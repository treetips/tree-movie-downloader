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

    /// 画質の上限高さ。最高画質（自動）と映像なしには上限がない。
    pub fn max_height(self) -> Option<u32> {
        match self {
            Self::P1080 => Some(1080),
            Self::P720 => Some(720),
            Self::P480 => Some(480),
            Self::Best | Self::AudioOnly => None,
        }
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
    /// 映像用コンテナ。新しい順に並べる。
    pub const VIDEO: [Self; 3] = [Self::Mkv, Self::Mp4, Self::Webm];
    /// 音声用コンテナ。新しい順に並べる。
    pub const AUDIO: [Self; 4] = [Self::Opus, Self::Flac, Self::M4a, Self::Mp3];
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

    pub fn description(self) -> &'static str {
        match self {
            Self::Mp4 => "汎用性が高く、多くの機器・アプリで再生しやすい形式です。",
            Self::Mkv => {
                "複数の映像・音声・字幕トラックを1つのファイルにまとめられるため、柔軟な収録・編集に向いています。"
            }
            Self::Webm => "軽量で、ブラウザでの再生やWeb配信に適しています。",
            Self::M4a => "AAC音声を収める一般的な音声コンテナです。",
            Self::Mp3 => "多くのプレイヤーで再生できる非可逆音声形式です。",
            Self::Opus => "高効率な非可逆音声コーデックで、容量と音質のバランスに優れます。",
            Self::Flac => "可逆圧縮で、音質を劣化させずに保存できます。",
        }
    }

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

    /// ファイル拡張子からコンテナを解決する。対応する形式がない場合は None。
    pub fn from_extension(extension: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|container| container.label().eq_ignore_ascii_case(extension))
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

