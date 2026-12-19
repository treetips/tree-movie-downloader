//! ダウンロードキューの状態と状態遷移。

use crate::tf;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use jiff::ZonedDateTime;

use crate::application::session::{SessionItem, SessionSnapshot};
use crate::application::settings::{decode_audio_priority, decode_video_priority};
use crate::domain::download::{
    AudioCodec, AudioQuality, Container, DownloadSettings, IDLE_TIMEOUT_MESSAGE, ItemStatus,
    Quality, Site, UNKNOWN_PROGRESS, VideoCodec, audio_container_from_index, compact_url,
    height_from_output_name, is_http_url, nonempty_metadata,
};

#[cfg(test)]
use crate::domain::download::{
    DEFAULT_AUDIO_CODEC, DEFAULT_AUDIO_CODEC_PRIORITY, DEFAULT_AUDIO_CONTAINER,
    DEFAULT_VIDEO_CODEC, DEFAULT_VIDEO_CODEC_PRIORITY,
};

const LOG_LIMIT: usize = 200;

/// キュー項目へ映像コーデックのプリセットを反映する。
/// スカラーのコーデックは優先順位の先頭に合わせる。
fn apply_video_preset(
    item: &mut QueueItem,
    _preset_index: usize,
    priority: [VideoCodec; 7],
    _custom: &[usize],
) {
    item.video_codec = priority[0];
    item.video_codec_priority = priority;
}

/// キュー項目へ音声コーデックのプリセットを反映する。
fn apply_audio_preset(
    item: &mut QueueItem,
    _preset_index: usize,
    priority: [AudioCodec; 7],
    _custom: &[usize],
) {
    item.audio_codec = priority[0];
    item.audio_codec_priority = priority;
}

/// キューの1項目。
///
/// タイトル・サムネイルはyt-dlpの結果から取得し、URLを表示上のフォールバックとする。
#[derive(Clone)]
pub struct QueueItem {
    id: u64,
    url: Arc<str>,
    site: Site,
    destination: Arc<str>,
    status: ItemStatus,
    progress: f32,
    downloaded: Arc<str>,
    total: Arc<str>,
    eta: Option<Arc<str>>,
    quality: Quality,
    audio: AudioQuality,
    container: Container,
    video_codec: VideoCodec,
    video_codec_priority: [VideoCodec; 7],
    audio_container: Container,
    audio_codec: AudioCodec,
    audio_codec_priority: [AudioCodec; 7],
    attempts: usize,
    error: Option<Arc<str>>,
    timed_out: bool,
    output_path: Option<Arc<str>>,
    actual_height: Option<u32>,
    partial_path: Option<Arc<str>>,
    title: Option<Arc<str>>,
    thumbnail_url: Option<Arc<str>>,
    single_item: bool,
}

impl QueueItem {
    #[allow(clippy::too_many_arguments)]
    fn new(
        id: u64,
        url: impl Into<Arc<str>>,
        quality: Quality,
        audio: AudioQuality,
        container: Container,
        video_codec: VideoCodec,
        video_codec_priority: [VideoCodec; 7],
        audio_container: Container,
        audio_codec: AudioCodec,
        audio_codec_priority: [AudioCodec; 7],
        destination: impl Into<Arc<str>>,
    ) -> Self {
        let url = url.into();
        let site = Site::from_url(&url);
        Self {
            id,
            url,
            site,
            destination: destination.into(),
            status: ItemStatus::Queued,
            progress: 0.0,
            downloaded: UNKNOWN_PROGRESS.into(),
            total: UNKNOWN_PROGRESS.into(),
            eta: None,
            quality,
            audio,
            container: container.for_quality(quality),
            video_codec,
            video_codec_priority,
            audio_container,
            audio_codec,
            audio_codec_priority,
            attempts: 0,
            error: None,
            timed_out: false,
            output_path: None,
            actual_height: None,
            partial_path: None,
            title: None,
            thumbnail_url: None,
            single_item: false,
        }
    }

    fn single(mut self) -> Self {
        self.single_item = true;
        self
    }

    #[cfg(test)]
    fn with_status(
        mut self,
        status: ItemStatus,
        progress: f32,
        downloaded: impl Into<Arc<str>>,
        total: impl Into<Arc<str>>,
    ) -> Self {
        self.status = status;
        self.progress = progress;
        self.downloaded = downloaded.into();
        self.total = total.into();
        self
    }

    #[cfg(test)]
    fn with_error(mut self, error: impl Into<Arc<str>>, attempts: usize) -> Self {
        self.error = Some(error.into());
        self.attempts = attempts;
        self
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn url(&self) -> &Arc<str> {
        &self.url
    }

    pub fn site(&self) -> Site {
        self.site
    }

    pub fn destination(&self) -> &Arc<str> {
        &self.destination
    }

    pub fn status(&self) -> ItemStatus {
        self.status
    }

    pub fn progress(&self) -> f32 {
        self.progress
    }

    pub fn downloaded(&self) -> &Arc<str> {
        &self.downloaded
    }

    pub fn total(&self) -> &Arc<str> {
        &self.total
    }

    pub fn eta(&self) -> Option<&Arc<str>> {
        self.eta.as_ref()
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }

    pub fn audio(&self) -> AudioQuality {
        self.audio
    }

    pub fn container(&self) -> Container {
        self.container
    }

    pub fn video_codec(&self) -> VideoCodec {
        self.video_codec
    }

    pub fn video_codec_priority(&self) -> &[VideoCodec; 7] {
        &self.video_codec_priority
    }

    pub fn audio_container(&self) -> Container {
        self.audio_container
    }

    pub fn audio_codec(&self) -> AudioCodec {
        self.audio_codec
    }

    pub fn audio_codec_priority(&self) -> &[AudioCodec; 7] {
        &self.audio_codec_priority
    }

    pub fn attempts(&self) -> usize {
        self.attempts
    }

    pub fn timed_out(&self) -> bool {
        self.timed_out
    }

    pub fn error(&self) -> Option<&Arc<str>> {
        self.error.as_ref()
    }

    pub fn output_path(&self) -> Option<&str> {
        if matches!(self.status, ItemStatus::Completed | ItemStatus::Skipped) {
            self.output_path.as_deref()
        } else {
            None
        }
    }

    /// 実際の映像の高さ。完了・スキップ後にだけ表示する。
    ///
    /// yt-dlp から取得できない場合は、ファイル名に含まれる幅x高さ表記から推定する。
    pub fn actual_height(&self) -> Option<u32> {
        if !matches!(self.status, ItemStatus::Completed | ItemStatus::Skipped) {
            return None;
        }
        self.actual_height.or_else(|| {
            let path = self.output_path.as_deref()?;
            let name = Path::new(path).file_name()?.to_str()?;
            height_from_output_name(name)
        })
    }

    /// 実際の出力ファイルの拡張子から解決したコンテナ。
    pub fn actual_container(&self) -> Option<Container> {
        self.actual_container_label()
            .and_then(Container::from_extension)
    }

    /// 実際の出力ファイルの拡張子。対応するコンテナがない形式もそのまま表示する。
    pub fn actual_container_label(&self) -> Option<&str> {
        if !matches!(self.status, ItemStatus::Completed | ItemStatus::Skipped) {
            return None;
        }
        Path::new(self.output_path.as_deref()?)
            .extension()
            .and_then(|extension| extension.to_str())
            .filter(|extension| !extension.is_empty())
    }

    pub fn title(&self) -> Option<&Arc<str>> {
        if matches!(self.status, ItemStatus::Completed | ItemStatus::Skipped) {
            self.title.as_ref()
        } else {
            None
        }
    }

    pub(crate) fn thumbnail_url(&self) -> Option<&str> {
        self.thumbnail_url.as_deref()
    }

    fn clear_result_metadata(&mut self) {
        self.title = None;
        self.thumbnail_url = None;
        self.actual_height = None;
    }

    // timed_out は再試行へ戻すときも維持し、次回開始時に強制再開へ引き継ぐ。
    fn reset_for_retry(&mut self) {
        self.status = ItemStatus::Queued;
        self.progress = 0.0;
        self.attempts = 0;
        self.error = None;
        self.eta = None;
        self.output_path = None;
        self.downloaded = UNKNOWN_PROGRESS.into();
        self.total = UNKNOWN_PROGRESS.into();
        self.clear_result_metadata();
    }

    pub fn is_single_item(&self) -> bool {
        self.single_item
    }

    pub fn is_total_unknown(&self) -> bool {
        self.total.as_ref() == UNKNOWN_PROGRESS
    }

    pub fn is_downloaded_unknown(&self) -> bool {
        self.downloaded.as_ref() == UNKNOWN_PROGRESS
    }
}

/// ログの重要度。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

/// ログパネルの1行。
#[derive(Clone)]
pub struct LogEntry {
    time: Arc<str>,
    level: LogLevel,
    site: Option<Site>,
    message: Arc<str>,
}

impl LogEntry {
    pub fn time(&self) -> &Arc<str> {
        &self.time
    }

    pub fn level(&self) -> LogLevel {
        self.level
    }

    pub fn message(&self) -> &Arc<str> {
        &self.message
    }
}
/// キュー、設定、ログをまとめて保持する。
pub struct Queue {
    items: Vec<QueueItem>,
    settings: DownloadSettings,
    destinations: Vec<String>,
    default_destination: String,
    logs: Vec<LogEntry>,
    next_id: u64,
}

/// yt-dlp が無出力のままタイムアウトしたエラーか。
fn is_timeout_error(error: &str) -> bool {
    error.contains(IDLE_TIMEOUT_MESSAGE)
}

impl Queue {
    /// 空のキューを作る。既定の保存先は Composition Root から渡す。
    pub fn new(default_destination: String) -> Self {
        Self {
            items: Vec::new(),
            settings: DownloadSettings::default(),
            destinations: vec![default_destination.clone()],
            default_destination,
            logs: Vec::new(),
            next_id: 1,
        }
    }

