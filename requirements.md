# 要件定義書：Qivmi（Gmail チャットビューアー / macOS デスクトップアプリ）

改訂日：2026-10-12（v3：他ユーザーへの配布に対応）

---

## 0. 改訂サマリ

方針は **「軽量・高速」と「完全無料運用」を最優先**。v1 から変更した主な点と理由は次のとおり。

| # | 変更点 | 理由 |
|---|--------|------|
| 1 | OAuth 同意画面を **「本番（未確認アプリ）」** で運用（各利用者が自分のプロジェクトで設定） | 「テスト」モードでは Gmail スコープのリフレッシュトークンが **7日で失効** し、毎週再ログインが必要になるため。個人利用なら審査不要・無料で回避できる |
| 2 | 新着検知を **`history.list` ポーリングを標準**、Pub/Sub は任意オプションに降格 | デスクトップアプリは結局 Pub/Sub を pull（＝ポーリング）する必要があり、得られる即時性に対し GCP 設定・IAM・追加スコープのコストが大きい。`history.list` は 1 回 2 ユニットと極めて安く、GCP 側の追加設定もゼロ |
| 3 | スコープを **`gmail.modify` 1本** に集約 | `gmail.modify` は読み取り・既読化・送信を包含する。`gmail.readonly` / `gmail.send` の重複指定は不要 |
| 4 | 全文検索を **FTS5 `trigram` トークナイザ** に変更 | 既定の `unicode61` は日本語を分かち書きできず、日本語検索が 0 件になる。2 文字以下の検索は `LIKE` にフォールバック |
| 5 | `messages` の主キーを **INTEGER（rowid）** に変更し Gmail ID は UNIQUE 列へ | FTS5 の external content は rowid に依存する。TEXT 主キーのテーブルでは `VACUUM` で rowid が変わり索引が壊れるため |
| 6 | 初回同期を **段階同期（メタデータ先行 → 本文は遅延取得）** に変更 | Gmail API のユーザー単位レート制限があり、1 年分（約 1.8 万通）を本文込みで一括取得すると十数分かかる。画面は数十秒で使える状態にする |
| 7 | HTML メールを **サニタイズ + サンドボックス iframe + 外部画像ブロック** で表示 | 吹き出し内で HTML をそのまま描画すると XSS・トラッキングピクセルの危険があるため |
| 8 | アバターを **イニシャル標準・連絡先写真は任意** に変更 | Gmail API は送信者のプロフィール画像を返さない。写真取得には People API と追加スコープが必要 |
| 9 | ローカル DB 暗号化（SQLCipher）を **任意** に変更 | FileVault でディスクは暗号化済み。SQLCipher は OpenSSL 同梱でバイナリ・起動が重くなるため、軽量優先で既定は無効 |
| 10 | 最小対応 OS を **macOS 13 (Ventura)** に変更 | Tailwind CSS v4 が要求する WebKit 機能（Safari 16.4 相当）を安定して使うため |
| 11 | 配布を **自作 Homebrew tap の formula（利用者の Mac でソースからビルド）** に変更 | macOS Sequoia 以降は Control+クリックでの Gatekeeper 回避が廃止され、Homebrew も Gatekeeper を通らない cask を 2026 年 9 月に無効化する方針。利用者の Mac でビルドすれば quarantine 属性が付かず、署名・公証（年 99 ドル）なしで警告なく起動できる |
| 12 | カラーを **グレイシャー基調**（iPhone 18 Pro「グレイシャー」に着想を得た淡いブルー）に変更、アプリ名を **quiv** に決定 | 淡色は面（背景・選択色）、同色相の深いトーンは吹き出し・アクセントに使い分け、白文字の可読性を確保 |
| 13 | 他ユーザーへの配布に対応。**各利用者が自分の GCP プロジェクトと OAuth クライアントを用意する方式（BYO クライアント）** を採用 | `gmail.modify` は Google の「制限付き」スコープで、1 つのクライアント ID を不特定多数で共有すると審査（場合により年額のセキュリティ評価）が必要になる。各自のプロジェクトなら全員が「個人利用」扱いとなり、無料・人数無制限で使える |
| 14 | 初期設定を補助する **`qivmi setup` コマンドと初回起動ウィザード** を追加 | BYO クライアント方式の弱点である GCP 設定の手間を、自動化と画面案内で 5 分程度に抑えるため |
| 15 | アプリ名を **quiv から Qivmi** に変更。表示名（アプリ・ウィンドウ・通知・同意画面）は `Qivmi`、コマンド・Homebrew formula・バンドル ID・データの保存先は小文字の `qivmi` | 開発者の判断による名称変更 |
| 16 | 会話一覧の並びを **未読優先から、未読・既読にかかわらず最新メール日時順** に変更 | 利用者の要望。未読が上に固まると時系列で追いにくいため |

---

## 1. プロジェクト概要

### 1.1 目的

Gmail のメールを **相手（やり取りの相手アドレス）ごと** にまとめ、チャット形式（吹き出し UI）で閲覧・送信できる macOS デスクトップアプリ **Qivmi** を開発する。

### 1.2 基本方針

1. **軽量**：アプリサイズ 15MB 以下、アイドル時メモリ 150MB 以下を目標
2. **高速**：起動から一覧表示まで 1 秒以内（キャッシュ済み時）
3. **無料**：開発者・利用者とも費用ゼロ。GCP の課金設定（請求先アカウント）、Apple Developer Program、Google の審査はいずれも不要
4. **サーバーレス**：開発者側でサーバーを持たない。メールデータは各利用者の Mac と Google の間でのみやり取りする
5. **シンプル**：依存ライブラリは必要最小限に絞る

### 1.3 配布形態・利用者

