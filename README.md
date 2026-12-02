# 動画一括ダウンロードツール

動画を `一括にダウンロード` するか、1ファイルを簡単にダウンロードするツールです。

![一括ダウンロード](./docs/images/tree-movie-downloader.png)

## 対象OS

| OS      | サポート     |
| ------- | ------------ |
| macOS   | サポート済み |
| Windows | 未サポート   |
| Linux   | 未サポート   |

## 外部ツール

yt-dlp・ffmpeg・Deno は初回起動時にアプリが GitHub Releases から取得します。利用者が別途インストールする必要はありません。

macOSでは、取得したツールを `~/Library/Application Support/tree-movie-downloader/tools/` に配置します。設定・壁紙・サウンドは `~/.config/tree-movie-downloader/` 配下に保存します。

## 設定

### アプリケーション設定ファイル

- `~/.config/tree-movie-downloader/settings.json` に、アプリケーション設定ファイルが保存されます。
- アプリケーションが上記設定ファイルを作成・編集し、次回起動時にアプリケーションの設定を復元します。

### ユーザーが用意したサウンドファイルを配置する

- ユーザーサウンドファイルは、アプリケーションを再起動すると読み込まれます。

#### 成功時のサウンド

- `~/.config/tree-movie-downloader/sounds/success` に、ユーザーが用意したサウンドファイルを配置すると、アプリケーションで選択可能になります。

#### 失敗時のサウンド

- `~/.config/tree-movie-downloader/sounds/error` に、ユーザーが用意したサウンドファイルを配置すると、アプリケーションで選択可能になります。

### ユーザーが用意した背景画像を配置する

- ユーザー背景画像ファイルは、アプリケーションを再起動すると読み込まれます。
- `~/.config/tree-movie-downloader/wallpaper` に、ユーザーが用意した背景画像ファイルを配置すると、アプリケーションで選択可能になります。
