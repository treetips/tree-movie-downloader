//! 表示言語とUI文字列の切り替え。
//!
//! 言語はDomainの値オブジェクトを共有し、翻訳表はPresentationが利用する。
//! 既定は日本語で、英語が選択された場合のみ対応表で置き換える。

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::domain::settings::Language;

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

/// 現在の表示言語を返す。
pub fn current_language() -> Language {
    match LANGUAGE.load(Ordering::Relaxed) {
        1 => Language::English,
        _ => Language::Japanese,
    }
}

/// 表示言語を切り替える。設定画面の選択と起動時の復元から呼び出す。
pub fn set_language(language: Language) {
    let value = match language {
        Language::Japanese => 0,
        Language::English => 1,
    };
    LANGUAGE.store(value, Ordering::Relaxed);
}

/// 現在の表示言語で文字列を返す。
pub fn t(japanese: &str) -> &str {
    text(current_language(), japanese)
}

/// 指定した言語で文字列を返す。
pub fn text(language: Language, japanese: &str) -> &str {
    match language {
        Language::Japanese => japanese,
        Language::English => english(japanese),
    }
}

/// プレースホルダー `{}` を引数で順に置き換えながら翻訳する。
pub fn format_t(japanese: &str, args: &[&dyn std::fmt::Display]) -> String {
    let template = t(japanese);
    debug_assert_eq!(
        template.matches("{}").count(),
        args.len(),
        "翻訳文と引数の数が一致しません: {japanese}"
    );
    let mut output = String::with_capacity(template.len() + 64);
    let mut rest = template;
    let mut index = 0;
    while let Some(position) = rest.find("{}") {
        output.push_str(&rest[..position]);
        if let Some(argument) = args.get(index) {
            let _ = write!(output, "{argument}");
        }
        rest = &rest[position + 2..];
        index += 1;
    }
    output.push_str(rest);
    output
}

