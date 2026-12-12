//! 設定の読み書きとアセット探索の契約。

use std::io;
use std::path::{Path, PathBuf};

use crate::application::download::queue::Queue;
use crate::domain::download::{
    AudioCodec, AudioCodecPreset, AudioQuality, Container, DEFAULT_AUDIO_CODEC_PRIORITY,
    DEFAULT_VIDEO_CODEC_PRIORITY, Quality, VideoCodec, VideoCodecPreset,
    audio_container_from_index,
};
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
    fn scan_sounds(&self, kind: &str, folder: Option<&str>) -> Vec<SoundOption>;

    fn scan_wallpapers(&self, folder: Option<&str>) -> Vec<WallpaperOption>;

    fn default_wallpaper_folder(&self) -> PathBuf;

    fn play_sound(&self, path: &Path) -> io::Result<()>;
}

pub fn apply_download_settings(queue: &mut Queue, settings: &AppSettings) {
    queue.set_destinations(settings.destinations.clone());
    queue.set_quality(Quality::from_index(settings.quality_index));
    queue.set_audio(AudioQuality::from_index(settings.audio_index));
    queue.set_container(Container::from_index(settings.container_index));
    queue.set_video_codec(VideoCodec::from_index(settings.video_codec_index));
    let video_preset = VideoCodecPreset::from_index(settings.video_codec_preset_index);
    let video_priority = if video_preset == VideoCodecPreset::Custom {
        decode_video_priority(&settings.video_codec_custom_priority)
    } else {
        video_preset.priority()
    };
    queue.set_video_codec_priority(video_priority);
    queue.set_video_codec_preset(
        settings.video_codec_preset_index,
        video_priority,
        &settings.video_codec_custom_priority,
    );
    queue.set_audio_container(audio_container_from_index(settings.audio_container_index));
    queue.set_audio_codec(AudioCodec::from_index(settings.audio_codec_index));
    let audio_preset = AudioCodecPreset::from_index(settings.audio_codec_preset_index);
    let audio_priority = if audio_preset == AudioCodecPreset::Custom {
        decode_audio_priority(&settings.audio_codec_custom_priority)
    } else {
        audio_preset.priority()
    };
    queue.set_audio_codec_priority(audio_priority);
    queue.set_audio_codec_preset(
        settings.audio_codec_preset_index,
        audio_priority,
        &settings.audio_codec_custom_priority,
    );
    queue.set_retries(settings.retries);
}

/// プリセット番号とカスタム配列から映像コーデック優先順位を解決する。
pub fn resolve_video_priority(preset_index: usize, custom: &[usize]) -> [VideoCodec; 7] {
    let preset = VideoCodecPreset::from_index(preset_index);
    if preset == VideoCodecPreset::Custom {
        decode_video_priority(custom)
    } else {
        preset.priority()
    }
}

/// プリセット番号とカスタム配列から音声コーデック優先順位を解決する。
pub fn resolve_audio_priority(preset_index: usize, custom: &[usize]) -> [AudioCodec; 7] {
    let preset = AudioCodecPreset::from_index(preset_index);
    if preset == AudioCodecPreset::Custom {
        decode_audio_priority(custom)
    } else {
        preset.priority()
    }
}

pub(crate) fn decode_video_priority(indices: &[usize]) -> [VideoCodec; 7] {
    let mut priority = DEFAULT_VIDEO_CODEC_PRIORITY;
    let mut seen = Vec::new();
    for index in indices {
        if let Some(codec) = VideoCodec::ALL.get(*index)
            && !seen.contains(codec)
        {
            seen.push(*codec);
        }
    }
    for codec in DEFAULT_VIDEO_CODEC_PRIORITY {
        if !seen.contains(&codec) {
            seen.push(codec);
        }
    }
    priority.copy_from_slice(&seen[..7]);
    priority
}

pub(crate) fn decode_audio_priority(indices: &[usize]) -> [AudioCodec; 7] {
    let mut priority = DEFAULT_AUDIO_CODEC_PRIORITY;
    let mut seen = Vec::new();
    for index in indices {
        if let Some(codec) = AudioCodec::ALL.get(*index)
            && !seen.contains(codec)
        {
            seen.push(*codec);
        }
    }
    for codec in DEFAULT_AUDIO_CODEC_PRIORITY {
        if !seen.contains(&codec) {
            seen.push(codec);
        }
    }
    priority.copy_from_slice(&seen[..7]);
    priority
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
            audio_container_index: Container::Flac.index(),
            retries: 5,
            ..AppSettings::default()
        };

        apply_download_settings(&mut queue, &settings);

        assert_eq!(queue.settings().quality(), Quality::P720);
        assert_eq!(queue.settings().audio(), AudioQuality::Kbps128);
        assert_eq!(queue.settings().container(), Container::Mkv);
        assert_eq!(queue.settings().audio_container(), Container::Flac);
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
