# CLI / 配布まわりの手作業メモ

1. GitHub に公開リポジトリ `quiv`（本リポジトリ）と、別リポジトリ `homebrew-quiv` を作成する。
2. `packaging/homebrew-quiv/Formula/quiv.rb` を `homebrew-quiv` の `Formula/quiv.rb` にコピーし、`OWNER` を GitHub ユーザー名に置換する（`homepage`、`url`）。`README.md` 内の `OWNER` も同様に置換する。
3. `quiv` リポジトリの Settings > Secrets に `TAP_GITHUB_TOKEN` を登録する（`homebrew-quiv` の Contents 書き込み権限を持つ fine-grained PAT）。
4. バージョンを上げるときは `package.json` / `src-tauri/Cargo.toml` / `src-tauri/tauri.conf.json` の version を揃え、`vX.Y.Z` タグを push する。`release.yml` が tarball の sha256 を計算し、tap の `url` / `sha256` を更新する。
5. 初回リリース前の `sha256 "PLACEHOLDER"` は release.yml が置換する。`verify-formula` ジョブは `brew audit --strict --online` を含むため、audit の指摘（説明文の文言など）が出たら formula を調整する。
6. 実機での確認（未実施）: `quiv setup` の対話フロー、`quiv install-app`（brew 経由の bundle 検出）、`quiv reset --all` のキーチェーン削除。CLI ロジックのうち純粋関数のみ単体テスト済み。
7. `quiv setup --check` の終了コード: 登録済みクライアントとログイン済みアカウント（トークンあり・再認証不要）があれば 0、それ以外は 1。
