//! ダウンロードのドメイン型と業務ルール。

/// ダウンロードする画質。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Best,
    P1080,
    P720,
    P480,
    AudioOnly,
}

impl Quality {
    pub const ALL: [Self; 5] = [
        Self::Best,
        Self::P1080,
        Self::P720,
        Self::P480,
        Self::AudioOnly,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Best => "最高画質（自動）",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
            Self::P480 => "480p",
            Self::AudioOnly => "映像なし",
        }
    }

    /// 表やステータスバーに出す短い表記。
    pub fn short(self) -> &'static str {
        match self {
            Self::Best => "自動",
            Self::P1080 => "1080p",
            Self::P720 => "720p",
            Self::P480 => "480p",
            Self::AudioOnly => "映像なし",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|quality| *quality == self)
            .unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(DEFAULT_QUALITY)
    }
}

/// 音質。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioQuality {
    Best,
    Kbps192,
    Kbps128,
    Mute,
}

impl AudioQuality {
    pub const ALL: [Self; 4] = [Self::Best, Self::Kbps192, Self::Kbps128, Self::Mute];

    pub fn label(self) -> &'static str {
        match self {
            Self::Best => "最高音質",
            Self::Kbps192 => "192 kbps",
            Self::Kbps128 => "128 kbps",
            Self::Mute => "音声なし",
        }
    }

    /// 表のメニューボタンに出す短い表記。
    pub fn short(self) -> &'static str {
        match self {
            Self::Best => "最高",
            Self::Kbps192 => "192k",
            Self::Kbps128 => "128k",
            Self::Mute => "なし",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|audio| *audio == self)
            .unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(DEFAULT_AUDIO)
    }
}

/// 出力コンテナ。
///
/// 映像ありの画質では映像用コンテナ、`映像なし` では音声用コンテナを使う。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mkv,
    Webm,
    M4a,
    Mp3,
    Opus,
    Flac,
}

impl Container {
    /// 映像用コンテナ。
    pub const VIDEO: [Self; 3] = [Self::Mp4, Self::Mkv, Self::Webm];
    /// 音声用コンテナ。
    pub const AUDIO: [Self; 4] = [Self::M4a, Self::Mp3, Self::Opus, Self::Flac];
    /// 設定画面など、すべてのコンテナを並べるときの順序。
    pub const ALL: [Self; 7] = [
        Self::Mp4,
        Self::Mkv,
        Self::Webm,
        Self::M4a,
        Self::Mp3,
        Self::Opus,
        Self::Flac,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mkv => "mkv",
            Self::Webm => "WebM",
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
            Self::Opus => "opus",
            Self::Flac => "flac",
        }
    }

    /// 音声用コンテナかどうか。
    pub fn is_audio(self) -> bool {
        Self::AUDIO.contains(&self)
    }

    /// 画質に応じたコンテナの選択肢。
    pub fn options_for(quality: Quality) -> &'static [Self] {
        if quality == Quality::AudioOnly {
            &Self::AUDIO
        } else {
            &Self::VIDEO
        }
    }

    /// 画質とコンテナの種類が食い違う場合、画質に合う既定値へ置き換える。
    pub fn for_quality(self, quality: Quality) -> Self {
        let wants_audio = quality == Quality::AudioOnly;
        if wants_audio == self.is_audio() {
            self
        } else if wants_audio {
            DEFAULT_AUDIO_CONTAINER
        } else {
            DEFAULT_CONTAINER
        }
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|container| *container == self)
            .unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(DEFAULT_CONTAINER)
    }
}

/// URLを追加したときの画質の初期値。
pub const DEFAULT_QUALITY: Quality = Quality::P1080;
/// URLを追加したときの音質の初期値。
pub const DEFAULT_AUDIO: AudioQuality = AudioQuality::Best;
/// 映像用コンテナの初期値。
pub const DEFAULT_CONTAINER: Container = Container::Mp4;
/// `映像なし` の音声用コンテナの初期値。
pub const DEFAULT_AUDIO_CONTAINER: Container = Container::M4a;

pub fn resolve_container(
    quality: Quality,
    current: Option<Container>,
    settings_container: Container,
) -> Container {
    let options = Container::options_for(quality);
    let fallback = if quality == Quality::AudioOnly {
        DEFAULT_AUDIO_CONTAINER
    } else {
        DEFAULT_CONTAINER
    };
    current
        .filter(|container| options.contains(container))
        .or_else(|| {
            options
                .contains(&settings_container)
                .then_some(settings_container)
        })
        .unwrap_or(fallback)
}

pub fn container_index(options: &[Container], selected: Container, fallback: Container) -> usize {
    options
        .iter()
        .position(|container| *container == selected)
        .or_else(|| options.iter().position(|container| *container == fallback))
        .unwrap_or(0)
}

