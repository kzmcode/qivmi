# Homebrew formula（テンプレート）

Qivmi の formula の原本です。配布は既存の tap リポジトリ [`kzmcode/homebrew-tap`](https://github.com/kzmcode/homebrew-tap) の `Formula/qivmi.rb` で行います（本リポジトリ内で配布はしません）。

## 更新の仕組み

`vX.Y.Z` タグを push すると、本リポジトリの `.github/workflows/release.yml` が次を行います。

1. `npx tauri build --bundles app` でビルドを検証する
2. タグの tarball の SHA-256 を計算する
3. このディレクトリの `Formula/qivmi.rb` の `url` と `sha256` を書き換えて、tap の `Formula/qivmi.rb` として push する（初回は新規追加）
4. tap から `brew audit` / `brew install --build-from-source` / `brew test` を実行する

formula の中身（依存関係・caveats など）を変えるときは、tap ではなくこのファイルを編集してください。次のリリースで tap に反映されます。

`qivmi` リポジトリの Secrets に `TAP_GITHUB_TOKEN`（`kzmcode/homebrew-tap` への **Contents: Read and write** 権限を持つ fine-grained PAT）が必要です。

## 利用者側のコマンド

```sh
brew tap kzmcode/tap
brew install qivmi
qivmi install-app
qivmi setup
```

## 手動でのバージョン更新

```sh
curl -L https://github.com/kzmcode/qivmi/archive/refs/tags/vX.Y.Z.tar.gz | shasum -a 256
```

出力されたハッシュを tap の `Formula/qivmi.rb` の `sha256` に、タグ名を `url` に反映する。

## 検証

```sh
brew audit --strict --online kzmcode/tap/qivmi
brew install --build-from-source kzmcode/tap/qivmi
brew test kzmcode/tap/qivmi
```
