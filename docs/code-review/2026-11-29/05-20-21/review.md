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
