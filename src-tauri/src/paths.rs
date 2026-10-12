//! Filesystem locations (usable from both GUI and CLI).
use std::path::PathBuf;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

pub fn ensure_private_dir(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

pub fn restrict_file(path: &std::path::Path) -> std::io::Result<()> {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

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
