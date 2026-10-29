# セキュリティレビュー結果（2026-10-12）

対象：Qivmi v0.1.0 の全ソース（Rust バックエンド、React フロントエンド、Tauri 設定、CLI、GitHub Actions）。
方法：コードレビューと、疑わしい箇所の単体テスト・実験による確認。

## 修正済み

| 重要度 | 問題 | 内容 | 修正 |
|--------|------|------|------|
| 高 | 添付ファイルに quarantine 属性が付かない | Qivmi が書き出した添付ファイルには `com.apple.quarantine` が付かないため、Gatekeeper の確認なしに開かれていた。`.terminal` ファイルや、アプリ入りの zip などをメールで送られ「開く」を押すと、警告なしにコードが実行されうる | `Info.plist` に `LSFileQuarantineEnabled` を追加。さらに「開く」「保存…」で書き出したファイルに明示的に quarantine 属性を付与（`commands/mod.rs` の `quarantine`） |
| 中 | 送信メールのヘッダーインジェクション | 件名・宛先・表示名に含まれる CR/LF がそのままヘッダーに出力されていた（実験で `Bcc:` 行の注入を確認）。受信メールの件名はエンコードされた CR/LF を含みうるため、攻撃者からのメールに返信すると、本人が気づかないまま第三者に Bcc されうる | `mime/build.rs` で、件名・表示名・添付ファイル名の制御文字を空白に置換。不正なアドレスと MIME タイプは拒否。回帰テストを追加 |
| 中 | アプリ内ナビゲーションの制限がない | HTML メール内のリンク（`target=_blank`）や外部への遷移について、扱いが定まっていなかった | メインウィンドウをコードで生成し、`on_navigation` でアプリ自身のコンテンツ以外への遷移を拒否するようにした。`on_new_window` では、http(s)/mailto リンクを既定のブラウザで開く（新しいアプリ内ウィンドウは作らない） |
| 低〜中 | サニタイズ後の HTML への値の挿入 | インライン画像（`cid:`）を data URI に置換する際、メール由来の MIME タイプを検証せずに HTML へ挿入していた。iframe の sandbox と CSP で実害は限定的だった | `image/*` の安全なトークンだけを受け付けるようにした |
| 低 | OAuth ループバックへの妨害 | 同じ Mac 上の他のプロセスが、ループバックポートに偽のリダイレクトを送ってログインを中断させたり、接続したまま待機させて止めたりできた | `state` が一致しないリクエストは無視して待ち続けるようにした。接続ごとに 5 秒の読み取りタイムアウトを追加。テストを追加 |
| 中 | アカウント削除後のデータ残存 | SQL 上の削除後も本文・下書き・送信待ちメールが DB/WAL に残ることを再現 | SQLite と FTS5 の secure-delete を有効化。アカウント削除後に VACUUM と WAL の TRUNCATE checkpoint を実行し、失敗はエラーとして返す。既存 DB は schema v2 移行で FTS を再構築し、過去の削除跡も消去 |
| 中 | 完全リセット後のトークン残存 | 通常の `reset` 後は DB がなく、`reset --all` が認証トークンの削除対象を取得できなかった | DB に依存せず、macOS キーチェーンから Qivmi のサービス名に一致する全認証情報を削除。個別削除も OS のエラーを返す API に変更し、アカウント削除時の認証情報削除失敗を利用者に返す |
| 中（条件付き） | quarantine 設定失敗でも添付を開く | xattr 失敗をログに記録した後も起動していた | quarantine を設定してから内容を書き込む。失敗時は開く処理を中断し、保存先の既存内容を保持 |
| 低（条件付き） | ローカルファイルの権限が環境依存 | 検証環境で DB は 644、ディレクトリは 755。親ディレクトリにアクセスできる利用者が読み取れる | DB・WAL・SHM・添付ファイルは 600、アプリのデータ・ログ・添付用ディレクトリは 700。既存 DB の権限も起動時に修正 |
| 低 | CI アクションの参照先が可変 | タグやブランチの変更で別コードが実行される | CI/release のすべてのアクションを公式リポジトリで取得したコミット SHA に固定。GITHUB_TOKEN は contents:read。CI に依存関係監査を追加 |