    /// テストでキューとログの状態を再現するためのダミーデータ。
    #[cfg(test)]
    pub fn demo(default_destination: String) -> Self {
        let items = vec![
            QueueItem::new(
                1,
                "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
                Quality::P1080,
                AudioQuality::Best,
                Container::Mkv,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                default_destination.clone(),
            )
            .with_status(ItemStatus::Completed, 100.0, "1.2 GB", "1.2 GB"),
            QueueItem::new(
                2,
                "https://www.youtube.com/watch?v=8jPQjjsBbIc",
                Quality::P1080,
                AudioQuality::Best,
                Container::Mp4,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                default_destination.clone(),
            )
            .with_status(ItemStatus::Completed, 100.0, "1.1 GB", "1.1 GB"),
            QueueItem::new(
                3,
                "https://www.youtube.com/@BlenderStudio",
                Quality::P720,
                AudioQuality::Best,
                Container::Mkv,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                default_destination.clone(),
            )
            .with_status(ItemStatus::Skipped, 0.0, UNKNOWN_PROGRESS, UNKNOWN_PROGRESS),
            QueueItem::new(
                4,
                "https://x.com/example/status/1840000000000000000",
                Quality::P1080,
                AudioQuality::Best,
                Container::Mp4,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                default_destination.clone(),
            )
            .with_status(ItemStatus::Completed, 100.0, "820 MB", "820 MB"),
            QueueItem::new(
                5,
                "https://x.com/example/status/1840000000000000001",
                Quality::P720,
                AudioQuality::Best,
                Container::Mkv,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                default_destination.clone(),
            )
            .with_status(ItemStatus::Skipped, 0.0, UNKNOWN_PROGRESS, UNKNOWN_PROGRESS),
            QueueItem::new(
                6,
                "https://www.twitch.tv/videos/2233445566",
                Quality::P720,
                AudioQuality::Kbps128,
                Container::Mkv,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                default_destination.clone(),
            )
            .with_status(ItemStatus::Completed, 100.0, "340 MB", "340 MB"),
            QueueItem::new(
                7,
                "https://www.twitch.tv/example_channel",
                Quality::P720,
                AudioQuality::Best,
                Container::Mkv,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                default_destination.clone(),
            )
            .with_status(ItemStatus::Completed, 100.0, "1.9 GB", "1.9 GB"),
            QueueItem::new(
                8,
                "https://vimeo.com/987654321",
                Quality::P1080,
                AudioQuality::Kbps192,
                Container::Mp4,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                default_destination.clone(),
            )
            .with_status(ItemStatus::Failed, 38.0, "512 MB", "1.3 GB")
            .with_error("HTTP 429: Too Many Requests", 3),
            QueueItem::new(
                9,
                "https://www.dailymotion.com/video/x123",
                Quality::AudioOnly,
                AudioQuality::Best,
                Container::Webm,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                default_destination.clone(),
            )
            .with_status(ItemStatus::Skipped, 0.0, UNKNOWN_PROGRESS, UNKNOWN_PROGRESS),
        ];

        let mut model = Self {
            items,
            settings: DownloadSettings::default(),
            destinations: vec![default_destination.clone()],
            default_destination,
            logs: Vec::new(),
            next_id: 10,
        };
        model.demo_logs();
        model
    }

    #[cfg(test)]
    fn demo_logs(&mut self) {
        let logs = [
            (
                "12:34:56",
                LogLevel::Info,
                "キューを開始しました（サイトごとに1件ずつ処理）",
            ),
            ("12:34:57", LogLevel::Info, "[1/7] aqz-KE-bpKQ の取得を開始"),
            (
                "12:35:02",
                LogLevel::Info,
                "[YouTube] 1080p / mkv / 最高音質 を選択しました",
            ),
            (
                "12:35:06",
                LogLevel::Info,
                "[X] 1080p / mp4 / 最高音質 を選択しました",
            ),
            (
                "12:35:10",
                LogLevel::Warn,
                "[YouTube] レート制限を検出しました。10秒後に再試行します（1/3）",
            ),
            ("12:35:20", LogLevel::Info, "[1/7] 再開しました"),
            (
                "12:35:28",
                LogLevel::Error,
                "[Vimeo] HTTP 429: Too Many Requests",
            ),
            (
                "12:35:29",
                LogLevel::Info,
                "[Vimeo] リトライ回数の上限に達したため、次の項目へ進みます",
            ),
        ];

        self.logs = logs
            .into_iter()
            .map(|(time, level, message)| {
                let site = if message.contains("[YouTube]") {
                    Some(Site::YouTube)
                } else if message.contains("[X]") {
                    Some(Site::X)
                } else if message.contains("[Twitch]") {
                    Some(Site::Twitch)
                } else if message.contains("[Vimeo]") {
                    Some(Site::Other)
                } else {
                    None
                };
                LogEntry {
                    time: time.into(),
                    level,
                    site,
                    message: message.into(),
                }
            })
            .collect();
    }

    pub fn items(&self) -> &[QueueItem] {
        &self.items
    }

    pub fn item(&self, id: u64) -> Option<&QueueItem> {
        self.items.iter().find(|item| item.id == id)
    }

    pub fn has_url(&self, url: &str) -> bool {
        let url = url.trim();
        self.items.iter().any(|item| item.url().as_ref() == url)
    }

    pub fn settings(&self) -> &DownloadSettings {
        &self.settings
    }

    pub fn destinations(&self) -> &[String] {
        &self.destinations
    }

    pub fn default_destination(&self) -> String {
        self.destinations
            .first()
            .cloned()
            .unwrap_or_else(|| self.default_destination.clone())
    }

    pub fn set_destinations(&mut self, destinations: Vec<String>) {
        let mut normalized = vec![self.default_destination.clone()];
        for destination in destinations {
            let destination = destination.trim().to_string();
            if !destination.is_empty() && !normalized.contains(&destination) {
                normalized.push(destination);
            }
        }
        self.destinations = normalized;
    }

    /// 現在のキュー状態を保存用スナップショットにする。
    pub fn snapshot(&self) -> SessionSnapshot {
        SessionSnapshot {
            version: 1,
            dialog: None,
            destinations: self.destinations.clone(),
            items: self
                .items
                .iter()
                .map(|item| SessionItem {
                    url: item.url.to_string(),
                    destination: item.destination.to_string(),
                    status: item.status.index(),
                    progress: item.progress,
                    downloaded: item.downloaded.to_string(),
                    total: item.total.to_string(),
                    quality: item.quality.index(),
                    audio: item.audio.index(),
                    container: item.container.index(),
                    video_codec: item.video_codec.index(),
                    video_priority: item
                        .video_codec_priority
                        .iter()
                        .map(|codec| codec.index())
                        .collect(),
                    audio_container: item.audio_container.index(),
                    audio_codec: item.audio_codec.index(),
                    audio_priority: item
                        .audio_codec_priority
                        .iter()
                        .map(|codec| codec.index())
                        .collect(),
                    attempts: item.attempts,
                    error: item.error.as_ref().map(|error| error.to_string()),
                    timed_out: item.timed_out,
                    output_path: item.output_path.as_ref().map(|path| path.to_string()),
                    partial_path: item.partial_path.as_ref().map(|path| path.to_string()),
                    actual_height: item.actual_height,
                    title: item.title.as_ref().map(|title| title.to_string()),
                    thumbnail_url: item.thumbnail_url.as_ref().map(|url| url.to_string()),
                    single_item: item.single_item,
                })
                .collect(),
        }
    }

    /// 保存されたスナップショットからキューを復元する。
    ///
    /// 前回取得中だった項目は一時停止として復元し、項目IDは振り直す。
    pub fn restore(&mut self, snapshot: &SessionSnapshot) {
        // 保存形式のバージョンが一致しない場合は復元しない。
        if snapshot.version != 1 {
            return;
        }
        if !snapshot.destinations.is_empty() {
            self.destinations = snapshot.destinations.clone();
        }
        self.items.clear();
        for entry in &snapshot.items {
            if entry.url.trim().is_empty() {
                continue;
            }
            let id = self.next_id;
            self.next_id += 1;
            let video_priority = decode_video_priority(&entry.video_priority);
            let audio_priority = decode_audio_priority(&entry.audio_priority);
            let mut item = QueueItem::new(
                id,
                entry.url.clone(),
                Quality::from_index(entry.quality),
                AudioQuality::from_index(entry.audio),
                Container::from_index(entry.container),
                VideoCodec::from_index(entry.video_codec),
                video_priority,
                audio_container_from_index(entry.audio_container),
                AudioCodec::from_index(entry.audio_codec),
                audio_priority,
                entry.destination.clone(),
            );
            item.status = match ItemStatus::from_index(entry.status) {
                ItemStatus::Downloading => ItemStatus::Paused,
                status => status,
            };
            item.progress = entry.progress.clamp(0.0, 100.0);
            item.downloaded = if entry.downloaded.is_empty() {
                UNKNOWN_PROGRESS.into()
            } else {
                entry.downloaded.clone().into()
            };
            item.total = if entry.total.is_empty() {
                UNKNOWN_PROGRESS.into()
            } else {
                entry.total.clone().into()
            };
            item.attempts = entry.attempts;
            item.error = entry.error.as_ref().map(|error| Arc::from(error.as_str()));
            item.timed_out = entry.timed_out;
            item.output_path = entry
                .output_path
                .as_ref()
                .map(|path| Arc::from(path.as_str()));
            item.partial_path = entry
                .partial_path
                .as_ref()
                .map(|path| Arc::from(path.as_str()));
            item.actual_height = entry.actual_height;
            item.title = entry.title.as_ref().map(|title| Arc::from(title.as_str()));
            item.thumbnail_url = entry
                .thumbnail_url
                .as_ref()
                .map(|url| Arc::from(url.as_str()));
            item.single_item = entry.single_item;
            self.items.push(item);
        }
    }
    pub fn set_quality(&mut self, quality: Quality) {
        self.settings.set_quality(quality);
    }

    pub fn set_audio(&mut self, audio: AudioQuality) {
        self.settings.set_audio(audio);
    }

