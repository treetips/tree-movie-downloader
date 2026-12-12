# システム

## アプリケーション形態

- [GPUI](https://gpui-ce.github.io/) と [GPUI Kit](https://gpui-kit.com/) によるデスクトップアプリです。GitHub Releasesで配布します。
- macOSのみ対応します。
- ダウンロードはサイトごとに1件ずつ順次実行します。

## アーキテクチャ

- MVVM とオニオンアーキテクチャを採用する。
- 依存方向は `Presentation → Application → Domain` とし、`Infrastructure` は Application または Domain が定義する port を実装する。
- Domainの依存先は業務ルールだけです。
- Application は UseCase と外部処理の port を定義する。Infrastructure は yt-dlp、設定保存、外部ツール、更新、画像取得を担当する。ダウンロードのスケジューリングと次項目への遷移は Application に集約する。
- Presentation は MVVM とし、アプリシェル、キュー、更新、ツール準備では View と ViewModel を分ける。設定・かんたんダウンロードは決定処理を Application へ置き、画面描画にまとめます。状態は購読と通知で伝えます。
- Composition Root で concrete な実装を組み立てる。アプリの入口は `src/main.rs` と `src/composition.rs` に集約する。
- ダウンロード実行、設定読み書き、アセット探索、ファイル起動、サムネイル取得、壁紙デコード、管理ツール、アプリ更新は port 経由で注入する。
- サムネイルの取得と保持は残します。タイトルとURLのテキスト表示は維持します。詳細は [一括ダウンロード](./feature/batch-download.md) と [かんたんダウンロード](./feature/easy-download.md) を参照します。
- 設定の読み書き、完了フィードバック、壁紙デコードはバックグラウンドで実行します。
- 設定はメイン画面の有効化前に適用します。保存は直列キューで行い、最新スナップショットだけを書き込みます。古い保存と古いキャッシュ更新は無視します。
- 終了時は保存完了を待ってから最新設定を書き込みます。ファイル起動もワーカーで終了を待ちます。
- yt-dlpはプロセスグループで実行します。一時停止・キャンセル時はTERMとKILLでグループ全体を終了します。
- 一時停止はキュー項目を残します。再開は既定の部分ファイル再開を使います。キャンセルは部分ファイルとキュー項目を削除します。
- 終了待ちには上限を設けます。通常のダウンロードは出力がある限り継続します。
- 依存方向は `src/architecture.rs` のテストで検証する。
- テストは Domain の純粋な状態遷移を最優先し、Application は外部処理を差し替え可能な形で検証する。
- 機能は `src/presentation/download`、`src/presentation/settings` のように機能単位でまとめます。
- 当初は単一crateで、モジュール境界で分けます。

```text
Presentation (View / ViewModel)
        ↓
Application (UseCase / port)
        ↓
Domain (エンティティ / 値オブジェクト / 業務ルール)

Infrastructure
        └─ Application または Domain の port を実装

Composition Root
        └─ 実装の組み立て
```

## Linter・Formatter

- Linterは [Clippy](https://github.com/rust-lang/rust-clippy) を使う。
- Formatterは [rustfmt](https://github.com/rust-lang/rustfmt) を使う。
- 実行手順（AGENTS.md「ビルド・テスト・検証方法」の順序に従う）:
  - `cargo clippy --all-targets -- -D warnings`
  - `cargo fmt`
  - `cargo build`
- MarkdownのLinter・Formatterは [rumdl](https://rumdl.dev/) を使う。設定はリポジトリ直下の `.rumdl.toml` で管理する。
  - Markdownを修正した場合は `rumdl fmt` でフォーマットし、`rumdl check` でlintチェックして違反があれば修正する。
  - GitHub Actions（`.github/workflows/markdown.yml`）でも検査します。対象は同梱スキル文書と同梱ツールの付属文書を除くMarkdownです。

## 外部ツール

- yt-dlp・ffmpeg（ffprobe を含む）・Deno はGitHub Releasesから取得します。
- 配布物は `tools-latest` タグの `tools-info.json` で管理し、実行中の OS と CPU に合う yt-dlp・ffmpeg・Deno の ZIP を選ぶ。
- 取得した ZIP は SHA-256 を検証してから `~/Library/Application Support/tree-movie-downloader/tools/` へ配置する。
- 起動時に旧 `~/.config/tree-movie-downloader/tools/` が存在する場合は、新保存先へ移して旧保存先を削除する。別ボリュームへの移動が必要な場合はコピー後に削除する。新保存先が不完全な場合は旧ツールを統合し、完全な場合は新保存先を優先する。
- 設定ファイル・壁紙・サウンドは、利用者が編集するファイルとして `~/.config/tree-movie-downloader/` 配下に保存する。
- 起動時のツール準備では、管理下の yt-dlp・ffmpeg・ffprobe・Deno が実行可能なファイルとして存在するかを確認する。1つでも欠けていれば、更新対象だけを取得してツール準備画面を表示し、完了するまでメイン画面の操作をブロックする。すべて揃っていれば、そのままメイン画面を表示します。
- ツール準備と日常の更新確認は分離する。ツールがそろっている場合も、準備完了後にライブラリの更新を1回バックグラウンドで確認する。
- ダウンロード中は受信バイト数と Content-Length から進捗率を求め、配置中は不確定表示にする。失敗時は理由を表示する。失敗した項目は、ツールバーの `開始する` で待機状態へ戻して再開始できる。
- yt-dlp の実行時は管理下のバイナリを使い、`--ffmpeg-location` で管理下の ffmpeg、`--js-runtimes deno:<path>` で管理下の Deno を渡す。
- Denoは必須ツールです。
- 配布物は `.github/workflows/tools-release.yml` と `tools/` 配下の生成・事前確認・公開スクリプトで管理する。上流の yt-dlp 公式 Releases・`eugeneware/ffmpeg-static`・Deno 公式 Releases を使用する。

## アップデート

- アプリ本体とライブラリ（yt-dlp、ffmpeg/ffprobe、Deno）を独立した2種類の更新として管理する。
- 起動時はアプリ本体をバックグラウンドで確認し、ツール準備完了後にライブラリも1回だけバックグラウンドで確認する。更新が見つかった場合だけヘッダー下の右上の更新ステータスピルへ反映します。
- メニューバーの `TreeMovieDownloader` → `アップデートを確認` と About 画面の `アップデートを確認` は、アプリとライブラリの両方を確認し、結果を集約して1つのダイアログで表示する。
- ヘッダー下の右上の更新ステータスピルにある `インストール` は、利用可能な更新をまとめてインストールするための確認ダイアログを開く。両方ある場合はライブラリ→アプリの順に更新し、アプリ更新の完了後は利用者が `再起動` ボタンを押したタイミングで再起動する。アプリ更新はライブラリ更新の成功後に始めます。
- ライブラリは `tools-info.json` の `version` / `platform` と `.installed.json` のローカル記録・バイナリの完全性を比較し、更新対象だけを SHA-256 検証して置換します。
- About 画面はアプリ更新とライブラリ更新を分け、yt-dlp・ffmpeg・Deno のバージョンを表示する。詳細は [アプリとライブラリの更新](./feature/update-application.md) を参照する。

## サウンドの再生

- 音声ファイルは同梱します。
- 同梱音声: `assets/sounds/success`（成功）／`assets/sounds/error`（失敗）
- ユーザー音声: 設定画面の `成功時のサウンドフォルダ` ／ `失敗時のサウンドフォルダ` で指定したフォルダ配下。未指定（空欄）時はOS標準のミュージックフォルダ配下の `success` ／ `error` フォルダを使い、旧設定ディレクトリ配下のサウンドも互換として探索する。フォルダに音声ファイルが無い場合や選択中のファイルが見つからない場合は、同梱のサンプル音声を再生する。

## 通知

- 起動時に許可を求め、アプリ前面表示中もバナーを出します。

## 国際化

- 日本語・英語に対応します。
- 日本語の文字列をキーに、英語の訳文を対応表で管理します。対応が無い文字列は日本語を返します。
- 翻訳表と表示言語は `Application` 層に置き、`Domain` は言語の値オブジェクトだけを保持します。
- 起動時に設定ファイルの言語を復元し、設定画面での変更は即時に画面へ反映します。プルダウンの選択肢は言語変更時に作り直します。
- 選択中インデックスは言語変更後も維持します。
- 内部エラー文字列は日本語のまま扱います。

## アプリケーション

- アプリケーションアイコンとAbout画面の表示アイコンは `assets/images/icon-tree-01.png` です。