fn english(japanese: &str) -> &str {
    match japanese {
        "設定" => "Settings",
        "アプリ全体とダウンロードの共通設定です。" => {
            "Common settings for the app and downloads."
        }
        "変換終了時のアクション" => "Actions when conversion finishes",
        "OSの通知を表示する" => "Show OS notifications",
        "OS内蔵の通知を表示します。通知の表示はOS側の権限設定が別途必要になります。" => {
            "Displays built-in OS notifications. Permission must also be granted in your OS settings."
        }
        "サウンドを再生する" => "Play a sound",
        "成功時のサウンド" => "Success sound",
        "ランダム" => "Random",
        "成功時のサウンドを再生" => "Play the success sound",
        ".config/tree-movie-downloader/sounds/success 配下に音声ファイルを配置すると、自分が用意したファイルを選択することができます。\nサンプル音声は「効果音ラボ https://soundeffect-lab.info/」を利用しています。" => {
            "Place audio files under .config/tree-movie-downloader/sounds/success to use your own.\nSample sounds are from Sound Effect Lab https://soundeffect-lab.info/."
        }
        "失敗時のサウンド" => "Error sound",
        "失敗時のサウンドを再生" => "Play the error sound",
        ".config/tree-movie-downloader/sounds/error 配下に音声ファイルを配置すると、自分が用意したファイルを選択することができます。\nサンプル音声は「効果音ラボ https://soundeffect-lab.info/」を利用しています。" => {
            "Place audio files under .config/tree-movie-downloader/sounds/error to use your own.\nSample sounds are from Sound Effect Lab https://soundeffect-lab.info/."
        }
        "成功時のサウンドフォルダ" => "Success sound folder",
        "失敗時のサウンドフォルダ" => "Error sound folder",
        "成功時のサウンドフォルダを選択" => "Choose success sound folder",
        "失敗時のサウンドフォルダを選択" => "Choose error sound folder",
        "空欄時はOSのミュージックフォルダ" => "OS Music folder when empty",
        "成功時のサウンドを置くフォルダを選べます。空欄時はOSのミュージックフォルダ配下のsuccessフォルダを使います。フォルダにファイルを追加・削除したときは「反映」を押すと一覧が更新されます。対応形式は MP3・WAV・FLAC・M4A・AAC・OGG・AIFF・CAF です。サウンドファイルが無い場合はサンプルサウンドが使われます。" => {
            "Choose the folder that contains the success sounds. When empty, the success subfolder of the OS Music folder is used. After adding or removing files in the folder, press Refresh to update the list. Supported formats are MP3, WAV, FLAC, M4A, AAC, OGG, AIFF, and CAF. When no sound file is found, a sample sound is used."
        }
        "失敗時のサウンドを置くフォルダを選べます。空欄時はOSのミュージックフォルダ配下のerrorフォルダを使います。フォルダにファイルを追加・削除したときは「反映」を押すと一覧が更新されます。対応形式は MP3・WAV・FLAC・M4A・AAC・OGG・AIFF・CAF です。サウンドファイルが無い場合はサンプルサウンドが使われます。" => {
            "Choose the folder that contains the error sounds. When empty, the error subfolder of the OS Music folder is used. After adding or removing files in the folder, press Refresh to update the list. Supported formats are MP3, WAV, FLAC, M4A, AAC, OGG, AIFF, and CAF. When no sound file is found, a sample sound is used."
        }
        "成功時のサウンドフォルダが見つかりません: {}" => {
            "Success sound folder not found: {}"
        }
        "失敗時のサウンドフォルダが見つかりません: {}" => {
            "Error sound folder not found: {}"
        }
        "成功時のサウンド一覧を更新しました（{}件）" => {
            "Updated the success sound list ({} items)"
        }
        "失敗時のサウンド一覧を更新しました（{}件）" => {
            "Updated the error sound list ({} items)"
        }
        "フォルダを再読み込みして成功時のサウンド一覧を更新" => {
            "Reload the folder and update the success sound list"
        }
        "フォルダを再読み込みして失敗時のサウンド一覧を更新" => {
            "Reload the folder and update the error sound list"
        }
        "「成功時のサウンドフォルダ」で選んだフォルダ内のサウンドが表示されます。サウンドファイルが無い場合はサンプルサウンドが使われます。" => {
            "Sounds in the folder chosen under Success sound folder are shown. When no sound file is found, a sample sound is used."
        }
        "「失敗時のサウンドフォルダ」で選んだフォルダ内のサウンドが表示されます。サウンドファイルが無い場合はサンプルサウンドが使われます。" => {
            "Sounds in the folder chosen under Error sound folder are shown. When no sound file is found, a sample sound is used."
        }
        "基本設定" => "General",
        "外観モード" => "Appearance",
        "言語" => "Language",
        "表示言語は即時に反映されます。" => {
            "Changes take effect immediately throughout the app."
        }
        "表示言語を切り替えます。画面の表示は直ちに切り替わります。" => {
            "Switches the display language. The whole interface updates as soon as you choose a language."
        }
        "文字の大きさ" => "Text size",
        "背景画像" => "Wallpaper",
        "「背景画像フォルダ」で選んだフォルダ内の画像が表示されます。対応形式は JPG・JPEG・PNG・WebP・JXL です。" => {
            "Images in the folder chosen under Wallpaper folder are shown. Supported formats are JPG, JPEG, PNG, WebP, and JXL."
        }
        "背景画像フォルダ" => "Wallpaper folder",
        "選択" => "Choose",
        "反映" => "Refresh",
        "背景画像フォルダを選択" => "Choose wallpaper folder",
        "空欄時はOSの写真フォルダ" => "OS Photos folder when empty",
        "フォルダを再読み込みして背景画像一覧を更新" => {
            "Reload the folder and update the wallpaper list"
        }
        "背景画像を置くフォルダを選べます。空欄時はOSの写真フォルダを使います。フォルダにファイルを追加・削除したときは「反映」を押すと一覧が更新されます。対応形式は JPG・JPEG・PNG・WebP・JXL です。" => {
            "Choose the folder that contains wallpaper images. When empty, the OS Photos folder is used. After adding or removing files in the folder, press Refresh to update the list. Supported formats are JPG, JPEG, PNG, WebP, and JXL."
        }
        "背景画像フォルダが見つかりません: {}" => "Wallpaper folder not found: {}",
        "背景画像の一覧を更新しました（{}件）" => {
            "Updated the wallpaper list ({} items)"
        }
        "背景無し" => "None",
        "背景画像のシャッフル" => "Wallpaper shuffle",
        "背景画像の不透明度" => "Wallpaper opacity",
        "背景画像の不透明度を調節できます。100%で背景画像がそのまま表示されます。" => {
            "Adjusts wallpaper opacity. At 100% the wallpaper is shown as-is."
        }
        "プレビュー" => "Preview",
        "背景色" => "Background color",
        "背景色の16進数" => "Background color hex value",
        "背景色を初期値に戻す" => "Reset background color",
        "色の形式が正しくありません（例: #FFFFFF）" => {
            "Invalid color format (for example: #FFFFFF)"
        }
        "背景画像は縦横比を維持するため、余白ができることがあります。その余白部分の色が背景色になります。" => {
            "Wallpapers keep their aspect ratio, which can leave empty margins. The background color fills those margins."
        }
        "画像を読み込めませんでした" => "Could not load the image",
        "ダウンロード" => "Download",
        "画質と音質は、一括ダウンロード画面の各行のメニュー、URL追加ダイアログ、かんたんダウンロードの詳細設定で変更できます。" => {
            "Quality can be changed from each row in the batch download screen, the Add URLs dialog, and the advanced settings of quick download."
        }
        "ファイル名ルール" => "Filename rule",
        "リセット" => "Reset",
        "プレビューはサンプル値です。実際のダウンロード時にはyt-dlpの出力テンプレートへ変換します。" => {
            "The preview uses sample values. It is converted to a yt-dlp output template when downloading."
        }
        "変数一覧" => "Variables",
        "変数名" => "Variable",
        "意味" => "Meaning",
        "アップロード日" => "Upload date",
        "動画タイトル" => "Video title",
        "再生時間" => "Duration",
        "動画の幅" => "Video width",
        "動画の高さ" => "Video height",
        "映像コーデック" => "Video codec",
        "フレームレート" => "Frame rate",
        "音声コーデック" => "Audio codec",
        "音声ビットレート" => "Audio bitrate",
        "動画ID" => "Video ID",
        "ファイル拡張子" => "File extension",
        "ダウンロード初期値" => "Download defaults",
        "URLを追加する際の初期値を上記に設定します。" => {
            "The settings above are used as defaults when adding URLs."
        }
        "保存先" => "Destination",
        "保存先フォルダ" => "Destination folders",
        "パス順に並べ替え" => "Sort by path",
        "1行に1件、保存先フォルダのフルパスを入力してください。OS標準のダウンロードフォルダは常に先頭に表示され、この欄には表示されません。" => {
            "Enter one full path per line. The OS default Downloads folder is always shown first and is not listed here."
        }
        "自動リトライ" => "Automatic retries",
        "待機時間を空けて、最大{}回まで再試行します。" => {
            "Retries up to {} times with a delay between attempts."
        }
        "ブラウザのCookie" => "Browser cookies",
        "YouTubeで「ログインして確認」と表示されたときに使います。ログイン済みのブラウザを選んでください。" => {
            "Used when YouTube asks you to sign in to confirm. Choose a browser where you are already signed in."
        }
        "ブラウザに保存されたCookieをyt-dlpへ渡します。macOSの権限により読み取れない場合は、環境変数 YT_DLP_COOKIES_FROM_BROWSER も利用できます。Safariはフルディスクアクセスが必要です。" => {
            "Passes browser cookies to yt-dlp. If macOS permissions prevent access, you can use the YT_DLP_COOKIES_FROM_BROWSER environment variable. Safari requires Full Disk Access."
        }
        "ブラウザのCookieを設定" => "Set browser cookies",
        "サンプル動画" => "Sample video",
        "（ファイル名が空です）" => "(No filename)",
        "説明を表示" => "Show details",
        "再生できるサウンドがありません" => "No sound available to play",
        "サウンドを再生できませんでした: {}" => "Could not play the sound: {}",
        "自動" => "Auto",
        "ライト" => "Light",
        "ダーク" => "Dark",
        "日本語 (ja-JP)" => "Japanese (ja-JP)",
        "英語 (en-US)" => "English (en-US)",
        "使用しない" => "Do not use",
        "小さい" => "Small",
        "標準" => "Medium",
        "大きい" => "Large",
        "1分ごと" => "Every minute",
        "5分ごと" => "Every 5 minutes",
        "15分ごと" => "Every 15 minutes",
        "30分ごと" => "Every 30 minutes",
        "1時間ごと" => "Every hour",
        "4時間ごと" => "Every 4 hours",
        "12時間ごと" => "Every 12 hours",
        "1日ごと" => "Every day",
        "最高画質（自動）" => "Best quality (automatic)",
        "映像なし" => "No video",
        "最高音質" => "Best audio",
        "音声なし" => "No audio",
        "1回" => "1 time",
        "3回" => "3 times",
        "5回" => "5 times",
        "汎用性が高く、多くの機器・アプリで再生しやすい形式です。" => {
            "Widely compatible and playable on most devices and apps."
        }
        "複数の映像・音声・字幕トラックを1つのファイルにまとめられるため、柔軟な収録・編集に向いています。" => {
            "Can bundle multiple video, audio, and subtitle tracks in one file, which is useful for flexible recording and editing."
        }
        "軽量で、ブラウザでの再生やWeb配信に適しています。" => {
            "Lightweight and well suited to browser playback and web delivery."
        }
        "AAC音声を収める一般的な音声コンテナです。" => {
            "A common audio container for AAC audio."
        }
        "多くのプレイヤーで再生できる非可逆音声形式です。" => {
            "A lossy audio format supported by most players."
        }
        "高効率な非可逆音声コーデックで、容量と音質のバランスに優れます。" => {
            "An efficient lossy codec with a good balance of size and quality."
        }
        "可逆圧縮で、音質を劣化させずに保存できます。" => {
            "Lossless compression that preserves audio quality."
        }
        "その他" => "Other",
        "待機中" => "Pending",
        "取得中" => "Fetching",
        "一時停止する" => "Pause",
        "完了" => "Completed",
        "失敗" => "Failed",
        "スキップ" => "Skipped",
        "バランス" => "Balanced",
        "互換性優先" => "Compatibility first",
        "圧縮率優先" => "Compression first",
        "カスタム" => "Custom",
        "容量と互換性のバランスを取ります" => {
            "Balances file size and compatibility"
        }
        "古い端末や編集ソフト向けです" => "For older devices and editing software",
        "容量を小さくしたい場合に選びます" => "Choose this to keep files small",
        "優先順位を自由に並べ替えます" => "Reorder the priorities freely",
        "高音質優先" => "Quality first",
        "通常利用に向きます" => "Good for everyday use",
        "再生環境を選ばない構成です" => "Works across a wide range of players",
        "可逆・高音質で保存します" => "Preserves audio losslessly at high quality",
        "一括ダウンロード" => "Batch download",
        "かんたんダウンロード" => "Quick download",
        "{}件のキュー" => "{} items in the queue",
        "{}/{} 完了" => "{}/{} completed",
        "インストール" => "Install",
        "アップデートを確認" => "Check for updates",
        "再起動" => "Restart",
        "ダウンロード中は再起動できません" => "Cannot restart while downloading",
        "再実行" => "Retry",
        "アプリケーション" => "Application",
        "バージョン" => "Version",
        "アップデート" => "Updates",
        "アプリ更新" => "App update",
        "アプリの更新を確認しています…" => "Checking for app updates…",
        "アプリは最新です。" => "The app is up to date.",
        "アプリの更新を確認できませんでした。{}" => {
            "Could not check for app updates. {}"
        }
        "アプリをインストール中: {}" => "Installing app: {}",
        "アプリのインストールに失敗しました。{}" => "App installation failed. {}",
        "ライブラリ更新" => "Library updates",
        "ライブラリの更新を確認しています…" => "Checking for library updates…",
        "ライブラリは最新です。" => "Libraries are up to date.",
        "ライブラリの更新を確認できませんでした。{}" => {
            "Could not check for library updates. {}"
        }
        "{} をアップデートできます。" => "An update is available for {}.",
        "ライブラリをインストール中: {}" => "Installing libraries: {}",
        "ライブラリのインストールに失敗しました。{}" => {
            "Library installation failed. {}"
        }
        "アップデートを確認中" => "Checking for updates",
        "アップデートのインストール進捗" => "Update installation progress",
        "インストールに失敗" => "Installation failed",
        "アップデートが完了しました" => "Update complete",
        "アップデートは有りません" => "No updates available",
        "閉じる" => "Close",
        "配布情報を確認しています…" => "Checking distribution information…",
        "{} をダウンロードしています" => "Downloading {}",
        "ツールのダウンロード進捗" => "Tool download progress",
        "{} を配置しています…" => "Installing {}…",
        "ツールの配置進捗" => "Tool installation progress",
        "準備に失敗しました" => "Setup failed",
        "ネットワーク接続を確認して、再試行してください。" => {
            "Check your network connection and try again."
        }
        "再試行" => "Try again",
        "動画ツールを準備しています" => "Preparing video tools",
        "yt-dlp・ffmpeg・Deno のうち、未準備・更新対象のツールを GitHub Releases から取得します。日常の更新確認とは分けて扱い、更新の自動インストールはしません。" => {
            "Downloads missing or outdated yt-dlp, ffmpeg, and Deno from GitHub Releases. This is separate from routine update checks and never installs updates automatically."
        }
        "準備が完了すると自動的にメイン画面へ進みます。" => {
            "You will be taken to the main screen automatically when setup finishes."
        }
        "開始する" => "Start",
        "完了・スキップ以外のキューを開始します。" => {
            "Starts all items in the queue except completed and skipped ones."
        }
        "中断する" => "Suspend",
        "全てのダウンロード処理を一時中断します。\n中断したキューは再開することができます。" => {
            "Suspends all downloads.\nSuspended items can be resumed later."
        }
        "キャンセルする" => "Cancel",
        "中断したキューを対象に、\nダウンロード時に作成された一時ファイルを極力削除してキューから削除します。" => {
            "Removes suspended items from the queue and deletes the temporary files created by the download where possible."
        }
        "一括操作" => "Bulk actions",
        "キューをまとめて操作します。" => "Perform actions on the queue in bulk.",
        "キューを全削除する" => "Delete the entire queue",
        "完了・スキップのキューを削除" => "Delete completed and skipped queue items",
        "未完了のキューのURLをコピー" => "Copy URLs of incomplete queue items",
        "完了・スキップのキューを削除しますか？" => {
            "Delete completed and skipped queue items?"
        }
        "完了・スキップした{}件の項目がキューから削除されます。ダウンロード済みのファイルは削除されません。" => {
            "{} completed or skipped item(s) will be removed from the queue. Downloaded files will not be deleted."
        }
        "削除する" => "Delete",
        "実行中はキューを削除できません" => {
            "Cannot delete queue items while downloading"
        }
        "{}件のURLをクリップボードにコピーしました" => {
            "Copied {} URL(s) to the clipboard"
        }
        "完了・スキップのキューを削除しました（{}件）" => {
            "Deleted completed and skipped queue items ({} items)"
        }
        "URLを追加…" => "Add URLs…",
        "実行中はURLを追加できません" => "Cannot add URLs while downloading",
        "URLを追加（⌘N）" => "Add URLs (⌘N)",
        "終了" => "Quit",
        "実行中" => "Running",
        "{}サイトで取得中: {}" => "Downloading from {} sites: {}",
        "取得中: {}" => "Downloading: {}",
        "キューは空です" => "The queue is empty",
        "完了 {} / {}" => "Completed {} / {}",
        "失敗 {}" => "Failed {}",
        "アプリの更新が完了しました。再起動すると適用されます。" => {
            "The app update is complete. Restart to apply it."
        }
        "アプリを v{} にアップデートできます。" => {
            "Version {} of the app is available."
        }
        "壁紙画像を読み込めませんでした。" => "Could not load the wallpaper.",
        "設定を読み込んでいます…" => "Loading settings…",
        "このサイトのログはまだありません。" => "No log for this site yet.",
        "キャンセル対象の項目が見つかりません。" => {
            "No item to cancel was found."
        }
        "実行中または一時停止中の項目だけをキャンセルできます。" => {
            "Only running or paused items can be canceled."
        }
        "実行中・一時停止中・待機中の項目だけをキャンセルできます。" => {
            "Only running, paused, or queued items can be canceled."
        }
        "ダウンロードを開始できませんでした: {}" => {
            "Could not start the download: {}"
        }
        "ダウンロード処理が途中で終了しました。" => {
            "The download stopped unexpectedly."
        }
        "サムネイルを表示できません: {}" => "Could not display the thumbnail: {}",
        "{}件" => "{} items",
        "{}件 取得中" => "{} downloading",
        "更新中は開始・一時停止できません" => {
            "Cannot start or pause during an update"
        }
        "このサイトのダウンロードを一時停止" => "Pause downloads for this site",
        "このサイトのダウンロードを開始" => "Start downloads for this site",
        "空にする" => "Clear",
        "このサイトのキューを空にする" => "Clear the queue for this site",
        "状態" => "Status",
        "進捗" => "Progress",
        "サイズ" => "Size",
        "操作" => "Actions",
        "ログ" => "Log",
        "このサイトのログをクリア" => "Clear the log for this site",
        "ログをコピー" => "Copy log",
        "ログをクリップボードにコピーしました" => "Log copied to the clipboard",
        "一括" => "Bulk",
        "このサイトの待機中の行を一括で変更" => {
            "Change all pending rows for this site at once"
        }
        "設定のカスタム値を適用" => "Apply the custom value from settings",
        "DLフォルダ" => "DL folder",
        "{}回" => "{} times",
        "ダウンロード中は変更できません" => "Cannot change while downloading",
        "画質を変更" => "Change quality",
        "画質: {}" => "Quality: {}",
        "画質: {}（変更）" => "Quality: {} (changed)",
        "映像コーデックのプリセットを変更" => "Change video codec preset",
        "映像コーデック: {}" => "Video codec: {}",
        "映像コーデック: {}（変更）" => "Video codec: {} (changed)",
        "音声コンテナを変更" => "Change audio container",
        "音声コンテナ: {}" => "Audio container: {}",
        "音声コンテナ: {}（変更）" => "Audio container: {} (changed)",
        "音声コーデックのプリセットを変更" => "Change audio codec preset",
        "音声コーデック: {}" => "Audio codec: {}",
        "音声コーデック: {}（変更）" => "Audio codec: {} (changed)",
        "映像コンテナを変更" => "Change video container",
        "映像コンテナ: {}" => "Video container: {}",
        "映像コンテナ: {}（変更）" => "Video container: {} (changed)",
        "DLフォルダ: {}" => "DL folder: {}",
        "DLフォルダ: {}（変更）" => "DL folder: {} (changed)",
        "この項目のダウンロードを一時停止" => "Pause this download",
        "一時停止" => "Pause",
        "一時停止: {}" => "Paused: {}",
        "この項目のダウンロードを再開" => "Resume this download",
        "再開: {}" => "Resumed: {}",
        "再開できませんでした。ほかのダウンロードの完了後に再試行してください。" => {
            "Could not resume. Retry after the other downloads finish."
        }
        "ダウンロードを中止して一時停止（次回開始時に再開）" => {
            "Stop this download and pause it (resumes on the next start)"
        }
        "キャンセル: {}" => "Canceled: {}",
        "再試行: {}" => "Retried: {}",
        "削除" => "Remove",
        "実行中は削除できません" => "Cannot remove while downloading",
        "キューから削除" => "Remove from queue",
        "キューから削除: {}" => "Removed from queue: {}",
        "再生" => "Play",
        "既定のアプリで再生" => "Play with the default app",
        "再生: {}" => "Playing: {}",
        "ファイルを再生できませんでした: {}" => "Could not play the file: {}",
        "操作1" => "Actions 1",
        "操作2" => "Actions 2",
        "URLをコピー" => "Copy URL",
        "タイトルをコピー" => "Copy title",
        "URLをコピー: {}" => "Copy URL: {}",
        "タイトルをコピー: {}" => "Copy title: {}",
        "URLをクリップボードにコピーしました" => "URL copied to the clipboard",
        "タイトルをクリップボードにコピーしました" => {
            "Title copied to the clipboard"
        }
        "{}のキューを空にしますか？" => "Clear the queue for {}?",
        "{}の待機中・失敗・完了を含むすべての項目がキューから削除されます。ダウンロード済みのファイルは削除されません。" => {
            "All pending, failed, and completed items for {} will be removed. Downloaded files are kept."
        }
        "やめる" => "Keep",
        "ダウンロードをキャンセルしますか？" => "Cancel downloads?",
        "中断した{}件をキャンセルします。部分ファイルは削除されます。取得中・待機中・完了・失敗・スキップの項目とダウンロード済みのファイルは残ります。" => {
            "Cancel {} suspended item(s). Partial files will be deleted. Downloading, pending, completed, failed, skipped items and downloaded files are kept."
        }
        "キューを空にしますか？" => "Clear the queue?",
        "待機中・失敗・完了を含むすべての項目がキューから削除されます。ダウンロード済みのファイルは削除されません。" => {
            "All pending, failed, and completed items will be removed. Downloaded files are kept."
        }
        "実行中はキューを空にできません" => {
            "Cannot clear the queue while downloading"
        }
        "開始できませんでした。一括ダウンロードから開始してください。" => {
            "Could not start. Start from batch download instead."
        }
        "このURLはすでにキューに追加されています。" => {
            "This URL is already in the queue."
        }
        "URLをキューに追加できませんでした。" => {
            "Could not add the URL to the queue."
        }
        "再ダウンロードを開始できませんでした。キューに残しているため、後から開始できます。" => {
            "Could not start the re-download. It remains in the queue and can be started later."
        }
        "ダウンロードを開始できませんでした。もう一度お試しください。" => {
            "Could not start the download. Please try again."
        }
        "動画URLを1件貼り付けて、保存先を確認するだけで始められます。" => {
            "Paste one video URL and confirm the destination to get started."
        }
        "動画URL" => "Video URL",
        "一括ダウンロードを開く" => "Open batch download",
        "保存先を検索" => "Search destinations",
        "詳細設定" => "Advanced settings",
        "更新処理中はダウンロードを開始できません。" => {
            "Cannot start a download during an update."
        }
        "別のダウンロードが実行中です。完了後に開始してください。" => {
            "Another download is running. Start after it finishes."
        }
        "更新処理中は開始できません" => "Cannot start during an update",
        "別のダウンロードが実行中です" => "Another download is running",
        "ダウンロードすると、ここに進捗が表示されます。" => {
            "Progress will appear here once the download starts."
        }
        "ダウンロードに失敗しました。" => "The download failed.",
        "詳細を隠す" => "Hide details",
        "保存先を開く" => "Open destination",
        "保存先を開けませんでした: {}" => "Could not open the destination: {}",
        "再ダウンロード" => "Re-download",
        "保存済み" => "Saved",
        "YouTubeの認証が必要です" => "YouTube sign-in is required",
        "ダウンロード {}%" => "Downloading {}%",
        "ダウンロード中" => "Downloading",
        "ダウンロードを検証中" => "Verifying download",
        "展開中" => "Extracting",
        "アプリを配置中" => "Installing app",
        "{} をダウンロード {}% ({}/{})" => "Downloading {} {}% ({}/{})",
        "{} をダウンロード中 ({}/{})" => "Downloading {} ({}/{})",
        "{} を配置中 ({}/{})" => "Installing {} ({}/{})",
        "アプリとライブラリの更新が有ります" => {
            "App and library updates are available"
        }
        "アプリの更新が有ります" => "An app update is available",
        "ライブラリの更新が有ります" => "Library updates are available",
        "ツール準備が完了していないため確認できません。" => {
            "Cannot check until tool setup is complete."
        }
        "アプリの更新が完了しています。再起動してください。" => {
            "The app update is complete. Please restart."
        }
        "アプリの更新確認を中断しました: {}" => {
            "App update check was interrupted: {}"
        }
        "ライブラリの更新確認を中断しました: {}" => {
            "Library update check was interrupted: {}"
        }
        "更新確認を中断しました: {}" => "Update check was interrupted: {}",
        "アプリ: {}" => "App: {}",
        "ライブラリ: {}" => "Libraries: {}",
        "アップデートを確認できませんでした" => "Could not check for updates",
        "アプリ: v{} → v{}" => "App: v{} → v{}",
        "ライブラリを更新した後、アプリを置き換えます。完了後は任意のタイミングで再起動できます。作業中のダウンロードは中断されます。" => {
            "Libraries are updated first, then the app is replaced. You can restart whenever you like afterward. Downloads in progress will be interrupted."
        }
        "ダウンロード後にアプリを置き換えます。完了後は任意のタイミングで再起動できます。作業中のダウンロードは中断されます。" => {
            "The app is replaced after downloading. You can restart whenever you like afterward. Downloads in progress will be interrupted."
        }
        "ライブラリを更新します。アプリの再起動は不要です。" => {
            "Updates libraries. No app restart is needed."
        }
        "アップデートが有ります" => "Updates are available",
        "後で" => "Later",
        "お使いのアプリとライブラリは最新です" => {
            "Your app and libraries are up to date"
        }
        "現在のアプリバージョンは v{} です。" => "The current app version is v{}.",
        "アプリの更新処理が途中で終了しました。" => {
            "The app update stopped unexpectedly."
        }
        "ライブラリの更新処理が途中で終了しました。" => {
            "The library update stopped unexpectedly."
        }
        "ライブラリを更新しました。" => "Libraries were updated.",
        "ライブラリの更新に失敗しました" => "Library update failed",
        "{}（旧アプリを復元しました）" => "{} (the previous app was restored)",
        "{}（旧アプリの復元に失敗しました: {}）" => {
            "{} (failed to restore the previous app: {})"
        }
        "再起動できませんでした" => "Could not restart",
        "開発ビルドのため自動更新できません。Finderで表示したアプリを確認してください。" => {
            "Automatic updates are disabled in development builds. Check the app in Finder."
        }
        "インストールに失敗しました" => "Installation failed",
        "ツール準備処理が途中で終了しました。" => {
            "Tool setup stopped unexpectedly."
        }
        "URLを追加" => "Add URLs",
        "キューに追加" => "Add to queue",
        "http:// または https:// で始まるURLを1行に1件ずつ貼り付けてください。動画・チャンネル・プレイリストに対応します。これらで始まらない行は追加しません。YouTubeの再生リストURL（list= 付きの動画URLを含む）は、再生リスト内の各動画URLに展開して追加します。同じURLは重複して追加できません。" => {
            "Paste one URL starting with http:// or https:// per line. Videos, channels, and playlists are supported. Lines that do not start with these are ignored. YouTube playlist URLs (including video URLs with list=) are expanded into each video URL in the playlist. Duplicate URLs are ignored."
        }
        "http:// または https:// で始まるURLを1行に1件入力してください" => {
            "Enter one URL starting with http:// or https:// per line"
        }
        "選択した画質・音質・コンテナ・ダウンロード先が、入力したすべてのURLに適用されます。画質で「映像なし」を選ぶと、コンテナは音声用（m4a・mp3・opus・flac）に切り替わります。" => {
            "The selected quality, container, and destination apply to every URL. Choosing 'No video' switches the container to an audio-only format (m4a, mp3, opus, flac)."
        }
        "追加できるURLがありません。URLの形式や重複を確認してください。" => {
            "No URLs could be added. Check the URL format and duplicates."
        }
        "{}件をキューに追加しました。画質などを確認して「開始する」を押してください。" => {
            "Added {} item(s) to the queue. Check the quality settings and press Start."
        }
        "再生リストを取得しています…" => "Loading the playlist…",
        "再生リストを取得できませんでした: {}" => "Could not load the playlist: {}",
        "{}件をキューに追加しました。{}件の再生リストを取得できませんでした（{}）" => {
            "Added {} item(s) to the queue. Could not load {} playlist(s) ({})."
        }
        "設定を保存できませんでした: {}" => "Could not save settings: {}",
        "キューを開始しました（サイトごとに1件ずつ処理）" => {
            "Queue started (one item at a time per site)"
        }
        "{} の取得を開始しました（画面確認用の状態）" => {
            "Started fetching {} (status preview)"
        }
        "[{}] {} の取得を開始しました（画面確認用の状態）" => {
            "[{}] Started fetching {} (status preview)"
        }
        "[{}] ダウンロード完了: {}" => "[{}] Download complete: {}",
        "[{}] を再試行キューに戻しました" => "[{}] was moved back to the retry queue",
        "失敗した{}件を再試行キューに戻しました" => {
            "Moved {} failed item(s) back to the retry queue"
        }
        "{} の取得を開始しました" => "Started fetching {}",
        "[{}] ダウンロード済みのファイルがあるためスキップしました: {}" => {
            "[{}] Skipped because the file already exists: {}"
        }
        "[{}] をキューから削除しました" => "[{}] was removed from the queue",
        "[{}] をキャンセルしました" => "[{}] was canceled",
        "キューを空にしました（{}件）" => "Queue cleared ({} items)",
        "キューを一時停止しました" => "Queue paused",
        "{}件をキューに追加しました（画質 {} / 音質 {} / コンテナ {}）" => {
            "Added {} item(s) to the queue (quality {} / audio {} / container {})"
        }
        "1件をキューに追加しました（画質 {} / 音質 {} / コンテナ {}）" => {
            "Added 1 item to the queue (quality {} / audio {} / container {})"
        }
        "1件を再ダウンロード用にキューへ追加しました（画質 {} / 音質 {} / コンテナ {}）" => {
            "Added 1 item to the queue for re-download (quality {} / audio {} / container {})"
        }
        "ダウンロード済みのファイルがあるため" => {
            "because the file already exists"
        }
        "対象の項目が見つかりません。" => "No matching item was found.",
        "実行中の項目だけを操作できます。" => {
            "Only running items can be operated on."
        }
        "実行中のプロセスが見つかりません。" => "No running process was found.",
        "指定した項目は現在実行中ではありません。" => {
            "The specified item is not currently running."
        }
        "{} は既に実行中です。" => "{} is already running.",
        "ダウンロード完了: {}" => "Download complete: {}",
        "ダウンロード失敗: {}" => "Download failed: {}",
        "目標" => "Target",
        "実際" => "Actual",
        "画質" => "Quality",
        "映像コンテナ" => "Video container",
        "音声コンテナ" => "Audio container",
        "ダウンロード先" => "Download destination",
        "キャンセル" => "Cancel",
        "開始" => "Start",
        "再開" => "Resume",
        "未取得" => "Unavailable",
        "詳細を表示" => "Show details",
        "ログをクリア" => "Clear log",
        "{}（現在の画面）" => "{} (current page)",
        "実行中のダウンロードを停止してから更新を開始してください。" => {
            "Stop the running download before starting an update."
        }
        "URLを複数行入力すると一気にダウンロードキューに登録できます" => {
            "Enter multiple URLs, one per line, to add them to the queue at once."
        }
        "開始待ち" => "Waiting to start",
        "変換中" => "Converting",
        "動画URLを入力してください。" => "Enter a video URL.",
        "http:// または https:// で始まる正しいURLを入力してください。" => {
            "Enter a valid URL starting with http:// or https://."
        }
        "URLは1件だけ入力してください。" => "Enter only one URL.",
        "この画面ではプレイリスト・チャンネルをダウンロードできません。一括ダウンロードを使ってください。" => {
            "Playlists and channels are not supported here. Use batch download instead."
        }
        _ => japanese,
    }
}

#[macro_export]
macro_rules! tf {
    ($japanese:literal $(, $argument:expr)* $(,)?) => {
        $crate::application::i18n::format_t(
            $japanese,
            &[$(&$argument as &dyn ::std::fmt::Display),*],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_is_returned_as_is() {
        assert_eq!(text(Language::Japanese, "設定"), "設定");
    }

    #[test]
    fn translations_are_available_for_both_languages() {
        assert_eq!(text(Language::English, "設定"), "Settings");
        assert_eq!(text(Language::English, "ダウンロード"), "Download");
        assert_eq!(text(Language::Japanese, "ダウンロード"), "ダウンロード");
    }

    #[test]
    fn format_t_replaces_placeholders_in_order() {
        assert_eq!(format_t("{}件のキュー", &[&3]), "3件のキュー");
        assert_eq!(format_t("{}件のキュー", &[&3]), "3件のキュー");
    }

    #[test]
    fn unknown_text_falls_back_to_japanese() {
        assert_eq!(text(Language::English, "未翻訳の文字列"), "未翻訳の文字列");
    }
}
