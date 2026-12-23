//! A synthetic `NoteStore.sqlite` (community schema, no personal data) in a temp container.
use std::io::Write;
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use prost::Message;
use rusqlite::Connection;
use rusqlite::config::DbConfig;
use waymark_core::import::apple_notes::proto;

const ACCOUNT: i64 = 14;
const FOLDER: i64 = 15;
const NOTE: i64 = 12;

/// Gzipped `NoteStoreProto` holding `text`.
pub fn body(text: &str) -> Vec<u8> {
    rich(&[(text, proto::AttributeRun::default())])
}

/// Gzipped `NoteStoreProto`: the pieces' text in order, each with its run (length filled in).
pub fn rich(parts: &[(&str, proto::AttributeRun)]) -> Vec<u8> {
    let msg = proto::NoteStoreProto {
        document: Some(proto::Document {
            version: Some(0),
            note: Some(proto::Note {
                note_text: Some(parts.iter().map(|p| p.0).collect()),
                attribute_run: parts
                    .iter()
                    .map(|(text, run)| proto::AttributeRun {
                        length: Some(text.encode_utf16().count() as i32),
                        ..run.clone()
                    })
                    .collect(),
            }),
        }),
    };
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    gz.write_all(&msg.encode_to_vec()).unwrap();
    gz.finish().unwrap()
}

/// A note row. `data` is the raw `ZICNOTEDATA.ZDATA` (use [`body`]).
pub struct Note {
    pub identifier: String,
    pub title: String,
    pub data: Vec<u8>,
    pub pinned: bool,
    pub locked: bool,
    /// Core Data seconds.
    pub created: f64,
    pub modified: f64,
}

impl Note {
    /// A note whose text is `title` then `text` on the next line.
    pub fn new(identifier: &str, title: &str, text: &str) -> Self {
        Note {
            identifier: identifier.into(),
            title: title.into(),
            data: body(&format!("{title}\n{text}")),
            pinned: false,
            locked: false,
            created: 0.0,
            modified: 0.0,
        }
    }
}

/// Writes `<container>/NoteStore.sqlite` in WAL mode. The connection stays open (like Notes
/// running) until dropped, and closing doesn't checkpoint, so the WAL is left behind.
pub struct Builder {
    pub conn: Connection,
    pub container: PathBuf,
}

impl Builder {
    pub fn new(container: &Path) -> Self {
        std::fs::create_dir_all(container).unwrap();
        let conn = Connection::open(container.join("NoteStore.sqlite")).unwrap();
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
            .unwrap();
        conn.pragma_update(None, "journal_mode", "WAL").unwrap();
        conn.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE Z_PRIMARYKEY (Z_ENT INTEGER PRIMARY KEY, Z_NAME VARCHAR, Z_SUPER INTEGER, Z_MAX INTEGER);
             INSERT INTO Z_PRIMARYKEY VALUES ({ACCOUNT}, 'ICAccount', 0, 0), ({FOLDER}, 'ICFolder', 0, 0), ({NOTE}, 'ICNote', 0, 0);
             CREATE TABLE ZICCLOUDSYNCINGOBJECT (
                Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZIDENTIFIER VARCHAR,
                ZACCOUNTTYPE INTEGER, ZNAME VARCHAR,
                ZTITLE1 VARCHAR, ZTITLE2 VARCHAR, ZPARENT INTEGER, ZOWNER INTEGER, ZFOLDERTYPE INTEGER,
                ZFOLDER INTEGER, ZNOTEDATA INTEGER, ZISPINNED INTEGER, ZISPASSWORDPROTECTED INTEGER,
                ZMARKEDFORDELETION INTEGER, ZCREATIONDATE1 TIMESTAMP, ZCREATIONDATE3 TIMESTAMP,
                ZMODIFICATIONDATE1 TIMESTAMP);
             CREATE TABLE ZICNOTEDATA (Z_PK INTEGER PRIMARY KEY, Z_ENT INTEGER, Z_OPT INTEGER, ZNOTE INTEGER, ZDATA BLOB);"
        ))
        .unwrap();
        Builder {
            conn,
            container: container.into(),
        }
    }

    /// `kind` 1 = iCloud, 3 = On My Mac (`ZACCOUNTTYPE`). Returns its `Z_PK`.
    pub fn account(&self, name: &str, kind: i64) -> i64 {
        self.conn
            .execute(
                "INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_ENT, ZIDENTIFIER, ZACCOUNTTYPE, ZNAME) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![ACCOUNT, format!("ACCOUNT-{name}"), kind, name],
            )
            .unwrap();
        self.conn.last_insert_rowid()
    }

    /// `kind` (`ZFOLDERTYPE`): 0 plain, 1 Recently Deleted, 3 smart.
    pub fn folder(&self, account: i64, parent: Option<i64>, title: &str, kind: i64) -> i64 {
        self.conn
            .execute(
                "INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_ENT, ZIDENTIFIER, ZTITLE2, ZPARENT, ZOWNER, ZFOLDERTYPE)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                rusqlite::params![FOLDER, format!("FOLDER-{title}"), title, parent, account, kind],
            )
            .unwrap();
        self.conn.last_insert_rowid()
    }

    pub fn note(&self, folder: i64, n: Note) -> i64 {
        self.conn
            .execute(
                "INSERT INTO ZICNOTEDATA (Z_ENT, ZDATA) VALUES (0, ?1)",
                [&n.data],
            )
            .unwrap();
        let data = self.conn.last_insert_rowid();
        self.conn
            .execute(
                "INSERT INTO ZICCLOUDSYNCINGOBJECT (Z_ENT, ZIDENTIFIER, ZTITLE1, ZFOLDER, ZNOTEDATA, ZISPINNED,
                 ZISPASSWORDPROTECTED, ZMARKEDFORDELETION, ZCREATIONDATE3, ZMODIFICATIONDATE1)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?9)",
                rusqlite::params![
                    NOTE,
                    n.identifier,
                    n.title,
                    folder,
                    data,
                    n.pinned,
                    n.locked,
                    n.created,
                    n.modified
                ],
            )
            .unwrap();
        let pk = self.conn.last_insert_rowid();
        self.conn
            .execute(
                "UPDATE ZICNOTEDATA SET ZNOTE = ?1 WHERE Z_PK = ?2",
                [pk, data],
            )
            .unwrap();
        pk
    }

    /// Moves everything so far into the main file; later writes stay in the WAL.
    pub fn checkpoint(&self) {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
}
