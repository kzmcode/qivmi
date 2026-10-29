# 実装後に手動で行う作業

Qivmi のコード実装は完了していますが、以下は人手（GitHub / Google Cloud の操作、実機での確認）が必要です。上から順に進めてください。

> 配布の準備（§1）より前に、手元でビルドして動作確認できます。手順は [`local-testing.md`](local-testing.md) を参照してください（必要なのは §2 の Google Cloud 設定のみ）。

---

## 1. リポジトリと配布の準備（開発者・初回のみ）

| # | 作業 | 詳細 |
|---|------|------|
| 1-1 | GitHub に公開リポジトリ `qivmi` を作成し、このディレクトリを push | `git remote add origin git@github.com:<あなた>/qivmi.git && git push -u origin main` |
| 1-2 | GitHub に別リポジトリ `homebrew-qivmi`（tap）を作成 | 公開リポジトリにする。名前は必ず `homebrew-qivmi` |
| 1-3 | `OWNER` プレースホルダーを GitHub ユーザー名に置換 | 対象：`README.md`、`docs/manual-steps.md`、`packaging/homebrew-qivmi/Formula/qivmi.rb`、`packaging/homebrew-qivmi/README.md`、`src-tauri/src/cli/setup.rs` と `src/components/Onboarding/Onboarding.tsx`（`PAGES_URL` / `PAGES_DOMAIN`）。`grep -rn OWNER --exclude-dir=node_modules --exclude-dir=target .` で漏れを確認 |
| 1-4 | formula を tap にコピー | `packaging/homebrew-qivmi/Formula/qivmi.rb` → `homebrew-qivmi` の `Formula/qivmi.rb`。tap の README には `packaging/homebrew-qivmi/README.md` を使う |
| 1-5 | `qivmi` リポジトリに Secret `TAP_GITHUB_TOKEN` を登録 | Settings → Secrets and variables → Actions。`homebrew-qivmi` に対する **Contents: Read and write** 権限を持つ fine-grained PAT |
| 1-6 | 最初のリリースタグを push | `git tag v0.1.0 && git push origin v0.1.0`。`release.yml` がビルド検証 → tarball の SHA-256 計算 → tap の `url` / `sha256`（初期値 `PLACEHOLDER`）を自動更新 |
| 1-7 | GitHub Pages を有効化 | `qivmi` リポジトリの Settings → Pages → Source: Deploy from a branch、Branch: `main` / `/docs`。`https://OWNER.github.io/qivmi/` と `/privacy` が開けることを確認。Google の同意画面を本番環境に公開するには、ホームページとプライバシーポリシーの URL が必須（`docs/index.md`、`docs/privacy.md`） |
| 1-8 | `verify-formula` ジョブの結果を確認 | `brew audit --strict --online` の指摘（desc の文言など）が出たら formula を修正 |

### バージョンを上げるとき

`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` の `version` を揃えてから `vX.Y.Z` タグを push します。アプリは起動時に brew 側のバージョンが新しいと「`qivmi install-app` を実行してください」というバナーを出します。

---

## 2. Google Cloud の設定（利用者ごと・開発者本人も必要）

`qivmi setup` コマンドかアプリの初回起動ウィザードが案内しますが、ブラウザでの操作は手動です（手順の詳細は `README.md` の「GCP セットアップ」）。

1. プロジェクトを作成（`gcloud` がログイン済みなら `qivmi setup` が自動作成）
2. Gmail API を有効化（同上）
3. Google Auth Platform で同意画面を設定：対象 **外部**、アプリ名 `Qivmi`、スコープ `gmail.modify` / `openid` / `email`
   - ブランディングに **ホームページ URL `https://OWNER.github.io/qivmi/`、プライバシーポリシー URL `https://OWNER.github.io/qivmi/privacy`、承認済みドメイン `OWNER.github.io`** を入力する。2026 年 10 月時点で、これがないと「アプリを公開」が押せない（ツールチップ：「有効なアプリ名、サポートメール アドレス、ホームページ URL、プライバシー ポリシー URL が必要です」）。ロゴは設定しない
   - GitHub Pages を有効にする前でも、URL を入力すれば公開ボタンは押せる見込み
4. **公開ステータスを「本番環境」にする（必須）**。「テスト」のままだとリフレッシュトークンが 7 日で失効し、毎週再ログインが必要になる。審査申請は不要
5. OAuth クライアント ID を種類「**デスクトップアプリ**」で作成し、JSON をダウンロード
6. `qivmi setup` またはウィザードで JSON を取り込む（キーチェーンに保存される）。取り込み後は JSON ファイルを削除する
7. 初回ログインで「Google はこのアプリを確認していません」と出たら「詳細」→「Qivmi（安全ではないページ）に移動」で進む

### 任意：Pub/Sub による即時通知

1. 自分のプロジェクトで Cloud Pub/Sub API を有効化
2. Topic と pull 型 Subscription を作成
3. Topic に `gmail-api-push@system.gserviceaccount.com` のパブリッシャー権限（`roles/pubsub.publisher`）を付与
4. 同意画面のスコープに `https://www.googleapis.com/auth/pubsub` を追加
5. アプリの設定 → 詳細設定で Pub/Sub を有効化し、`projects/<p>/topics/<t>` と `projects/<p>/subscriptions/<s>` を入力
6. **アカウントを再ログイン**して pubsub スコープ付きのトークンを取り直す（設定で Pub/Sub を有効にした後の `アカウントを追加` / 再ログインで追加スコープが要求されます）

---

## 3. 実機での動作確認（未実施）

開発環境では単体テスト（Rust 82 件）、型チェック、`tauri build --bundles app` までを確認済みです。Google の実 API と macOS の GUI が必要な以下の項目は、まだ一度も実行していません。実際の Gmail アカウントで確認してください。

