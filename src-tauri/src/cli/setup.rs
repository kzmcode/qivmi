//! `qivmi setup [--resume] [--check]` (requirements 2.8.1).
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::util::*;
use crate::auth::{keychain, AuthManager};
use crate::db::Db;
use crate::gmail::ratelimit::{RateLimiter, UNITS_PER_MINUTE};
use crate::gmail::GmailClient;
use crate::paths;

/// Qivmi's GitHub Pages site (homepage + privacy policy), required to publish the consent screen.
const PAGES_URL: &str = "https://kzmcode.github.io/qivmi";
const PAGES_DOMAIN: &str = "kzmcode.github.io";

#[derive(Debug, Default, Serialize, Deserialize)]
struct SetupState {
    /// Completed step numbers (1..=8).
    #[serde(default)]
    completed: Vec<u8>,
    #[serde(default)]
    project_id: Option<String>,
}

impl SetupState {
    fn path() -> PathBuf {
        paths::data_dir().join("setup-state.json")
    }
    fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    fn save(&self) {
        let _ = std::fs::create_dir_all(paths::data_dir());
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), s);
        }
    }
    fn done(&self, step: u8) -> bool {
        self.completed.contains(&step)
    }
    fn mark(&mut self, steps: &[u8]) {
        for s in steps {
            if !self.completed.contains(s) {
                self.completed.push(*s);
            }
        }
        self.save();
    }
}

