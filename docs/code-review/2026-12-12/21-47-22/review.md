# コードレビュー結果

- 対象: 再試行ボタン削除・失敗項目の開始・実行中行の流光枠修正・一括操作プルダウン追加（feature/queue-bulk-actions）
- 実行: scripts/ocr-review --from main --to feature/queue-bulk-actions --effort high（Open Code Review、session: ee79f6ba-2f91-41eb-8c50-92a8bd3df4f2）

## 指摘と採否

| #    | 重要度                   | 内容                                                                                                                                                        | 採否                                                                                                                                                |
| :--- | :----------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | maintainability / low    | 「未完了」ステータス集合が has_incomplete と incomplete_urls に重複。共通述語へ集約を検討                                                                   | 採用。ItemStatus::is_incomplete を追加し両メソッドで利用                                                                                            |
| 2    | maintainability / low    | 「開始可能」集合が Queue::has_startable / has_startable_for_site / queue_table 側に重複。共通述語へ集約を検討                                               | 採用。ItemStatus::is_startable を追加し各所で利用                                                                                                   |
| 3    | maintainability / low    | 「完了・スキップ」集合が has_completed_or_skipped と clear_completed_and_skipped に重複。共通述語へ集約を検討                                               | 採用。ItemStatus::is_completed_or_skipped を追加し各所で利用                                                                                        |
| 4    | maintainability / medium | has_startable_for_site は Failed を含むが select_item は Paused/Queued のみで、呼び出し側が事前にリセットしていないと Start が無言の no-op になる暗黙の前提 | 採用。select_item で Failed を最終候補として選び、DownloadManager::start_task の取り出し直前に retry で待機中へ戻すことで担保。前提もコメントに明記 |
| 5    | maintainability / medium | clear_completed_and_skipped が件数だけを返し、呼び出し側がキャッシュ掃除のために同じ条件で id を収集し直している二重管理                                    | 採用。削除したIDの Vec<u64> を返すAPIに変更し、呼び出し側は返却IDでキャッシュを解放                                                                 |