## 問題なし（確認した主な点）

- **OAuth**：PKCE（S256）と `state` を検証している。リダイレクト先は `127.0.0.1` のみに bind。リフレッシュトークンとクライアントシークレットはキーチェーンに保存し、ログやファイルには出力していない
- **SQL**：すべてプレースホルダーを使用。FTS5 のクエリはフレーズとしてエスケープし、LIKE は `%` `_` をエスケープしている
- **HTML メール**：ammonia でサニタイズ（script / iframe / form / イベント属性を除去。href は http, https, mailto, tel のみ）。iframe は `allow-scripts` なしの sandbox（スクリプトは一切実行されない）。2026-10-28 に、内容の高さを親側から測るため `allow-same-origin` を追加した。スクリプトが動かない限り同一オリジンでも悪用経路はないが、サニタイザーと CSP の防御が前提になる。`<style>` は CSS をサニタイズして許可（`<` とバックスラッシュを除去し、`@import`・`expression()` 等を含む規則を削除）。iframe 内でも CSP（`default-src 'none'`）を設定し、外部画像はブロックしている（サニタイザーとの二重防御）
- **フロントエンド**：`dangerouslySetInnerHTML` を使用していない。アプリ全体の CSP は `script-src 'self'`。Tauri の権限（capabilities）は main ウィンドウに必要な最小限
- **ファイル削除**：`delete_file` は `client_secret*.json` のみ削除可能
- **CLI**：外部コマンドは引数配列で渡しており、シェルを経由しない
- **データ送信**：Google 以外への通信はない（テレメトリなし）

## 残存リスク（受容、または今後の検討）

| 重要度 | 内容 | 方針 |
|--------|------|------|
| 低 | `save_attachment` / `file_sizes` / `import_client_credentials` / 送信の添付は、フロントエンドから任意のパスを受け取る。WebView で XSS が成立した場合に限り、任意のファイルの読み書き・送信に悪用されうる | CSP と React のエスケープにより XSS の可能性は低い。より堅くするなら、ダイアログで選ばれたパスだけを Rust 側で許可する方式に変更 |
| 低 | ad-hoc 署名のため、`brew upgrade` で再ビルドするたびにキーチェーンのアクセス許可ダイアログが出る可能性がある | 「常に許可」で対応。セキュリティ上の問題ではない |
| 情報 | デスクトップアプリ用の `client_secret` は Google の仕様上、機密情報として扱われない | 対応不要（各利用者が自分のプロジェクトで作成するため影響は本人に限られる） |

## 追加検証と制限