fn gcloud_output(gcloud: &PathBuf, args: &[&str]) -> Option<String> {
    let out = Command::new(gcloud).args(args).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

fn gcloud_run(gcloud: &PathBuf, args: &[&str]) -> bool {
    Command::new(gcloud).args(args).status().map(|s| s.success()).unwrap_or(false)
}

pub fn run_setup(resume: bool) -> i32 {
    let mut state = if resume { SetupState::load() } else { SetupState::default() };
    if resume && !state.completed.is_empty() {
        println!("前回の続きから再開します（完了済みステップ: {:?}）。", state.completed);
    }
    println!("{}", bold("Qivmi セットアップ"));
    println!("自分の Google Cloud プロジェクトに OAuth クライアントを作成して Gmail に接続します（すべて無料）。\n");

    // Step 1
    println!("{}", bold("[1/8] 事前確認"));
    let gcloud = find_gcloud();
    let mut support_email: Option<String> = None;
    let mut use_gcloud = false;
    match &gcloud {
        Some(g) => {
            println!("gcloud を検出しました: {}", g.display());
            support_email = gcloud_output(g, &["auth", "list", "--filter=status:ACTIVE", "--format=value(account)"]).filter(|s| !s.is_empty());
            match &support_email {
                Some(a) => {
                    println!("gcloud のアクティブなアカウント: {a}");
                    use_gcloud = true;
                }
                None => {
                    println!("{}", warn_style("gcloud にログインしていません。自動化したい場合は別ターミナルで `gcloud auth login` を実行し、`qivmi setup --resume` で再開してください。"));
                    println!("今回は手動（ブラウザ案内）で進めます。");
                }
            }
        }
        None => println!("gcloud が見つかりません。ブラウザの案内に従って手動で進めます。（`brew install --cask gcloud-cli` で後から自動化も可能です）"),
    }
    state.mark(&[1]);

    // Steps 2-3
    if !(state.done(2) && state.done(3)) || state.project_id.is_none() {
        let mut project_id: Option<String> = state.project_id.clone();
        if use_gcloud {
            let g = gcloud.as_ref().unwrap();
            let id = project_id.clone().unwrap_or_else(random_project_id);
            if !state.done(2) {
                println!("\n{}", bold(&format!("[2/8] プロジェクト作成: {id}")));
                if gcloud_run(g, &["projects", "create", &id]) {
                    state.project_id = Some(id.clone());
                    state.mark(&[2]);
                    project_id = Some(id.clone());
                } else {
                    eprintln!("{}", err_style("プロジェクトの作成に失敗しました。手動手順に切り替えます。"));
                    use_gcloud = false;
                }
            }
            if use_gcloud && !state.done(3) {
                println!("\n{}", bold("[3/8] Gmail API の有効化"));
                if gcloud_run(g, &["services", "enable", "gmail.googleapis.com", "--project", &id]) {
                    state.mark(&[3]);
                } else {
                    eprintln!("{}", err_style("Gmail API の有効化に失敗しました。手動手順に切り替えます。"));
                    use_gcloud = false;
                }
            }
        }
        if !use_gcloud && !(state.done(2) && state.done(3)) {
            println!("\n{}", bold("[2-3/8] プロジェクト作成と Gmail API 有効化（手動）"));
            if project_id.is_none() {
                println!("ブラウザでプロジェクト作成ページを開きます。プロジェクト名は `qivmi` など自由です。");
                open_url("https://console.cloud.google.com/projectcreate");
                println!("作成後、プロジェクト ID（名前の下に表示される英数字とハイフンの文字列）を入力してください。");
                loop {
                    match prompt("プロジェクト ID: ") {
                        Some(s) if !s.trim().is_empty() => {
                            project_id = Some(s.trim().to_string());
                            break;
                        }
                        Some(_) => continue,
                        None => {
                            eprintln!("入力が中断されました。");
                            return 1;
                        }
                    }
                }
            }
            let pid = project_id.clone().unwrap();
            state.project_id = Some(pid.clone());
            state.save();
            println!("Gmail API のページを開きます。「有効にする」を押してください。");
            open_url(&format!("https://console.cloud.google.com/apis/library/gmail.googleapis.com?project={pid}"));
            wait_enter("有効化できたら Enter を押してください...");
            state.mark(&[2, 3]);
        }
    }
    let pid = match state.project_id.clone() {
        Some(p) => p,
        None => {
            eprintln!("プロジェクト ID が不明です。`qivmi setup` を最初からやり直してください。");
            return 1;
        }
    };
    println!("プロジェクト ID: {}", bold(&pid));

    // Steps 4-5
    if !state.done(4) {
        println!("\n{}", bold("[4/8] OAuth 同意画面の設定"));
        println!("ブラウザで「Google Auth Platform」を開きます。表示される案内に従い、次の値を入力してください。");
        println!("  アプリ名         : {}", bold("Qivmi"));
        println!("  対象 (User type) : {}", bold("外部"));
        println!("  サポートメール   : {}", bold(support_email.as_deref().unwrap_or("自分の Gmail アドレス")));
        println!("  連絡先メール     : 自分のアドレス");
        println!("  ホームページ     : {}", bold(&format!("{PAGES_URL}/")));
        println!("  プライバシー ポリシー: {}", bold(&format!("{PAGES_URL}/privacy")));
        println!("  承認済みドメイン : {}", bold(PAGES_DOMAIN));
        println!("    （ホームページとプライバシー ポリシーがないと「本番環境」に公開できません。ロゴは設定しないでください）");
        println!("  スコープ         : {}, {}, {}", bold("https://www.googleapis.com/auth/gmail.modify"), bold("openid"), bold("email"));
        println!("    （「データアクセス」→「スコープを追加または削除」から追加）");
        open_url(&format!("https://console.cloud.google.com/auth/branding?project={pid}"));
        wait_enter("同意画面の設定が終わったら Enter を押してください...");
        state.mark(&[4]);
    }
    if !state.done(5) {
        println!();
        banner(&[
            "[5/8] 重要: 公開ステータスを「本番環境」にしてください",
            "",
            "  「対象」ページで「アプリを公開」を押し、「本番環境」へ移行します。",
            "  （審査の申請は不要です。確認画面で「確認」を押すだけです）",
            "",
            "  これを行わないと「テスト」のままになり、",
            "  ログインが 7 日ごとに失効します。必ず実施してください。",
        ]);
        open_url(&format!("https://console.cloud.google.com/auth/audience?project={pid}"));
        loop {
            match prompt(&warn_style("「本番環境」に公開しましたか？ [y/N]: ")) {
                Some(s) if matches!(s.trim().to_lowercase().as_str(), "y" | "yes") => break,
                Some(_) => println!("公開ステータスが「本番環境」になるまで次に進めません（Ctrl-C で中断し、`qivmi setup --resume` で再開できます）。"),
                None => return 1,
            }
        }
        println!("（初回ログイン時に「Google はこのアプリを確認していません」と出たら「詳細」→「Qivmi（安全ではないページ）に移動」で進みます。自分のプロジェクトなので問題ありません）");
        state.mark(&[5]);
    }

    // Step 6
    if !state.done(6) {
        println!("\n{}", bold("[6/8] OAuth クライアント ID の作成"));
        println!("  アプリケーションの種類: {}", bold("デスクトップ アプリ"));
        println!("  名前: 任意（例: qivmi）");
        println!("作成後、「JSON をダウンロード」で client_secret_*.json を保存してください。");
        open_url(&format!("https://console.cloud.google.com/auth/clients/create?project={pid}"));
        println!("（既に作成済みの場合: https://console.cloud.google.com/auth/clients?project={pid} ）");
        wait_enter("JSON をダウンロードできたら Enter を押してください...");
        state.mark(&[6]);
    }

    let http = crate::http_client();
    let auth = Arc::new(AuthManager::new(http.clone()));

    // Step 7
    if !state.done(7) || matches!(keychain::load_client(), Ok(None) | Err(_)) {
        println!("\n{}", bold("[7/8] 認証情報の取り込み"));
        loop {
            let Some(raw) = prompt("client_secret_*.json のパス（ファイルをここにドラッグ＆ドロップ可）: ") else {
                return 1;
            };
            let path = clean_path(&raw);
            if path.is_empty() {
                continue;
            }
            let json = match std::fs::read_to_string(&path) {
                Ok(j) => j,
                Err(e) => {
                    eprintln!("{}", err_style(&format!("読み込めません: {path} ({e})")));
                    continue;
                }
            };
            match auth.import_client(&json) {
                Ok(info) => {
                    println!("{} クライアント ID {} をキーチェーンに保存しました。", ok_style("OK"), mask_client_id(&info.client_id));
                    if confirm("取り込み元の JSON ファイルを削除しますか？（推奨）") {
                        match std::fs::remove_file(&path) {
                            Ok(_) => println!("削除しました。"),
                            Err(e) => eprintln!("削除できませんでした: {e}"),
                        }
                    }
                    state.mark(&[7]);
                    break;
                }
                Err(e) => eprintln!("{}", err_style(&format!("認証情報として使えません: {e}"))),
            }
        }
    }

    // Step 8
    println!("\n{}", bold("[8/8] 動作確認（Gmail ログイン）"));
    println!("ブラウザが開きます。Gmail アカウントでログインし、権限を許可してください。");
    let rt = match tokio::runtime::Runtime::new() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("ランタイムの初期化に失敗しました: {e}");
            return 1;
        }
    };
    let result: crate::error::Result<(String, String)> = rt.block_on(async {
        let login = auth
            .login(&[], |url| {
                open_url(url);
                println!("ブラウザが開かない場合は次の URL を開いてください:\n{url}");
            })
            .await?;
        let gmail = GmailClient::new(login.account_id.clone(), http.clone(), auth.clone(), Arc::new(RateLimiter::new(UNITS_PER_MINUTE)));
        let profile = gmail.get_profile().await?;
        std::fs::create_dir_all(paths::data_dir())?;
        let db = Db::open(&paths::db_path())?;
        db.upsert_account(&login.account_id, &login.email, login.display_name.as_deref())?;
        Ok((login.email, profile.email_address))
    });
    match result {
        Ok((email, profile_email)) => {
            state.mark(&[8]);
            println!("\n{} {} （{}）でログインし、Gmail への接続を確認しました。", ok_style("セットアップ完了:"), email, profile_email);
            println!("Qivmi アプリを起動すると、初回同期が自動的に始まります。");
            let _ = std::fs::remove_file(SetupState::path());
            0
        }
        Err(e) => {
            eprintln!("{}", err_style(&format!("ログインまたは動作確認に失敗しました: {e}")));
            eprintln!("原因の候補: 同意画面が「テスト」のまま／スコープ未設定／クライアントの種類が「デスクトップ」ではない。");
            eprintln!("修正後 `qivmi setup --resume` で再開できます。");
            1
        }
    }
}

