#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("loro: {0}")]
    Loro(String),
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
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

pub type Result<T> = std::result::Result<T, Error>;
