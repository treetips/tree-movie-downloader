# MVVMとオニオンアーキテクチャの採用

- ステータス: Accepted
- 日付: 2026-11-29
- 影響範囲: 全体構造

## 背景

画面数は少ない。ただし、ダウンロードキュー、外部ツール、設定、更新の処理は増えている。変更の影響範囲も広がっていた。リファクタリング前は `src/app.rs` や `src/model.rs` に画面、状態、外部処理の調整が集まり、GPUI の型と外部 I/O の境界が曖昧になっていた。

`docs/design/system.md` では Model、View、UseCase、Service、Core の分離を方針としているが、依存方向と責務をコード上で一貫して適用するには至っていない。

## 決定

- アプリケーションを Domain、Application、Infrastructure、Presentation、Composition Root の境界に整理する。
- MVVM をアプリシェル、キュー、更新、ツール準備に適用し、View は描画と入力、ViewModel は画面状態と操作を担当する。設定・かんたんダウンロードは純粋な決定処理を Application へ抽出し、フォーム描画は Feature View としてまとめる。
- Domain は GPUI、ファイル、ネットワーク、プロセス実行に依存させない。
- Application は UseCase と外部処理の port を定義する。Infrastructure が port を実装する。ダウンロードの開始可否、サイト内の1件制限、次項目への遷移、キャンセル判定は Application のスケジューラーに集約する。
- 依存は Presentation → Application → Domain に向け、Infrastructure は Application または Domain が定義する port に従う。
- Composition Root で concrete な実装を組み立て、ViewModel へ渡す。起動時の組み立ては `src/composition.rs` に集約する。
- ダウンロード実行、設定読み書き、アセット探索、ファイル起動、サムネイル取得、壁紙デコード、管理ツール、アプリ更新を port 経由で差し替え可能にする。
- サムネイルは GPUI 非依存のデータとして Application まで運び、Presentation で描画用画像へ変換する。
- 設定の初期読み込みと保存、完了フィードバック、壁紙デコードは UI スレッドで同期実行しない。設定はメイン画面の有効化前に適用し、設定ページと壁紙シャッフルは共通の直列保存キューへ最新スナップショットを送る。スナップショットには stage 時の revision を結び付け、古い保存と古いキャッシュ更新を無視する。保存中も staged 設定を dirty として保持し、ファイル I/O はキャッシュのロック外で実行する。書き込みは一時ファイルと rename で原子的に行い、終了時の flush は保存中の処理を待って最新設定を書き切る。ファイル起動はワーカーで終了を待ち、結果だけ UI へ返す。
- yt-dlp は独立したプロセスグループで実行し、キャンセル時はグループへ TERM と KILL を即時送信する。メイン実行と metadata probe の両方で PID 登録、watchdog、reap、パイプの待機を同じ手順で扱う。キャンセル・watchdog・キャンセル直後の spawn race では親の終了待ちとパイプの待機を上限付きにし、子孫がパイプを保持してもキューを永久に停止させない。通常のダウンロードは進行中に出力がある限り継続する。
- Domain、Application、Infrastructure、Presentation の禁止依存を `src/architecture.rs` のテストで検証する。
- 最初は単一 crate 内のモジュール境界で適用する。画面や helper ごとに crate は増やさない。
- 機能は `presentation/download`、`presentation/settings` のように機能単位でまとめ、機能横断の `models`、`views`、`services` ディレクトリは作らない。
- テストは Domain の純粋な状態遷移を最優先し、Application は port のテスト実装、Presentation は GPUI の Entity とイベント契約を検証する。

```text
Presentation
  View / ViewModel
        ↓
Application
  UseCase / port
        ↓
Domain
  エンティティ / 値オブジェクト / 業務ルール

Infrastructure
  yt-dlp / 設定保存 / 外部ツール / 更新 / 画像取得
        └─ Application または Domain の port を実装

Composition Root
  実装の組み立て
```

## 理由

画面遷移が少なく、処理の中心がキュー、外部ツール、更新にあるため、依存方向を内側へ向けるオニオンアーキテクチャの効果が大きい。一方、画面数やチーム規模に対して CQRS、Event Sourcing、plugin architecture、多数の crate、全画面の一律な ViewModel 分割は過剰であり、採用しない。

MVVM は GPUI の `Entity<T>`、購読、通知をそのまま使い、View からビジネスルールや外部 I/O を直接呼ばない形にする。これにより UI を変えずに Domain と Application のテストを強化できる。

## 結果

- 画面、状態、外部処理の責務が明確になり、変更の影響範囲を小さくできる。
- yt-dlp、設定保存、ツール管理、更新、サムネイル取得を差し替えたテストがしやすくなる。
- GPUI に依存しないダウンロード規則と設定を単体テストできる。
- 既存のキュー、設定、ダウンロード、更新、Infrastructure のテストを維持し、依存方向とサムネイル表示の回帰テストを追加する。
- 初期移行ではファイル移動と import 変更が増えるが、利用者向けの動作・画面・設定形式は変更しない。
- プロセスグループの指定は PID/PGID を使う。完了フラグと試行ごとの watchdog 停止で誤 signal の可能性を狭めるが、OS が PID を再利用した場合のリスクを完全には排除しない。
- 将来、機能がさらに大きくなった場合にのみ、対応する機能を crate へ切り出す。
