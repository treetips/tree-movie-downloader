//! キュー状態を GPUI へ公開する ViewModel。

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};

use gpui_kit::EventEmitter;

use crate::application::download::queue::{Queue, QueueItem};
use crate::domain::download::{
    AudioCodec, AudioQuality, Container, ItemStatus, Quality, Site, VideoCodec,
};

#[cfg(test)]
use crate::domain::download::{
    DEFAULT_AUDIO_CODEC, DEFAULT_AUDIO_CODEC_PRIORITY, DEFAULT_AUDIO_CONTAINER,
    DEFAULT_VIDEO_CODEC, DEFAULT_VIDEO_CODEC_PRIORITY,
};
use crate::presentation::download::thumbnail::Thumbnail;

/// キューの変更を他のビューへ知らせるイベント。
#[derive(Clone, Copy, Debug)]
pub enum QueueEvent {
    Changed,
    QualityDefaultChanged(Quality),
    ContainerDefaultChanged(Container),
    AudioContainerDefaultChanged(Container),
}

pub struct QueueModel {
    queue: Queue,
    thumbnails: HashMap<u64, (String, Thumbnail)>,
    metadata_generations: HashMap<u64, u64>,
}

impl QueueModel {
    pub fn new(default_destination: String) -> Self {
        Self {
            queue: Queue::new(default_destination),
            thumbnails: HashMap::new(),
            metadata_generations: HashMap::new(),
        }
    }

    #[cfg(test)]
    pub fn demo(default_destination: String) -> Self {
        Self {
            queue: Queue::demo(default_destination),
            thumbnails: HashMap::new(),
            metadata_generations: HashMap::new(),
        }
    }
    pub fn set_item_thumbnail(&mut self, id: u64, url: &str, thumbnail: Thumbnail) -> bool {
        let Some(item) = self.queue.item(id) else {
            return false;
        };
        if item.thumbnail_url() != Some(url) {
            return false;
        }
        self.thumbnails.insert(id, (url.to_string(), thumbnail));
        true
    }

    pub fn set_item_metadata(&mut self, id: u64, title: Option<&str>, thumbnail_url: Option<&str>) {
        self.thumbnails.remove(&id);
        let generation = self.metadata_generations.entry(id).or_default();
        *generation = generation.wrapping_add(1);
        self.queue.set_item_metadata(id, title, thumbnail_url);
    }

    pub fn thumbnail_generation(&self, id: u64) -> u64 {
        self.metadata_generations.get(&id).copied().unwrap_or(0)
    }

    pub fn skip_already_downloaded(&mut self, id: u64, path: &str, size: Option<&str>) {
        self.queue.skip_already_downloaded_with_size(id, path, size);
    }

    pub fn take_item_for_site(&mut self, site: Site, id: u64) -> Option<QueueItem> {
        let item = self.queue.take_item_for_site(site, id)?;
        self.thumbnails.remove(&item.id());
        Some(item)
    }

    pub fn retry(&mut self, id: u64) {
        let retryable = self
            .queue
            .item(id)
            .is_some_and(|item| item.status() == ItemStatus::Failed);
        self.queue.retry(id);
        if retryable {
            self.thumbnails.remove(&id);
        }
    }

    pub fn retry_failed(&mut self) -> usize {
        let ids: Vec<u64> = self
            .queue
            .items()
            .iter()
            .filter(|item| item.status() == ItemStatus::Failed)
            .map(|item| item.id())
            .collect();
        let retried = self.queue.retry_failed();
        for id in ids {
            self.thumbnails.remove(&id);
        }
        retried
    }

    pub fn retry_failed_for_site(&mut self, site: Site) -> usize {
        let ids: Vec<u64> = self
            .queue
            .items()
            .iter()
            .filter(|item| item.site() == site && item.status() == ItemStatus::Failed)
            .map(|item| item.id())
            .collect();
        let retried = self.queue.retry_failed_for_site(site);
        for id in ids {
            self.thumbnails.remove(&id);
        }
        retried
    }

    pub fn clear_site(&mut self, site: Site) -> usize {
        let ids: Vec<u64> = self
            .queue
            .items()
            .iter()
            .filter(|item| item.site() == site)
            .map(|item| item.id())
            .collect();
        let cleared = self.queue.clear_site(site);
        for id in ids {
            self.thumbnails.remove(&id);
            self.metadata_generations.remove(&id);
        }
        cleared
    }

    pub fn remove(&mut self, id: u64) {
        self.queue.remove(id);
        self.thumbnails.remove(&id);
        self.metadata_generations.remove(&id);
    }

    /// 項目をキャンセルしてキューから削除する。残っていれば部分ファイルのパスを返す。
    pub fn cancel(&mut self, id: u64) -> Option<String> {
        let partial_path = self.queue.cancel(id);
        self.thumbnails.remove(&id);
        self.metadata_generations.remove(&id);
        partial_path
    }

    pub fn clear(&mut self) {
        self.queue.clear();
        self.thumbnails.clear();
        self.metadata_generations.clear();
    }

    /// 完了・スキップの項目だけを削除し、サムネイルなどのキャッシュも解放する。
    pub fn clear_completed_and_skipped(&mut self) -> usize {
        let ids: Vec<u64> = self
            .queue
            .items()
            .iter()
            .filter(|item| matches!(item.status(), ItemStatus::Completed | ItemStatus::Skipped))
            .map(|item| item.id())
            .collect();
        let cleared = self.queue.clear_completed_and_skipped();
        for id in ids {
            self.thumbnails.remove(&id);
            self.metadata_generations.remove(&id);
        }
        cleared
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
        let replacement = self.queue.replace_completed_single_url(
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
        )?;
        self.thumbnails.remove(&id);
        self.metadata_generations.remove(&id);
        Some(replacement)
    }

