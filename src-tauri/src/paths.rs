//! Filesystem locations (usable from both GUI and CLI).
use std::path::PathBuf;

/// ~/Library/Application Support/quiv
pub fn data_dir() -> PathBuf {
    dirs::data_dir().expect("no data dir").join("quiv")
}

pub fn db_path() -> PathBuf {
    data_dir().join("quiv.db")
}

/// ~/Library/Logs/quiv
pub fn log_dir() -> PathBuf {
    dirs::home_dir().expect("no home dir").join("Library/Logs/quiv")
}

/// Temp dir for opened attachments (deleted on exit).
pub fn temp_attachment_dir() -> PathBuf {
    std::env::temp_dir().join("quiv-attachments")
}