/// 自動リトライ回数の選択肢。
pub const RETRY_CHOICES: [usize; 3] = [1, 3, 5];
pub const RETRY_LABELS: [&str; 3] = ["1回", "3回", "5回"];

/// キュー全体に適用するダウンロード初期値。
///
/// 画質・音質・コンテナはURLごとにも保持するが、ここには新規追加時の初期値を保持する。
#[derive(Clone, Copy, Debug)]
pub struct DownloadSettings {
    quality: Quality,
    audio: AudioQuality,
    container: Container,
    retries: usize,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            quality: DEFAULT_QUALITY,
            audio: DEFAULT_AUDIO,
            container: DEFAULT_CONTAINER,
            retries: 3,
        }
    }
}

impl DownloadSettings {
    pub fn quality(&self) -> Quality {
        self.quality
    }

    pub fn set_quality(&mut self, quality: Quality) {
        self.quality = quality;
    }

    pub fn audio(&self) -> AudioQuality {
        self.audio
    }

    pub fn set_audio(&mut self, audio: AudioQuality) {
        self.audio = audio;
    }

    pub fn container(&self) -> Container {
        self.container
    }

    pub fn set_container(&mut self, container: Container) {
        self.container = container;
    }

    pub fn retries(&self) -> usize {
        self.retries
    }

    pub fn set_retries(&mut self, retries: usize) {
        self.retries = retries;
    }

    pub fn retry_index(&self) -> usize {
        RETRY_CHOICES
            .iter()
            .position(|choice| *choice == self.retries)
            .unwrap_or(1)
    }
}

/// URLの登録元サイト。サイト単位でキューを分け、同時実行数を1件に制限する。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Site {
    YouTube,
    X,
    Twitch,
    Other,
}

impl Site {
    pub const ALL: [Self; 4] = [Self::YouTube, Self::X, Self::Twitch, Self::Other];

    pub fn label(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::X => "X",
            Self::Twitch => "Twitch",
            Self::Other => "その他",
        }
    }

    pub fn from_url(url: &str) -> Self {
        let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
        let host = rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .trim_start_matches("www.")
            .to_lowercase();

        if host == "youtu.be" || host == "youtube.com" || host.ends_with(".youtube.com") {
            Self::YouTube
        } else if host == "x.com"
            || host.ends_with(".x.com")
            || host == "twitter.com"
            || host.ends_with(".twitter.com")
        {
            Self::X
        } else if host == "twitch.tv" || host.ends_with(".twitch.tv") {
            Self::Twitch
        } else {
            Self::Other
        }
    }
}

/// キューの1項目の状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemStatus {
    Queued,
    Downloading,
    Paused,
    Completed,
    Failed,
    Skipped,
}

impl ItemStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "待機中",
            Self::Downloading => "取得中",
            Self::Paused => "一時停止",
            Self::Completed => "完了",
            Self::Failed => "失敗",
            Self::Skipped => "スキップ",
        }
    }
}

/// 進捗不明の内部判定と表示に使う sentinel。表示を変更する場合は判定ヘルパーも一緒に更新する。
pub(crate) const UNKNOWN_PROGRESS: &str = "—";
const LOG_URL_LIMIT: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbnailFormat {
    Png,
    Jpeg,
    Webp,
    Gif,
    Bmp,
    Tiff,
    Ico,
    Pnm,
}

#[derive(Clone, Debug)]
pub struct ThumbnailData {
    pub preview: Vec<u8>,
    pub preview_format: ThumbnailFormat,
    pub full: Vec<u8>,
    pub format: ThumbnailFormat,
    pub width: u32,
    pub height: u32,
}

pub(crate) fn is_http_url(url: &str) -> bool {
    if url
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control() || ch == '\\')
    {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = authority
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']').map(|(host, _)| host))
        .unwrap_or_else(|| authority.split(':').next().unwrap_or_default());
    !host.is_empty() && host != "." && host != ".."
}

/// 表に出すためのURL表記。スキームと `www.` を省いて識別しやすくする。
pub fn display_url(url: &str) -> String {
    let stripped = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    stripped
        .strip_prefix("www.")
        .unwrap_or(stripped)
        .to_string()
}

/// ログに出すための短いURL表記。
pub fn compact_url(url: &str) -> String {
    let stripped = display_url(url);
    if stripped.chars().count() > LOG_URL_LIMIT {
        let mut text: String = stripped.chars().take(LOG_URL_LIMIT).collect();
        text.push('…');
        text
    } else {
        stripped
    }
}

pub(crate) fn nonempty_metadata(value: Option<&str>) -> Option<&str> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "NA")
}