| 項目 | 内容 |
|------|------|
| 利用者 | 開発者本人に加え、Qivmi をインストールした任意の macOS ユーザー（人数制限なし） |
| 配布方法 | GitHub で公開する自作 Homebrew tap の formula。利用者の Mac でソースからビルドしてインストール（5.6 参照） |
| インストール | `brew install <開発者>/qivmi/qivmi` → `qivmi install-app` |
| 認証方式 | 各利用者が自分の GCP プロジェクトに OAuth クライアントを作成し、その認証情報で自分の Gmail にログインする（BYO クライアント方式） |
| 初期設定 | `qivmi setup` コマンド、またはアプリの初回起動ウィザードで案内（2.8 参照） |
| 更新 | `brew upgrade qivmi`（再ビルドされる） |

---

## 2. 機能要件

### 2.1 メール閲覧

| 項目 | 内容 |
|------|------|
| グルーピング | 「相手アドレス」単位で会話をまとめる。受信は From、送信は To の先頭アドレスを相手とする。アドレスは小文字化・`+` サブアドレス除去で正規化 |
| 表示形式 | 吹き出し形式で時系列表示。件名が変わった箇所に小さな件名ラベルを挿入 |
| 取得範囲 | 初回は直近 1 年分。メタデータ（件名・送信者・日時・スニペット）を先に取得し、本文はバックグラウンドで順次取得 |
| 追加取得 | 1 年以上前のメールは会話の最上部までスクロールした時点で、その相手分のみ `q=from:… OR to:…` で追加取得 |
| 本文表示 | プレーンテキスト版があれば吹き出し内に表示。HTML のみのメールは「HTML で表示」ボタンでサニタイズ済み HTML をサンドボックス iframe に描画（外部画像は既定でブロック、相手ごとに許可可能） |
| 引用の折りたたみ | 返信メール中の引用部分（`>` 行・`On … wrote:` 以降・Gmail の `gmail_quote`）は既定で折りたたみ |
| 添付ファイル | ファイル名・サイズ・種類アイコンを表示。クリック時に Gmail API から取得し、一時ファイルとして開く（保存は「保存…」メニューから） |
| 既読同期 | 会話を開いて表示されたメールを既読化。API 呼び出しは `messages.batchModify` で 1 回にまとめる |

### 2.2 相手一覧（トークリスト）

- 画面左側に相手一覧を表示（アバター・名前・最新メッセージのスニペット・日時・未読数）
- ソート：未読・既読にかかわらず最新メール日時の降順（ミュート中の会話は末尾）
- **ノイズ除外**：Gmail カテゴリ「プロモーション」「ソーシャル」「新着（フォーラム）」は既定で一覧から除外（設定で表示切替可）
- **ミュート**：相手ごとにミュート可能（通知・バッジ対象外、一覧下部へ）

### 2.3 検索・フィルタ

| 機能 | 詳細 |
|------|------|
| 相手検索 | 名前・アドレスで部分一致（一覧上部の検索バー、入力に応じて即時絞り込み） |
| 本文キーワード検索 | 件名・本文に対する全文検索（ローカル DB のみ、オフラインで動作）。3 文字以上は FTS5、2 文字以下は `LIKE` |
| 日付範囲フィルタ | 開始日・終了日で絞り込み |
| 結果表示 | ヒットしたメッセージを一覧表示し、クリックで該当会話の該当位置へジャンプ |

### 2.4 メール送信

| 項目 | 内容 |
|------|------|
| 新規作成 | 宛先・件名・本文を入力して送信 |
| 返信 | チャット画面下部の入力欄から直接返信。直前の受信メールに対し `threadId` と `In-Reply-To` / `References` ヘッダーを付与し、Gmail 上でも同一スレッドになるようにする |
| リッチテキスト | 太字・イタリック・リンク・箇条書き・画像埋め込み（`cid:` インライン画像） |
| 添付ファイル | ドラッグ＆ドロップまたはファイル選択で添付。合計 25MB まで |
| 送信形式 | `multipart/alternative`（テキスト版 + HTML 版）で送信 |
| 送信取り消し | 送信ボタン押下後 5 秒間は取り消し可能（ローカルで待機してから API 送信） |
| 下書き | 入力中の内容は相手ごとにローカル保存（Gmail の下書きには同期しない） |

### 2.5 通知

| 項目 | 内容 |
|------|------|
| macOS 通知センター | 新着受信時に通知（相手名・件名・スニペット）。クリックで該当会話を開く |
| Dock バッジ | 未読数（ミュート・除外カテゴリを除く）をバッジ表示 |
| 新着チェック | `history.list` による差分ポーリング（2.5.1 参照）。Pub/Sub は任意オプション |

#### 2.5.1 新着チェック間隔

| 状態 | 間隔 |
|------|------|
| ウィンドウがアクティブ | 20 秒 |
| バックグラウンド（ウィンドウ非アクティブ） | 60 秒 |
| スリープ復帰・ネットワーク復帰直後 | 即時 1 回 |

1 回 2 ユニットのため、20 秒間隔でも 1 分あたり 6 ユニット程度で、レート制限に対して無視できる量。

### 2.6 マルチアカウント

- 複数の Gmail アカウントを登録・切り替え可能
- アカウントごとに一覧・会話を独立表示
- 新着チェックは全アカウントに対して実行し、Dock バッジは全アカウントの合計
- 1 つの OAuth クライアント（利用者自身の GCP プロジェクト）で、その利用者の複数の Gmail アカウントにログインできる

### 2.7 UI/UX