pub fn run_check() -> i32 {
    let mut ok = true;
    println!("{}", bold("Qivmi セットアップ診断"));

    match keychain::load_client() {
        Ok(Some(c)) => {
            println!("{} OAuth クライアント: 登録済み ({})", ok_style("OK "), mask_client_id(&c.client_id));
            if let Some(p) = c.project_id {
                println!("     プロジェクト ID: {p}");
            }
        }
        Ok(None) => {
            ok = false;
            println!("{} OAuth クライアント: 未登録（`qivmi setup` を実行してください）", err_style("NG "));
        }
        Err(e) => {
            ok = false;
            println!("{} OAuth クライアント: キーチェーンを読めません ({e})", err_style("NG "));
        }
    }

    if paths::db_path().exists() {
        match Db::open(&paths::db_path()).and_then(|d| d.list_accounts()) {
            Ok(accts) if accts.is_empty() => {
                ok = false;
                println!("{} アカウント: 未登録", err_style("NG "));
            }
            Ok(accts) => {
                for a in accts {
                    let token = match keychain::load_refresh_token(&a.id) {
                        Ok(Some(_)) => true,
                        _ => false,
                    };
                    let mut problems = vec![];
                    if !token {
                        problems.push("リフレッシュトークンがキーチェーンにありません");
                    }
                    if a.needs_reauth {
                        problems.push("再ログインが必要です (needs_reauth)");
                    }
                    if problems.is_empty() {
                        println!("{} アカウント: {} （トークンあり）", ok_style("OK "), a.email);
                    } else {
                        ok = false;
                        println!("{} アカウント: {} — {}", err_style("NG "), a.email, problems.join(" / "));
                    }
                }
            }
            Err(e) => {
                ok = false;
                println!("{} データベースを読めません: {e}", err_style("NG "));
            }
        }
    } else {
        ok = false;
        println!("{} アカウント: データベースがありません（未ログイン）", err_style("NG "));
    }

    println!();
    banner(&[
        "注意: 同意画面の公開ステータスが「本番環境」であることを確認してください。",
        "「テスト」のままだとログインが 7 日で失効します。API では確認できません。",
        "確認: https://console.cloud.google.com/auth/audience",
    ]);
    if ok {
        0
    } else {
        1
    }
}