/// 保存されたインデックスから音声用コンテナを解決する。
///
/// 映像用コンテナのインデックスが保存されていた場合など、音声用として不正な値は既定値へ戻す。
pub fn audio_container_from_index(index: usize) -> Container {
    Container::ALL
        .get(index)
        .copied()
        .filter(|container| container.is_audio())
        .unwrap_or(DEFAULT_AUDIO_CONTAINER)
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
    video_codec: VideoCodec,
    video_codec_priority: [VideoCodec; 7],
    video_codec_preset_index: usize,
    video_codec_custom_priority: [usize; 7],
    audio_container: Container,
    audio_codec: AudioCodec,
    audio_codec_priority: [AudioCodec; 7],
    audio_codec_preset_index: usize,
    audio_codec_custom_priority: [usize; 7],
    retries: usize,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            quality: DEFAULT_QUALITY,
            audio: DEFAULT_AUDIO,
            container: DEFAULT_CONTAINER,
            video_codec: DEFAULT_VIDEO_CODEC,
            video_codec_priority: DEFAULT_VIDEO_CODEC_PRIORITY,
            video_codec_preset_index: 0,
            video_codec_custom_priority: [0, 1, 2, 3, 4, 5, 6],
            audio_container: DEFAULT_AUDIO_CONTAINER,
            audio_codec: DEFAULT_AUDIO_CODEC,
            audio_codec_priority: DEFAULT_AUDIO_CODEC_PRIORITY,
            audio_codec_preset_index: 0,
            audio_codec_custom_priority: [0, 1, 2, 3, 4, 5, 6],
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

    pub fn video_codec(&self) -> VideoCodec {
        self.video_codec
    }

    pub fn set_video_codec(&mut self, video_codec: VideoCodec) {
        self.video_codec = video_codec;
    }

    pub fn video_codec_priority(&self) -> &[VideoCodec; 7] {
        &self.video_codec_priority
    }

    pub fn set_video_codec_priority(&mut self, priority: [VideoCodec; 7]) {
        self.video_codec_priority = priority;
        self.video_codec = priority[0];
    }

    pub fn video_codec_preset_index(&self) -> usize {
        self.video_codec_preset_index
    }

    pub fn set_video_codec_preset(
        &mut self,
        index: usize,
        priority: [VideoCodec; 7],
        custom: &[usize],
    ) {
        self.video_codec_preset_index = index;
        self.video_codec_priority = priority;
        self.video_codec = priority[0];
        for (slot, value) in self
            .video_codec_custom_priority
            .iter_mut()
            .zip(custom.iter())
        {
            *slot = *value;
        }
    }

    pub fn video_codec_custom_priority(&self) -> &[usize; 7] {
        &self.video_codec_custom_priority
    }

    pub fn audio_container(&self) -> Container {
        self.audio_container
    }

    pub fn set_audio_container(&mut self, audio_container: Container) {
        self.audio_container = audio_container;
    }

    pub fn audio_codec(&self) -> AudioCodec {
        self.audio_codec
    }

    pub fn set_audio_codec(&mut self, audio_codec: AudioCodec) {
        self.audio_codec = audio_codec;
    }

    pub fn audio_codec_priority(&self) -> &[AudioCodec; 7] {
        &self.audio_codec_priority
    }

    pub fn set_audio_codec_priority(&mut self, priority: [AudioCodec; 7]) {
        self.audio_codec_priority = priority;
        self.audio_codec = priority[0];
    }

    pub fn audio_codec_preset_index(&self) -> usize {
        self.audio_codec_preset_index
    }

    pub fn set_audio_codec_preset(
        &mut self,
        index: usize,
        priority: [AudioCodec; 7],
        custom: &[usize],
    ) {
        self.audio_codec_preset_index = index;
        self.audio_codec_priority = priority;
        self.audio_codec = priority[0];
        for (slot, value) in self
            .audio_codec_custom_priority
            .iter_mut()
            .zip(custom.iter())
        {
            *slot = *value;
        }
    }

    pub fn audio_codec_custom_priority(&self) -> &[usize; 7] {
        &self.audio_codec_custom_priority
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

    /// URLから動画IDを直接抽出する。形式が確実なURLだけを対象とし、それ以外はNone。
    pub fn video_id_from_url(url: &str) -> Option<String> {
        let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
        let (raw_host, path_and_query) = rest.split_once('/').unwrap_or((rest, ""));
        let host_part = raw_host.rsplit('@').next().unwrap_or(raw_host);
        let host = host_part
            .split(':')
            .next()
            .unwrap_or(host_part)
            .trim_start_matches("www.")
            .to_lowercase();
        let path = path_and_query.split(['?', '#']).next().unwrap_or_default();
        let query = url.split(['?', '#']).nth(1).unwrap_or_default();

        if host == "youtu.be" {
            let segment = path.split('/').next().unwrap_or_default();
            return valid_id(segment, 11);
        }
        if host == "youtube.com" || host.ends_with(".youtube.com") {
            if path == "watch" {
                return query_value(query, "v").and_then(|value| valid_id(value, 11));
            }
            for prefix in ["shorts/", "live/", "embed/"] {
                if let Some(rest_path) = path.strip_prefix(prefix) {
                    return valid_id(rest_path.split('/').next().unwrap_or_default(), 11);
                }
            }
            return None;
        }
        if is_bilibili_url(url) {
            let path = strip_language_prefix(path);
            let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
            if segments.len() >= 2 && segments[0] == "video" {
                return valid_id(segments[1], 0);
            }
            return None;
        }
        None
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

fn query_value<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name.eq_ignore_ascii_case(key)).then_some(value)
    })
}

fn valid_id(value: &str, exact_len: usize) -> Option<String> {
    let value = value.trim();
    if exact_len > 0 && value.len() != exact_len {
        return None;
    }
    if exact_len == 0 && value.is_empty() {
        return None;
    }
    if !value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some(value.to_string())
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
    pub const ALL: [Self; 6] = [
        Self::Queued,
        Self::Downloading,
        Self::Paused,
        Self::Completed,
        Self::Failed,
        Self::Skipped,
    ];

    /// セッション保存のインデックス。並び順は保存形式の一部として変更しない。
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|status| *status == self)
            .unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Queued)
    }

    /// 開始できる状態か（待機中・一時停止・失敗）。開始前に失敗は待機中へ戻す。
    pub fn is_startable(self) -> bool {
        matches!(self, Self::Queued | Self::Paused | Self::Failed)
    }

    /// 未完了の状態か（待機中・一時停止・取得中・失敗）。
    pub fn is_incomplete(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Paused | Self::Downloading | Self::Failed
        )
    }

    /// 完了・スキップの状態か。
    pub fn is_completed_or_skipped(self) -> bool {
        matches!(self, Self::Completed | Self::Skipped)
    }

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
/// yt-dlp が無出力でタイムアウトしたことを表す共通の文言。生成側と判定側で共有する。
pub const IDLE_TIMEOUT_MESSAGE: &str = "出力を返さなかったためタイムアウト";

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

