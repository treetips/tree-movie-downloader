# コードレビュー結果

実行日時: 2026-11-29 20:24:18
範囲: main..feature/video-codec
モデル: deepseek-v4.1-flash (reasoning_effort: low)

## 採否

| 指摘                                                    | 判定 | 対応                                                                                         |
| ------------------------------------------------------- | ---- | -------------------------------------------------------------------------------------------- |
| settings/page.rs の範囲外 panic                         | 採択 | コーデック値を受け取り生リスト内で位置を解決し、空リスト・範囲外を early return するよう修正 |
| yt_dlp.rs で単一コーデックが無視                        | 採択 | format_sort で選択コーデックを先頭に挿入し重複を除外                                         |
| replace_completed_single_url が UI 選択を無視           | 採択 | 引数で受け取り、呼び出し元から UI 計算値を渡すよう修正                                       |
| app_view.rs で古い settings_data を丸ごと反映           | 採択 | コーデック関連のみ更新し、プリセット番号も Custom に設定                                     |
| queue_table.rs の行メニュー変更が yt-dlp に反映されない | 採択 | 2件目と同じ format_sort の修正で解消                                                         |

                                                                                  .position(|c| c == codec)
                                                                                  .unwrap_or(usize::MAX);
+                                                                             let enabled = index != usize::MAX;

─── src/presentation/settings/page.rs:875-883 ───
[bug · high] 呼び出し元から渡る `index` はデコード済み `priority`（常に長さ 7）内の位置ですが、ここでは生の
`video_codec_custom_priority` に対して `list.swap(index, target)` を行っています。チェックを外して生リストが 7
未満になると、デコードで末尾に復元されたコーデックの position は 6 になる一方で生リスト長は 6 のため、その行の「上へ」を押すと `list.swap(6, 5)` で範囲外 panic
します。全チェックを外して `list` が空になると `list.len() - 1` がアンダーフロー（デバッグでは panic、リリースでは巨大値）となり同様に panic
します。`move_audio_codec` も同じ実装で同じ問題があります。`index` ではなくコーデックを受け取り、内部で `list.iter().position(|i| *i ==
codec.index())` により生リスト上の位置を求めたうえで、`list.len().checked_sub(1)` で空リストを早期 return するよう修正してください。

─── src/infrastructure/yt_dlp.rs:994-999 ───
[bug · high] 選択された単一コーデック (`video_codec` / `audio_codec`) が未使用のまま無視され、優先順位配列のみから `--format-sort`
を組み立てています。

`Queue` 側の `set_item_video_codec` / `set_all_video_codec_for_site`（および audio
版）はスカラー値だけを更新し、`video_codec_priority` 配列はアイテム作成時の値を保持するため、キュー表のプルダウンで映像/音声コーデックを変更しても実際の yt-dlp
呼び出しには一切反映されません（UI 表示と出力が乖離します）。

選択コーデックを優先順位へ組み込む（例: 先頭に `vcodec:<選択>` を追加して重複を除く）か、各 setter で `priority[0]` を更新して整合させる必要があります。

─── src/application/download/queue.rs:1096-1100 ───
[bug · high] `replace_completed_single_url`（再ダウンロード経路）はコーデック系の値をグローバル設定から取得していますが、呼び出し元の
`quick_download.rs` では再ダウンロード時にも `video_priority` / `audio_priority` / `audio_container` を UI
から計算しており、それらは `add_single_url_with`
にしか渡されずここでは破棄されます。そのため再ダウンロードではユーザーが選択したコーデック・音声コンテナが無視され、設定画面の値で出力されます。`add_single_url_with`
と同様に引数で受け取る（または置換前のアイテムの値を使う）ようにしてください。

─── src/presentation/app_view.rs:2616-2618 ───
[bug · high] `settings_data` は設定画面での変更を反映しない古いスナップショットです。ここで `apply_download_settings`
に全体を渡すと、設定画面で変更済みの画質・保存先・音声コンテナ等まで古い値に巻き戻します。またカスタム優先順位を保存するだけでプリセット番号を Custom に更新していないため、次回表示時に選択が
Custom になりません。`queue` の `set_video_codec_preset(Custom.index(), ...)` /
`set_audio_codec_preset(...)` などコーデック関連だけを更新し、`settings_data` も同時に整合させてください。

+         let settings = data.settings.clone();
+         let custom = priority.to_vec();
+         let codecs = resolve_video_priority(VideoCodecPreset::Custom.index(), &custom);
          self.queue.update(cx, |model, cx| {
+             apply_download_settings(model, &settings);
+             model.set_video_codec_preset(VideoCodecPreset::Custom.index(), codecs, &custom);
+             cx.emit(QueueEvent::Changed);
+             cx.notify();
+         });

─── src/presentation/download/queue_table.rs:991-991 ───
[bug · high] 行メニューで映像コーデックを変更しても `item.video_codec` が変わるだけで、実際の yt-dlp は `format_sort` に
`video_codec_priority` しか渡していません（`_video_codec`
は未使用）。このため選択したコーデックがダウンロード結果に反映されません。音声コーデックの行メニューと、一括変更の `set_all_video_codec_for_site` /
`set_all_audio_codec_for_site` も同様です。コーデック選択時に優先順位配列も更新するか、yt-dlp 側で選択コーデックを優先するよう渡してください。
