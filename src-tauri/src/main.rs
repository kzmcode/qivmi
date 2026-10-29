// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // With a subcommand (or --version/--help) run as CLI without opening a window.
    if std::env::args_os().len() > 1 && !qivmi_lib::cli::is_gui_launch() {
        std::process::exit(qivmi_lib::cli::run());
    }
    qivmi_lib::run()
}