/// bilibili.com（`www.`付きを含む）URLなら (scheme, rest) を返す。
fn bilibili_parts(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://").filter(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    })?;
    let authority = rest.split('/').next().unwrap_or(rest);
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = host.split(':').next().unwrap_or(host);
    if host.eq_ignore_ascii_case("bilibili.com") || host.eq_ignore_ascii_case("www.bilibili.com") {
        Some((scheme, rest))
    } else {
        None
    }
}

/// URLが bilibili.com（`www.`付きを含む）かどうか。
pub fn is_bilibili_url(url: &str) -> bool {
    bilibili_parts(url).is_some()
}

/// yt-dlp へ渡す URL を正規化する。
///
/// bilibili の URL に言語プレフィックスが付いていると、yt-dlp の抽出器に
/// マッチせず generic 抽出器へフォールバックしてダウンロードに失敗する。
/// 対象を bilibili.com に限定し、言語プレフィックスと追跡用パラメータを
/// 除去する。視聴位置を指定する `p` / `t` は保持する。
/// それ以外の URL はそのまま返す。
pub fn yt_dlp_url(url: &str) -> String {
    let Some((scheme, rest)) = bilibili_parts(url) else {
        return url.to_string();
    };
    let (authority, path_and_query) = rest.split_once('/').unwrap_or((rest, ""));

    let without_fragment = path_and_query.split('#').next().unwrap_or_default();
    let (path, query) = without_fragment
        .split_once('?')
        .unwrap_or((without_fragment, ""));
    let query = keep_bilibili_query(query);
    let suffix = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    if path.is_empty() {
        return format!("{scheme}://{authority}/{suffix}");
    }
    let path = strip_language_prefix(path);
    format!("{scheme}://{authority}/{path}{suffix}")
}