| 項目 | 内容 |
|------|------|
| ダークモード | macOS のシステム設定に連動して自動切替 |
| レイアウト | 左：相手一覧、右：チャットビュー の 2 ペイン |
| サイドバー質感 | 左ペインに macOS 標準のサイドバー半透明マテリアル（vibrancy）を適用 |
| キーボードショートカット | 最低限のみ（⌘N 新規作成、⌘F 検索、⌘Enter 送信）。macOS 標準の編集ショートカットは当然有効 |
| オフライン | ローカルキャッシュ済みのメールは閲覧・検索可能。送信はオンライン復帰時に再試行 |

### 2.8 初期設定（オンボーディング）

BYO クライアント方式の初期設定を、CLI とアプリの両方から案内する。どちらで設定しても同じ認証情報（キーチェーン）を使う。

#### 2.8.1 `qivmi setup` コマンド

| ステップ | 内容 | 自動化 |
|----------|------|--------|
| 1. 事前確認 | `gcloud` の有無を確認。あれば手順 2〜3 を自動実行、なければブラウザ案内に切り替え | 自動 |
| 2. プロジェクト作成 | `gcloud projects create qivmi-<ランダム文字列>` | `gcloud` があれば自動 |
| 3. Gmail API 有効化 | `gcloud services enable gmail.googleapis.com` | `gcloud` があれば自動 |
| 4. 同意画面の設定 | Cloud Console の該当ページをブラウザで開き、入力値（アプリ名・対象「外部」・スコープ）をターミナルに表示 | 手動（画面案内） |
| 5. 本番環境に公開 | 同ページで「アプリを公開」を押すよう案内（審査申請はしない）。**7 日でログインが切れるのを防ぐ必須手順** として強調表示 | 手動（画面案内） |
| 6. クライアント ID 作成 | 「認証情報」ページを開き、種類「デスクトップアプリ」で作成するよう案内 | 手動（画面案内） |
| 7. 認証情報の取り込み | ダウンロードした `client_secret_*.json` のパスを受け取る（ドラッグ＆ドロップ可）。内容を検証してキーチェーンに保存し、元ファイルの削除を提案 | 自動 |
| 8. 動作確認 | ブラウザで Gmail にログイン → `users.getProfile` が成功したら完了 | 自動 |

- 各ステップは途中から再開できる（`qivmi setup --resume`）
- `qivmi setup --check` で設定状態（クライアント登録済みか、公開ステータスの注意喚起など）を診断

#### 2.8.2 初回起動ウィザード（アプリ内）

- 認証情報が未登録の状態でアプリを起動すると、2.8.1 と同じ手順を画面で案内する（各ステップに「Console を開く」ボタン）
- 認証情報 JSON はファイル選択またはドラッグ＆ドロップで登録
- 完了後、Gmail ログイン → 初回同期へ進む

#### 2.8.3 認証情報の管理

- 設定画面で、登録済みクライアント ID の確認・差し替え・削除が可能
- ログインが `invalid_grant` で失敗し続ける場合は「同意画面が『テスト』のままの可能性があります」と原因候補を表示

---

## 3. デザイン要件

### 3.1 コンセプト

Apple 純正アプリに準じたクリーン・ミニマルなデザイン。iPhone 18 Pro の「グレイシャー」（氷河のような淡いブルー）を基調色とし、装飾は抑えて余白と整列で情報を整理する。

### 3.2 カラー

#### 3.2.1 基本パレット

| 名称 | 値 | 役割 |
|------|-----|------|
| グレイシャー | `#A9C6DC` | 基調色。アイコン・イラスト・アバター等の面で使用 |
| ディープグレイシャー | `#2F6F98` | 吹き出し・ボタン・バッジなど白文字を載せる面。ライトモードのアクセント |
| ペールグレイシャー | `#9EC3DD` | ダークモードのアクセント（リンク・アイコン） |
| アイス | `#EEF3F7` | ライトモードのサイドバー背景 |

※ Apple は製品色の HEX 値を公開していないため、上記は実機写真の印象からの近似値。

#### 3.2.2 デザイントークン

色は CSS 変数（デザイントークン）として定義し、Tailwind v4 の `@theme` から参照する。

| トークン | 用途 | ライト | ダーク |
|----------|------|--------|--------|
| `--color-bg-chat` | チャットエリア背景 | `#FFFFFF` | `#16191C` |
| `--color-bg-sidebar` | 相手一覧背景（vibrancy 非対応時のフォールバック） | `#EEF3F7` | `#22272B` |
| `--color-accent` | アクセント（アイコン、リンク、未読ドット） | `#2F6F98` | `#9EC3DD` |
| `--color-button` | 送信ボタン等の塗り（文字は白） | `#2F6F98` | `#2F6F98` |
| `--color-bubble-me` | 自分の吹き出し（文字は白） | `#2F6F98` | `#2F6F98` |
| `--color-bubble-them` | 相手の吹き出し | `#E9EEF2` | `#33393E` |
| `--color-selected` | 一覧の選択行背景 | `#DCEAF4` | `#1F3A4D` |
| `--color-unread-badge` | 未読数バッジ背景（文字は白） | `#2F6F98` | `#2F6F98` |
| `--color-text` | 本文テキスト | `#000000` | `#FFFFFF` |
| `--color-text-sub` | 補助テキスト | `#8E8E93` | `#8E8E93` |
| `--color-separator` | 区切り線 | `#D3DCE3` | `#343A40` |

- 自分の吹き出し `#2F6F98` × 白文字はコントラスト比 約 5.5:1（WCAG AA 適合）。淡いグレイシャー `#A9C6DC` は白文字が読めないため、文字を載せる面には使わない
- 背景・区切り線もわずかに青みを帯びたグレーにして、画面全体に統一感を出す
- アプリアイコンはグレイシャー基調（淡色の地にディープグレイシャーのモチーフ）で作成する

