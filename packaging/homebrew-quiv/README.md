# homebrew-quiv

quiv の Homebrew tap 用テンプレートです。このディレクトリの内容は、別リポジトリ `homebrew-quiv` に置いて使います（本リポジトリ内で配布はしません）。

## tap リポジトリの作り方

1. GitHub に空の公開リポジトリ `homebrew-quiv` を作成する（名前は必ず `homebrew-` で始める）。
2. このディレクトリの `Formula/quiv.rb` を、リポジトリの `Formula/quiv.rb` としてコピーしてコミットする。
3. `quiv.rb` 内の `OWNER`（`homepage` と `url`）を自分の GitHub ユーザー名（または Organization 名）に置換する。
4. 最初のリリース前は `sha256 "PLACEHOLDER"` のままで構いません。リリースタグを push すると、本リポジトリの `release.yml` が `url` と `sha256` を自動更新して tap に push します。
5. `quiv` リポジトリの Secrets に `TAP_GITHUB_TOKEN`（`homebrew-quiv` への contents 書き込み権限を持つ Personal Access Token）を登録する。

## 利用者側のコマンド

```sh
brew tap OWNER/quiv
brew install quiv
quiv install-app
quiv setup
```

## 手動でのバージョン更新

```sh
curl -L https://github.com/OWNER/quiv/archive/refs/tags/vX.Y.Z.tar.gz | shasum -a 256
```

出力されたハッシュを `sha256` に、タグ名を `url` に反映する。

## 検証

```sh
brew audit --strict --online OWNER/quiv/quiv
brew install --build-from-source OWNER/quiv/quiv
brew test OWNER/quiv/quiv
```