/// 視聴位置を指定するパラメータだけを残す。
fn keep_bilibili_query(query: &str) -> String {
    query
        .split('&')
        .filter(|pair| {
            let key = pair.split_once('=').map(|(key, _)| key).unwrap_or(pair);
            key.eq_ignore_ascii_case("p") || key.eq_ignore_ascii_case("t")
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// パス先頭の言語プレフィックスを除去する。
///
/// `/ja/video/...` のような 2 文字の言語コードと、`/zh-Hans/video/...`
/// のようにハイフン付きの言語タグを対象にする。動画 ID など、言語コードに
/// 見えないパスは変更しない。
fn strip_language_prefix(path: &str) -> &str {
    let Some((prefix, rest)) = path.split_once('/') else {
        return path;
    };
    let language = prefix.split('-').next().unwrap_or(prefix);
    let is_language =
        language.len() == 2 && language.bytes().all(|byte| byte.is_ascii_alphabetic());
    if is_language && !rest.is_empty() {
        rest
    } else {
        path
    }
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

/// ファイル名に含まれる幅x高さ表記から高さを取り出す。
///
/// 既定のファイル名ルールが幅・高さを含むため、スキップ時に実際の高さを表示できる。
pub fn height_from_output_name(name: &str) -> Option<u32> {
    let bytes = name.as_bytes();
    height_in_brackets(bytes).or_else(|| height_in_fallback(bytes))
}

/// 既定テンプレートの解像度表記は角括弧内に現れるため、括弧内の幅x高さを優先する。
fn height_in_brackets(bytes: &[u8]) -> Option<u32> {
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b'[' {
            continue;
        }
        let mut start = index + 1;
        while start < bytes.len() && bytes[start] == b' ' {
            start += 1;
        }
        if let Some(height) = parse_dimension(bytes, start) {
            return Some(height);
        }
    }
    None
}

fn height_in_fallback(bytes: &[u8]) -> Option<u32> {
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'x' && index > 0 && bytes[index - 1].is_ascii_digit() {
            let mut start = index - 1;
            while start > 0 && bytes[start - 1].is_ascii_digit() {
                start -= 1;
            }
            if let Some(height) = parse_dimension(bytes, start) {
                return Some(height);
            }
        }
    }
    None
}

/// 幅x高さ表記から、妥当な範囲の高さだけを取り出す。
fn parse_dimension(bytes: &[u8], start: usize) -> Option<u32> {
    let mut end = start;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end == start || end >= bytes.len() || bytes[end] != b'x' {
        return None;
    }
    let height_start = end + 1;
    let mut height_end = height_start;
    while height_end < bytes.len() && bytes[height_end].is_ascii_digit() {
        height_end += 1;
    }
    if height_end == height_start {
        return None;
    }
    let height: u32 = std::str::from_utf8(&bytes[height_start..height_end])
        .ok()?
        .parse()
        .ok()?;
    (100..=4320).contains(&height).then_some(height)
}

pub(crate) fn nonempty_metadata(value: Option<&str>) -> Option<&str> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty() && *value != "NA")
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;

    #[test]
    fn container_options_are_ordered_newest_first() {
        assert_eq!(
            Container::VIDEO,
            [Container::Mkv, Container::Mp4, Container::Webm]
        );
        assert_eq!(
            Container::AUDIO,
            [
                Container::Opus,
                Container::Flac,
                Container::M4a,
                Container::Mp3
            ]
        );
    }

    #[test]
    fn audio_container_index_only_accepts_audio_containers() {
        for container in Container::AUDIO {
            assert_eq!(audio_container_from_index(container.index()), container);
        }
        for index in [
            Container::Mp4.index(),
            Container::Mkv.index(),
            Container::Webm.index(),
            99,
        ] {
            assert_eq!(audio_container_from_index(index), DEFAULT_AUDIO_CONTAINER);
        }
    }

    #[test]
    fn container_from_extension_is_case_insensitive() {
        assert_eq!(Container::from_extension("MP4"), Some(Container::Mp4));
        assert_eq!(Container::from_extension("webm"), Some(Container::Webm));
        assert_eq!(Container::from_extension("m4a"), Some(Container::M4a));
        assert_eq!(Container::from_extension("mov"), None);
    }

    #[test]
    fn height_from_output_name_reads_the_default_template_shape() {
        assert_eq!(
            height_from_output_name("20240101_title [1920x1080 h264 30].mp4"),
            Some(1080)
        );
        assert_eq!(height_from_output_name("title.mp4"), None);
        assert_eq!(height_from_output_name("title [1280x].mp4"), None);
        assert_eq!(
            height_from_output_name("title 8x8 [1920x1080 h264].mp4"),
            Some(1080)
        );
    }

    #[test]
    fn normalizes_bilibili_urls_with_language_prefixes_and_queries() {
        assert_eq!(
            yt_dlp_url("https://www.bilibili.com/ja/video/BV1xx411c7mD?spm_id_from=333.1007"),
            "https://www.bilibili.com/video/BV1xx411c7mD"
        );
        assert_eq!(
            yt_dlp_url("https://bilibili.com/zh-Hans/video/BV1xx411c7mD#reply"),
            "https://bilibili.com/video/BV1xx411c7mD"
        );
        assert_eq!(
            yt_dlp_url("http://www.bilibili.com/en/video/BV1xx411c7mD"),
            "http://www.bilibili.com/video/BV1xx411c7mD"
        );
        assert_eq!(
            yt_dlp_url("HTTPS://WWW.BILIBILI.COM/ja/video/BV1xx411c7mD?spm_id_from=1"),
            "HTTPS://WWW.BILIBILI.COM/video/BV1xx411c7mD"
        );
    }

    #[test]
    fn keeps_bilibili_viewing_position_parameters() {
        assert_eq!(
            yt_dlp_url("https://www.bilibili.com/ja/video/BV1xx411c7mD?p=2&spm_id_from=333&t=30"),
            "https://www.bilibili.com/video/BV1xx411c7mD?p=2&t=30"
        );
        assert_eq!(
            yt_dlp_url("https://www.bilibili.com/video/BV1xx411c7mD?t=60#reply"),
            "https://www.bilibili.com/video/BV1xx411c7mD?t=60"
        );
    }

    #[test]
    fn leaves_bilibili_urls_without_prefix_unchanged() {
        assert_eq!(
            yt_dlp_url("https://www.bilibili.com/video/BV1xx411c7mD"),
            "https://www.bilibili.com/video/BV1xx411c7mD"
        );
        assert_eq!(
            yt_dlp_url("https://www.bilibili.com/"),
            "https://www.bilibili.com/"
        );
        assert_eq!(
            yt_dlp_url("https://www.bilibili.com/BV1xx411c7mD"),
            "https://www.bilibili.com/BV1xx411c7mD"
        );
    }

    #[test]
    fn leaves_non_bilibili_urls_unchanged() {
        for url in [
            "https://www.youtube.com/watch?v=OHuNxItVx_A&list=PL1",
            "https://example.com/ja/video/123?spm_id_from=1",
            "https://bilibili.example.com/ja/video/BV1",
            "not-a-url",
        ] {
            assert_eq!(yt_dlp_url(url), url);
        }
    }

    #[test]
    fn recognizes_bilibili_urls() {
        for url in [
            "https://www.bilibili.com/video/BV1aa4y1u7Ct",
            "https://bilibili.com/video/BV1aa4y1u7Ct",
            "http://www.bilibili.com/video/BV1aa4y1u7Ct",
            "HTTPS://WWW.BILIBILI.COM/video/BV1aa4y1u7Ct",
        ] {
            assert!(is_bilibili_url(url), "{url}");
        }
        for url in [
            "https://www.youtube.com/watch?v=OHuNxItVx_A",
            "https://bilibili.example.com/video/BV1",
            "https://example.com/bilibili.com/video/BV1",
            "not-a-url",
        ] {
            assert!(!is_bilibili_url(url), "{url}");
        }
    }
}

