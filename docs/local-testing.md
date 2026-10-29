# ローカルでの動作確認（配布準備の前に）

GitHub リポジトリや Homebrew tap を用意しなくても、手元の Mac でアプリをビルドして実際の Gmail アカウントで試せます。必要なのは **Google Cloud の OAuth クライアント（[manual-steps.md](manual-steps.md) の §2）だけ**です。

## 0. 前提

- Xcode Command Line Tools、Rust（stable）、Node.js 22.23.4 以降（Node.js 20 以前は CVE-2026-111497 の修正がないため不可）
- 依存関係のインストール：`npm install`

## 1. 開発モードで起動（おすすめ）

```sh
npm run tauri dev
```

Vite の開発サーバー（`localhost:1420`）とアプリが起動し、フロントエンドの変更は即時反映されます。Rust 側を変更すると自動で再ビルドされます。

- ログ：ターミナルと `~/Library/Logs/qivmi/`
- 初回起動ウィザードで OAuth クライアントの JSON を取り込み、ログインします

## 2. CLI を試す

ビルド済みのバイナリに引数を付けると CLI として動きます。

```sh
cd src-tauri
cargo run --release -- setup          # 対話セットアップ
cargo run --release -- setup --check  # 設定の確認
```

## 3. 配布物と同じ形（リリースビルド）で試す

```sh
npx tauri build --bundles app
open src-tauri/target/release/bundle/macos/Qivmi.app
```

Homebrew で配布されるものとほぼ同じ `.app` です（ad-hoc 署名）。通知・Dock バッジ・ウィンドウ半透明・添付ファイルの quarantine など、**`.app` として起動しないと正しく確認できない項目はこちらで確認**してください。

`~/Applications` への配置（`qivmi install-app`）も試せます：

```sh
src-tauri/target/release/bundle/macos/Qivmi.app/Contents/MacOS/qivmi install-app
```

## 4. 確認項目

[manual-steps.md の §3](manual-steps.md#3-実機での動作確認未実施) と [security-review.md の「実機で確認すべき項目」](security-review.md#実機で確認すべき項目) のチェックリストを使ってください。Homebrew 経由のインストール以外は、すべてローカルで確認できます。

## 5. 注意点

- **データは本番と共通**です。開発モードでもリリースビルドでも、`~/Library/Application Support/qivmi/`（DB）とキーチェーン（サービス名 `app.qivmi.desktop`）を使います
- やり直したいときは `qivmi reset --all` で、DB・ログ・一時ファイルと、キーチェーンに保存したトークン・クライアント情報を削除できます
  ```sh
  cd src-tauri && cargo run --release -- reset --all
  ```
- ビルドし直すたびにバイナリの署名が変わるため、キーチェーンの許可ダイアログが出ることがあります。「常に許可」を選んでください
- 通知の許可は、`.app` の場合は「システム設定 → 通知 → Qivmi」に出ます。開発モードでは通知の挙動が `.app` と異なることがあります