    pub fn set_container(&mut self, container: Container) {
        self.settings.set_container(container);
    }

    pub fn set_video_codec(&mut self, video_codec: VideoCodec) {
        self.settings.set_video_codec(video_codec);
    }

    pub fn set_video_codec_priority(&mut self, priority: [VideoCodec; 7]) {
        self.settings.set_video_codec_priority(priority);
    }

    pub fn set_video_codec_preset(
        &mut self,
        index: usize,
        priority: [VideoCodec; 7],
        custom: &[usize],
    ) {
        self.settings
            .set_video_codec_preset(index, priority, custom);
    }

    pub fn set_audio_container(&mut self, audio_container: Container) {
        self.settings.set_audio_container(audio_container);
    }

    pub fn set_audio_codec(&mut self, audio_codec: AudioCodec) {
        self.settings.set_audio_codec(audio_codec);
    }

    pub fn set_audio_codec_priority(&mut self, priority: [AudioCodec; 7]) {
        self.settings.set_audio_codec_priority(priority);
    }

    pub fn set_audio_codec_preset(
        &mut self,
        index: usize,
        priority: [AudioCodec; 7],
        custom: &[usize],
    ) {
        self.settings
            .set_audio_codec_preset(index, priority, custom);
    }

    pub fn set_retries(&mut self, retries: usize) {
        self.settings.set_retries(retries);
    }

