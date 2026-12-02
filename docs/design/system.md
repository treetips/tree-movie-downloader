# システム

## アプリケーション形態

- デスクトップアプリ。
- macOSのみ対応。

## アーキテクチャ

- MVVM とオニオンアーキテクチャを採用する。詳細は [ADR 0030](../adr/0001-1000/0030-mvvm-onion-architecture.md) を参照する。
- 依存方向は `Presentation → Application → Domain` とし、`Infrastructure` は Application または Domain が定義する port を実装する。
- Domain は GPUI、ファイル、ネットワーク、プロセス実行に依存させない。
- Application は UseCase と外部処理の port を定義する。Infrastructure は yt-dlp、設定保存、外部ツール、更新、画像取得を担当する。ダウンロードのスケジューリングと次項目への遷移は Application に集約する。
- Presentation は MVVM とし、アプリシェル、キュー、更新、ツール準備では View と ViewModel を分ける。設定・かんたんダウンロードは純粋な決定処理を Application へ抽出し、フォーム描画は Feature View としてまとめる。GPUI の `Entity<T>`、購読、通知を使って状態を伝える。
- Composition Root で concrete な実装を組み立てる。アプリの入口は `src/main.rs` と `src/composition.rs` に集約する。
- ダウンロード実行、設定読み書き、アセット探索、ファイル起動、サムネイル取得、壁紙デコード、管理ツール、アプリ更新は port 経由で注入する。
- サムネイルは GPUI 非依存のデータとして扱い、Presentation で描画用画像へ変換する。
- 設定の初期読み込みと保存、完了フィードバック、壁紙デコードはバックグラウンドで実行する。設定はメイン画面の有効化前に適用し、設定ページと壁紙シャッフルは共通の直列保存キューへ最新スナップショットを送る。stage 時の revision をスナップショットに結び付け、古い保存と古いキャッシュ更新を無視する。保存中も staged 設定を保持し、ファイル I/O はキャッシュのロック外で実行する。終了時の flush は保存中の処理を待ち、最新設定を原子的に書き込む。ファイル起動もワーカーで終了を待つ。
- yt-dlp はプロセスグループで実行し、一時停止・キャンセル時は TERM と KILL でグループ全体を終了する。一時停止はキュー項目を残し、再開は yt-dlp の既定の部分ファイル再開を使う。キャンセルは部分ファイルとキュー項目を削除する。メイン実行と metadata probe の両方で PID 登録、watchdog、reap、パイプ待機を同じ手順で扱う。キャンセル・watchdog・キャンセル直後の起動 race では終了待ちを上限付きにし、子孫がパイプを保持してもキューを永久に停止させない。通常のダウンロードは進行中に出力がある限り継続する。
- 依存方向は `src/architecture.rs` のテストで検証する。
- 機能は `src/presentation/download`、`src/presentation/settings` のように機能単位でまとめる。機能横断の `models`、`views`、`services` ディレクトリは作らない。
- 初期は単一 crate 内のモジュール境界で適用し、画面や helper ごとに crate は増やさない。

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
  - GitHub Actions（`.github/workflows/markdown.yml`）でも `rumdl check` と `rumdl fmt --check` を実行し、違反があるとCIに失敗する（ワークフローは今後整備）。対象は `.opencode`（同梱スキル文書）と `tools`（同梱ツールの付属文書）を除くすべてのMarkdown。

## 外部ツール

