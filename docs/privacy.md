---
title: プライバシーポリシー - Qivmi
permalink: /privacy
---

# プライバシーポリシー

最終更新日：2026-10-29

Qivmi（以下「本アプリ」）は、利用者の Mac 上で動作する Gmail クライアントです。本アプリの開発者はサーバーを運営しておらず、利用者のデータを受け取ることはありません。

## 取得するデータ

本アプリは、利用者が許可した Google アカウントについて、Google の API を通じて次のデータにアクセスします。

| スコープ | 用途 |
|---|---|
| `gmail.modify` | メールとラベルの取得、既読にする操作、ゴミ箱への移動、メールの送信 |
| `openid`、`email` | ログインしたアカウントのメールアドレスの識別 |
| `pubsub`（任意） | 新着通知を即時に受け取る機能を利用者が有効にした場合のみ |

## データの保存場所

- メールの内容・検索用索引・設定・下書きは、利用者の Mac の `~/Library/Application Support/qivmi/` に保存されます
- 認証情報（リフレッシュトークンと OAuth クライアント情報）は macOS のキーチェーンに保存されます
- これらが開発者や第三者に送信されることはありません

## 通信先

本アプリが通信するのは Google のサービス（Gmail API、Google の認証サーバー、利用者が有効にした場合の Cloud Pub/Sub）のみです。利用者が HTML メールの外部画像の表示を許可した場合に限り、その画像の配信元に接続します。広告、アクセス解析、テレメトリは使用していません。

## Google ユーザーデータの利用制限

本アプリによる Google API から受け取った情報の使用および他のアプリへの転送は、限定的使用の要件を含め、[Google API サービスのユーザーデータに関するポリシー](https://developers.google.com/terms/api-services-user-data-policy)に準拠します。取得したデータは、メールの閲覧・送信という本アプリの機能の提供にのみ使用し、販売・広告・第三者への提供は行いません。

## データの削除

- 本アプリのアカウント削除、または `qivmi reset --all` で、Mac 上のデータとキーチェーンの認証情報を削除できます
- [Google アカウントのサードパーティ接続](https://myaccount.google.com/connections)から、本アプリへのアクセス権をいつでも取り消せます
- Gmail 上のメールは、本アプリのデータ削除の影響を受けません

## お問い合わせ

[GitHub リポジトリの Issues]({{ site.github.repository_url }}/issues) からご連絡ください。

---

## Privacy Policy (English summary)

Qivmi is a desktop Gmail client that runs entirely on the user's Mac. The developer operates no servers and never receives user data. Gmail data accessed through the `gmail.modify`, `openid` and `email` scopes (and `pubsub` if enabled) is stored only on the user's Mac, with credentials in the macOS Keychain. The app communicates only with Google services, plus image hosts when the user chooses to show remote images. No ads, analytics or telemetry. Qivmi's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements. Users can delete local data with `qivmi reset --all` and revoke access at [Google Account connections](https://myaccount.google.com/connections).