### 3.3 タイポグラフィ

| 要素 | サイズ | ウェイト |
|------|--------|----------|
| 相手名（一覧） | 15px | Semibold |
| メール本文 | 14px | Regular |
| 件名ラベル | 12px | Medium |
| 日時ラベル | 12px | Regular（等幅数字 `tabular-nums`） |
| 検索バー | 14px | Regular |
| セクションヘッダー | 13px | Medium |

`font-family: -apple-system, BlinkMacSystemFont, system-ui, "Hiragino Sans", sans-serif;`（日本語はヒラギノ角ゴにフォールバック）

### 3.4 吹き出し

| 項目 | 仕様 |
|------|------|
| 角丸 | `18px`（同一送信者の連続時は送信者側の角のみ `6px` にして連結感を出す） |
| 影 | なし |
| 最大幅 | チャットエリアの 65% |
| 内側余白 | `8px 14px` |
| 間隔 | 同一送信者連続時 `4px`、送信者切替時 `12px` |
| 日付区切り | 日付が変わる位置に中央寄せの日付ラベル |

### 3.5 アバター

- 一覧：`40px` 円形、チャットビュー：相手メッセージの左に `28px` 円形（連続時は最後の 1 件のみ表示）
- **標準**：名前のイニシャル（白文字・Semibold）をグレイシャー系の円形背景で表示。相手アドレスのハッシュから 3 段階の濃淡（`#2F6F98` / `#3E7BA3` / `#5F87A5`）を選び、見分けやすくする
- **任意**：設定で「連絡先の写真を使う」を有効にした場合のみ People API から連絡先写真を取得し、ローカルにキャッシュ（追加スコープ `contacts.readonly` / `contacts.other.readonly` が必要）

### 3.6 レイアウト寸法

| 要素 | 寸法 |
|------|------|
| ウィンドウ初期サイズ | 1200 × 800px（前回のサイズ・位置を復元） |
| ウィンドウ最小サイズ | 800 × 500px |
| 相手一覧ペイン幅 | 280px（220〜400px でリサイズ可、幅を記憶） |
| 一覧の行高 | 64px |
| 入力エリア | 最小 48px、最大 240px まで自動拡張 |

### 3.7 アニメーション

- 送信時：吹き出しがフェードイン（150ms ease-out）
- 相手切替：右ペインがクロスフェード（200ms）
- CSS のみで実装（アニメーションライブラリは使わない）
- `prefers-reduced-motion` 有効時はアニメーションを無効化

---

## 4. 非機能要件

### 4.1 パフォーマンス目標

| 項目 | 目標 |
|------|------|
| アプリサイズ（ビルド後の Qivmi.app） | 15MB 以下 |
| インストール（ソースビルド） | 15 分以内（一般的な Apple Silicon Mac、初回） |
| アイドル時メモリ | 150MB 以下 |
| 起動 → 一覧表示（キャッシュ済み） | 1 秒以内 |
| 相手切替 → 会話表示 | 100ms 以内 |
| 全文検索 | 200ms 以内（1.8 万通時） |
| 初回同期：一覧が使える状態になるまで | 60 秒以内（直近 500 件のメタデータ取得完了時点） |
| 初回同期：1 年分のメタデータ完了 | 15 分以内（レート制限内で自動調整） |
| スクロール | 1 万件超の会話でも 60fps（仮想スクロール） |

### 4.2 軽量化のための設計ルール

- Gmail API 呼び出し・DB 操作・MIME 解析・HTML サニタイズはすべて **Rust 側** で行い、フロントエンドには表示用の整形済みデータのみ渡す
- フロントエンドへのデータ受け渡しはページ単位（50 件ずつ）とし、会話全体を一度に渡さない
- リッチテキストエディタ（Tiptap）は作成画面を開いた時点で動的読み込み（初期バンドルに含めない）
- HTML 本文は zstd 圧縮して DB に保存（テキスト版は検索のため非圧縮）
- 依存ライブラリは本書 5 章に記載したもの以外を原則追加しない

### 4.3 データ保存

| 項目 | 内容 |
|------|------|
| ローカルキャッシュ | メタデータ・本文テキスト・HTML（圧縮）を SQLite に保存 |
| 推定容量 | 1 年分で 100〜250MB（FTS 索引含む） |
| 添付ファイル | 保存しない（都度取得。開いたファイルは一時フォルダに置き、終了時に削除） |
| 保存場所 | `~/Library/Application Support/qivmi/` |
| DB 設定 | WAL モード、`synchronous=NORMAL`、起動時に `PRAGMA optimize` |

### 4.4 セキュリティ

| 項目 | 内容 |
|------|------|
| トークン保存 | OAuth リフレッシュトークンは macOS キーチェーンに保存 |
| OAuth フロー | インストール型アプリ向けのループバックリダイレクト（`http://127.0.0.1:<ランダムポート>`）+ PKCE |
| OAuth クライアント情報 | ソースコード・バイナリに一切埋め込まない。利用者が登録したクライアント ID・シークレットはキーチェーンに保存し、取り込み元の JSON ファイルは削除を推奨 |
| データの流れ | メールデータは利用者の Mac と Google の間でのみ通信。開発者や第三者のサーバーには送信しない（テレメトリ・クラッシュレポートの外部送信もしない） |
| DB 暗号化 | 既定は FileVault に依存（SQLCipher は任意。有効化時の鍵はキーチェーンに保存） |
| HTML メール | Rust 側（ammonia）でサニタイズ → `sandbox` 属性付き iframe（スクリプト無効）で描画。外部リソースは既定ブロック |
| Tauri 権限 | Capabilities で必要なコマンド・プラグインのみ許可。CSP を設定 |
| 通信 | すべて HTTPS |