- yt-dlp・ffmpeg（ffprobe を含む）・Deno はアプリ本体へ同梱せず、GitHub Releases から取得する。
- 配布物は `tools-latest` タグの `tools-info.json` で管理し、実行中の OS と CPU に合う yt-dlp・ffmpeg・Deno の ZIP を選ぶ。
- 取得した ZIP は SHA-256 を検証してから `~/Library/Application Support/tree-movie-downloader/tools/` へ配置する。
- 起動時に旧 `~/.config/tree-movie-downloader/tools/` が存在する場合は、新保存先へ移して旧保存先を削除する。別ボリュームへの移動が必要な場合はコピー後に削除する。新保存先が不完全な場合は旧ツールを統合し、完全な場合は新保存先を優先する。
- 設定ファイル・壁紙・サウンドは、利用者が編集するファイルとして `~/.config/tree-movie-downloader/` 配下に保存する。
- 起動時のツール準備では、管理下の yt-dlp・ffmpeg・ffprobe・Deno が実行可能なファイルとして存在するかを確認する。1つでも欠けていれば、更新対象だけを取得してツール準備画面を表示し、完了するまでメイン画面の操作をブロックする。すべて揃っていれば、この準備処理では通信せずメイン画面を表示する。
- ツール準備と日常の更新確認は分離する。ツールがそろっている場合も、準備完了後にライブラリの更新を1回バックグラウンドで確認する。
- ダウンロード中は受信バイト数と Content-Length から進捗率を求め、配置中は不確定表示にする。失敗時は理由と再試行ボタンを表示する。
- yt-dlp の実行時は管理下のバイナリを使い、`--ffmpeg-location` で管理下の ffmpeg、`--js-runtimes deno:<path>` で管理下の Deno を渡す。
- 配布物は `.github/workflows/tools-release.yml` と `tools/` 配下の生成・事前確認・公開スクリプトで管理する。上流の yt-dlp 公式 Releases・`eugeneware/ffmpeg-static`・Deno 公式 Releases を使用する。

## アップデート

- アプリ本体とライブラリ（yt-dlp、ffmpeg/ffprobe、Deno）を独立した2種類の更新として管理する。更新の自動インストールは行わない。
- 起動時はアプリ本体をバックグラウンドで確認し、ツール準備完了後にライブラリも1回だけバックグラウンドで確認する。どちらもダイアログは表示せず、更新が見つかった場合だけヘッダー下の右上の更新ステータスピルへ反映する。
- メニューバーの `TreeMovieDownloader` → `アップデートを確認` と About 画面の `アップデートを確認` は、アプリとライブラリの両方を確認し、結果を集約して1つのダイアログで表示する。片方の確認失敗で、もう片方の成功結果・更新情報を消さない。
- ヘッダー下の右上の更新ステータスピルにある `インストール` は、利用可能な更新をまとめてインストールするための確認ダイアログを開く。両方ある場合はライブラリ→アプリの順に更新し、アプリ更新の完了後は利用者が `再起動` ボタンを押したタイミングで再起動する。ライブラリのみの場合は再起動しない。ライブラリ更新の失敗時はアプリ更新を開始しない。
- ライブラリは `tools-info.json` の `version` / `platform` と `.installed.json` のローカル記録・バイナリの完全性を比較し、更新対象だけを SHA-256 検証して置換する。manifest schema と installed schema は変更しない。
- About 画面はアプリ更新とライブラリ更新を分け、yt-dlp・ffmpeg・Deno のバージョンを表示する。詳細は [アプリとライブラリの更新](./feature/update-application.md) を参照する。

## サウンドの再生

- 音声ファイルは同梱します。
- 再生対象のフォルダは以下の通りです。
  - アプリバンドル内の `assets/sounds/success` 。最初から同梱されている `成功音声` のフォルダです。このフォルダには必ず音声ファイルが配置されています。
  - アプリバンドル内の `assets/sounds/error` 。最初から同梱されている `失敗音声` のフォルダです。このフォルダには必ず音声ファイルが配置されています。
  - `~/.config/tree-movie-downloader/sounds/success` 。ユーザーが自分で用意した `成功音声` のフォルダです。ユーザーが任意に配置するので、フォルダ・ファイルが存在しない場合があります。
  - `~/.config/tree-movie-downloader/sounds/error` 。ユーザーが自分で用意した `失敗音声` のフォルダです。ユーザーが任意に配置するので、フォルダ・ファイルが存在しない場合があります。

## 通知

- 起動時に許可を求め、アプリ前面表示中もバナーを出します。

## 国際化

- 日本語・英語に対応します。
- 日本語の文字列をキーに、英語の訳文を対応表で管理します。対応が無い文字列は日本語を返します。
- 翻訳表と表示言語は `Application` 層に置き、`Domain` は言語の値オブジェクトだけを保持します。
- 起動時に設定ファイルの言語を復元し、設定画面での変更は即時に画面へ反映します。プルダウンの選択肢は言語変更時に作り直します。
- 詳細は [ADR 0041](../adr/0001-1000/0041-implement-japanese-english-localization.md) を参照します。

## アプリケーション

- アプリケーションアイコンは `assets/images/icon-tree-01.png` を使用します。
- About画面の表示アイコンは `assets/images/icon-tree-01.png` を使用します。
