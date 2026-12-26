#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("loro: {0}")]
    Loro(String),
    #[error("sqlite: {0}")]
    Sqlite(rusqlite::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("locked: {0}")]
    Locked(String),
    /// A locked note, or a lock action, while its lock key isn't held.
    #[error("note locked: {0}")]
    NoteLocked(String),
}

impl From<rusqlite::Error> for Error {
    /// A full disk is the same whoever meets it first, so the apps need to know only one error.
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DiskFull) => {
                let full = if cfg!(windows) { 112 } else { 28 };
                Error::Io(std::io::Error::from_raw_os_error(full))
            }
            _ => Error::Sqlite(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_says_a_full_disk_as_the_system_does() {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE t(x); PRAGMA max_page_count = 3")
            .unwrap();
        let fill = "INSERT INTO t VALUES (zeroblob(100000))";
        let full: Error = db.execute(fill, []).unwrap_err().into();
        assert!(matches!(full, Error::Io(_)), "{full}");
        #[cfg(unix)]
        assert_eq!(
            full.to_string(),
            "io: No space left on device (os error 28)"
        );
        let other: Error = db.execute("nonsense", []).unwrap_err().into();
        assert!(matches!(other, Error::Sqlite(_)), "{other}");
    }
}
