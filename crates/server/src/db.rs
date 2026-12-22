//! `<data dir>/waymark.db`: users, device tokens and login failures. The admin
//! commands and the running server open it at the same time.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};

use crate::blobs::{BlobPath, parse_path};

/// AUTOINCREMENT: a removed user's id (and so their folder) is never reused.
/// `failures.key` is `user:<name>`, `pair:<name>:<ip>` or `ip:<ip>`.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    salt BLOB,
    kdf_json TEXT,
    auth_hash BLOB,
    auth_salt BLOB,
    verifier BLOB,
    recovery_wrap TEXT,
    reset_hash BLOB,
    setup_code_hash BLOB,
    setup_code_expires INTEGER,
    counter INTEGER NOT NULL DEFAULT 0,
    bytes_used INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS devices (
    id TEXT NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    token_hash BLOB NOT NULL UNIQUE,
    created_at INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    PRIMARY KEY (user_id, id)
);
CREATE TABLE IF NOT EXISTS failures (key TEXT NOT NULL, at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS failures_key ON failures (key, at);
CREATE TABLE IF NOT EXISTS server_secret (value BLOB NOT NULL);
";

const SETUP_CODE_SECS: i64 = 7 * 24 * 3600;
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

#[derive(Debug)]
pub enum Error {
    BadName,
    Exists,
    NoUser,
    Sql(rusqlite::Error),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::BadName => f.write_str("names are 1 to 32 characters of a-z, 0-9, _ and -"),
            Error::Exists => f.write_str("that user already exists"),
            Error::NoUser => f.write_str("no such user"),
            Error::Sql(e) => write!(f, "database: {e}"),
            Error::Io(e) => write!(f, "files: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Sql(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub struct UserRow {
    pub id: i64,
    pub name: String,
    /// Unix seconds.
    pub created_at: i64,
    pub devices: usize,
    /// False until the first device has set a password with the setup code.
    pub set_up: bool,
}

pub struct Db {
    conn: Mutex<Connection>,
    data_dir: PathBuf,
    secret: [u8; 32],
}

pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system's random source failed");
    bytes
}

pub(crate) fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// 40 random bits as `XXXX-XXXX`.
fn new_setup_code() -> String {
    let bits = random::<5>()
        .iter()
        .fold(0u64, |acc, b| acc << 8 | u64::from(*b));
    let mut code: String = (0..8)
        .map(|i| char::from(CROCKFORD[(bits >> (35 - 5 * i) & 31) as usize]))
        .collect();
    code.insert(4, '-');
    code
}

impl Db {
    /// Creates `data_dir` if needed; only the server's user can read it or the database.
    pub fn open(data_dir: &Path) -> Result<Db> {
        std::fs::create_dir_all(data_dir)?;
        private(data_dir, 0o700)?;
        let db_path = data_dir.join("waymark.db");
        let mut conn = Connection::open(&db_path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // SQLite gives a new -wal and -shm the database file's mode.
        for end in ["", "-wal", "-shm"] {
            let f = data_dir.join(format!("waymark.db{end}"));
            if f.exists() {
                private(&f, 0o600)?;
            }
        }
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.execute_batch(SCHEMA)?;
        // Files made before `bytes_used` was added; locked so two processes don't both add it.
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let has: bool = tx.query_row(
            "SELECT count(*) FROM pragma_table_info('users') WHERE name = 'bytes_used'",
            [],
            |r| r.get(0),
        )?;
        if !has {
            tx.execute_batch("ALTER TABLE users ADD COLUMN bytes_used INTEGER NOT NULL DEFAULT 0")?;
        }
        tx.commit()?;
        // One statement, so two processes opening at once agree on the secret.
        conn.execute(
            "INSERT INTO server_secret (value)
             SELECT ?1 WHERE NOT EXISTS (SELECT 1 FROM server_secret)",
            [random::<32>()],
        )?;
        let secret = conn.query_row("SELECT value FROM server_secret", [], |r| r.get(0))?;
        Ok(Db {
            conn: Mutex::new(conn),
            data_dir: data_dir.to_owned(),
            secret,
        })
    }

    pub fn server_secret(&self) -> [u8; 32] {
        self.secret
    }

    /// Where a user's blobs live.
    pub fn user_dir(&self, id: i64) -> PathBuf {
        self.data_dir.join("users").join(id.to_string())
    }

    /// What is stored instead of a setup code. Typed codes are read the
    /// Crockford way: case, spaces and dashes don't matter, O is 0, I and L are 1.
    pub fn setup_code_hash(&self, code: &str) -> [u8; 32] {
        let code: String = code
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            })
            .collect();
        Sha256::new()
            .chain_update(self.secret)
            .chain_update(code)
            .finalize()
            .into()
    }

    pub(crate) fn conn(&self) -> MutexGuard<'_, Connection> {
        // A panic mid-call rolled its transaction back; the connection is fine.
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns the one-time setup code; only its hash is kept.
    pub fn add_user(&self, name: &str) -> Result<String> {
        if !valid_name(name) {
            return Err(Error::BadName);
        }
        let code = new_setup_code();
        let now = now();
        let added = self.conn().execute(
            "INSERT INTO users (name, setup_code_hash, setup_code_expires, created_at)
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT (name) DO NOTHING",
            params![
                name,
                self.setup_code_hash(&code),
                now + SETUP_CODE_SECS,
                now
            ],
        )?;
        if added == 0 {
            return Err(Error::Exists);
        }
        Ok(code)
    }

    pub fn list_users(&self) -> Result<Vec<UserRow>> {
        let conn = self.conn();
        let mut query = conn.prepare(
            "SELECT id, name, created_at,
                    (SELECT count(*) FROM devices WHERE user_id = users.id),
                    auth_hash IS NOT NULL
             FROM users ORDER BY id",
        )?;
        let rows = query.query_map([], |r| {
            Ok(UserRow {
                id: r.get(0)?,
                name: r.get(1)?,
                created_at: r.get(2)?,
                devices: r.get::<_, i64>(3)? as usize,
                set_up: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Deletes the account and its files. Under the write lock the folder is
    /// renamed aside (an upload still running then can't write into it), and it is
    /// deleted after the commit. If the rename fails the account stays, so the
    /// command can be run again.
    pub fn remove_user(&self, name: &str) -> Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = user_id(&tx, name)?;
        clear_lockout(&tx, name)?;
        tx.execute("DELETE FROM users WHERE id = ?1", [id])?;
        let dir = self.user_dir(id);
        let aside = self
            .data_dir
            .join("users")
            .join(format!(".removed-{id}-{}", hex::encode(random::<8>())));
        let moved = match std::fs::rename(&dir, &aside) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(e) => return Err(e.into()),
        };
        if let Err(e) = tx.commit() {
            if moved {
                let _ = std::fs::rename(&aside, &dir);
            }
            return Err(e.into());
        }
        if moved {
            std::fs::remove_dir_all(&aside).map_err(|e| {
                std::io::Error::new(e.kind(), format!("left {} behind: {e}", aside.display()))
            })?;
        }
        Ok(())
    }

    /// A new setup code (the old password and devices stay) and no lockout.
    pub fn reset_login(&self, name: &str) -> Result<String> {
        let code = new_setup_code();
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = user_id(&tx, name)?;
        tx.execute(
            "UPDATE users SET setup_code_hash = ?1, setup_code_expires = ?2 WHERE id = ?3",
            params![self.setup_code_hash(&code), now() + SETUP_CODE_SECS, id],
        )?;
        clear_lockout(&tx, name)?;
        tx.commit()?;
        Ok(code)
    }

    /// Signs every device out and deletes their files, as revoking each one
    /// does; returns how many there were.
    pub fn revoke_devices(&self, name: &str) -> Result<usize> {
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = user_id(&tx, name)?;
        let devices: Vec<String> = tx
            .prepare("SELECT id FROM devices WHERE user_id = ?1")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for dev in &devices {
            forget_device(&tx, &self.user_dir(id), id, dev)?;
        }
        tx.commit()?;
        Ok(devices.len())
    }
}

/// Signs `dev` out and deletes its `devices/<dev>/` and `snapshots/<dev>-*`.
/// Run under the write lock: `bytes_used` drops by what is deleted and the change
/// counter goes up. Returns the new counter, or `None` if there was nothing.
// ponytail: files go before the commit; if the commit then fails, `bytes_used`
// stays too high (quota errs strict). Rename aside first if that ever matters.
pub(crate) fn forget_device(
    conn: &Connection,
    user_dir: &Path,
    user_id: i64,
    dev: &str,
) -> Result<Option<i64>> {
    let signed_in = conn.execute(
        "DELETE FROM devices WHERE user_id = ?1 AND id = ?2",
        params![user_id, dev],
    )? > 0;
    let folder = user_dir.join("devices").join(dev);
    let snapshots = user_dir.join("snapshots");
    // Parsed, not prefix-matched: `a-b-<seq>.bin` belongs to `a-b`, not `a`.
    let mine = |name: &str| {
        matches!(parse_path(&format!("snapshots/{name}")),
                 Ok(BlobPath::Snapshot { dev: d, .. }) if d == dev)
    };
    let mut files = entries(&folder, |_| true)?;
    let snaps = entries(&snapshots, mine)?;
    files.extend(snaps.iter().cloned());
    if !signed_in && files.is_empty() && !folder.exists() {
        return Ok(None);
    }
    let mut freed = 0u64;
    for f in &files {
        freed += std::fs::metadata(f)?.len();
    }
    let counter = conn.query_row(
        "UPDATE users SET bytes_used = max(bytes_used - ?1, 0), counter = counter + 1
         WHERE id = ?2 RETURNING counter",
        params![freed as i64, user_id],
        |r| r.get(0),
    )?;
    for f in &snaps {
        std::fs::remove_file(f)?;
    }
    if !snaps.is_empty() {
        std::fs::File::open(&snapshots)?.sync_all()?;
    }
    match std::fs::remove_dir_all(&folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    Ok(Some(counter))
}

/// Files in `dir` whose names pass `keep`; a missing folder is empty.
fn entries(dir: &Path, keep: impl Fn(&str) -> bool) -> Result<Vec<PathBuf>> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let mut out = vec![];
    for e in rd {
        let e = e?;
        if e.file_type()?.is_file() && e.file_name().to_str().is_some_and(&keep) {
            out.push(e.path());
        }
    }
    Ok(out)
}

#[cfg(unix)]
fn private(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn private(_: &Path, _: u32) -> std::io::Result<()> {
    Ok(())
}

pub fn valid_name(name: &str) -> bool {
    let ok = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-';
    (1..=32).contains(&name.len()) && name.bytes().all(ok)
}

fn user_id(conn: &Connection, name: &str) -> Result<i64> {
    conn.query_row("SELECT id FROM users WHERE name = ?1", [name], |r| r.get(0))
        .optional()?
        .ok_or(Error::NoUser)
}

/// Names hold no GLOB wildcards, so this matches this user only.
fn clear_lockout(conn: &Connection, name: &str) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM failures WHERE key = 'user:' || ?1 OR key GLOB 'pair:' || ?1 || ':*'",
        [name],
    )
}
