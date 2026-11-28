# コードレビュー: fix/queue-progress-and-skip-display

- 実行日時: 2026-11-29 05:20:21
- 対象: `main` → `fix/queue-progress-and-skip-display`
- ツール: `ocr review --from main --to fix/queue-progress-and-skip-display`
- 結果: 3件の指摘

## 指摘と対応

### 1. `src/presentation/download/video_preview.rs` — Card 表示のフォールバック喪失（bug / low）

`title()` が `None` のとき `?` で早期リターンしていたため、メタデータ取得に失敗して完了した項目のカードに何も表示されなくなる。

**採否: 採用**。Card _size_ のときは URL を `display_url` で整形してタイトル代わりに表示するように修正した。Row は既存の `url_cell` 側のフォールバックに任せるため従来通り `None` を返す。

### 2. `src/application/download/queue.rs` — フォールバックタイトルの生成コスト（performance / low）

`title()` の getter 内で `to_string_lossy` と `Arc` の割り当てを毎回行っていた。行描画のたびに呼ばれるためスキップ項目が多いと負荷が積み上がる。

**採否: 採用**。`skip_already_downloaded` の時点でファイル名（拡張子なし）を `item.title` に一度だけ格納し、getter は参照を返すだけに戻した。取得済みタイトルがある場合は上書きしない。

### 3. `src/presentation/download/thumbnail.rs` — 未使用になった取得経路（maintainability / medium）

サムネイル表示を削除したため `Thumbnail` のメソッドは未使用。ネットワーク取得と画像デコードが無駄に動き続ける。取得経路ごと削除するか意図を明記すべき。

**採否: 一部採用**。今回はユーザー指示で「表示のみ削除」と範囲を定めており、取得・データ保持の削除は対象外のため経路は残す。意図が分かるようモジュールと構造体のコメントを更新し、`#[allow(dead_code)]` の理由を補足した。取得経路の削除は別タスクで検討する。

## 再レビュー（2回目）

修正後の差分で再実行し、3件の指摘が出た。

### 4. `src/presentation/app_view.rs` — 完了時の進捗値が 100% に達しない（bug / low）

`overall_progress()` はスキップを 0 として数えるため、スキップを含むキューでは「終了」表示·緑色なのにバーが途中で止まる。

**採否: 採用**。完了時は表示値を 100.0 に固定した。進捗計算自体は従来の仕様を維持する。

### 5. `src/presentation/app_view.rs` — ステータスバーにスキップ件数が出ない（maintainability / low）

集計にスキップが含まれないため、一覧で分かってもサマリーでは不可視。

**採否: 却下**。今回の依頼は進捗色とスキップ時のタイトル表示であり、ステータスバーの集計変更は範囲外。一覧の行にスキップ状態が表示されるため、別タスクで検討する。

### 6. `src/presentation/download/thumbnail.rs` — 取得経路の無駄（performance / medium）

表示しない画像の取得·デコード·保持が継続する。

**採否: 却下**。指摘3と同じく、取得とデータ保持を残すという今回の範囲に反するため。コメントで意図を明記済み。取得経路の削除は別タスクで検討する。
