//! `install-app`, `uninstall-app`, `reset`.
use std::path::{Path, PathBuf};
use std::process::Command;

use super::util::*;
use crate::auth::keychain;
use crate::db::Db;
use crate::paths;

/// The `X.app` bundle containing `exe` (…/X.app/Contents/MacOS/bin), if any.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    if macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && app.extension()? == "app" {
        Some(app.to_path_buf())
    } else {
        None
    }
}

fn find_source_bundle() -> Option<PathBuf> {
    if let Some(b) = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok()).and_then(|e| bundle_of(&e)) {
        return Some(b);
    }
    let prefix = Command::new("brew").args(["--prefix"]).output().ok().filter(|o| o.status.success())?;
    let prefix = String::from_utf8_lossy(&prefix.stdout).trim().to_string();
    let p = PathBuf::from(prefix).join("opt/quiv/quiv.app");
    p.exists().then_some(p)
}

pub fn install_app() -> i32 {
    let Some(src) = find_source_bundle() else {
        eprintln!("{}", err_style("quiv.app が見つかりません。`brew install quiv` でインストールしてから実行してください。"));
        return 1;
    };
    let dest = user_apps_bundle();
    if let Some(parent) = dest.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            eprintln!("{}", err_style(&format!("{} を作成できません: {e}", parent.display())));
            return 1;
        }
    }
    if dest.exists() {
        if let Err(e) = std::fs::remove_dir_all(&dest) {
            eprintln!("{}", err_style(&format!("既存の {} を削除できません: {e}", dest.display())));
            return 1;
        }
    }
    println!("コピー中: {} -> {}", src.display(), dest.display());
    match Command::new("ditto").arg(&src).arg(&dest).status() {
        Ok(s) if s.success() => {
            println!("{} ~/Applications/quiv.app に配置しました。", ok_style("完了:"));
            println!("起動方法: Spotlight（Cmd+Space）で「quiv」と入力、または `open ~/Applications/quiv.app`");
            0
        }
        Ok(s) => {
            eprintln!("{}", err_style(&format!("ditto が失敗しました ({s})")));
            1
        }
        Err(e) => {
            eprintln!("{}", err_style(&format!("ditto を実行できません: {e}")));
            1
        }
    }
}

pub fn uninstall_app(yes: bool) -> i32 {
    let dest = user_apps_bundle();
    if !dest.exists() {
        println!("{} は存在しません。", dest.display());
        return 0;
    }
    if !yes && !confirm(&format!("{} を削除しますか？", dest.display())) {
        println!("中止しました。");
        return 0;
    }
    match std::fs::remove_dir_all(&dest) {
        Ok(_) => {
            println!("{} 削除しました。続けて `brew uninstall quiv` で本体を削除できます。", ok_style("完了:"));
            0
        }
        Err(e) => {
            eprintln!("{}", err_style(&format!("削除できません: {e}")));
            1
        }
    }
}

pub fn reset(all: bool, yes: bool) -> i32 {
    println!("{}", bold("削除対象:"));
    println!("  ローカル DB・キャッシュ: {}", paths::data_dir().display());
    if all {
        println!("  ログ: {}", paths::log_dir().display());
        println!("  一時ファイル: {}", paths::temp_attachment_dir().display());
        println!("  キーチェーン: OAuth クライアント情報とすべてのアカウントのリフレッシュトークン");
    }
    println!("（Gmail 上のメールには影響しません）");
    if !yes && !confirm("本当に削除しますか？") {
        println!("中止しました。");
        return 0;
    }

    let mut failed = false;
    // Read account ids before the DB is deleted.
    let mut account_ids: Vec<String> = vec![];
    if all && paths::db_path().exists() {
        match Db::open(&paths::db_path()).and_then(|d| d.list_accounts()) {
            Ok(a) => account_ids = a.into_iter().map(|a| a.id).collect(),
            Err(e) => eprintln!("アカウント一覧を読めませんでした（キーチェーンのトークンは一部残る可能性があります）: {e}"),
        }
    }
    let mut dirs_to_remove = vec![paths::data_dir()];
    if all {
        dirs_to_remove.push(paths::log_dir());
        dirs_to_remove.push(paths::temp_attachment_dir());
    }
    for d in dirs_to_remove {
        if d.exists() {
            match std::fs::remove_dir_all(&d) {
                Ok(_) => println!("削除: {}", d.display()),
                Err(e) => {
                    failed = true;
                    eprintln!("{}", err_style(&format!("削除できません {}: {e}", d.display())));
                }
            }
        }
    }
    if all {
        for id in &account_ids {
            if let Err(e) = keychain::delete_refresh_token(id) {
                failed = true;
                eprintln!("リフレッシュトークンを削除できません ({id}): {e}");
            }
        }
        if let Err(e) = keychain::delete_client() {
            failed = true;
            eprintln!("クライアント情報を削除できません: {e}");
        } else {
            println!("キーチェーンの認証情報を削除しました。");
        }
    }
    println!("{}", if failed { err_style("一部の削除に失敗しました。") } else { ok_style("完了しました。") });
    if failed {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_detection() {
        assert_eq!(bundle_of(Path::new("/opt/x/quiv.app/Contents/MacOS/quiv")), Some(PathBuf::from("/opt/x/quiv.app")));
        assert_eq!(bundle_of(Path::new("/usr/local/bin/quiv")), None);
    }
}
