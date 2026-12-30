//! GPUI や外部 I/O に依存しない設定値。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sys_locale::get_locale;

use crate::domain::download::{
    DEFAULT_AUDIO, DEFAULT_AUDIO_CODEC, DEFAULT_AUDIO_CONTAINER, DEFAULT_CONTAINER,
    DEFAULT_QUALITY, DEFAULT_VIDEO_CODEC,
};

/// ダウンロードファイル名の初期テンプレート。
pub const DEFAULT_FILENAME_TEMPLATE: &str = "${uploadDate}_${title} [${duration}][${width}x${height} ${vcodec} ${fps} ${acodec} ${abr}][${id}].${ext}";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AppearanceMode {
    #[default]
    Auto,
    Light,
    Dark,
}

impl AppearanceMode {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自動",
            Self::Light => "ライト",
            Self::Dark => "ダーク",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Auto)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "ja-JP")]
    Japanese,
    #[serde(rename = "en-US")]
    English,
}

impl Default for Language {
    fn default() -> Self {
        locale_language()
    }
}

impl Language {
    pub const ALL: [Self; 2] = [Self::Japanese, Self::English];

    pub fn label(self) -> &'static str {
        match self {
            Self::Japanese => "日本語 (ja-JP)",
            Self::English => "英語 (en-US)",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|language| *language == self)
            .unwrap_or(1)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::English)
    }
}

fn locale_language() -> Language {
    match get_locale() {
        Some(locale) if locale.to_lowercase().starts_with("ja") => Language::Japanese,
        _ => Language::English,
    }
}

/// YouTubeの認証に使う、ログイン済みブラウザのCookie取得元。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CookieBrowser {
    /// Cookieを使わない。
    #[default]
    None,
    Safari,
    Chrome,
    Firefox,
    Edge,
    Brave,
    Vivaldi,
    Chromium,
    Opera,
    Whale,
}

impl CookieBrowser {
    pub const ALL: [Self; 10] = [
        Self::None,
        Self::Safari,
        Self::Chrome,
        Self::Firefox,
        Self::Edge,
        Self::Brave,
        Self::Vivaldi,
        Self::Chromium,
        Self::Opera,
        Self::Whale,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "使用しない",
            Self::Safari => "Safari",
            Self::Chrome => "Chrome",
            Self::Firefox => "Firefox",
            Self::Edge => "Edge",
            Self::Brave => "Brave",
            Self::Vivaldi => "Vivaldi",
            Self::Chromium => "Chromium",
            Self::Opera => "Opera",
            Self::Whale => "Whale",
        }
    }

    /// `yt-dlp --cookies-from-browser` に渡す値。
    pub fn yt_dlp_value(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Safari => Some("safari"),
            Self::Chrome => Some("chrome"),
            Self::Firefox => Some("firefox"),
            Self::Edge => Some("edge"),
            Self::Brave => Some("brave"),
            Self::Vivaldi => Some("vivaldi"),
            Self::Chromium => Some("chromium"),
            Self::Opera => Some("opera"),
            Self::Whale => Some("whale"),
        }
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|browser| *browser == self)
            .unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::None)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FontScale {
    Small,
    #[default]
    Medium,
    Large,
}

