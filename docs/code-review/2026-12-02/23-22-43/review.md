# コードレビュー結果

- 対象: `feature/i18n-language-switch` (main との差分)
- 実行: `scripts/ocr-review --from main --to feature/i18n-language-switch --audience agent`
- レビュー対象: Rust 17 ファイル（Markdown は ocr の unsupported_ext で除外）
- 検出: 12 件 / すべて採用

| #   | 箇所                                                     | 指摘                                                                     | 採否 | 対応                                                                                |
| --- | -------------------------------------------------------- | ------------------------------------------------------------------------ | ---- | ----------------------------------------------------------------------------------- |
| 1   | `src/application/i18n.rs` `format_t`                     | プレースホルダー数と引数数の不一致が検知できない                         | 採用 | `debug_assert_eq!` で件数一致を検証し、全 `tf!` 呼び出しを静的に確認した            |
| 2   | `src/application/i18n.rs` テスト                         | 期待値を実装と同じ `replace` で組み立てており独立検証になっていない      | 採用 | 期待値をリテラル `"3件のキュー"` に変更                                             |
| 3   | `src/application/download/quick.rs` `QuickAction::Pause` | 操作ボタンが英語で過去分詞 `Paused` になっていた                         | 採用 | アクション専用キー `"一時停止する"` を追加し英語訳を `Pause` に変更（テストも更新） |
| 4   | `src/application/download/quick.rs` `status_label`       | 「取得中」と「ダウンロード中」が英語で同一表示になっていた               | 採用 | `"取得中"` の英語訳を `Fetching` に変更                                             |
| 5   | `src/presentation/app_view.rs`                           | 翻訳済み `phase.label()` をさらに `t()` に渡す二重翻訳                   | 採用 | `t()` を外して直接渡す                                                              |
| 6   | `src/presentation/app_view.rs`                           | 言語変更のたびに設定ページの購読が蓄積する                               | 採用 | 設定ページを作り直さず選択肢だけ差し替える方式へ変更し、購読の追加を解消            |
| 7   | `src/presentation/quick_download.rs`                     | `action.label()` の二重翻訳                                              | 採用 | `.label(action.label())` に変更                                                     |
| 8   | `src/main.rs` メニューバー                               | 言語変更後もメニューが旧言語のままになる                                 | 採用 | メニュー構築を `app_menus()` に切り出し、言語変更時にも `cx.set_menus` を実行       |
| 9   | `src/application/download/queue.rs`                      | サイト単位の開始ログに英語訳が未登録                                     | 採用 | `"{} の取得を開始しました（画面確認用の状態）"` の訳を追加                          |
| 10  | `src/presentation/download/queue_table.rs`               | ログパネルの要素 ID に翻訳後文字列を使っており、言語変更で状態が失われる | 採用 | ID は未翻訳の `site.label()` に変更                                                 |
| 11  | `src/application/i18n.rs` 対応表                         | 9 と同じ未登録キーの指摘                                                 | 採用 | 9 と同じ対応で解消                                                                  |
| 12  | `src/presentation/app_view.rs`                           | 設定ページの再生成で古い `settings_data` から作り直され、設定が巻き戻る  | 採用 | `SettingsPage::relabel_language` を追加し、ページを破棄せず選択肢のみ更新する       |

## 再検証

- `cargo fmt`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test --locked`
- `cargo build --locked`

すべて成功。
