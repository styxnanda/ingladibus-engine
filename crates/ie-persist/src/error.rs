//! Errors for saving and loading.

use std::fmt;

/// Why a save could not be written or read.
#[derive(Clone, Eq, PartialEq, Debug)]
pub enum PersistError {
    /// The file system refused.
    Io(String),
    /// Not an IE save file.
    BadMagic,
    /// Saved by a different format version.
    UnsupportedVersion(u32),
    /// The file is damaged or too large.
    Corrupt(String),
    /// Saved with different content packs.
    ContentMismatch,
    /// The database refused.
    Db(String),
    /// The world inside the file is inconsistent.
    Sim(String),
}

impl fmt::Display for PersistError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PersistError::Io(e) => write!(f, "file error: {e}"),
            PersistError::BadMagic => f.write_str("not an Ingladibus save file"),
            PersistError::UnsupportedVersion(v) => {
                write!(f, "save format version {v} is not supported by this build")
            }
            PersistError::Corrupt(why) => write!(f, "save file is damaged: {why}"),
            PersistError::ContentMismatch => {
                f.write_str("the save was made with different content packs")
            }
            PersistError::Db(e) => write!(f, "database error: {e}"),
            PersistError::Sim(e) => write!(f, "invalid world in save: {e}"),
        }
    }
}

impl std::error::Error for PersistError {}

impl From<std::io::Error> for PersistError {
    fn from(e: std::io::Error) -> Self {
        PersistError::Io(e.to_string())
    }
}

impl From<rusqlite::Error> for PersistError {
    fn from(e: rusqlite::Error) -> Self {
        PersistError::Db(e.to_string())
    }
}