/// 映像コーデック。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    H265,
    Vp8,
    Vp9,
    Av1,
    Theora,
    Mpeg4,
}

impl VideoCodec {
    pub const ALL: [Self; 7] = [
        Self::H264,
        Self::H265,
        Self::Vp8,
        Self::Vp9,
        Self::Av1,
        Self::Theora,
        Self::Mpeg4,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "h264",
            Self::H265 => "h265",
            Self::Vp8 => "vp8",
            Self::Vp9 => "vp9",
            Self::Av1 => "av1",
            Self::Theora => "theora",
            Self::Mpeg4 => "mpeg4",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(DEFAULT_VIDEO_CODEC)
    }
}

pub const DEFAULT_VIDEO_CODEC: VideoCodec = VideoCodec::H264;

/// 音声コーデック。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioCodec {
    Aac,
    Mp3,
    Opus,
    Vorbis,
    Flac,
    Alac,
    Ac3,
}

impl AudioCodec {
    pub const ALL: [Self; 7] = [
        Self::Aac,
        Self::Mp3,
        Self::Opus,
        Self::Vorbis,
        Self::Flac,
        Self::Alac,
        Self::Ac3,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Aac => "aac",
            Self::Mp3 => "mp3",
            Self::Opus => "opus",
            Self::Vorbis => "vorbis",
            Self::Flac => "flac",
            Self::Alac => "alac",
            Self::Ac3 => "ac3",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(DEFAULT_AUDIO_CODEC)
    }
}

pub const DEFAULT_AUDIO_CODEC: AudioCodec = AudioCodec::Aac;

/// 映像コーデックの優先順位プリセット。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoCodecPreset {
    Balanced,
    Compatibility,
    Compression,
    Custom,
}

impl VideoCodecPreset {
    pub const ALL: [Self; 4] = [
        Self::Balanced,
        Self::Compatibility,
        Self::Compression,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "バランス",
            Self::Compatibility => "互換性優先",
            Self::Compression => "圧縮率優先",
            Self::Custom => "カスタム",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Balanced => "容量と互換性のバランスを取ります",
            Self::Compatibility => "古い端末や編集ソフト向けです",
            Self::Compression => "容量を小さくしたい場合に選びます",
            Self::Custom => "優先順位を自由に並べ替えます",
        }
    }

    pub fn priority(self) -> [VideoCodec; 7] {
        match self {
            Self::Balanced => [
                VideoCodec::Av1,
                VideoCodec::Vp9,
                VideoCodec::H264,
                VideoCodec::H265,
                VideoCodec::Vp8,
                VideoCodec::Theora,
                VideoCodec::Mpeg4,
            ],
            Self::Compatibility => [
                VideoCodec::H264,
                VideoCodec::H265,
                VideoCodec::Vp9,
                VideoCodec::Av1,
                VideoCodec::Vp8,
                VideoCodec::Theora,
                VideoCodec::Mpeg4,
            ],
            Self::Compression => [
                VideoCodec::Av1,
                VideoCodec::Vp9,
                VideoCodec::H265,
                VideoCodec::H264,
                VideoCodec::Vp8,
                VideoCodec::Theora,
                VideoCodec::Mpeg4,
            ],
            Self::Custom => DEFAULT_VIDEO_CODEC_PRIORITY,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Balanced)
    }

    /// 優先順位配列から一致するプリセットを求める。一致しなければ `Custom`。
    pub fn from_video_priority(priority: &[VideoCodec; 7]) -> Self {
        Self::ALL
            .iter()
            .find(|preset| preset.priority() == *priority)
            .copied()
            .unwrap_or(Self::Custom)
    }
}

