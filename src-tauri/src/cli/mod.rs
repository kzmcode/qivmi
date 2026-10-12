//! CLI subcommands (clap): `setup [--resume] [--check]`, `install-app`, `uninstall-app`,
//! `reset [--all]`, `--version`. Runs without opening a window.

/// True when the extra args are ones macOS/Tauri may pass on GUI launch (e.g. `-psn_…`),
/// i.e. we should start the GUI anyway.
pub fn is_gui_launch() -> bool {
    std::env::args().skip(1).all(|a| a.starts_with("-psn_") || a == "-NSDocumentRevisionsDebugMode")
}

/// Parse args and run. Returns process exit code.
pub fn run() -> i32 {
    todo!()
}
