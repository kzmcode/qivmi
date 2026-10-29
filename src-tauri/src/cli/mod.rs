//! CLI subcommands (clap): `setup [--resume] [--check]`, `install-app`, `uninstall-app`,
//! `reset [--all]`, `--version`. Runs without opening a window.
mod app;
mod debug;
mod setup;
mod util;

use clap::{Parser, Subcommand};

/// True when the extra args are ones macOS/Tauri may pass on GUI launch (e.g. `-psn_…`),
/// i.e. we should start the GUI anyway.
pub fn is_gui_launch() -> bool {
    std::env::args().skip(1).all(|a| a.starts_with("-psn_") || a == "-NSDocumentRevisionsDebugMode")
}

#[derive(Parser)]
#[command(name = "qivmi", version, about = "Gmail をチャット形式で読む macOS アプリ Qivmi", disable_help_subcommand = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// GCP プロジェクトと OAuth クライアントを設定し、Gmail にログインする
    Setup {
        /// 前回中断したところから再開する
        #[arg(long)]
        resume: bool,
        /// 設定状態を診断する（変更はしない）
        #[arg(long)]
        check: bool,
    },
    /// Qivmi.app を ~/Applications にコピーする
    InstallApp,
    /// ~/Applications/Qivmi.app を削除する
    UninstallApp {
        /// 確認を省略する
        #[arg(short, long)]
        yes: bool,
    },
    /// ローカルデータを削除する
    Reset {
        /// ログ・一時ファイル・キーチェーンの認証情報も削除する
        #[arg(long)]
        all: bool,
        /// 確認を省略する
        #[arg(short, long)]
        yes: bool,
    },
    /// Print a message's MIME structure (diagnostics; no content is printed)
    #[command(hide = true)]
    DebugMime { gmail_id: String },
}

/// Parse args and run. Returns process exit code.
pub fn run() -> i32 {
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            return e.exit_code();
        }
    };
    match cli.command {
        None => {
            use clap::CommandFactory;
            let _ = Cli::command().print_help();
            0
        }
        Some(Cmd::Setup { check: true, .. }) => setup::run_check(),
        Some(Cmd::Setup { resume, .. }) => setup::run_setup(resume),
        Some(Cmd::InstallApp) => app::install_app(),
        Some(Cmd::UninstallApp { yes }) => app::uninstall_app(yes),
        Some(Cmd::Reset { all, yes }) => app::reset(all, yes),
        Some(Cmd::DebugMime { gmail_id }) => debug::run(&gmail_id),
    }
}