### 認証・初期設定
- [ ] `qivmi setup` の対話フロー（gcloud ありの自動作成と、gcloud なしの手動案内の両方）
- [ ] `qivmi setup --resume` / `qivmi setup --check`
- [ ] アプリ初回起動ウィザード：JSON のドラッグ＆ドロップ取り込み、元ファイル削除、ブラウザでのログイン（ループバック + PKCE）
- [ ] キーチェーンへの保存（初回アクセス時に macOS のキーチェーン許可ダイアログが出る場合は「常に許可」）

### 同期・閲覧
- [ ] 初回同期：進捗バー表示、500 件取得後に一覧が使えること、再起動しても途中から再開すること
- [ ] 本文の遅延取得（会話を開くとその会話が優先されること）
- [ ] 1 年以上前のメール：会話の最上部までスクロールしたときの追加取得
- [ ] 日本語メール（ISO-2022-JP / Shift_JIS）の文字化けがないこと、引用の折りたたみ
- [ ] 「HTML で表示」：サンドボックス iframe での表示、外部画像のブロックと「この相手の画像を常に表示」。**CSP（`tauri.conf.json` の `frame-src`）で srcdoc iframe がブロックされないか**を確認
- [ ] 添付ファイルを開く / 保存…、終了時に一時ファイルが削除されること
- [ ] 既読同期（Gmail 側でも既読になること）
- [ ] 「すべて既読にする」（一覧の右クリック / 会話ヘッダーのボタン）で、画面に表示していない古い未読も含めて既読になり、Gmail 側にも反映されること
- [ ] 「会話を削除…」（一覧の右クリック / ヘッダーのゴミ箱ボタン）と「このメールを削除…」（吹き出しの右クリック）で、Gmail のゴミ箱に移動すること。最後の 1 通を消すと会話が一覧から消えること
- [ ] 以前文字化けしていたメール（例：楽天カードの利用お知らせ）が、本文の再取得後に正しく表示されること

### 新着・通知
- [ ] 20 秒（アクティブ）/ 60 秒（バックグラウンド）の差分ポーリング、スリープ復帰後の即時チェック
- [ ] macOS 通知（初回は通知の許可が必要）、Dock バッジの未読数
- [ ] 通知クリック：Tauri の通知プラグインは macOS でクリックのコールバックを取れないため、**通知表示から 10 秒以内にアプリがアクティブになったら該当会話を開く**という代替実装にしています。体感を確認してください

### 送信
- [ ] 返信が Gmail 上で同一スレッドになること（`threadId` / `In-Reply-To` / `References`）
- [ ] 太字・リンク・箇条書き・インライン画像（`cid:`）・添付（合計 25MB 上限）
- [ ] 5 秒間の送信取り消し、下書きの自動保存と復元
- [ ] オフラインで送信 → オンライン復帰時の再送

### その他
- [ ] マルチアカウント（追加・切り替え・削除、Dock バッジが全アカウント合計になること）
- [ ] トークン失効時の「再ログインが必要です」バナー
- [ ] ダークモード切替、サイドバーの半透明（vibrancy）、ウィンドウ位置・サイズとサイドバー幅の復元
- [ ] `qivmi install-app` / `qivmi uninstall-app` / `qivmi reset --all`
- [ ] Homebrew 経由のインストール（`brew tap` → `brew install qivmi`）が 15 分以内で終わること

### 性能目標の計測（§4.1）
- [ ] アイドル時メモリ 150MB 以下（アクティビティモニタで `qivmi` と WebContent プロセスの合計）
- [ ] キャッシュ済みでの起動から一覧表示まで 1 秒以内、会話切替 100ms 以内、全文検索 200ms 以内（約 1.8 万通）

---

## 4. 仕様上の判断・未対応事項（必要なら見直し）

| 項目 | 現状 | 対応案 |
|------|------|--------|
| 既定で非表示にするカテゴリ | 要件の「新着（フォーラム）」を **フォーラム** と解釈し、既定ではプロモーション・ソーシャル・フォーラムを非表示にしています（「新着」= Updates は表示） | 設定画面で切り替え可能。既定を変える場合は `src-tauri/src/models.rs` の `Settings::default()` を変更 |
| 連絡先の写真（People API） | 未実装（設定項目は「未対応・将来の機能」として無効表示） | 任意機能。実装する場合は `contacts.readonly` / `contacts.other.readonly` スコープの追加が必要 |
| SQLCipher | `cargo` の `sqlcipher` feature として切り替え口のみ用意（鍵管理は未実装・未検証） | 任意機能 |
| HTML メールの `<style>` | `<style>` ブロックは CSS をサニタイズして残す（`@import`・`expression()` などは除去）。外部への読み込みは iframe 内の CSP で遮断 | 現状のままで可 |
| HTML 表示の高さ・配色 | iframe を内容の高さに自動で合わせる。メールは白背景前提で作られているため、ダークモードでも HTML 表示は常にライト配色 | 現状のままで可 |
| アプリアイコン | 支給のアイコン（濃紺地に光るリング）を macOS のアイコングリッド（1024px キャンバスに 824px の本体）に合わせて `assets/icon-source.png` に配置し、生成済み | 差し替える場合は 1024×1024 PNG を用意し、`npx tauri icon <png>` で再生成。生成後 `src-tauri/icons/` の android / ios / Square* / StoreLogo は不要なので削除 |
| ライセンス | MIT（`LICENSE`、著作権者表記は “Qivmi contributors”） | 必要に応じて変更 |

---

## 5. セキュリティ

セキュリティレビューの結果と、残存リスク・実機確認項目は [`security-review.md`](security-review.md) を参照してください。公開前に GitHub Actions のサードパーティアクションをコミット SHA で固定することを推奨します。