impl FontScale {
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "小さい",
            Self::Medium => "標準",
            Self::Large => "大きい",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|scale| *scale == self)
            .unwrap_or(1)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Medium)
    }

    pub fn px(self) -> f32 {
        match self {
            Self::Small => 14.0,
            Self::Medium => 16.0,
            Self::Large => 18.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShuffleInterval {
    OneMinute,
    FiveMinutes,
    FifteenMinutes,
    ThirtyMinutes,
    #[default]
    OneHour,
    FourHours,
    TwelveHours,
    OneDay,
}

impl ShuffleInterval {
    pub const ALL: [Self; 8] = [
        Self::OneMinute,
        Self::FiveMinutes,
        Self::FifteenMinutes,
        Self::ThirtyMinutes,
        Self::OneHour,
        Self::FourHours,
        Self::TwelveHours,
        Self::OneDay,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::OneMinute => "1分ごと",
            Self::FiveMinutes => "5分ごと",
            Self::FifteenMinutes => "15分ごと",
            Self::ThirtyMinutes => "30分ごと",
            Self::OneHour => "1時間ごと",
            Self::FourHours => "4時間ごと",
            Self::TwelveHours => "12時間ごと",
            Self::OneDay => "1日ごと",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|interval| *interval == self)
            .unwrap_or(4)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::OneHour)
    }

    pub fn duration(self) -> std::time::Duration {
        use std::time::Duration;

        match self {
            Self::OneMinute => Duration::from_secs(60),
            Self::FiveMinutes => Duration::from_secs(5 * 60),
            Self::FifteenMinutes => Duration::from_secs(15 * 60),
            Self::ThirtyMinutes => Duration::from_secs(30 * 60),
            Self::OneHour => Duration::from_secs(60 * 60),
            Self::FourHours => Duration::from_secs(4 * 60 * 60),
            Self::TwelveHours => Duration::from_secs(12 * 60 * 60),
            Self::OneDay => Duration::from_secs(24 * 60 * 60),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WallpaperSource {
    User(PathBuf),
}

fn default_quality_index() -> usize {
    DEFAULT_QUALITY.index()
}

fn default_audio_index() -> usize {
    DEFAULT_AUDIO.index()
}

fn default_container_index() -> usize {
    DEFAULT_CONTAINER.index()
}

fn default_video_codec_index() -> usize {
    DEFAULT_VIDEO_CODEC.index()
}

fn default_audio_container_index() -> usize {
    DEFAULT_AUDIO_CONTAINER.index()
}

fn default_audio_codec_index() -> usize {
    DEFAULT_AUDIO_CODEC.index()
}

fn default_video_codec_priority() -> Vec<usize> {
    (0..7).collect()
}

fn default_audio_codec_priority() -> Vec<usize> {
    (0..7).collect()
}

/// かんたんダウンロード画面の前回の入力・選択値。
/// 項目が無い場合はダウンロード初期値を使う。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickDownloadSettings {
    pub url: String,
    pub destination: Option<String>,
    pub quality_index: Option<usize>,
    pub audio_index: Option<usize>,
    pub container_index: Option<usize>,
    pub video_codec_preset_index: Option<usize>,
    pub audio_container_index: Option<usize>,
    pub audio_codec_preset_index: Option<usize>,
    pub details_open: Option<bool>,
}

/// 前回表示していたウィンドウのサイズ。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: f32,
    pub height: f32,
}

impl WindowSize {
    pub fn sanitized(
        self,
        min_width: f32,
        min_height: f32,
        max_width: f32,
        max_height: f32,
        fallback_width: f32,
        fallback_height: f32,
    ) -> Self {
        let width = if self.width.is_finite() {
            self.width
        } else {
            fallback_width
        };
        let height = if self.height.is_finite() {
            self.height
        } else {
            fallback_height
        };
        Self {
            width: width.clamp(min_width, max_width),
            height: height.clamp(min_height, max_height),
        }
    }
}

/// 設定ファイル。存在しない、または壊れている場合は既定値を使う。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub notify_on_complete: bool,
    pub play_sound: bool,
    pub success_sound: Option<String>,
    pub success_random: bool,
    pub success_sound_folder: Option<String>,
    pub error_sound: Option<String>,
    pub error_random: bool,
    pub error_sound_folder: Option<String>,
    pub appearance: AppearanceMode,
    pub language: Language,
    pub font_scale: FontScale,
    pub wallpaper: Option<String>,
    pub wallpaper_random: bool,
    pub wallpaper_interval: ShuffleInterval,
    pub wallpaper_opacity: f32,
    pub wallpaper_folder: Option<String>,
    pub background_color: Option<String>,
    pub filename_template: String,
    pub destinations: Vec<String>,
    // 既存の設定ファイルとの互換性のため、選択肢は安定した配列インデックスで保存する。
    #[serde(default = "default_quality_index")]
    pub quality_index: usize,
    #[serde(default = "default_audio_index")]
    pub audio_index: usize,
    #[serde(default = "default_container_index")]
    pub container_index: usize,
    #[serde(default = "default_video_codec_index")]
    pub video_codec_index: usize,
    #[serde(default)]
    pub video_codec_preset_index: usize,
    #[serde(default = "default_video_codec_priority")]
    pub video_codec_custom_priority: Vec<usize>,
    #[serde(default = "default_audio_container_index")]
    pub audio_container_index: usize,
    #[serde(default = "default_audio_codec_index")]
    pub audio_codec_index: usize,
    #[serde(default)]
    pub audio_codec_preset_index: usize,
    #[serde(default = "default_audio_codec_priority")]
    pub audio_codec_custom_priority: Vec<usize>,
    pub retries: usize,
    pub cookies_from_browser: CookieBrowser,
    pub window_size: Option<WindowSize>,
    pub quick_download: QuickDownloadSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            notify_on_complete: true,
            play_sound: false,
            success_sound: None,
            success_random: false,
            success_sound_folder: None,
            error_sound: None,
            error_random: false,
            error_sound_folder: None,
            appearance: AppearanceMode::Auto,
            language: Language::default(),
            font_scale: FontScale::default(),
            wallpaper: None,
            wallpaper_random: false,
            wallpaper_interval: ShuffleInterval::default(),
            wallpaper_opacity: 1.0,
            wallpaper_folder: None,
            background_color: None,
            filename_template: DEFAULT_FILENAME_TEMPLATE.to_string(),
            destinations: Vec::new(),
            quality_index: default_quality_index(),
            audio_index: default_audio_index(),
            container_index: default_container_index(),
            video_codec_index: default_video_codec_index(),
            video_codec_preset_index: 0,
            video_codec_custom_priority: default_video_codec_priority(),
            audio_container_index: default_audio_container_index(),
            audio_codec_index: default_audio_codec_index(),
            audio_codec_preset_index: 0,
            audio_codec_custom_priority: default_audio_codec_priority(),
            retries: 3,
            cookies_from_browser: CookieBrowser::None,
            window_size: None,
            quick_download: QuickDownloadSettings::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_browser_maps_to_yt_dlp_values() {
        assert_eq!(
            AppSettings::default().cookies_from_browser,
            CookieBrowser::None
        );
        assert_eq!(CookieBrowser::None.yt_dlp_value(), None);
        assert_eq!(CookieBrowser::Chrome.yt_dlp_value(), Some("chrome"));
        assert_eq!(CookieBrowser::Safari.yt_dlp_value(), Some("safari"));
        for browser in CookieBrowser::ALL {
            assert_eq!(CookieBrowser::from_index(browser.index()), browser);
        }
    }

    #[test]
    fn shuffle_intervals_have_expected_durations() {
        use std::time::Duration;

        assert_eq!(
            ShuffleInterval::OneMinute.duration(),
            Duration::from_secs(60)
        );
        assert_eq!(
            ShuffleInterval::FiveMinutes.duration(),
            Duration::from_secs(5 * 60)
        );
        assert_eq!(
            ShuffleInterval::OneHour.duration(),
            Duration::from_secs(60 * 60)
        );
        assert_eq!(
            ShuffleInterval::OneDay.duration(),
            Duration::from_secs(24 * 60 * 60)
        );
    }

    #[test]
    fn settings_round_trip_through_json() {
        let settings = AppSettings {
            appearance: AppearanceMode::Dark,
            font_scale: FontScale::Large,
            play_sound: true,
            success_random: true,
            success_sound_folder: Some("/tmp/success-sounds".into()),
            error_sound_folder: Some("/tmp/error-sounds".into()),
            wallpaper: Some("user:/tmp/wallpaper.jpg".into()),
            wallpaper_opacity: 0.5,
            background_color: Some("#1E1E1E".into()),
            filename_template: "custom-${title}.${ext}".into(),
            destinations: vec!["/tmp/a".into(), "/tmp/b".into()],
            quality_index: 2,
            audio_index: 1,
            container_index: 1,
            window_size: Some(WindowSize {
                width: 1440.0,
                height: 900.0,
            }),
            ..AppSettings::default()
        };

        let json = serde_json::to_string(&settings).expect("serialize settings");
        let restored: AppSettings = serde_json::from_str(&json).expect("deserialize settings");

        assert_eq!(restored.appearance, AppearanceMode::Dark);
        assert_eq!(restored.font_scale, FontScale::Large);
        assert!(restored.play_sound);
        assert!(restored.success_random);
        assert_eq!(
            restored.success_sound_folder.as_deref(),
            Some("/tmp/success-sounds")
        );
        assert_eq!(
            restored.error_sound_folder.as_deref(),
            Some("/tmp/error-sounds")
        );
        assert_eq!(
            restored.wallpaper.as_deref(),
            Some("user:/tmp/wallpaper.jpg")
        );
        assert_eq!(restored.wallpaper_opacity, 0.5);
        assert_eq!(restored.background_color.as_deref(), Some("#1E1E1E"));
        assert_eq!(restored.filename_template, "custom-${title}.${ext}");
        assert_eq!(restored.destinations, vec!["/tmp/a", "/tmp/b"]);
        assert_eq!(restored.quality_index, 2);
        assert_eq!(restored.audio_index, 1);
        assert_eq!(restored.container_index, 1);
        assert_eq!(
            restored.window_size,
            Some(WindowSize {
                width: 1440.0,
                height: 900.0,
            })
        );
    }

    #[test]
    fn quick_download_settings_round_trip_and_missing_defaults() {
        let settings = AppSettings {
            quick_download: QuickDownloadSettings {
                url: "https://example.com/video".into(),
                destination: Some("/tmp/destination".into()),
                quality_index: Some(2),
                audio_index: Some(1),
                container_index: Some(1),
                video_codec_preset_index: Some(2),
                audio_container_index: Some(3),
                audio_codec_preset_index: Some(4),
                details_open: Some(false),
            },
            ..AppSettings::default()
        };
        let json = serde_json::to_string(&settings).expect("serialize settings");
        let restored: AppSettings = serde_json::from_str(&json).expect("deserialize settings");
        assert_eq!(restored.quick_download, settings.quick_download);

        let missing: AppSettings =
            serde_json::from_str("{}").expect("deserialize settings without quick download");
        assert_eq!(missing.quick_download, QuickDownloadSettings::default());
    }

    #[test]
    fn saved_window_size_is_restored() {
        let size = WindowSize {
            width: 1440.0,
            height: 900.0,
        }
        .sanitized(1120.0, 700.0, 7680.0, 4320.0, 1280.0, 820.0);

        assert_eq!(
            size,
            WindowSize {
                width: 1440.0,
                height: 900.0,
            }
        );
    }

    #[test]
    fn invalid_window_size_falls_back_and_undersized_values_are_clamped() {
        let size = WindowSize {
            width: 800.0,
            height: f32::NAN,
        }
        .sanitized(1120.0, 700.0, 7680.0, 4320.0, 1280.0, 820.0);

        assert_eq!(
            size,
            WindowSize {
                width: 1120.0,
                height: 820.0,
            }
        );
    }

    #[test]
    fn oversized_window_size_is_clamped() {
        let size = WindowSize {
            width: 1.0e30,
            height: 900.0,
        }
        .sanitized(1120.0, 700.0, 7680.0, 4320.0, 1280.0, 820.0);

        assert_eq!(
            size,
            WindowSize {
                width: 7680.0,
                height: 900.0,
            }
        );
    }

    #[test]
    fn missing_download_defaults_keep_their_initial_values() {
        let settings: AppSettings =
            serde_json::from_str("{}").expect("deserialize settings without download defaults");

        assert_eq!(settings.quality_index, default_quality_index());
        assert_eq!(settings.audio_index, default_audio_index());
        assert_eq!(settings.container_index, default_container_index());
        assert_eq!(
            crate::domain::download::Quality::from_index(settings.quality_index),
            DEFAULT_QUALITY
        );
        assert_eq!(
            crate::domain::download::AudioQuality::from_index(settings.audio_index),
            DEFAULT_AUDIO
        );
        assert_eq!(
            crate::domain::download::Container::from_index(settings.container_index),
            DEFAULT_CONTAINER
        );
        assert_eq!(
            crate::domain::download::audio_container_from_index(settings.audio_container_index),
            DEFAULT_AUDIO_CONTAINER
        );
    }

    #[test]
    fn partial_settings_keep_missing_download_defaults() {
        let settings: AppSettings = serde_json::from_str(r#"{"container_index": 1}"#)
            .expect("deserialize partial settings");

        assert_eq!(settings.quality_index, default_quality_index());
        assert_eq!(settings.audio_index, default_audio_index());
        assert_eq!(settings.container_index, 1);
    }

    #[test]
    fn download_default_indices_remain_stable() {
        assert_eq!(crate::domain::download::Quality::P1080.index(), 1);
        assert_eq!(crate::domain::download::AudioQuality::Best.index(), 0);
        assert_eq!(crate::domain::download::Container::Mp4.index(), 0);
        assert_eq!(crate::domain::download::Container::M4a.index(), 3);
    }
}
