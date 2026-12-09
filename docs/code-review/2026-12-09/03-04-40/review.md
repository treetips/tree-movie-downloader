# コードレビュー結果

- 対象: 事前スキップ判定の並列化（URL→ID抽出・保存先走査）と実行中行の流光枠
- 実行: `scripts/ocr-review`（Open Code Review、session: d629e395-3ef3-43ae-ac42-c2f9880bd6fe）

## 指摘と採否

| #    | ファイル                                            | 重要度                   | 内容                                                                                 | 採否                                                                                                               |
| :--- | :-------------------------------------------------- | :----------------------- | :----------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------- |
| 1    | `src/presentation/download/download_manager.rs:199` | performance / high       | 事前チェックがUIスレッドで同期実行されており、フォルダ走査中UIがフリーズする         | 採用。`cx.spawn` + `background_spawn` で非同期化し、完了後にスキップ確定と開始処理（`FollowUp`）を続行する形に修正 |
| 2    | `src/infrastructure/yt_dlp.rs:1027`                 | bug / medium             | `existing_file` が常に `size: None` のため、スキップ行のサイズが常に「—」表示        | 採用。`list_media_files` で保持した実サイズを `ExistingFile.size` に設定するよう修正                               |
| 3    | `src/infrastructure/yt_dlp.rs:899`                  | bug / medium             | `DirEntry::metadata()` はシンボリックリンクを辿らないため、動画リンクを検出できない  | 採用。`path.metadata()`（リンクを辿る）へ戻すよう修正                                                              |
| 4    | `src/presentation/download/download_manager.rs:215` | bug / medium             | `set_item_metadata(..., None)` がサムネイルURLを消し、取得済みメタデータを上書きする | 採用。事前チェックではメタデータ設定を行わず、スキップ処理側のファイル名由来タイトル補完のみに委ねるよう修正       |
| 5    | `src/presentation/flowing_light_button.rs:85`       | bug / medium             | `flat()` がハイライト時に無効化され、実行行だけ3px膨らむレイアウトシフトが起きる     | 採用。ハイライト時も指定した枠幅を尊重し、非ハイライト時は枠を確保する形に修正。行は `.flat()` で枠無し描画に統一  |
| 6    | `src/presentation/download/queue_table.rs:563`      | maintainability / medium | 同上。`flat()` が無効化されているのに使われている                                    | 採用。上記5と同じ修正で解消                                                                                        |
| 7    | `src/presentation/download/download_manager.rs:204` | maintainability / low    | ワーカーパニック時に `join()` のエラーが握りつぶされる                               | 採用。`join()` のエラーを標準エラー出力へ記録するよう修正                                                          |
| 8    | `src/presentation/download/queue_table.rs:515`      | performance / low        | 非実行行でも毎回 `row_id` の文字列を確保している                                     | 採用。生成を実行行の分岐内へ移動                                                                                   |
| 9    | `src/infrastructure/yt_dlp.rs:979`                  | maintainability / low    | `collect_existing` の未使用引数 `_cache`                                             | 採用。引数を削除                                                                                                   |
