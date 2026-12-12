# コードレビュー結果

- 対象: 設定ダイアログ化・タイムアウト再開・キャンセル挙動・背景画像フォルダ（feature/settings-dialog-and-resume-fixes）
- 実行: scripts/ocr-review --from main --to feature/settings-dialog-and-resume-fixes --effort high（Open Code Review、session: 55549284-34c8-4210-bf0a-107193fe5743）。11件の指摘が出力された時点で実行がタイムアウトし、Round 3 の再集計は未完了だったが、指摘一覧は揃っている。

## 指摘と採否

| #    | 重要度                   | 内容                                                                                      | 採否                                                                                                           |
| :--- | :----------------------- | :---------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- |
| 1    | bug / low                | open_settings_dialog に既存ダイアログのガードが無い                                       | 採用。has_active_dialog のガードを追加                                                                         |
| 2    | documentation / low      | default_wallpaper_folder 挿入で config_dir の doc がずれた。HOME 未設定時は相対パスになる | doc 分離のみ採用。OS別の写真フォルダ解決は不採用（macOS前提のアプリで HOME 未設定は異常系のため）              |
| 3    | bug / low                | 既定パスを初期値に埋めると「空欄＝既定」と矛盾し、反映時に Some(path) として保存される    | 不採用。写真フォルダを初期値として表示するのは仕様として指示されたため。保存されてもスキャン結果は同じ         |
| 4    | bug / low                | cancel_enabled が新しい cancel_item の対象状態とずれている                                | 採用。Downloading / Queued に変更し、Paused は削除ボタン側で扱う（#8と一体）                                   |
| 5    | bug / low                | 存在しないフォルダでも成功通知（0件）が出る                                               | 採用。実在しないフォルダは警告通知を出し、保存・再読み込みしない                                               |
| 6    | security / medium        | テストの std::env::set_var("HOME") が並列実行と競合する                                   | 採用。HOME の書き換えを廃止し、設定ストアを一時パスに差し替える注入へ変更                                      |
| 7    | maintainability / medium | タイムアウト判定が日本語文字列の部分一致に依存し、文言変更で静かに壊れる                  | 部分採用。共有定数 IDLE_TIMEOUT_MESSAGE を domain に置き生成側・判定側・テストで共有。型付き伝播までは行わない |
| 8    | bug / medium             | 新しい cancel_item は Paused で無反応になり、Paused の個別削除導線が失われた              | 採用。Paused を削除ボタンで削除可能にし、cancel_enabled から Paused を外した                                   |
| 9    | bug / medium             | timed_out が消費されず、毎回の開始で強制上書きが再適用される                              | 採用。take_at（開始時）で timed_out をクリアし、強制再開は初回のみにした                                       |
| 10   | bug / medium             | 再読み込み時に選択が有効でも画像がクリアされ、プレビューが復旧しない                      | 採用。ソースが変わったときだけ画像をクリアするよう変更                                                         |
| 11   | bug / high               | test_support() が通常ビルドで失敗する可能性がある                                         | 不採用。TestSupportExt は gpui-base で常時利用可能（feature 無効時は無操作）であり、通常ビルドの通過を実証済み |
