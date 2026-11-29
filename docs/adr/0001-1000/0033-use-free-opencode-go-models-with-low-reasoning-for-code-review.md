# コードレビューで無料の OpenCode Go モデルを低推論設定で順次利用する

- ステータス: Accepted
- 日付: 2026-11-29
- 影響範囲: コードレビュー・開発ワークフロー

## 背景

コードレビューは [Open Code Review](https://open-codereview.ai/) の `ocr` で行っており、現在は `deepseek-v4.1-flash` または `deepseek-v4-pro` を指定している。OpenCode / OpenCode Go には無料モデルが多数存在するが、利用期限切れやレート制限により、いつでも同じモデルが使えるとは限らない。そのため、その時点で利用可能なモデルを順に探して使う運用が必要になった。

## 決定

- `ocr` のモデルは OpenCode Go のカタログに含まれるものだけを対象とする。
- レビュー実行前に、`ocr llm test` で疎通確認できたモデルから順に利用する。確認できなかったモデルはスキップし、次の候補に進む。
- 候補の優先順位は、現在の既定モデルを先頭に置き、その後に無料モデルを並べる。
- 推論量は `custom_providers.opencode-go.extra_body` の `reasoning_effort` を `low` に設定して抑える。完全なオフ (`none`) は `ocr` から確実に制御できないため使用しない。
- モデル切り替えは一時的なものとし、レビュー完了後は設定を元の値へ戻す。
- この手順はシェルスクリプトのラッパーとして準備し、`ocr review` の代わりに利用する。

## 理由

`ocr` にはモデル自動フォールバック機能がなく、`ocr llm test` にもモデル指定オプションが無い。一方、`ocr config set model` での切り替えと `ocr llm test` による疎通確認は実際に動作することを確認済みである。また、`extra_body` 経由で `reasoning_effort: low` を渡してもエラーにならず、レビュー実行に支障がないことを確認した。これらを組み合わせることで、期限切れやレート制限に影響されずレビューを継続できる。

## 確認済みの利用可能モデル

`opencode-go` プロバイダーで疎通確認できたモデル:

- `deepseek-v4.1-flash`
- `beam-free`
- `hy4-flash-free`
- `glm-5.3-flash`
- `mimo-v2.6-flash`
- `qwen3.8-flash`

OpenCode Go のカタログに含まれず利用できなかったモデル:

- `deepseek-v4.1-flash-free`
- `mimo-v2.6-flash-free`
- `nemotron-3.5-lightning-free`
- `flint-40b-free`