- `cargo test --locked`、`npm run build`、`npm audit --json`、`cargo audit --target-os macos --json` を実行。依存関係の通常の脆弱性報告は 0 件。
- 一時 DB を使い、削除した本文・下書き・送信待ちメールが DB/WAL に残らないこと、他アカウントの検索が保たれること、既存 DB の削除跡と FTS の古い検索語が移行時に除去されることを検証。
- 独立した一時キーチェーンで、個別削除と全件削除を検証。他サービスのデータは保持。利用者の実際の認証情報はテストで操作しない。
- 実ファイルの quarantine 属性と権限を検証。quarantine の失敗を注入し、既存ファイルを上書きしないことも確認。
- RustSec の情報警告は `paste`（保守停止）、`proc-macro-error`（保守停止）、`glib`（unsound）の 3 件。後者 2 件は macOS の依存ツリーに含まれない。`paste` は specta 経由で使用され、確認した最新の specta rc.25 にも残っているため、単純なバージョン更新では解消しない。[paste の通知](https://rustsec.org/advisories/RUSTSEC-2024-0436.html)
- 消去対象は現在の DB・WAL・FTS。Time Machine や APFS のスナップショット、SSD 上の過去の物理領域の消去は保証しない。初回移行とアカウント削除時は DB 全体の VACUUM が必要なため、大きな DB では時間と空き容量が必要。

## 追加レビュー：依存関係と HTTP2Shell（2026-10-29）

HTTP2Shell（CVE-2026-111497）は、Google の Brotli（C 実装）1.0.3〜1.2.0 の展開処理にあるメモリ破壊の脆弱性。細工した圧縮データで任意コード実行に至りうる。Node.js・Python・Bun・.NET・Envoy など、Brotli を同梱する多くの環境が影響を受ける。

| 対象 | 影響 | 対応 |
|------|------|------|
| アプリ本体（Rust） | 影響なし。Google の C 実装は含まれない。`brotli` クレート（純 Rust 実装）は、Tauri がビルド時に自前のフロントエンド資産を圧縮・展開するためだけに使う。外部から受け取るデータは展開しない。HTTP クライアント（reqwest）は brotli 機能を無効にしている | `brotli` 9.1.1 / `brotli-decompressor` 6.2.0 に更新 |
| WebView（WKWebView） | macOS 標準の WebKit を使う。アプリ側で Brotli を同梱していない | macOS を最新に保つ |
| ビルド時の Node.js | 影響あり（Node.js 22.23.4 / 24.22.1 / 26.12.1 未満）。開発サーバー（Vite）とビルドでのみ使い、配布物には含まれない | CI と release に `check-latest: true` を追加。`package.json` の `engines` で 22.23.4 以上を指定。手元の Node.js は 22.23.4（修正版）を確認 |
| Homebrew の `brotli` | 開発機の Homebrew `brotli` 1.2.0 は影響範囲（curl・ffmpeg などの依存）。Qivmi は使わない | `brew upgrade brotli`（1.2.1）を推奨 |

同時に `cargo audit` で見つかった脆弱性 11 件も、依存関係の更新で解消した（`cargo audit` の脆弱性 0 件、`npm audit` 0 件）。

- `ammonia` 4.2.4：CSS の `url()` を大文字小文字を区別せずに判定する（RUSTSEC-2026-0373）。HTML 表示では CSP でも外部読み込みを遮断している
- `rustls` 0.23.46 / `rustls-webpki` 0.103.16 / `webpki-roots` 1.0.11：TLS の鍵交換の格下げ、Brotli 証明書展開時の大量確保、失効中間証明書の受理など（RUSTSEC-2026-0346〜0349、0381、0382）
- `zstd` 0.14 系（`zstd-safe` 8.2 以降、`zstd-sys` 2.1.2）：ストリーム再利用時のデータ混入など（RUSTSEC-2026-0391、0398、0403、0410）
- 残る RustSec の情報警告は、保守停止（`paste`、`proc-macro-error`、`zbus_names`、`zvariant`）と unsound（`glib`、`tokio` の `AsyncFd`）。`glib`・`zbus` 系は Linux 向けの依存で macOS のビルドには含まれない。Qivmi は `AsyncFd` を使っていない

参考：[CVE-2026-111497 の解説（Upwind）](https://www.upwind.io/feed/http2shell-cve-2026-111497-one-brotli-bug-rce-across-the-http-stack)、[影響を受ける環境と修正版（Brandefense）](https://brandefense.io/blog/http2shell-brotli-cve-2026-111497/)

## 実機で確認すべき項目

- [ ] HTML メール内のリンクをクリックすると既定のブラウザで開き、アプリ内では遷移しないこと
- [ ] 添付ファイルを「開く」で開いたファイルに `xattr -l <ファイル>` で `com.apple.quarantine` が付いていること
- [ ] 返信時の件名に改行を含むメール（テスト用に自作）でも、送信メールに余計なヘッダーが付かないこと