### 4.5 エラー処理・耐障害性

- `invalid_grant`（トークン失効）を検知したら該当アカウントを「再ログインが必要」状態にし、一覧上部にバナー表示。ログイン後 7 日前後で失効が起きた場合は、同意画面が「テスト」のままである可能性を案内する
- `429` / `userRateLimitExceeded` は指数バックオフで再試行
- `history.list` が `404`（`historyId` が古すぎる）を返した場合は、直近分の再同期（メタデータ差分照合）にフォールバック
- ログは `~/Library/Logs/qivmi/` に出力（7 日でローテーション）

---

## 5. 技術要件

### 5.1 技術スタック

| レイヤー | 技術 | 理由 |
|----------|------|------|
| フレームワーク | **Tauri 2.x**（最新安定版） | OS 標準の WebKit を使うため Electron より大幅に軽量。Dock バッジ API（`set_badge_count`）を標準搭載 |
| バックエンド | **Rust**（tokio 非同期ランタイム） | API 通信・DB・MIME 解析を高速・省メモリに処理 |
| フロントエンド | **React 19 + TypeScript + Vite** | チャット UI の構築に適し、エコシステムが豊富 |
| スタイリング | **Tailwind CSS 4.x** | Rust 製エンジンでビルド高速。設定は CSS（`@theme`）に集約でき、デザイントークン管理が容易 |
| リッチテキスト | **Tiptap 3.x**（遅延読み込み） | ProseMirror ベース。v3 で拡張がまとまりバンドルが小さくなった |
| 状態管理 | **Zustand** | 軽量（約 1KB）。サーバー状態は Rust 側が持つため大型ライブラリは不要 |
| 仮想スクロール | **react-virtuoso** | 可変高さの吹き出し・下端固定（チャット型）スクロール・上方向追加読み込みに標準対応 |
| 型付き IPC | **tauri-specta** | Rust コマンドの TypeScript 型を自動生成し、フロントとの型ずれを防ぐ |

### 5.2 Rust クレート

| 用途 | クレート |
|------|----------|
| HTTP | `reqwest`（rustls） |
| OAuth | `oauth2` |
| DB | `rusqlite`（`bundled` 機能。SQLCipher 有効化時は `bundled-sqlcipher`） |
| キーチェーン | `keyring` |
| MIME 解析 | `mail-parser` |
| MIME 生成（送信） | `mail-builder` |
| HTML サニタイズ | `ammonia` |
| 圧縮 | `zstd` |
| シリアライズ | `serde` / `serde_json` |
| ログ | `tracing` + `tauri-plugin-log` |
| CLI 引数解析 | `clap`（`qivmi setup` などのサブコマンド。サブコマンド指定時はウィンドウを開かずに CLI として動作） |

### 5.3 Tauri プラグイン

| プラグイン | 用途 |
|------------|------|
| `notification` | macOS 通知センター |
| `window-state` | ウィンドウサイズ・位置の復元 |
| `single-instance` | 多重起動防止 |
| `opener` | 添付ファイル・リンクを既定アプリで開く |
| `dialog` | 添付ファイル選択・保存ダイアログ |

Gmail API 呼び出しは Rust 側の `reqwest` で直接行う（`tauri-plugin-http` は不要）。

### 5.4 Gmail 連携

| 項目 | 内容 |
|------|------|
| API | Gmail API v1（REST）。一括取得には batch リクエスト（1 バッチ最大 50 件）を使用 |
| 認証 | OAuth 2.0（デスクトップアプリ用クライアント）。**クライアントは各利用者が自分の GCP プロジェクトに作成**し、同意画面は **外部・本番（未確認）** に設定する |
| 審査 | 各プロジェクトの利用者は作成者本人のみ（個人利用）となるため、Google の OAuth 審査・セキュリティ評価は不要 |
| スコープ | `gmail.modify`、`openid`、`email`（任意機能で `contacts.readonly` / `contacts.other.readonly` / `pubsub`） |
| 費用 | Gmail API の利用は無料。GCP の請求先アカウント設定は不要 |
| レート制限 | ユーザー単位の毎分クォータ（現行ドキュメントで 6,000 ユニット／分）を前提に、Rust 側のトークンバケットで毎分 5,000 ユニット以内に自主制限。プロジェクト単位のクォータも利用者ごとに独立するため、利用者が増えても互いに影響しない |

主要メソッドのコスト：`messages.list` 5、`messages.get` 5、`history.list` 2、`messages.batchModify` 50、`messages.send` 100、`messages.attachments.get` 5（ユニット）。

### 5.5 同期設計

#### 5.5.1 初回同期

```
1. users.getProfile で historyId を取得・保存（以降の差分起点）
2. messages.list（newer_than:1y、500 件/ページ）で ID を全件取得
3. 新しい順に messages.get(format=metadata) を 50 件バッチで取得
   → 500 件取れた時点で一覧を表示可能にする
4. 残りのメタデータをバックグラウンドで取得（レート制限内）
5. 本文（format=full）は「開いた会話」を最優先、その後アイドル時に新しい順で取得
```

1.8 万通の場合、メタデータ取得は約 9 万ユニット（毎分 5,000 で約 18 分）。本文はアイドル時に追随取得するため、体感上の待ち時間は最初の 1 分程度。

#### 5.5.2 差分同期（新着検知）

```
タイマー（2.5.1 の間隔）
   ↓
history.list(startHistoryId=保存値, historyTypes=messageAdded,labelAdded,labelRemoved)
   ↓
├ 追加メッセージ → messages.get → DB 保存 → 通知・バッジ更新
├ ラベル変化（既読/未読など） → DB の is_read 等を更新
└ 最新 historyId を保存
```

