# セキュリティ診断

`.github/workflows/security.yml` の4ジョブで診断する。ビルド（macOS/Xcode）には依存せず、ソースのみを対象に ubuntu ランナー上で実行する。

## 実施場所とタイミング

- 実施場所は GitHub Actions の `.github/workflows/security.yml`。
- 契機は `main` への push、`main` 向け pull_request、週次（月曜 03:23 UTC）、手動実行。
- 対象ファイルの変更に限らず実行する。依存関係やシークレットは、どのファイルの変更でも入り得るため。

## 診断ツール

### gitleaks

- 目的はシークレットの検出。
- `gitleaks/gitleaks-action@v3` で、全コミット履歴と取り込み済みコミットを対象に走査する。
- リークを検出したときに失敗する。

### osv-scanner

- 目的は依存関係の脆弱性の確認。
- 公式の再利用ワークフロー（`google/osv-scanner-action` v2.8.0）で、`Cargo.lock` 等のロックファイルを再帰的に走査する。
- 脆弱性を検出したときに失敗する。
- 保守終了（unmaintained）の勧告のうち修正版のない推移的依存5件は、`osv-scanner.toml` で理由付き・期限付き除外する。直接依存だった chrono は勧告を受けて `jiff` へ移行した。

### trivy

- 目的は脆弱性、シークレット、設定ミスの確認。
- `aquasecurity/trivy-action@v0.36.0` のファイルシステムスキャンで、リポジトリ全体を対象にする。
- CRITICAL または HIGH を検出したときに失敗する。修正版のない脆弱性は対象から外す。

### semgrep

- 目的は Rust コードの問題パターンの確認。
- 公式 Docker イメージで `p/rust` を対象に `--error` 付きで実行する。
- 除外した3パターン以外を検出したときに失敗する。
- 除外したのは、既存コードで意図的に使うパターンである。一時ディレクトリの作成、実行ファイル自身のパス取得、unsafe ブロックの使用（AppKit FFI）。

## 導入していないツールと理由

- Rust Doctor は CI の ubuntu ではビルドに必要な Linux 側ライブラリが未検証なため組み込まない。既存 CI の clippy（警告をエラーとして扱う設定）が代替する。ローカルでは `npx -y rust-doctor@0.10.0 .` で実行できる。
- cargo audit は osv-scanner と trivy と重複するため導入しない。
- cargo deny は、ライセンス等の方針設計が必要なため導入しない。
- ZAP は、HTTP サーバーがなく、外部への通信はクライアント側のみのため導入しない。

## シークレット検出の設定

- `.gitleaks.toml` はデフォルトルールセットの拡張のみで、カスタムルールは追加しない。
- ローカルの prek（Betterleaks）はステージ済み差分のみを対象にする。CI 側の gitleaks が履歴全体を担当し、併用する。

## 導入時の検証

- actionlint と YAML 構文は問題なし。gitleaks ではリークなし。semgrep は除外後の全体スキャンで問題なし。
- Rust Doctor はローカル実施で 82/100、エラー0件。
- 初回 CI で osv-scanner が保守終了勧告6件（重大度不明、修正版なし）を検出した。直接依存の chrono は `jiff` へ移行して解消し、GPUI 系経由の推移的依存5件（paste、ttf-parser、zvariant、zbus_names、zvariant_derive）は `osv-scanner.toml` で理由付き・期限付き（2027-06-30）除外した。ローカルの osv-scanner v2.8.0 でも除外後に問題なし。
- trivy は初回 CI で通過した（CRITICAL / HIGH なし）。
