# Qivmi

Gmail のメールを **相手ごと** にまとめ、チャット形式（吹き出し UI）で閲覧・送信できる macOS アプリです。Tauri 2 + Rust + React 製で、軽量・高速・完全無料で動くことを目指しています。

- サーバーレス: メールデータは自分の Mac と Google の間でのみ通信します
- 無料: GCP の課金設定、Apple Developer Program、Google の審査はいずれも不要です
- 対応 OS: macOS 13 (Ventura) 以降

## 主な機能

- 相手ごとのトークリスト、吹き出し形式のスレッド表示
- 検索（日本語対応の全文検索）・フィルタ
- 返信・新規送信（取り消し猶予つき）、下書き保存
- 会話ごとの「すべて既読にする」、会話・メール単位でのゴミ箱への移動
- 通知、複数アカウント
- HTML メールはサニタイズして表示（外部画像は既定でブロック）

## インストール

Homebrew の自作 tap から、お使いの Mac でソースからビルドします（初回 5〜15 分、ビルド中は 2〜3GB ほどのディスクを使います）。事前に Xcode Command Line Tools（`xcode-select --install`）が必要です。

```sh
brew tap kzmcode/tap
brew install qivmi        # ソースからビルド
qivmi install-app         # ~/Applications/Qivmi.app に配置
qivmi setup               # GCP 設定と Gmail ログイン
```

自分の Mac でビルドするため、署名・公証なしでも Gatekeeper の警告なしに起動できます。

## GCP セットアップ（利用者ごと・すべて無料）

Qivmi は、各利用者が自分の GCP プロジェクトに OAuth クライアントを作る方式（BYO クライアント）です。請求先アカウントの登録は不要です。通常は `qivmi setup` が手順を案内し、`gcloud` があれば一部を自動化します。手動で行う場合は次のとおりです。

1. [Google Cloud Console](https://console.cloud.google.com/projectcreate) でプロジェクトを作成（例: `qivmi-abc123`）
2. Gmail API を有効化
3. 「Google Auth Platform」で同意画面を設定
   - 対象: **外部**
   - アプリ名: `Qivmi`（任意）、サポートメール: 自分のアドレス
   - ブランディングの「アプリのホームページ」: `https://kzmcode.github.io/qivmi/`、「アプリのプライバシー ポリシーへのリンク」: `https://kzmcode.github.io/qivmi/privacy`、「承認済みドメイン」: `kzmcode.github.io`（本番環境への公開に必須。Qivmi 公式のページをそのまま入力してかまいません）
   - アプリのロゴは設定しない（ロゴを設定すると Google の確認が必要になります）
   - スコープ: `gmail.modify`、`openid`、`email`
4. **公開ステータスを「本番環境」に変更**（「アプリを公開」を押す。審査申請は不要）
   - 「テスト」のままだとリフレッシュトークンが **7 日で失効** し、毎週再ログインが必要になります
   - 初回ログイン時に「Google はこのアプリを確認していません」と表示されたら、「詳細」→「Qivmi（安全ではないページ）に移動」で進みます。自分で作ったプロジェクトなので問題ありません
5. OAuth クライアント ID を **「デスクトップ アプリ」** で作成し、JSON をダウンロード
6. `qivmi setup` またはアプリの初回起動ウィザードで JSON を取り込む（キーチェーンに保存されます。取り込み元ファイルは削除を推奨します）

注意: Gmail スコープを含むリフレッシュトークンは、Google アカウントのパスワード変更時にも失効します。その場合は再ログインしてください。

## 使い方

```sh
qivmi setup            # 初期設定（途中で止めた場合は qivmi setup --resume で再開）
qivmi setup --check    # 設定状態の診断
qivmi install-app      # ~/Applications/Qivmi.app に配置
qivmi uninstall-app    # ~/Applications/Qivmi.app を削除
qivmi reset            # ローカル DB・キャッシュを削除
qivmi reset --all      # ログ・キーチェーンの認証情報も含めて完全削除
qivmi --version
```

セットアップ後は Spotlight で「Qivmi」を起動します。初回起動時に同期が始まります。`--yes` を付けると確認を省略できます（`uninstall-app`, `reset`）。

## 更新・アンインストール

```sh
brew upgrade qivmi     # 再ビルドされます
qivmi install-app      # 新しいアプリを ~/Applications に再配置
```

```sh
qivmi uninstall-app    # アプリを削除
brew uninstall qivmi   # 本体を削除
qivmi reset --all      # （任意）ローカルデータとキーチェーンの認証情報を削除
```

## 開発

Node.js 22.23.4 以降（CVE-2026-111497 の修正版）、Rust（stable）、Xcode Command Line Tools が必要です。

```sh
npm install
npm run tauri dev      # 開発モードで起動
npm run bindings       # Rust の型から src/bindings.ts を再生成
npm run build          # フロントエンドのビルド
cd src-tauri && cargo test
```

仕様は [requirements.md](requirements.md) を参照してください。Homebrew tap のテンプレートは [packaging/homebrew](packaging/homebrew/README.md) にあります。

## プライバシー

- メールデータは自分の Mac と Google の間でのみ通信します。開発者や第三者のサーバーには送信しません（テレメトリ・クラッシュレポートの外部送信もしません）
- OAuth のリフレッシュトークンと、自分で登録したクライアント ID・シークレットは macOS キーチェーンに保存します。ソースコードやバイナリには埋め込まれていません
- ローカル DB の暗号化は FileVault に依存します
- HTML メールは Rust 側でサニタイズし、スクリプト無効のサンドボックス iframe で表示します。外部リソースは既定でブロックします
- すべての通信は HTTPS です

## ライセンス

MIT