- アプリ起動時・スリープ復帰時も同じ処理で取りこぼしを回収
- `historyId` が失効して 404 の場合は直近 7 日分を `messages.list` で再照合

#### 5.5.3 Pub/Sub（任意オプション）

ポーリングでは物足りない場合のみ有効化する。

```
Gmail 新着 → Gmail watch() → Pub/Sub Topic → Subscription
   → qivmi が REST の pull を長時間待機で呼び出し → 通知受信で 5.5.2 を即時実行
```

- `watch()` は有効期限 7 日。アプリ起動時と 1 日 1 回再登録
- Pub/Sub は無料枠内で収まるが、GCP 側に Topic・Subscription・IAM 設定が必要で、`pubsub` スコープの追加も必要
- 有効時もポーリングは間隔を 5 分に延ばして併用（取りこぼし対策）

### 5.6 ビルド・配布

| 項目 | 内容 |
|------|------|
#### 5.6.1 配布方式の概要

自作の Homebrew tap（既存の GitHub リポジトリ `kzmcode/homebrew-tap`、`brew tap kzmcode/tap`）で formula を公開し、**利用者の Mac でソースからビルド** する。ビルド済みバイナリ（bottle・DMG）は配布しない。

| 項目 | 内容 |
|------|------|
| ソース公開 | GitHub の `qivmi` リポジトリ。リリースごとにタグを打ち、ソースの tarball を formula から参照 |
| tap | `kzmcode/homebrew-tap` リポジトリの `Formula/qivmi.rb` |
| ビルド依存 | `depends_on "rust" => :build`、`depends_on "node" => :build`、Xcode Command Line Tools |
| ビルド内容 | `npm ci` → `tauri build --bundles app`（利用者の Mac の CPU 向けにネイティブビルド。Apple Silicon / Intel 両対応） |
| インストール先 | `$(brew --prefix)/opt/qivmi/Qivmi.app`。CLI として `qivmi` コマンドを `bin` にリンク |
| アプリ配置 | `qivmi install-app` で `~/Applications/Qivmi.app` にコピー（管理者権限不要、Spotlight・Launchpad から起動可能）。formula の caveats でこのコマンドを案内する |
| 署名 | ad-hoc 署名（`signingIdentity: "-"`）。Apple Developer Program（有料）は不要 |
| Gatekeeper | 利用者の Mac 上でビルドされたアプリには quarantine 属性が付かないため、警告なしで起動できる |
| 最小対応 OS | macOS 13 (Ventura) 以降（`bundle.macOS.minimumSystemVersion: "13.0"`） |
| 想定ビルド時間 | 5〜15 分（初回。Rust の依存クレートのコンパイルが大半） |
| 想定ディスク使用量 | ビルド中に一時的に 2〜3GB。完了後のアプリ本体は 15MB 以下 |

#### 5.6.2 利用者のインストール手順

```sh
brew tap <開発者>/qivmi          # Homebrew 6 以降はサードパーティ tap の信頼確認が表示される
brew install qivmi              # ソースからビルド（5〜15 分）
qivmi install-app               # ~/Applications に配置
qivmi setup                     # GCP 設定と Gmail ログイン（2.8 参照）
```

#### 5.6.3 更新・アンインストール

| 操作 | 方法 |
|------|------|
| 更新 | `brew upgrade qivmi` → `qivmi install-app`。アプリ起動時に `brew` 側のバージョンが新しいことを検知したら、再配置を促すバナーを表示 |
| アンインストール | `qivmi uninstall-app`（アプリ削除）→ `brew uninstall qivmi` |
| 完全削除 | `qivmi reset --all`（ローカル DB・キャッシュ・ログ・キーチェーンの認証情報を削除） |

#### 5.6.4 リリース作業（開発者側）

- GitHub Actions（公開リポジトリは無料）でタグ push 時にビルド検証を行い、tarball の SHA-256 を計算して `kzmcode/homebrew-tap` の formula を自動更新する
- `brew audit --strict` と `brew test` で formula を検証。`test do` ブロックでは `qivmi --version` の実行を確認する

#### 5.6.5 将来の選択肢

利用者が増えてビルド時間が負担になった場合は、Apple Developer Program（年 99 ドル）に加入し、Developer ID 署名・公証済みのアプリを cask で配布する方式に切り替える。

### 5.7 ディレクトリ構成

```
qivmi/
├── src-tauri/
│   ├── src/
│   │   ├── main.rs           # 引数があれば CLI、なければ GUI を起動
│   │   ├── lib.rs            # Builder・プラグイン登録
│   │   ├── cli/              # setup / install-app / uninstall-app / reset サブコマンド
│   │   ├── commands/         # フロントから呼ぶ Tauri コマンド
│   │   ├── gmail/            # API クライアント・batch・レート制限
│   │   ├── sync/             # 初回同期・差分同期・バックグラウンドキュー
│   │   ├── mime/             # MIME 解析・生成、引用検出、HTML サニタイズ
│   │   ├── db/               # スキーマ・マイグレーション・クエリ・FTS
│   │   ├── auth/             # OAuth（ループバック + PKCE）・キーチェーン
│   │   ├── pubsub/           # 任意：Pub/Sub pull
│   │   └── notify/           # 通知・Dock バッジ
│   ├── capabilities/
│   ├── Cargo.toml
│   └── tauri.conf.json
├── src/
│   ├── components/
│   │   ├── ConversationList/ # 相手一覧
│   │   ├── ChatView/         # 吹き出し・日付区切り・添付
│   │   ├── HtmlMessage/      # サンドボックス iframe 表示
│   │   ├── Composer/         # 返信欄・新規作成（Tiptap を遅延読み込み）
│   │   ├── Search/
│   │   ├── Onboarding/       # 初回起動ウィザード
│   │   └── AccountSwitcher/
│   ├── bindings.ts           # tauri-specta 自動生成
│   ├── stores/               # Zustand
│   ├── styles/theme.css      # @theme トークン定義
│   └── App.tsx
├── .github/workflows/
│   └── release.yml           # タグ push 時のビルド検証と formula 更新
├── package.json
└── README.md                 # インストール手順・GCP 設定手順

homebrew-tap/                  # 別リポジトリ（既存の tap）
└── Formula/
    └── qivmi.rb
```