    pub fn set_item_thumbnail_if_generation(
        &mut self,
        id: u64,
        url: &str,
        generation: u64,
        thumbnail: Thumbnail,
    ) -> bool {
        if self.thumbnail_generation(id) != generation {
            return false;
        }
        self.set_item_thumbnail(id, url, thumbnail)
    }

    pub fn thumbnail_matches_generation(&self, id: u64, url: &str, generation: u64) -> bool {
        self.thumbnail_generation(id) == generation
            && self.queue.item(id).and_then(|item| item.thumbnail_url()) == Some(url)
    }

    #[allow(dead_code)]
    pub fn thumbnail(&self, id: u64) -> Option<&Thumbnail> {
        let item = self.queue.item(id)?;
        if !matches!(item.status(), ItemStatus::Completed | ItemStatus::Skipped) {
            return None;
        }
        let (url, thumbnail) = self.thumbnails.get(&id)?;
        (item.thumbnail_url() == Some(url.as_str())).then_some(thumbnail)
    }
}

impl Deref for QueueModel {
    type Target = Queue;

    fn deref(&self) -> &Self::Target {
        &self.queue
    }
}

impl DerefMut for QueueModel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.queue
    }
}

impl EventEmitter<QueueEvent> for QueueModel {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::download::{
        DEFAULT_AUDIO, DEFAULT_CONTAINER, DEFAULT_QUALITY, ThumbnailData, ThumbnailFormat,
    };

    fn thumbnail() -> Thumbnail {
        Thumbnail::from_data(&ThumbnailData {
            preview: b"thumbnail".to_vec(),
            preview_format: ThumbnailFormat::Png,
            full: b"thumbnail".to_vec(),
            format: ThumbnailFormat::Png,
            width: 1,
            height: 1,
        })
    }

    #[test]
    fn thumbnail_visibility_follows_item_status() {
        let mut model = QueueModel::new("/tmp".to_string());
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
            "/tmp",
        );
        let id = model.items().last().unwrap().id();
        model.set_item_metadata(
            id,
            Some("動画タイトル"),
            Some("https://example.com/thumbnail.jpg"),
        );
        assert!(model.set_item_thumbnail(id, "https://example.com/thumbnail.jpg", thumbnail()));
        assert!(model.thumbnail(id).is_none());

        model.complete_item(id, Some("/tmp/video.mp4"));

        assert!(model.thumbnail(id).is_some());
    }

    #[test]
    fn stale_thumbnail_results_are_ignored() {
        let mut model = QueueModel::new("/tmp".to_string());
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
            "/tmp",
        );
        let id = model.items().last().unwrap().id();
        model.set_item_metadata(id, None, Some("https://example.com/old.jpg"));

        assert!(!model.set_item_thumbnail(id, "https://example.com/new.jpg", thumbnail()));
        assert!(model.set_item_thumbnail(id, "https://example.com/old.jpg", thumbnail()));
    }

    #[test]
    fn lifecycle_commands_release_cached_thumbnails() {
        let mut model = QueueModel::new("/tmp".to_string());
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
            "/tmp",
        );
        let id = model.items().last().unwrap().id();
        model.set_item_metadata(id, None, Some("https://example.com/thumb.jpg"));
        assert!(model.set_item_thumbnail(id, "https://example.com/thumb.jpg", thumbnail()));
        model.fail_item(id, "failed");
        model.retry(id);
        assert!(model.thumbnails.is_empty());

        model.set_item_metadata(id, None, Some("https://example.com/thumb.jpg"));
        assert!(model.set_item_thumbnail(id, "https://example.com/thumb.jpg", thumbnail()));
        model.remove(id);
        assert!(model.thumbnails.is_empty());

        model.add_urls_with(
            "https://example.com/other",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            "/tmp",
        );
        let other_id = model.items().last().unwrap().id();
        model.set_item_metadata(other_id, None, Some("https://example.com/thumb.jpg"));
        assert!(model.set_item_thumbnail(other_id, "https://example.com/thumb.jpg", thumbnail()));
        assert_eq!(model.clear_site(Site::Other), 1);
        assert!(model.thumbnails.is_empty());

        model.add_urls_with(
            "https://example.com/last",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            "/tmp",
        );
        let last_id = model.items().last().unwrap().id();
        model.set_item_metadata(last_id, None, Some("https://example.com/thumb.jpg"));
        assert!(model.set_item_thumbnail(last_id, "https://example.com/thumb.jpg", thumbnail()));
        model.clear();
        assert!(model.thumbnails.is_empty());
    }

    #[test]
    fn cancelling_releases_cached_metadata() {
        let mut model = QueueModel::new("/tmp".to_string());
        model.add_urls_with(
            "https://example.com/cancel",
            DEFAULT_QUALITY,
            DEFAULT_AUDIO,
            DEFAULT_CONTAINER,
            DEFAULT_VIDEO_CODEC,
            DEFAULT_VIDEO_CODEC_PRIORITY,
            DEFAULT_AUDIO_CONTAINER,
            DEFAULT_AUDIO_CODEC,
            DEFAULT_AUDIO_CODEC_PRIORITY,
            "/tmp",
        );
        let id = model.items().last().unwrap().id();
        model.set_item_metadata(id, None, Some("https://example.com/thumb.jpg"));
        assert!(model.set_item_thumbnail(id, "https://example.com/thumb.jpg", thumbnail()));

        assert!(model.cancel(id).is_none());
        assert!(model.item(id).is_none());
        assert!(model.thumbnails.is_empty());
        assert!(model.metadata_generations.is_empty());
    }
}
