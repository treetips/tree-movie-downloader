# Git運用ルール

Git の操作に関するルールをまとめる。GitHub 上の PR・ラベル・リリースの運用は
[GitHub運用ルール](./github.md) を参照する。

## 禁止事項

- こちらからの指示が無い場合はgitの操作を行わないこと。
- mainブランチへの直接pushは禁止。必ずfeatureブランチからPRを作成。

## コミットメッセージ

- コミットメッセージは [Conventional Commits](https://www.conventionalcommits.org/ja/v1.0.0/) に準拠し、日本語で記述する。

### 基本形式

```text
<type>[optional scope]: <description>

[optional body]

[optional footer(s)]
```

### type

| type       | 用途                                               |
| :--------- | :------------------------------------------------- |
| `feat`     | 新機能の追加                                       |
| `fix`      | バグ修正                                           |
| `refactor` | 振る舞いを変えないコードの整理・改善               |
| `perf`     | パフォーマンス改善                                 |
| `docs`     | ドキュメントのみの変更                             |
| `style`    | コードの動作に影響しない整形（空白・セミコロン等） |
| `test`     | テストの追加・修正                                 |
| `chore`    | その他（依存更新・設定変更・雑務）                 |
| `build`    | ビルドシステム・外部依存の変更                     |
| `ci`       | CI設定・スクリプトの変更                           |

### 例

```text
feat: 変換結果のサマリーを画面下部に固定表示
fix: 配布版でツール実行に失敗する問題を修正
refactor: パス解決をOS標準APIへ統一
docs: リリースフローにConventional Commitsの規約を追記
ci: Releaseワークフローにupdater用メタデータの生成を追加
chore(deps): 依存を更新
```

### 規約

- **description は日本語**で記述する。
- description は簡潔な命令形にする（例: `追加しました` ではなく `追加` / `修正しました` ではなく `修正`）。
- scope は必要な場合のみ付与する（例: `feat(queue): ...`）。

## ブランチ命名規則

| ブランチ    | 用途                       |
| :---------- | :------------------------- |
| `feature/*` | 機能追加                   |
| `fix/*`     | バグ修正・リリース前の修正 |
| `release/*` | リリース準備（必要時のみ） |

例

```text
feature/result-summary-fixed
fix/tools-app-support
release/v0.1.0
```

## 既存コミットの扱い

Conventional Commits 導入以前のコミット（`first commit` など）は遡って書き換えない。既存PR・既存リリースを壊さないため、**新規コミットから本ルールを適用**する。

## 同時進行

- `git-worktree` を使い、サブエージェントで同時作業が可能な場合は実施する。ただし煩雑でミスが増えそうな場合は無理をしないこと。

## 開発環境の導入とコミット時のチェック

- `./setup.sh` で開発ツール（`Brewfile`経由のrumdl・prek・Betterleaks等）、git hook、VSCode拡張を導入します。
- VSCode拡張の正は `.vscode/extensions.json` に置きます。`setup.sh` はその `recommendations` を全件導入します。`code` コマンドが無い環境では拡張の導入だけをスキップし、他のセットアップは続けます。
- commit時には `prek` のhookが2つ動きます。Markdownの整形（rumdl fmt。整形で差分が出たらcommitを中断し、変更を確認して再ステージさせます）と、ステージ済み差分だけを対象にしたBetterleaksの機密情報チェックです。全体を調べたいときは `tools/betterleaks.sh git .` を手動で実行します。
- BetterleaksはHomebrewで提供されるv1を使います。
- hookは `tools/` 配下のラッパースクリプト経由でツールを起動します。GUIからcommitしても動きます。hookの手動実行は `prek run --all-files` です。