---

## 6. データモデル（SQLite）

```sql
-- アカウント
CREATE TABLE accounts (
  id              TEXT PRIMARY KEY,          -- Google の sub
  email           TEXT NOT NULL UNIQUE,
  display_name    TEXT,
  history_id      TEXT,                      -- 差分同期の起点
  watch_expires_at INTEGER,                  -- 任意：Pub/Sub watch 期限（UNIX ms）
  needs_reauth    INTEGER NOT NULL DEFAULT 0,
  created_at      INTEGER NOT NULL
);

-- 会話（相手単位）
CREATE TABLE conversations (
  id              INTEGER PRIMARY KEY,
  account_id      TEXT NOT NULL REFERENCES accounts(id),
  peer_email      TEXT NOT NULL,             -- 正規化済み相手アドレス
  peer_name       TEXT,
  last_message_at INTEGER NOT NULL,
  last_snippet    TEXT,
  unread_count    INTEGER NOT NULL DEFAULT 0,
  is_muted        INTEGER NOT NULL DEFAULT 0,
  allow_remote_images INTEGER NOT NULL DEFAULT 0,
  avatar_path     TEXT,                      -- 任意：連絡先写真キャッシュ
  UNIQUE (account_id, peer_email)
);
CREATE INDEX idx_conv_sort ON conversations(account_id, unread_count > 0 DESC, last_message_at DESC);

-- メッセージ
CREATE TABLE messages (
  id              INTEGER PRIMARY KEY,       -- FTS 用の安定 rowid
  gmail_id        TEXT NOT NULL,
  account_id      TEXT NOT NULL REFERENCES accounts(id),
  conversation_id INTEGER NOT NULL REFERENCES conversations(id),
  thread_id       TEXT NOT NULL,
  rfc_message_id  TEXT,                      -- Message-ID ヘッダー（返信用）
  references_hdr  TEXT,                      -- References ヘッダー（返信用）
  from_email      TEXT NOT NULL,
  from_name       TEXT,
  to_emails       TEXT,                      -- JSON 配列
  subject         TEXT,
  snippet         TEXT,
  body_text       TEXT,                      -- 検索用プレーンテキスト（引用除去済み）
  body_html_zstd  BLOB,                      -- サニタイズ済み HTML（zstd 圧縮）
  body_state      INTEGER NOT NULL DEFAULT 0,-- 0:未取得 1:取得済み
  date            INTEGER NOT NULL,          -- UNIX ms
  is_read         INTEGER NOT NULL,
  is_outgoing     INTEGER NOT NULL,
  has_attachments INTEGER NOT NULL,
  category        TEXT,                      -- primary / promotions / social / updates / forums
  label_ids       TEXT,                      -- JSON 配列
  UNIQUE (account_id, gmail_id)
);
CREATE INDEX idx_msg_conv_date ON messages(conversation_id, date);
CREATE INDEX idx_msg_unread   ON messages(account_id, is_read) WHERE is_read = 0;
CREATE INDEX idx_msg_body_todo ON messages(account_id, date DESC) WHERE body_state = 0;

-- 添付ファイル（メタデータのみ）
CREATE TABLE attachments (
  id              INTEGER PRIMARY KEY,
  message_id      INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
  gmail_attachment_id TEXT NOT NULL,
  filename        TEXT NOT NULL,
  mime_type       TEXT,
  size            INTEGER,
  content_id      TEXT                       -- インライン画像（cid:）
);

-- ローカル下書き
CREATE TABLE drafts (
  conversation_id INTEGER PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE,
  content_json    TEXT NOT NULL,             -- Tiptap ドキュメント
  updated_at      INTEGER NOT NULL
);

-- 全文検索（日本語対応の trigram）
CREATE VIRTUAL TABLE messages_fts USING fts5(
  subject, body_text, from_name, from_email,
  content='messages', content_rowid='id',
  tokenize='trigram'
);
-- messages の INSERT / UPDATE / DELETE に合わせて messages_fts を更新するトリガーを定義する
```

- 検索クエリは FTS5 の特殊文字をエスケープしてフレーズ検索として扱う
- 2 文字以下の日本語クエリは `body_text LIKE '%…%'` にフォールバック

---

## 7. 画面構成

```
┌──────────────────────────────────────────────────┐
│ ● ● ●  [アカウント ▾]  [🔍 検索]          [✎ 新規] │
├──────────────┬───────────────────────────────────┤
│ (半透明)     │  相手の名前  example@mail.com      │
│ 🔵 送信者A 2 │ ───────────── 4月1日 ───────────── │
│ ○ 送信者B    │  Ⓐ ┌──────────┐                   │
│ ○ 送信者C    │     │ 受信MSG   │ 10:24             │
│ ○ 送信者D    │     └──────────┘                   │
│  …           │              ┌──────────┐          │
│              │       10:31  │ 送信MSG  │ (深青)    │
│              │              └──────────┘          │
│              │  Ⓐ ┌──────────┐                   │
│              │     │ 受信MSG   │                   │
│              │     │ 📎 file   │                   │
│              │     └──────────┘                   │
│              ├───────────────────────────────────┤
│              │  [B I 🔗 • 🖼 📎]                    │
│              │  [返信を入力…             ] [送信]   │
└──────────────┴───────────────────────────────────┘
```