pub const DEFAULT_VIDEO_CODEC_PRIORITY: [VideoCodec; 7] = VideoCodec::ALL;

/// 音声コーデックの優先順位プリセット。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioCodecPreset {
    Balanced,
    Compatibility,
    HighQuality,
    Compression,
    Custom,
}

impl AudioCodecPreset {
    pub const ALL: [Self; 5] = [
        Self::Balanced,
        Self::Compatibility,
        Self::HighQuality,
        Self::Compression,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "バランス",
            Self::Compatibility => "互換性優先",
            Self::HighQuality => "高音質優先",
            Self::Compression => "圧縮率優先",
            Self::Custom => "カスタム",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Balanced => "通常利用に向きます",
            Self::Compatibility => "再生環境を選ばない構成です",
            Self::HighQuality => "可逆・高音質で保存します",
            Self::Compression => "容量を小さくしたい場合に選びます",
            Self::Custom => "優先順位を自由に並べ替えます",
        }
    }

    pub fn priority(self) -> [AudioCodec; 7] {
        match self {
            Self::Balanced => [
                AudioCodec::Aac,
                AudioCodec::Opus,
                AudioCodec::Mp3,
                AudioCodec::Vorbis,
                AudioCodec::Flac,
                AudioCodec::Alac,
                AudioCodec::Ac3,
            ],
            Self::Compatibility => [
                AudioCodec::Aac,
                AudioCodec::Mp3,
                AudioCodec::Ac3,
                AudioCodec::Opus,
                AudioCodec::Vorbis,
                AudioCodec::Flac,
                AudioCodec::Alac,
            ],
            Self::HighQuality => [
                AudioCodec::Flac,
                AudioCodec::Alac,
                AudioCodec::Opus,
                AudioCodec::Aac,
                AudioCodec::Mp3,
                AudioCodec::Vorbis,
                AudioCodec::Ac3,
            ],
            Self::Compression => [
                AudioCodec::Opus,
                AudioCodec::Aac,
                AudioCodec::Mp3,
                AudioCodec::Vorbis,
                AudioCodec::Flac,
                AudioCodec::Alac,
                AudioCodec::Ac3,
            ],
            Self::Custom => DEFAULT_AUDIO_CODEC_PRIORITY,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Balanced)
    }

    /// 優先順位配列から一致するプリセットを求める。一致しなければ `Custom`。
    pub fn from_audio_priority(priority: &[AudioCodec; 7]) -> Self {
        Self::ALL
            .iter()
            .find(|preset| preset.priority() == *priority)
            .copied()
            .unwrap_or(Self::Custom)
    }
}

pub const DEFAULT_AUDIO_CODEC_PRIORITY: [AudioCodec; 7] = AudioCodec::ALL;

/// コーデック優先順位を「a > b > c」形式で表示する（先頭4件）。
pub fn video_priority_label(priority: &[VideoCodec; 7]) -> String {
    priority[..4]
        .iter()
        .map(|codec| codec.label())
        .collect::<Vec<_>>()
        .join(" > ")
}

/// 音声コーデック優先順位を「a > b > c」形式で表示する（先頭4件）。
pub fn audio_priority_label(priority: &[AudioCodec; 7]) -> String {
    priority[..4]
        .iter()
        .map(|codec| codec.label())
        .collect::<Vec<_>>()
        .join(" > ")
}
