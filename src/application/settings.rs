//! 設定の読み書きとアセット探索の契約。

use std::io;
use std::path::{Path, PathBuf};

use crate::application::download::queue::Queue;
use crate::domain::download::{AudioCodec, AudioQuality, Container, Quality, VideoCodec};
use crate::domain::settings::{AppSettings, WallpaperSource};

#[derive(Clone, Debug)]
pub struct SoundOption {
    pub label: String,
    pub id: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct WallpaperOption {
    pub label: String,
    pub id: String,
    pub source: WallpaperSource,
}

#[derive(Clone, Debug)]
pub struct StagedSettings {
    pub settings: AppSettings,
    pub revision: u64,
}

pub trait SettingsStore: Send + Sync {
    fn load(&self) -> AppSettings;

    fn stage(&self, _settings: &AppSettings) -> u64 {
        0
    }

    fn save(&self, staged: StagedSettings) -> io::Result<()>;

    fn cached(&self) -> Option<AppSettings> {
        None
    }

    fn flush(&self) -> io::Result<()> {
        Ok(())
    }
}

pub trait AppResources: Send + Sync {
    fn scan_sounds(&self, kind: &str) -> Vec<SoundOption>;

    fn scan_wallpapers(&self) -> Vec<WallpaperOption>;

    fn play_sound(&self, path: &Path) -> io::Result<()>;
}

pub fn apply_download_settings(queue: &mut Queue, settings: &AppSettings) {
    queue.set_destinations(settings.destinations.clone());
    queue.set_quality(Quality::from_index(settings.quality_index));
    queue.set_audio(AudioQuality::from_index(settings.audio_index));
    queue.set_container(Container::from_index(settings.container_index));
    queue.set_video_codec(VideoCodec::from_index(settings.video_codec_index));
    queue.set_audio_container(Container::from_index(settings.audio_container_index));
    queue.set_audio_codec(AudioCodec::from_index(settings.audio_codec_index));
    queue.set_retries(settings.retries);
}

pub fn normalize_destinations(text: &str, default: &str) -> Vec<String> {
    let mut paths = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if line == default || paths.iter().any(|path| path == line) {
            continue;
        }
        paths.push(line.to_string());
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applies_saved_download_defaults_to_queue() {
        let mut queue = Queue::new("/tmp".to_string());
        let settings = AppSettings {
            destinations: vec!["/tmp/a".into(), "/tmp/b".into()],
            quality_index: Quality::P720.index(),
            audio_index: AudioQuality::Kbps128.index(),
            container_index: Container::Mkv.index(),
            retries: 5,
            ..AppSettings::default()
        };

        apply_download_settings(&mut queue, &settings);

        assert_eq!(queue.settings().quality(), Quality::P720);
        assert_eq!(queue.settings().audio(), AudioQuality::Kbps128);
        assert_eq!(queue.settings().container(), Container::Mkv);
        assert_eq!(queue.settings().retries(), 5);
        assert_eq!(
            queue.destinations(),
            &[
                "/tmp".to_string(),
                "/tmp/a".to_string(),
                "/tmp/b".to_string()
            ]
        );
    }
}