- 書式ツールバーは入力欄にフォーカスしたときのみ表示
- 初回同期中は一覧上部に進捗バー（「1 年分のメールを取得中 3,200 / 18,000」）を表示

---

## 8. GCP セットアップ手順（利用者ごと・すべて無料、請求先アカウント不要）

開発者本人を含むすべての利用者が、自分の Google アカウントで以下を行う。通常は `qivmi setup`（2.8.1）が手順を案内・一部自動化する。README にも同じ手順を掲載する。

1. Google Cloud Console でプロジェクトを作成（例：`qivmi-<任意の文字列>`）
2. Gmail API を有効化
3. 「Google Auth Platform」で同意画面を設定
   - 対象：**外部**
   - アプリ名：`Qivmi`（任意）、サポートメール：自分のアドレス
   - スコープ：`gmail.modify`、`openid`、`email`
4. **公開ステータスを「本番環境」に変更**（審査申請はしない）
   - 初回ログイン時に「Google はこのアプリを確認していません」と表示されるので、「詳細」→「Qivmi（安全ではないページ）に移動」で進む。自分で作ったプロジェクトなので問題ない
   - 本番ステータスにすることで、リフレッシュトークンの 7 日失効を回避できる
5. OAuth クライアント ID を「デスクトップアプリ」で作成し、JSON をダウンロード
6. `qivmi setup` またはアプリの初回起動ウィザードで JSON を取り込む（キーチェーンに保存される）

（任意：Pub/Sub を使う場合のみ、自分のプロジェクトで）

7. Cloud Pub/Sub API を有効化
8. Topic と pull 型 Subscription を作成
9. Topic に `gmail-api-push@system.gserviceaccount.com` のパブリッシャー権限を付与
10. 同意画面のスコープに `pubsub` を追加

注意：Gmail スコープを含むリフレッシュトークンは、Google アカウントのパスワード変更時にも失効する（その場合は再ログイン）。

---

## 9. 開発フェーズ

| フェーズ | 内容 | 目安 |
|----------|------|------|
| Phase 1 | プロジェクト雛形（Tauri + React + Tailwind v4 + tauri-specta）、OAuth（ループバック + PKCE）、キーチェーン保存 | 1 週間 |
| Phase 2 | DB スキーマ、初回同期（メタデータ先行 + 本文遅延）、レート制限、MIME 解析 | 1〜2 週間 |
| Phase 3 | チャット UI（相手一覧・吹き出し・仮想スクロール・HTML 表示・添付） | 1〜2 週間 |
| Phase 4 | 差分同期（history.list ポーリング）、既読同期、macOS 通知、Dock バッジ | 1 週間 |
| Phase 5 | 検索（FTS5 trigram + LIKE フォールバック）・日付フィルタ | 1 週間 |
| Phase 6 | 送信（返信スレッド維持、リッチテキスト、添付、送信取り消し、下書き） | 1〜2 週間 |
| Phase 7 | マルチアカウント | 1 週間 |
| Phase 8 | ダークモード・vibrancy・アニメーション仕上げ、パフォーマンス計測 | 1 週間 |
| Phase 9 | 配布対応：`qivmi setup` / 初回起動ウィザード、CLI サブコマンド、Homebrew formula と tap、GitHub Actions によるリリース自動化、README | 1〜2 週間 |
| 任意 | Pub/Sub 即時通知、連絡先写真、SQLCipher | 必要に応じて |

---

## 10. 検討して採用しなかった選択肢

| 選択肢 | 不採用の理由 |
|--------|--------------|
| OAuth 同意画面「テスト」のまま運用 | リフレッシュトークンが 7 日で失効し、毎週再ログインが必要 |
| Pub/Sub を標準の新着検知にする | デスクトップからは結局 pull が必要で、GCP 設定・追加スコープの割に、20 秒ポーリングとの体感差が小さい |
| IMAP（Gmail の IMAP IDLE） | 即時性は高いが、Gmail のラベル・カテゴリ・スレッド ID の扱いが API より煩雑。実装量が増える |
| Electron | アプリサイズ・メモリ使用量が Tauri の数倍 |
| SwiftUI ネイティブ | 最も軽量だが、リッチテキストメール作成と HTML メール表示の実装コストが高い |
| FTS5 既定トークナイザ（unicode61） | 日本語の部分一致検索ができない |
| TanStack Query 等のデータ取得ライブラリ | データ取得・キャッシュは Rust 側が担うため、フロント側では不要 |
| 開発者の OAuth クライアントを全利用者で共有（未確認のまま） | 「未確認アプリ」の新規ユーザーは累計 100 人までの上限がある |
| 開発者の OAuth クライアントで Google の審査を受ける | プライバシーポリシー・所有ドメイン・デモ動画などの準備と数週間の審査が必要。セキュリティ評価（CASA）が求められた場合は年 540 ドル以上かかる |
| Google Workspace の「内部」アプリ | 審査不要で最も簡単だが、同じ組織のアカウントしか使えず、個人の Gmail ユーザーに配れない |
| 署名なしの Homebrew cask・DMG 配布 | Homebrew は Gatekeeper を通らない cask を無効化する方針で、DMG も利用者側で「このまま開く」操作が必要 |
| `curl … \| sh` のインストールスクリプト | 手軽だが、外部スクリプトの実行を利用者に求める点と、将来の macOS で警告なしに動き続ける保証が薄い点から不採用 |
| Developer ID 署名・公証 + cask | 最も利用者に優しいが年 99 ドルかかる。利用者が増えた段階の選択肢として保留（5.6.5） |