    /// URLごとの画質を変更する。開始済みの項目は変更しない。
    pub fn set_item_quality(&mut self, id: u64, quality: Quality) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.id == id && item.status == ItemStatus::Queued)
        {
            item.quality = quality;
            item.container = item.container.for_quality(quality);
        }
    }

    /// URLごとのコンテナを変更する。開始済みの項目は変更しない。
    pub fn set_item_container(&mut self, id: u64, container: Container) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.id == id && item.status == ItemStatus::Queued)
        {
            item.container = container.for_quality(item.quality);
        }
    }

    /// URLごとの音質を変更する。開始済みの項目は変更しない。
    #[allow(dead_code)]
    pub fn set_item_audio(&mut self, id: u64, audio: AudioQuality) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.id == id && item.status == ItemStatus::Queued)
        {
            item.audio = audio;
        }
    }

    /// URLごとの映像コーデックをプリセットで変更する。開始済みの項目は変更しない。
    pub fn set_item_video_preset(
        &mut self,
        id: u64,
        preset_index: usize,
        priority: [VideoCodec; 7],
        custom: &[usize],
    ) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.id == id && item.status == ItemStatus::Queued)
        {
            apply_video_preset(item, preset_index, priority, custom);
        }
    }

    /// URLごとの音声コーデックをプリセットで変更する。開始済みの項目は変更しない。
    pub fn set_item_audio_preset(
        &mut self,
        id: u64,
        preset_index: usize,
        priority: [AudioCodec; 7],
        custom: &[usize],
    ) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.id == id && item.status == ItemStatus::Queued)
        {
            apply_audio_preset(item, preset_index, priority, custom);
        }
    }

    /// URLごとの音声コンテナを変更する。開始済みの項目は変更しない。
    pub fn set_item_audio_container(&mut self, id: u64, audio_container: Container) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.id == id && item.status == ItemStatus::Queued)
        {
            item.audio_container = audio_container;
        }
    }

    /// URLごとの保存先を変更する。開始済みの項目は変更しない。
    pub fn set_item_destination(&mut self, id: u64, destination: &str) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.id == id && item.status == ItemStatus::Queued)
        {
            item.destination = destination.to_string().into();
        }
    }

    pub fn set_all_quality_for_site(&mut self, site: Site, quality: Quality) {
        for item in self
            .items
            .iter_mut()
            .filter(|item| item.site == site && item.status == ItemStatus::Queued)
        {
            item.quality = quality;
            item.container = item.container.for_quality(quality);
        }
    }

    #[allow(dead_code)]
    pub fn set_all_audio_for_site(&mut self, site: Site, audio: AudioQuality) {
        for item in self
            .items
            .iter_mut()
            .filter(|item| item.site == site && item.status == ItemStatus::Queued)
        {
            item.audio = audio;
        }
    }

    pub fn set_all_container_for_site(&mut self, site: Site, container: Container) {
        for item in self
            .items
            .iter_mut()
            .filter(|item| item.site == site && item.status == ItemStatus::Queued)
        {
            item.container = container.for_quality(item.quality);
        }
    }

    pub fn set_all_audio_container_for_site(&mut self, site: Site, audio_container: Container) {
        for item in self
            .items
            .iter_mut()
            .filter(|item| item.site == site && item.status == ItemStatus::Queued)
        {
            item.audio_container = audio_container;
        }
    }

    /// サイトの待機中項目へ映像コーデックのプリセットを一括適用する。
    pub fn set_all_video_preset_for_site(
        &mut self,
        site: Site,
        preset_index: usize,
        priority: [VideoCodec; 7],
        custom: &[usize],
    ) {
        for item in self
            .items
            .iter_mut()
            .filter(|item| item.site == site && item.status == ItemStatus::Queued)
        {
            apply_video_preset(item, preset_index, priority, custom);
        }
    }

    /// サイトの待機中項目へ音声コーデックのプリセットを一括適用する。
    pub fn set_all_audio_preset_for_site(
        &mut self,
        site: Site,
        preset_index: usize,
        priority: [AudioCodec; 7],
        custom: &[usize],
    ) {
        for item in self
            .items
            .iter_mut()
            .filter(|item| item.site == site && item.status == ItemStatus::Queued)
        {
            apply_audio_preset(item, preset_index, priority, custom);
        }
    }

    pub fn set_all_destination_for_site(&mut self, site: Site, destination: &str) {
        for item in self
            .items
            .iter_mut()
            .filter(|item| item.site == site && item.status == ItemStatus::Queued)
        {
            item.destination = destination.to_string().into();
        }
    }

    pub fn push_log(&mut self, level: LogLevel, message: impl Into<Arc<str>>) {
        self.push_log_entry(None, level, message);
    }

    pub fn push_log_for_site(&mut self, site: Site, level: LogLevel, message: impl Into<Arc<str>>) {
        self.push_log_entry(Some(site), level, message);
    }

    fn push_log_entry(
        &mut self,
        site: Option<Site>,
        level: LogLevel,
        message: impl Into<Arc<str>>,
    ) {
        let time_of_day = ZonedDateTime::now().time();
        let time = format!(
            "{:02}:{:02}:{:02}",
            time_of_day.hour(),
            time_of_day.minute(),
            time_of_day.second()
        );
        self.logs.push(LogEntry {
            time: time.into(),
            level,
            site,
            message: message.into(),
        });
        if self.logs.len() > LOG_LIMIT {
            let overflow = self.logs.len() - LOG_LIMIT;
            self.logs.drain(0..overflow);
        }
    }

    pub fn logs_for_site(&self, site: Site) -> Vec<LogEntry> {
        self.logs
            .iter()
            .filter(|entry| entry.site == Some(site))
            .cloned()
            .collect()
    }

    /// 指定サイトのログを消す。消した件数を返す。
    pub fn clear_logs_for_site(&mut self, site: Site) -> usize {
        let before = self.logs.len();
        self.logs.retain(|entry| entry.site != Some(site));
        before - self.logs.len()
    }

    pub fn completed_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status == ItemStatus::Completed)
            .count()
    }

    pub fn failed_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status == ItemStatus::Failed)
            .count()
    }

    pub fn skipped_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status == ItemStatus::Skipped)
            .count()
    }

    pub fn overall_progress(&self) -> f32 {
        if self.items.is_empty() {
            return 0.0;
        }

        let sum: f32 = self
            .items
            .iter()
            .map(|item| match item.status {
                ItemStatus::Completed => 100.0,
                ItemStatus::Skipped => 0.0,
                _ => item.progress,
            })
            .sum();
        sum / self.items.len() as f32
    }

    pub fn active_item(&self) -> Option<&QueueItem> {
        self.items
            .iter()
            .find(|item| item.status == ItemStatus::Downloading)
    }

    pub fn active_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.status == ItemStatus::Downloading)
            .count()
    }

    /// 開始できる項目（待機中・一時停止・失敗）があるか。完了・スキップは対象外。
    pub fn has_startable(&self) -> bool {
        self.items.iter().any(|item| item.status.is_startable())
    }

    /// 完了・スキップの項目があるか。
    pub fn has_completed_or_skipped(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.status.is_completed_or_skipped())
    }

    /// 未完了（待機中・一時停止・取得中・失敗）の項目があるか。
    pub fn has_incomplete(&self) -> bool {
        self.items.iter().any(|item| item.status.is_incomplete())
    }

    /// キュー内のすべての項目が終了状態（完了・失敗・スキップ）か。
    pub fn is_finished(&self) -> bool {
        !self.items.is_empty()
            && self.items.iter().all(|item| {
                matches!(
                    item.status,
                    ItemStatus::Completed | ItemStatus::Failed | ItemStatus::Skipped
                )
            })
    }

    /// 開始・一時停止の見た目を切り替える。実際のダウンロードはまだ行わない。
    ///
    /// サイトごとに同時取得は1件までとし、サイトが異なれば同時に取得できる。
    /// 戻り値は、開始後に取得中の項目があるかどうか。
    #[cfg(test)]
    pub fn set_running(&mut self, running: bool) -> bool {
        if running {
            let mut started = false;
            for site in Site::ALL {
                if self
                    .items
                    .iter()
                    .any(|item| item.site == site && item.status == ItemStatus::Downloading)
                {
                    started = true;
                    continue;
                }
                let next = self
                    .items
                    .iter()
                    .position(|item| item.site == site && item.status == ItemStatus::Paused)
                    .or_else(|| {
                        self.items
                            .iter()
                            .position(|item| item.site == site && item.status == ItemStatus::Queued)
                    });
                if let Some(index) = next {
                    self.items[index].status = ItemStatus::Downloading;
                    let label = Site::label(self.items[index].site);
                    let url = compact_url(&self.items[index].url);
                    self.push_log(
                        LogLevel::Info,
                        tf!(
                            "[{}] {} の取得を開始しました（画面確認用の状態）",
                            label,
                            url
                        ),
                    );
                    started = true;
                }
            }
            started
        } else {
            let mut paused = 0;
            for item in &mut self.items {
                if item.status == ItemStatus::Downloading {
                    item.status = ItemStatus::Paused;
                    paused += 1;
                }
            }
            if paused > 0 {
                self.push_log(LogLevel::Info, "キューを一時停止しました");
            }
            false
        }
    }

    /// 画質と音質を指定してURLを追加する。コンテナは共通設定の値を使う。
    ///
    /// `http://` または `https://` で始まる行だけを追加する。
    #[allow(clippy::too_many_arguments)]
    pub fn add_urls_with(
        &mut self,
        text: &str,
        quality: Quality,
        audio: AudioQuality,
        container: Container,
        video_codec: VideoCodec,
        video_codec_priority: [VideoCodec; 7],
        audio_container: Container,
        audio_codec: AudioCodec,
        audio_codec_priority: [AudioCodec; 7],
        destination: &str,
    ) -> usize {
        let urls: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| is_http_url(line))
            .collect();
        let container = container.for_quality(quality);

        let mut added = 0;
        let mut added_sites = Vec::new();
        let mut registered_urls: HashSet<String> = self
            .items
            .iter()
            .map(|item| item.url().to_string())
            .collect();
        for url in urls {
            if !registered_urls.insert(url.to_string()) {
                continue;
            }
            let (_, site) = self.push_url(
                url,
                quality,
                audio,
                container,
                video_codec,
                video_codec_priority,
                audio_container,
                audio_codec,
                audio_codec_priority,
                destination,
                false,
            );
            added_sites.push(site);
            added += 1;
        }

        for site in Site::ALL {
            let count = added_sites.iter().filter(|added| **added == site).count();
            if count > 0 {
                self.push_log_for_site(
                    site,
                    LogLevel::Info,
                    format!(
                        "{count}件をキューに追加しました（画質 {} / 音質 {} / コンテナ {}）",
                        quality.short(),
                        audio.label(),
                        container.label()
                    ),
                );
            }
        }
        added
    }

    /// 動画URLを1件だけ追加し、その項目の識別子を返す。
    #[allow(dead_code)]
    pub fn add_single_url(
        &mut self,
        url: &str,
        quality: Quality,
        audio: AudioQuality,
        container: Container,
        destination: &str,
    ) -> Option<u64> {
        let video_codec = self.settings.video_codec();
        let video_codec_priority = *self.settings.video_codec_priority();
        let audio_container = self.settings.audio_container();
        let audio_codec = self.settings.audio_codec();
        let audio_codec_priority = *self.settings.audio_codec_priority();
        self.add_single_url_with(
            url,
            quality,
            audio,
            container,
            video_codec,
            video_codec_priority,
            audio_container,
            audio_codec,
            audio_codec_priority,
            destination,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_single_url_with(
        &mut self,
        url: &str,
        quality: Quality,
        audio: AudioQuality,
        container: Container,
        video_codec: VideoCodec,
        video_codec_priority: [VideoCodec; 7],
        audio_container: Container,
        audio_codec: AudioCodec,
        audio_codec_priority: [AudioCodec; 7],
        destination: &str,
    ) -> Option<u64> {
        let url = url.trim();
        if !is_http_url(url) || self.has_url(url) {
            return None;
        }
        let container = container.for_quality(quality);
        let (id, site) = self.push_url(
            url,
            quality,
            audio,
            container,
            video_codec,
            video_codec_priority,
            audio_container,
            audio_codec,
            audio_codec_priority,
            destination,
            true,
        );
        self.push_log_for_site(
            site,
            LogLevel::Info,
            format!(
                "1件をキューに追加しました（画質 {} / 音質 {} / コンテナ {}）",
                quality.short(),
                audio.label(),
                container.label()
            ),
        );
        Some(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn replace_completed_single_url(
        &mut self,
        id: u64,
        url: &str,
        quality: Quality,
        audio: AudioQuality,
        container: Container,
        video_codec: VideoCodec,
        video_codec_priority: [VideoCodec; 7],
        audio_container: Container,
        audio_codec: AudioCodec,
        audio_codec_priority: [AudioCodec; 7],
        destination: &str,
    ) -> Option<u64> {
        let url = url.trim();
        if !is_http_url(url) {
            return None;
        }
        let index = self.items.iter().position(|item| {
            item.id == id
                && item.url.as_ref() == url
                && matches!(item.status, ItemStatus::Completed | ItemStatus::Skipped)
        })?;
        self.items.remove(index);

        let container = container.for_quality(quality);
        let (new_id, site) = self.push_url(
            url,
            quality,
            audio,
            container,
            video_codec,
            video_codec_priority,
            audio_container,
            audio_codec,
            audio_codec_priority,
            destination,
            true,
        );
        self.push_log_for_site(
            site,
            LogLevel::Info,
            format!(
                "1件を再ダウンロード用にキューへ追加しました（画質 {} / 音質 {} / コンテナ {}）",
                quality.short(),
                audio.label(),
                container.label()
            ),
        );
        Some(new_id)
    }

    #[allow(clippy::too_many_arguments)]
    fn push_url(
        &mut self,
        url: &str,
        quality: Quality,
        audio: AudioQuality,
        container: Container,
        video_codec: VideoCodec,
        video_codec_priority: [VideoCodec; 7],
        audio_container: Container,
        audio_codec: AudioCodec,
        audio_codec_priority: [AudioCodec; 7],
        destination: &str,
        single_item: bool,
    ) -> (u64, Site) {
        let destination = if destination.trim().is_empty() {
            self.default_destination()
        } else {
            destination.to_string()
        };
        let id = self.next_id;
        self.next_id += 1;
        let mut item = QueueItem::new(
            id,
            url,
            quality,
            audio,
            container,
            video_codec,
            video_codec_priority,
            audio_container,
            audio_codec,
            audio_codec_priority,
            destination,
        );
        if single_item {
            item = item.single();
        }
        let site = item.site;
        self.items.push(item);
        (id, site)
    }

    /// 指定した項目を取得中に切り替える。ほかのサイトや項目は変更しない。
    pub fn take_item_for_site(&mut self, site: Site, id: u64) -> Option<QueueItem> {
        let index = self.items.iter().position(|item| {
            item.id == id
                && item.site == site
                && matches!(item.status, ItemStatus::Paused | ItemStatus::Queued)
        })?;
        Some(self.take_at(index))
    }

    fn take_at(&mut self, index: usize) -> QueueItem {
        let item = &mut self.items[index];
        let resuming = item.status == ItemStatus::Paused;
        item.status = ItemStatus::Downloading;
        item.error = None;
        item.timed_out = false;
        item.eta = None;
        if !resuming {
            item.progress = 0.0;
            item.downloaded = UNKNOWN_PROGRESS.into();
            item.total = UNKNOWN_PROGRESS.into();
            item.partial_path = None;
        }
        item.clear_result_metadata();
        let url = compact_url(&item.url);
        let item = item.clone();
        self.push_log_for_site(
            item.site,
            LogLevel::Info,
            tf!("{} の取得を開始しました", url),
        );
        item
    }

    /// 実行中プロセスを持たない取得中の項目だけを一時停止にする。
    ///
    /// 停止要求済みでプロセスが残っているサイトの項目は、停止イベントが届いた時点で
    /// 一時停止になる。ここで先に一時停止にすると、再開操作が実行中のプロセスと
    /// 競合するため対象にしない。
    pub fn pause_without_active_sites(&mut self, active_sites: &[Site]) -> usize {
        let mut paused = 0;
        for item in &mut self.items {
            if item.status == ItemStatus::Downloading && !active_sites.contains(&item.site) {
                item.status = ItemStatus::Paused;
                item.eta = None;
                paused += 1;
            }
        }
        if paused > 0 {
            self.push_log(LogLevel::Info, "キューを一時停止しました");
        }
        paused
    }

    pub fn pause_site(&mut self, site: Site) {
        for item in self.items.iter_mut().filter(|item| item.site == site) {
            if item.status == ItemStatus::Downloading {
                item.status = ItemStatus::Paused;
                item.eta = None;
            }
        }
    }

    pub fn set_item_progress(
        &mut self,
        id: u64,
        progress: f32,
        downloaded: Arc<str>,
        total: Arc<str>,
        eta: Option<Arc<str>>,
        partial_path: Option<Arc<str>>,
    ) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.progress = progress.clamp(0.0, 100.0);
            item.downloaded = downloaded;
            item.total = total;
            item.eta = eta;
            item.partial_path = partial_path;
        }
    }

    pub fn set_item_metadata(&mut self, id: u64, title: Option<&str>, thumbnail_url: Option<&str>) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.title = nonempty_metadata(title).map(Into::into);
            item.thumbnail_url = nonempty_metadata(thumbnail_url).map(Into::into);
        }
    }

    #[cfg(test)]
    pub fn complete_item(&mut self, id: u64, path: Option<&str>) {
        self.complete_item_with_size(id, path, None, None);
    }

    pub fn complete_item_with_size(
        &mut self,
        id: u64,
        path: Option<&str>,
        size: Option<&str>,
        height: Option<u32>,
    ) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.status = ItemStatus::Completed;
            item.progress = 100.0;
            item.eta = None;
            if let Some(size) = size.filter(|size| !size.is_empty()) {
                item.downloaded = size.into();
                item.total = size.into();
            } else if item.total.as_ref() == UNKNOWN_PROGRESS {
                item.downloaded = "完了".into();
            } else {
                item.downloaded = item.total.clone();
            }
            item.error = None;
            item.timed_out = false;
            item.output_path = path.map(Into::into);
            item.actual_height = height;
            item.partial_path = None;
            let site = item.site;
            let url = compact_url(&item.url);
            item.downloaded = item.downloaded.clone();
            let path = path.unwrap_or("（出力先はyt-dlpのログを確認してください）");
            self.push_log_for_site(
                site,
                LogLevel::Info,
                tf!("[{}] ダウンロード完了: {}", url, path),
            );
        }
    }

    /// 情報ログを、その項目のサイトのログへ記録する。
    pub fn info_item(&mut self, id: u64, message: impl Into<Arc<str>>) {
        let Some(item) = self.items.iter().find(|item| item.id == id) else {
            return;
        };
        let site = item.site;
        let url = compact_url(&item.url);
        self.push_log_for_site(site, LogLevel::Info, format!("[{url}] {}", message.into()));
    }

    /// yt-dlpの警告を、その項目のサイトのログへ記録する。
    pub fn warn_item(&mut self, id: u64, message: impl Into<Arc<str>>) {
        let Some(item) = self.items.iter().find(|item| item.id == id) else {
            return;
        };
        let site = item.site;
        let url = compact_url(&item.url);
        self.push_log_for_site(site, LogLevel::Warn, format!("[{url}] {}", message.into()));
    }

    pub fn fail_item(&mut self, id: u64, error: impl Into<Arc<str>>) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id) {
            item.status = ItemStatus::Failed;
            item.eta = None;
            item.attempts += 1;
            let error = error.into();
            item.timed_out = is_timeout_error(&error);
            item.error = Some(error.clone());
            let site = item.site;
            let url = compact_url(&item.url);
            self.push_log_for_site(site, LogLevel::Error, format!("[{url}] {error}"));
        }
    }

    pub fn pause_item(&mut self, id: u64) {
        if let Some(item) = self.items.iter_mut().find(|item| item.id == id)
            && matches!(item.status, ItemStatus::Downloading | ItemStatus::Queued)
        {
            item.status = ItemStatus::Paused;
            item.eta = None;
        }
    }

    pub fn retry(&mut self, id: u64) {
        let url = if let Some(item) = self.items.iter_mut().find(|item| item.id == id)
            && item.status == ItemStatus::Failed
        {
            let site = item.site;
            item.reset_for_retry();
            Some((site, compact_url(&item.url)))
        } else {
            None
        };
        if let Some((site, url)) = url {
            self.push_log_for_site(
                site,
                LogLevel::Info,
                tf!("[{}] を再試行キューに戻しました", url),
            );
        }
    }

    pub fn retry_failed(&mut self) -> usize {
        let mut retried = 0;
        for item in &mut self.items {
            if item.status == ItemStatus::Failed {
                item.reset_for_retry();
                retried += 1;
            }
        }
        if retried > 0 {
            self.push_log(
                LogLevel::Info,
                tf!("失敗した{}件を再試行キューに戻しました", retried),
            );
        }
        retried
    }

    pub fn retry_failed_for_site(&mut self, site: Site) -> usize {
        let mut retried = 0;
        for item in self.items.iter_mut().filter(|item| item.site == site) {
            if item.status == ItemStatus::Failed {
                item.reset_for_retry();
                retried += 1;
            }
        }
        if retried > 0 {
            self.push_log_for_site(
                site,
                LogLevel::Info,
                tf!("失敗した{}件を再試行キューに戻しました", retried),
            );
        }
        retried
    }

    pub fn site_is_running(&self, site: Site) -> bool {
        self.items
            .iter()
            .any(|item| item.site == site && item.status == ItemStatus::Downloading)
    }

    #[cfg(test)]
    pub fn toggle_site_running(&mut self, site: Site) -> bool {
        if self.site_is_running(site) {
            for item in self.items.iter_mut().filter(|item| item.site == site) {
                if item.status == ItemStatus::Downloading {
                    item.status = ItemStatus::Paused;
                }
            }
            self.push_log_for_site(site, LogLevel::Info, "キューを一時停止しました");
            false
        } else {
            let next = self
                .items
                .iter()
                .position(|item| item.site == site && item.status == ItemStatus::Paused)
                .or_else(|| {
                    self.items
                        .iter()
                        .position(|item| item.site == site && item.status == ItemStatus::Queued)
                });
            if let Some(index) = next {
                self.items[index].status = ItemStatus::Downloading;
                let url = compact_url(&self.items[index].url);
                self.push_log_for_site(
                    site,
                    LogLevel::Info,
                    tf!("{} の取得を開始しました（画面確認用の状態）", url),
                );
                true
            } else {
                false
            }
        }
    }

    pub fn clear_site(&mut self, site: Site) -> usize {
        let before = self.items.len();
        self.items.retain(|item| item.site != site);
        before - self.items.len()
    }

    /// 保存先に同じIDのダウンロード済みファイルがある項目を、取得せずスキップ済みにする。
    #[cfg(test)]
    pub fn skip_already_downloaded(&mut self, id: u64, path: &str) {
        self.skip_already_downloaded_with_size(id, path, None, None);
    }

    pub fn skip_already_downloaded_with_size(
        &mut self,
        id: u64,
        path: &str,
        size: Option<&str>,
        height: Option<u32>,
    ) {
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return;
        };
        item.status = ItemStatus::Skipped;
        item.progress = 0.0;
        item.eta = None;
        item.error = None;
        item.timed_out = false;
        item.output_path = Some(path.into());
        item.actual_height = height;
        item.partial_path = None;
        if item.title.is_none() {
            item.title = Path::new(path)
                .file_stem()
                .map(|stem| Arc::from(stem.to_string_lossy().as_ref()));
        }
        if let Some(size) = size.filter(|size| !size.is_empty()) {
            item.downloaded = size.into();
            item.total = size.into();
        } else {
            item.downloaded = UNKNOWN_PROGRESS.into();
            item.total = UNKNOWN_PROGRESS.into();
        }
        let site = item.site;
        let url = compact_url(&item.url);
        self.push_log_for_site(
            site,
            LogLevel::Info,
            tf!(
                "[{}] ダウンロード済みのファイルがあるためスキップしました: {}",
                url,
                path
            ),
        );
    }

    pub fn remove(&mut self, id: u64) {
        if let Some(index) = self.items.iter().position(|item| item.id == id) {
            let item = self.items.remove(index);
            self.push_log_for_site(
                item.site,
                LogLevel::Info,
                tf!("[{}] をキューから削除しました", compact_url(&item.url)),
            );
        }
    }

    /// 項目をキャンセルしてキューから削除する。残っていれば部分ファイルのパスを返す。
    pub fn cancel(&mut self, id: u64) -> Option<String> {
        let index = self.items.iter().position(|item| item.id == id)?;
        let item = self.items.remove(index);
        let partial_path = item.partial_path.as_ref().map(|path| path.to_string());
        self.push_log_for_site(
            item.site,
            LogLevel::Info,
            tf!("[{}] をキャンセルしました", compact_url(&item.url)),
        );
        partial_path
    }

    pub fn clear(&mut self) {
        let count = self.items.len();
        self.items.clear();
        if count > 0 {
            self.push_log(LogLevel::Info, tf!("キューを空にしました（{}件）", count));
        }
    }

    /// 未完了（待機中・一時停止・取得中・失敗）の項目のURLを、キュー順に返す。
    pub fn incomplete_urls(&self) -> Vec<String> {
        self.items
            .iter()
            .filter(|item| item.status.is_incomplete())
            .map(|item| item.url.to_string())
            .collect()
    }

    /// 完了・スキップの項目だけを削除する。戻り値は削除した項目のID。
    pub fn clear_completed_and_skipped(&mut self) -> Vec<u64> {
        let removed_ids: Vec<u64> = self
            .items
            .iter()
            .filter(|item| item.status.is_completed_or_skipped())
            .map(|item| item.id)
            .collect();
        if removed_ids.is_empty() {
            return removed_ids;
        }
        self.items
            .retain(|item| !item.status.is_completed_or_skipped());
        self.push_log(
            LogLevel::Info,
            tf!(
                "完了・スキップのキューを削除しました（{}件）",
                removed_ids.len()
            ),
        );
        removed_ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::domain::download::{
        AudioCodecPreset, DEFAULT_AUDIO, DEFAULT_AUDIO_CODEC, DEFAULT_AUDIO_CONTAINER,
        DEFAULT_CONTAINER, DEFAULT_QUALITY, VideoCodecPreset,
    };

    fn default_downloads_dir() -> String {
        "/tmp".to_string()
    }

    #[test]
    fn new_queue_starts_empty() {
        let model = Queue::new(default_downloads_dir());

        assert!(model.items().is_empty());
        assert!(model.logs_for_site(Site::YouTube).is_empty());
        assert!(model.active_item().is_none());
        assert_eq!(model.destinations().len(), 1);
        assert_eq!(model.destinations()[0], default_downloads_dir());
    }

    #[test]
    fn completed_items_keep_their_output_path() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://example.com/video",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().last().unwrap().id();

        model.complete_item(id, Some("/tmp/video.mp4"));

        let item = model.items().last().unwrap();
        assert_eq!(item.status(), ItemStatus::Completed);
        assert_eq!(item.output_path(), Some("/tmp/video.mp4"));

        model.retry(id);

        let item = model.items().last().unwrap();
        assert_eq!(item.status(), ItemStatus::Completed);
        assert_eq!(item.output_path(), Some("/tmp/video.mp4"));

        model.fail_item(id, "failed");
        model.retry(id);

        let item = model.items().last().unwrap();
        assert_eq!(item.status(), ItemStatus::Queued);
        assert_eq!(item.output_path(), None);

        model.complete_item(id, None);

        let item = model.items().last().unwrap();
        assert_eq!(item.status(), ItemStatus::Completed);
        assert_eq!(item.output_path(), None);
    }

    #[test]
    fn completion_replaces_estimated_size_with_the_actual_file_size() {
        let mut model = Queue::demo(default_downloads_dir());
        model.set_item_progress(1, 99.0, "900 MB".into(), "1.0 GB".into(), None, None);

        model.complete_item_with_size(1, Some("/tmp/video.mp4"), Some("1.1 GB"), None);

        let item = model.item(1).expect("completed item");
        assert_eq!(item.downloaded().as_ref(), "1.1 GB");
        assert_eq!(item.total().as_ref(), "1.1 GB");
    }

    #[test]
    fn actual_format_comes_from_the_completed_result() {
        let mut model = Queue::demo(default_downloads_dir());

        model.complete_item_with_size(1, Some("/tmp/video.mkv"), Some("1.1 GB"), Some(720));

        let item = model.item(1).expect("completed item");
        assert_eq!(item.actual_height(), Some(720));
        assert_eq!(item.actual_container(), Some(Container::Mkv));
        assert_eq!(item.actual_container_label(), Some("mkv"));

        model.fail_item(1, "failed");
        model.retry(1);
        let item = model.item(1).expect("retried item");
        assert_eq!(item.actual_height(), None);
        assert_eq!(item.actual_container(), None);
    }

    #[test]
    fn skipped_item_height_falls_back_to_the_file_name() {
        let mut model = Queue::demo(default_downloads_dir());

        model.skip_already_downloaded(1, "/tmp/title [1280x720 h264].mp4");

        let item = model.item(1).expect("skipped item");
        assert_eq!(item.actual_height(), Some(720));
        assert_eq!(item.actual_container(), Some(Container::Mp4));
    }

    #[test]
    fn probed_height_wins_over_the_file_name_for_skipped_items() {
        let mut model = Queue::demo(default_downloads_dir());

        model.skip_already_downloaded_with_size(
            1,
            "/tmp/title [1920x1080 h264].mp4",
            None,
            Some(480),
        );

        let item = model.item(1).expect("skipped item");
        assert_eq!(item.actual_height(), Some(480));
    }

    #[test]
    fn snapshot_restores_the_queue_state() {
        let mut model = Queue::demo(default_downloads_dir());
        model.complete_item_with_size(
            1,
            Some("/tmp/video [1920x1080 h264].mp4"),
            Some("1.1 GB"),
            Some(480),
        );
        model.items[1].status = ItemStatus::Downloading;

        let snapshot = model.snapshot();
        let mut restored = Queue::new(default_downloads_dir());
        restored.restore(&snapshot);

        assert_eq!(restored.items().len(), model.items().len());
        let first = &restored.items()[0];
        assert_eq!(first.status(), ItemStatus::Completed);
        assert_eq!(first.quality(), model.items()[0].quality());
        assert_eq!(first.container(), model.items()[0].container());
        assert_eq!(first.actual_height(), Some(480));
        assert_eq!(first.output_path(), Some("/tmp/video [1920x1080 h264].mp4"));
        assert_eq!(restored.items()[1].status(), ItemStatus::Paused);
    }

    #[test]
    fn result_metadata_is_visible_only_after_success() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://example.com/video",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().last().unwrap().id();
        model.set_item_metadata(
            id,
            Some("動画タイトル"),
            Some("https://example.com/thumbnail.jpg"),
        );
        let item = model.items().last().unwrap();
        assert_eq!(item.title(), None);

        model.complete_item(id, Some("/tmp/video.mp4"));

        let item = model.items().last().unwrap();
        assert_eq!(item.title().unwrap().as_ref(), "動画タイトル");
    }

    #[test]
    fn skipped_item_without_title_uses_the_file_name_without_extension() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://example.com/video",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().last().unwrap().id();
        model.skip_already_downloaded(id, "/tmp/downloads/example [abc123].mp4");

        let item = model.items().last().unwrap();
        assert_eq!(item.title().unwrap().as_ref(), "example [abc123]");
    }

    #[test]
    fn retry_clears_previous_result_metadata() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://example.com/video",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().last().unwrap().id();
        model.set_item_metadata(
            id,
            Some("動画タイトル"),
            Some("https://example.com/thumb.jpg"),
        );
        model.fail_item(id, "failed");
        model.retry(id);

        let item = model.items().last().unwrap();
        assert!(item.title.is_none());
        assert!(item.thumbnail_url.is_none());
    }

    #[test]
    fn bulk_retries_clear_previous_result_metadata() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://example.com/video",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().last().unwrap().id();
        model.set_item_metadata(
            id,
            Some("動画タイトル"),
            Some("https://example.com/thumb.jpg"),
        );
        model.fail_item(id, "failed");
        assert_eq!(model.retry_failed_for_site(Site::Other), 1);
        assert!(model.items().last().unwrap().title.is_none());
        assert!(model.items().last().unwrap().thumbnail_url.is_none());

        model.set_item_metadata(
            id,
            Some("動画タイトル"),
            Some("https://example.com/thumb.jpg"),
        );
        model.fail_item(id, "failed");
        assert_eq!(model.retry_failed(), 1);
        assert!(model.items().last().unwrap().title.is_none());
        assert!(model.items().last().unwrap().thumbnail_url.is_none());
    }

    #[test]
    fn destinations_always_start_with_the_downloads_folder() {
        let mut model = Queue::new(default_downloads_dir());
        model.set_destinations(vec!["/tmp/b".into(), "/tmp/a".into()]);

        assert_eq!(model.destinations().len(), 3);
        assert_eq!(model.destinations()[0], default_downloads_dir());
        assert_eq!(model.destinations()[1], "/tmp/b");
        assert_eq!(model.destinations()[2], "/tmp/a");
    }

    #[test]
    fn warnings_are_recorded_for_the_item_site() {
        let mut model = Queue::demo(default_downloads_dir());
        let id = model
            .items()
            .iter()
            .find(|item| item.site() == Site::YouTube)
            .map(|item| item.id())
            .unwrap();

        model.warn_item(id, "WARNING: unable to fetch PO token");

        let logs = model.logs_for_site(Site::YouTube);
        assert!(
            logs.iter().any(
                |entry| entry.level() == LogLevel::Warn && entry.message().contains("PO token")
            )
        );
    }

    #[test]
    fn clear_logs_only_affects_the_selected_site() {
        let mut model = Queue::demo(default_downloads_dir());
        assert!(!model.logs_for_site(Site::YouTube).is_empty());
        assert!(!model.logs_for_site(Site::X).is_empty());

        assert!(model.clear_logs_for_site(Site::YouTube) > 0);

        assert!(model.logs_for_site(Site::YouTube).is_empty());
        assert!(!model.logs_for_site(Site::X).is_empty());
    }

    #[test]
    fn add_urls_uses_default_quality_and_audio() {
        let mut model = Queue::demo(default_downloads_dir());
        let before = model.items().len();

        let added = model.add_urls_with(
            " https://example.com/a \n\n https://example.com/b \n",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );

        assert_eq!(added, 2);
        assert_eq!(model.items().len(), before + 2);
        let added_item = model.items().last().unwrap();
        assert_eq!(added_item.url().to_string(), "https://example.com/b");
        assert_eq!(added_item.quality(), DEFAULT_QUALITY);
        assert_eq!(added_item.audio(), DEFAULT_AUDIO);
        assert_eq!(added_item.container(), DEFAULT_CONTAINER);
    }

    #[test]
    fn add_urls_skips_duplicates_in_the_queue_and_the_same_input() {
        let mut model = Queue::new(default_downloads_dir());

        let added = model.add_urls_with(
            " https://example.com/a \nhttps://example.com/a\nhttps://example.com/b\nhttps://example.com/b\n",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,

            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,

            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        assert_eq!(added, 2);
        assert_eq!(model.items().len(), 2);
        assert!(model.has_url(" https://example.com/a "));

        let added = model.add_urls_with(
            "https://example.com/a\nhttps://example.com/c\n",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        assert_eq!(added, 1);
        assert_eq!(model.items().len(), 3);
        assert_eq!(
            model
                .items()
                .iter()
                .map(|item| item.url().as_ref())
                .collect::<Vec<_>>(),
            vec![
                "https://example.com/a",
                "https://example.com/b",
                "https://example.com/c"
            ]
        );
    }

    #[test]
    fn single_url_additions_reject_duplicates_until_the_item_is_removed() {
        let mut model = Queue::new(default_downloads_dir());
        let id = model
            .add_single_url_with(
                "https://example.com/video",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                &default_downloads_dir(),
            )
            .expect("add one URL");
        model.complete_item(id, Some("/tmp/video.mp4"));

        assert!(
            model
                .add_single_url_with(
                    " https://example.com/video ",
                    DEFAULT_QUALITY,
                    DEFAULT_AUDIO,
                    DEFAULT_CONTAINER,
                    DEFAULT_VIDEO_CODEC,
                    DEFAULT_VIDEO_CODEC_PRIORITY,
                    DEFAULT_AUDIO_CONTAINER,
                    DEFAULT_AUDIO_CODEC,
                    DEFAULT_AUDIO_CODEC_PRIORITY,
                    &default_downloads_dir(),
                )
                .is_none()
        );
        assert_eq!(model.items().len(), 1);

        model.remove(id);
        assert!(
            model
                .add_single_url_with(
                    "https://example.com/video",
                    DEFAULT_QUALITY,
                    DEFAULT_AUDIO,
                    DEFAULT_CONTAINER,
                    DEFAULT_VIDEO_CODEC,
                    DEFAULT_VIDEO_CODEC_PRIORITY,
                    DEFAULT_AUDIO_CONTAINER,
                    DEFAULT_AUDIO_CODEC,
                    DEFAULT_AUDIO_CODEC_PRIORITY,
                    &default_downloads_dir(),
                )
                .is_some()
        );
        assert_eq!(model.items().len(), 1);
    }

    #[test]
    fn completed_single_urls_can_be_replaced_for_redownload() {
        let mut model = Queue::new(default_downloads_dir());
        let id = model
            .add_single_url(
                "https://example.com/video",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add URL");
        model.complete_item(id, Some("/tmp/video.mkv"));

        let new_id = model
            .replace_completed_single_url(
                id,
                "https://example.com/video",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                "/tmp",
            )
            .expect("replace completed URL");

        assert_ne!(new_id, id);
        assert_eq!(model.items().len(), 1);
        assert!(model.item(id).is_none());
        assert_eq!(
            model.item(new_id).expect("new item").status(),
            ItemStatus::Queued
        );
    }

    #[test]
    fn single_url_additions_are_marked_for_single_item_downloads() {
        let mut model = Queue::new(default_downloads_dir());

        let id = model
            .add_single_url_with(
                " https://example.com/video ",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                &default_downloads_dir(),
            )
            .expect("add one URL");

        let item = model.item(id).expect("added item");
        assert_eq!(item.url().as_ref(), "https://example.com/video");
        assert!(item.is_single_item());
        assert_eq!(model.items().len(), 1);
    }

    #[test]
    fn single_url_additions_reject_non_http_values() {
        let mut model = Queue::new(default_downloads_dir());

        for url in [
            "",
            "example.com/video",
            "ftp://example.com/video",
            "https://",
            "https://example.com/a b",
            "https://example.com/a\nhttps://example.com/b",
        ] {
            assert!(
                model
                    .add_single_url_with(
                        url,
                        DEFAULT_QUALITY,
                        DEFAULT_AUDIO,
                        DEFAULT_CONTAINER,
                        DEFAULT_VIDEO_CODEC,
                        DEFAULT_VIDEO_CODEC_PRIORITY,
                        DEFAULT_AUDIO_CONTAINER,
                        DEFAULT_AUDIO_CODEC,
                        DEFAULT_AUDIO_CODEC_PRIORITY,
                        &default_downloads_dir(),
                    )
                    .is_none(),
                "{url}"
            );
        }
        assert!(model.items().is_empty());
    }

    #[test]
    fn a_specific_item_can_start_without_changing_other_queued_items() {
        let mut model = Queue::new(default_downloads_dir());
        let first = model.add_urls_with(
            "https://example.com/first",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let second = model
            .add_single_url_with(
                "https://example.com/second",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                DEFAULT_VIDEO_CODEC,
                DEFAULT_VIDEO_CODEC_PRIORITY,
                DEFAULT_AUDIO_CONTAINER,
                DEFAULT_AUDIO_CODEC,
                DEFAULT_AUDIO_CODEC_PRIORITY,
                &default_downloads_dir(),
            )
            .expect("add one URL");
        assert_eq!(first, 1);
        let first_id = model.items()[0].id();

        let started = model
            .take_item_for_site(Site::Other, second)
            .expect("start the requested item");

        assert_eq!(started.id(), second);
        assert_eq!(started.status(), ItemStatus::Downloading);
        assert_eq!(
            model.item(first_id).expect("first item").status(),
            ItemStatus::Queued
        );
    }

    #[test]
    fn add_urls_ignores_lines_without_an_http_scheme() {
        let mut model = Queue::demo(default_downloads_dir());
        let before = model.items().len();

        let added = model.add_urls_with(
            "example.com/a\nftp://example.com/b\n  http://example.com/c  \r\n\nhttps://example.com/d\nHTTPS://example.com/e\nhttpsx://example.com/f\n",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,

            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,

            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );

        assert_eq!(added, 3);
        assert_eq!(model.items().len(), before + 3);
        let added_urls: Vec<_> = model
            .items()
            .iter()
            .skip(before)
            .map(|item| item.url().to_string())
            .collect();
        assert_eq!(
            added_urls,
            vec![
                "http://example.com/c",
                "https://example.com/d",
                "HTTPS://example.com/e"
            ]
        );
    }

    #[test]
    fn add_urls_with_only_invalid_lines_adds_nothing() {
        let mut model = Queue::demo(default_downloads_dir());
        let before = model.items().len();

        let added = model.add_urls_with(
            "example.com/a\nftp://example.com/b\njavascript:alert(1)\n",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );

        assert_eq!(added, 0);
        assert_eq!(model.items().len(), before);
    }

    #[test]
    fn add_urls_with_applies_selected_quality_audio_and_container() {
        let mut model = Queue::demo(default_downloads_dir());
        let added = model.add_urls_with(
            "https://example.com/c",
            Quality::P480,
            AudioQuality::Mute,
            Container::Webm,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );

        assert_eq!(added, 1);
        let item = model.items().last().unwrap();
        assert_eq!(item.quality(), Quality::P480);
        assert_eq!(item.audio(), AudioQuality::Mute);
        assert_eq!(item.container(), Container::Webm);
    }

    #[test]
    fn audio_only_items_use_an_audio_container() {
        let mut model = Queue::demo(default_downloads_dir());
        model.add_urls_with(
            "https://example.com/audio",
            Quality::AudioOnly,
            DEFAULT_AUDIO,
            Container::Mkv,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );

        let item = model.items().last().unwrap();
        assert_eq!(item.quality(), Quality::AudioOnly);
        assert_eq!(item.container(), DEFAULT_AUDIO_CONTAINER);
        assert!(
            Container::options_for(Quality::AudioOnly)
                .iter()
                .all(|container| container.is_audio())
        );
        assert!(
            Container::options_for(DEFAULT_QUALITY)
                .iter()
                .all(|container| !container.is_audio())
        );
    }

    #[test]
    fn bulk_setters_only_update_waiting_items() {
        let mut model = Queue::demo(default_downloads_dir());
        model.add_urls_with(
            "https://www.youtube.com/watch?v=bulk",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let before: Vec<_> = model
            .items()
            .iter()
            .filter(|item| item.site() == Site::YouTube && item.status() != ItemStatus::Queued)
            .map(|item| (item.id(), item.quality(), item.audio(), item.container()))
            .collect();
        assert!(!before.is_empty());

        model.set_all_quality_for_site(Site::YouTube, Quality::P720);
        model.set_all_audio_for_site(Site::YouTube, AudioQuality::Kbps192);
        model.set_all_container_for_site(Site::YouTube, Container::Webm);

        let waiting: Vec<_> = model
            .items()
            .iter()
            .filter(|item| item.site() == Site::YouTube && item.status() == ItemStatus::Queued)
            .collect();
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].quality(), Quality::P720);
        assert_eq!(waiting[0].audio(), AudioQuality::Kbps192);
        assert_eq!(waiting[0].container(), Container::Webm);

        for (id, quality, audio, container) in before {
            let item = model.items().iter().find(|item| item.id() == id).unwrap();
            assert_eq!(item.quality(), quality);
            assert_eq!(item.audio(), audio);
            assert_eq!(item.container(), container);
        }
    }

    #[test]
    fn per_item_quality_and_audio_can_be_changed_while_waiting() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://example.com/a",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().first().unwrap().id();

        model.set_item_quality(id, Quality::P720);
        model.set_item_audio(id, AudioQuality::Kbps128);

        let item = model.items().first().unwrap();
        assert_eq!(item.quality(), Quality::P720);
        assert_eq!(item.audio(), AudioQuality::Kbps128);
    }

    #[test]
    fn started_items_keep_their_settings() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://example.com/a",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().first().unwrap().id();
        model.items[0].status = ItemStatus::Downloading;

        model.set_item_quality(id, Quality::P480);
        model.set_item_audio(id, AudioQuality::Mute);
        model.set_item_container(id, Container::Webm);
        model.set_item_destination(id, "/tmp/other");

        let item = &model.items[0];
        assert_eq!(item.quality(), DEFAULT_QUALITY);
        assert_eq!(item.audio(), DEFAULT_AUDIO);
        assert_eq!(item.container(), DEFAULT_CONTAINER);
        assert_eq!(item.destination().as_ref(), default_downloads_dir());
    }

    #[test]
    fn changing_quality_keeps_the_container_kind_in_sync() {
        let mut model = Queue::new(default_downloads_dir());
        let destination = default_downloads_dir();
        model.add_urls_with(
            "https://www.youtube.com/watch?v=a\nhttps://www.youtube.com/watch?v=b",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &destination,
        );
        let id = model.items().first().unwrap().id();

        model.set_item_quality(id, Quality::AudioOnly);
        assert_eq!(model.items().first().unwrap().container(), Container::M4a);

        model.set_item_quality(id, Quality::P720);
        assert_eq!(model.items().first().unwrap().container(), Container::Mp4);

        model.set_all_quality_for_site(Site::YouTube, Quality::AudioOnly);
        assert!(
            model
                .items()
                .iter()
                .filter(|item| item.site() == Site::YouTube)
                .all(|item| item.container().is_audio())
        );
    }

    #[test]
    fn retry_failed_returns_items_to_the_queue() {
        let mut model = Queue::demo(default_downloads_dir());
        assert!(model.failed_count() > 0);

        assert!(model.retry_failed() > 0);

        assert_eq!(model.failed_count(), 0);
        assert!(
            model
                .items()
                .iter()
                .any(|item| item.status() == ItemStatus::Queued)
        );
    }

    #[test]
    fn timeout_failure_is_remembered_until_the_next_failure() {
        let mut model = Queue::demo(default_downloads_dir());
        let id = model
            .items()
            .iter()
            .find(|item| item.status() == ItemStatus::Failed)
            .map(|item| item.id())
            .expect("failed demo item");
        model.fail_item(
            id,
            format!(
                "yt-dlpが180秒間{IDLE_TIMEOUT_MESSAGE}しました。ネットワークまたは認証設定を確認してください。"
            ),
        );
        assert!(model.item(id).expect("item").timed_out());

        model.retry_failed();
        assert!(
            model.item(id).expect("item").timed_out(),
            "retry reset keeps the timeout mark for the next start"
        );

        model.fail_item(id, "other failure");
        assert!(!model.item(id).expect("item").timed_out());
    }

    #[test]
    fn site_is_detected_from_url_host() {
        assert_eq!(
            Site::from_url("https://www.youtube.com/watch?v=x"),
            Site::YouTube
        );
        assert_eq!(Site::from_url("https://youtu.be/x"), Site::YouTube);
        assert_eq!(Site::from_url("https://x.com/user/status/1"), Site::X);
        assert_eq!(Site::from_url("https://twitter.com/user/status/1"), Site::X);
        assert_eq!(Site::from_url("https://www.twitch.tv/user"), Site::Twitch);
        assert_eq!(Site::from_url("https://vimeo.com/1"), Site::Other);
        assert_eq!(Site::from_url("https://notyoutube.com/x"), Site::Other);
    }

    #[test]
    fn extracts_video_ids_from_certain_urls() {
        assert_eq!(
            Site::video_id_from_url("https://www.youtube.com/watch?v=OHuNxItVx_A&list=PL1"),
            Some("OHuNxItVx_A".to_string())
        );
        assert_eq!(
            Site::video_id_from_url("https://youtu.be/OHuNxItVx_A?t=42"),
            Some("OHuNxItVx_A".to_string())
        );
        assert_eq!(
            Site::video_id_from_url("https://www.youtube.com/shorts/OHuNxItVx_A"),
            Some("OHuNxItVx_A".to_string())
        );
        assert_eq!(
            Site::video_id_from_url("https://www.bilibili.com/ja/video/BV1aa4y1u7Ct?p=2"),
            Some("BV1aa4y1u7Ct".to_string())
        );
        assert_eq!(
            Site::video_id_from_url("https://www.youtube.com/@channel/videos"),
            None
        );
        assert_eq!(
            Site::video_id_from_url("https://www.youtube.com/watch?v=short"),
            None
        );
        assert_eq!(Site::video_id_from_url("https://vimeo.com/12345"), None);
    }

    #[test]
    fn urls_are_grouped_by_site_and_destination() {
        let mut model = Queue::demo(default_downloads_dir());
        let destination = "/tmp/downloads";
        model.add_urls_with(
            "https://www.youtube.com/watch?v=test1\nhttps://x.com/test/status/1",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            destination,
        );

        let added: Vec<_> = model
            .items()
            .iter()
            .filter(|item| item.destination().as_ref() == destination)
            .collect();
        assert_eq!(added.len(), 2);
        assert!(added.iter().any(|item| item.site() == Site::YouTube));
        assert!(added.iter().any(|item| item.site() == Site::X));
    }

    #[test]
    fn running_keeps_at_most_one_active_item_per_site() {
        let mut model = Queue::demo(default_downloads_dir());
        model.set_running(false);
        model.set_running(true);

        for site in Site::ALL {
            let active = model
                .items()
                .iter()
                .filter(|item| item.site() == site && item.status() == ItemStatus::Downloading)
                .count();
            assert!(active <= 1, "{site:?} has {active} active items");
        }
    }

    #[test]
    fn site_actions_are_scoped() {
        let mut model = Queue::demo(default_downloads_dir());
        let twitch_count = model
            .items()
            .iter()
            .filter(|item| item.site() == Site::Twitch)
            .count();
        assert!(twitch_count > 0);
        model.add_urls_with(
            "https://x.com/test/status/2",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );

        assert!(model.toggle_site_running(Site::X));
        assert!(model.site_is_running(Site::X));
        assert!(!model.toggle_site_running(Site::X));
        assert!(!model.site_is_running(Site::X));

        let retried = model.retry_failed_for_site(Site::Other);
        assert!(retried > 0);
        assert!(
            !model
                .items()
                .iter()
                .any(|item| item.site() == Site::Other && item.status() == ItemStatus::Failed)
        );

        model.clear_site(Site::Twitch);
        assert!(!model.items().iter().any(|item| item.site() == Site::Twitch));
        assert!(!model.logs_for_site(Site::YouTube).is_empty());
    }

    #[test]
    fn pending_items_are_reported() {
        let mut model = Queue::new(default_downloads_dir());
        assert!(!model.has_startable());

        model.add_urls_with(
            "https://example.com/a",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );

        assert!(model.has_startable());

        model.items[0].status = ItemStatus::Completed;
        assert!(!model.has_startable());
        model.items[0].status = ItemStatus::Skipped;
        assert!(!model.has_startable());
        model.items[0].status = ItemStatus::Failed;
        assert!(model.has_startable());
    }

    #[test]
    fn clear_completed_and_skipped_keeps_incomplete_items() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://example.com/a\nhttps://example.com/b\nhttps://example.com/c\nhttps://example.com/d\nhttps://example.com/e",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        model.items[0].status = ItemStatus::Completed;
        model.items[1].status = ItemStatus::Skipped;
        model.items[2].status = ItemStatus::Failed;
        model.items[3].status = ItemStatus::Paused;
        // items[4] は待機中のまま。

        assert!(model.has_completed_or_skipped());
        assert!(model.has_incomplete());
        assert_eq!(
            model.incomplete_urls(),
            vec![
                "https://example.com/c",
                "https://example.com/d",
                "https://example.com/e",
            ]
        );

        let removed_ids = model.clear_completed_and_skipped();
        assert_eq!(removed_ids.len(), 2);
        assert!(
            model
                .items()
                .iter()
                .all(|item| !removed_ids.contains(&item.id()))
        );
        assert!(!model.has_completed_or_skipped());
        assert_eq!(model.items().len(), 3);
        assert!(model.clear_completed_and_skipped().is_empty());
    }

    #[test]
    fn queue_is_finished_only_when_every_item_has_ended() {
        let mut model = Queue::new(default_downloads_dir());
        assert!(!model.is_finished());

        model.add_urls_with(
            "https://example.com/a\nhttps://example.com/b",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        assert!(!model.is_finished());

        model.items[0].status = ItemStatus::Completed;
        assert!(!model.is_finished());

        model.items[1].status = ItemStatus::Failed;
        assert!(model.is_finished());

        model.items[1].status = ItemStatus::Paused;
        assert!(!model.is_finished());

        model.items[1].status = ItemStatus::Skipped;
        assert!(model.is_finished());
    }

    #[test]
    fn skipping_an_already_downloaded_item_keeps_the_reason_in_the_log() {
        let mut model = Queue::demo(default_downloads_dir());
        let id = model.items().first().unwrap().id();

        model.skip_already_downloaded(id, "/tmp/downloads/example [abc123].mp4");

        let item = model.items().first().unwrap();
        assert_eq!(item.status(), ItemStatus::Skipped);
        assert_eq!(
            item.output_path(),
            Some("/tmp/downloads/example [abc123].mp4")
        );
        assert!(model.logs_for_site(Site::YouTube).iter().any(|entry| {
            entry
                .message()
                .contains("ダウンロード済みのファイルがあるため")
        }));
    }

    #[test]
    fn item_video_preset_updates_priority_and_scalar_codec() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://www.youtube.com/watch?v=preset-test",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().first().unwrap().id();

        let priority = VideoCodecPreset::Compression.priority();
        let custom: Vec<usize> = priority.iter().map(|codec| codec.index()).collect();
        model.set_item_video_preset(id, VideoCodecPreset::Compression.index(), priority, &custom);

        let item = model.items().first().unwrap();
        assert_eq!(item.video_codec(), priority[0]);
        assert_eq!(item.video_codec_priority(), &priority);
    }

    #[test]
    fn site_audio_preset_applies_to_queued_items_only() {
        let mut model = Queue::new(default_downloads_dir());
        model.add_urls_with(
            "https://www.youtube.com/watch?v=preset-bulk",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().first().unwrap().id();
        model.set_running(true);
        model.set_running(false);

        let priority = AudioCodecPreset::HighQuality.priority();
        let custom: Vec<usize> = priority.iter().map(|codec| codec.index()).collect();
        model.set_all_audio_preset_for_site(
            Site::YouTube,
            AudioCodecPreset::HighQuality.index(),
            priority,
            &custom,
        );

        // 一時停止中は変更されない。
        let item = model.items().iter().find(|item| item.id() == id).unwrap();
        assert_eq!(item.audio_codec(), DEFAULT_AUDIO_CODEC);
    }

    #[test]
    fn pausing_stops_the_active_item() {
        let mut model = Queue::demo(default_downloads_dir());
        model.add_urls_with(
            "https://www.youtube.com/watch?v=pause-test",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        assert!(model.set_running(true));
        assert!(model.active_item().is_some());

        model.set_running(false);

        assert!(model.active_item().is_none());
        assert!(
            model
                .items()
                .iter()
                .any(|item| item.status() == ItemStatus::Paused)
        );
    }

    #[test]
    fn resuming_a_paused_item_keeps_progress_and_partial_path() {
        let mut model = Queue::demo(default_downloads_dir());
        model.add_urls_with(
            "https://www.youtube.com/watch?v=resume-test",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        let id = model.items().last().unwrap().id();
        assert!(model.set_running(true));
        model.set_item_progress(
            id,
            42.0,
            "42 MB".into(),
            "100 MB".into(),
            None,
            Some("/tmp/resume-test.part".into()),
        );
        model.pause_item(id);

        let started = model
            .take_item_for_site(Site::YouTube, id)
            .expect("resume the paused item");

        assert_eq!(started.status(), ItemStatus::Downloading);
        assert_eq!(started.progress, 42.0);
        assert_eq!(&*started.downloaded, "42 MB");
        assert_eq!(&*started.total, "100 MB");
        assert_eq!(
            started.partial_path.as_deref(),
            Some("/tmp/resume-test.part")
        );
    }

    #[test]
    fn pausing_a_queued_item_keeps_it_in_the_queue() {
        let mut model = Queue::demo(default_downloads_dir());
        let id = model
            .add_single_url(
                "https://example.com/queued",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add queued item");

        model.pause_item(id);

        let item = model.item(id).expect("item remains in queue");
        assert_eq!(item.status(), ItemStatus::Paused);
    }

    #[test]
    fn pausing_without_active_sites_keeps_sites_with_processes_running() {
        let mut model = Queue::demo(default_downloads_dir());
        model.add_urls_with(
            "https://www.youtube.com/watch?v=active
https://x.com/user/status/1",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            &default_downloads_dir(),
        );
        assert!(model.set_running(true));

        let paused = model.pause_without_active_sites(&[Site::YouTube]);

        assert_eq!(paused, 1);
        assert!(
            model.items().iter().any(
                |item| item.site() == Site::YouTube && item.status() == ItemStatus::Downloading
            )
        );
        assert!(
            model
                .items()
                .iter()
                .any(|item| item.site() == Site::X && item.status() == ItemStatus::Paused)
        );
    }
}
