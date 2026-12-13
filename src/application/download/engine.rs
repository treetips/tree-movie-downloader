//! ダウンロード実行の契約。

use crate::tf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32};

use crate::domain::download::{AudioCodec, AudioQuality, Container, Quality, VideoCodec};

#[derive(Clone)]
pub(crate) struct ActiveDownload {
    pub(crate) id: u64,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) pid: Arc<AtomicU32>,
    pub(crate) finished: Arc<AtomicBool>,
    /// キャンセル時に部分ファイルを削除するかどうか。一時停止では false のままにする。
    pub(crate) discard: Arc<AtomicBool>,
}

#[derive(Clone)]
pub(crate) struct DownloadTask {
    pub(crate) id: u64,
    pub(crate) url: String,
    pub(crate) quality: Quality,
    pub(crate) audio: AudioQuality,
    pub(crate) container: Container,
    pub(crate) video_codec: VideoCodec,
    pub(crate) video_codec_priority: [VideoCodec; 7],
    pub(crate) audio_container: Container,
    pub(crate) audio_codec: AudioCodec,
    pub(crate) audio_codec_priority: [AudioCodec; 7],
    pub(crate) destination: String,
    pub(crate) filename_template: String,
    pub(crate) cookies_from_browser: Option<String>,
    pub(crate) retries: usize,
    pub(crate) single_item: bool,
    pub(crate) force: bool,
}

pub(crate) enum DownloadEvent {
    Progress {
        id: u64,
        percent: f32,
        downloaded: String,
        total: String,
        eta: Option<String>,
        /// 書き込み中の部分ファイル。キャンセル時の削除に使う。
        partial_path: Option<String>,
    },
    Completed {
        id: u64,
        url: String,
        path: Option<String>,
        size: Option<String>,
        /// 実際の映像の高さ。音声だけのファイルや取得できない場合は None。
        height: Option<u32>,
    },
    Failed {
        id: u64,
        url: String,
        error: String,
    },
    Skipped {
        id: u64,
        path: String,
        title: Option<String>,
        thumbnail_url: Option<String>,
        size: Option<String>,
        /// 実ファイルの映像の高さ。取得できない場合は None。
        height: Option<u32>,
    },
    Metadata {
        id: u64,
        title: Option<String>,
        thumbnail_url: Option<String>,
    },
    Warning {
        id: u64,
        message: String,
    },
    Cancelled {
        id: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TerminalFeedback {
    pub(crate) success: bool,
    pub(crate) notification: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TerminalKind {
    Completed,
    Failed,
    Skipped,
    Cancelled,
}

pub(crate) fn terminal_kind(event: &DownloadEvent) -> Option<TerminalKind> {
    match event {
        DownloadEvent::Completed { .. } => Some(TerminalKind::Completed),
        DownloadEvent::Failed { .. } => Some(TerminalKind::Failed),
        DownloadEvent::Skipped { .. } => Some(TerminalKind::Skipped),
        DownloadEvent::Cancelled { .. } => Some(TerminalKind::Cancelled),
        DownloadEvent::Progress { .. }
        | DownloadEvent::Metadata { .. }
        | DownloadEvent::Warning { .. } => None,
    }
}

pub(crate) fn is_terminal_event(event: &DownloadEvent) -> bool {
    terminal_kind(event).is_some()
}

pub(crate) fn terminal_feedback(event: &DownloadEvent) -> Option<TerminalFeedback> {
    match event {
        DownloadEvent::Completed { url, .. } => Some(TerminalFeedback {
            success: true,
            notification: Some(tf!("ダウンロード完了: {}", url)),
        }),
        DownloadEvent::Failed { url, .. } => Some(TerminalFeedback {
            success: false,
            notification: Some(tf!("ダウンロード失敗: {}", url)),
        }),
        DownloadEvent::Skipped { .. } => Some(TerminalFeedback {
            success: true,
            notification: None,
        }),
        DownloadEvent::Progress { .. }
        | DownloadEvent::Metadata { .. }
        | DownloadEvent::Warning { .. }
        | DownloadEvent::Cancelled { .. } => None,
    }
}

/// 完了フィードバックを OS 通知と効果音へ渡す port。
pub(crate) trait CompletionReporter: Send + Sync {
    fn report(&self, feedback: Option<TerminalFeedback>);
}

pub(crate) trait ThumbnailLoader: Send + Sync {
    fn load(&self, url: &str) -> Result<crate::domain::download::ThumbnailData, String>;
}

/// 事前スキップ判定で検出された、保存先に既存のファイル。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExistingFile {
    pub(crate) id: u64,
    pub(crate) path: String,
    /// ファイル名から推定した表示用タイトル。
    pub(crate) title: Option<String>,
    pub(crate) size: Option<String>,
    /// 実ファイルの映像の高さ。取得できない場合は None。
    pub(crate) height: Option<u32>,
}

/// yt-dlp など、ダウンロードを実行する外部処理の port。
pub(crate) trait DownloadEngine: Send + Sync {
    fn cookies_from_browser(&self) -> Option<String>;

    fn cancel(&self, active: &ActiveDownload);

    /// キャンセルした項目の部分ファイルを削除する。存在しない場合は何もしない。
    fn discard_partial(&self, path: &str);

    /// 保存先に同じIDのファイルがある項目を並列に検出する（既定は検出なし）。
    fn find_existing_files(
        &self,
        targets: &[(u64, String, String)],
        _parallelism: usize,
    ) -> Vec<ExistingFile> {
        let _ = targets;
        Vec::new()
    }

    fn run(
        &self,
        task: DownloadTask,
        cancel: Arc<AtomicBool>,
        pid: Arc<AtomicU32>,
        events: smol::channel::Sender<DownloadEvent>,
        finished: Arc<AtomicBool>,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_events_are_recognized() {
        assert!(is_terminal_event(&DownloadEvent::Completed {
            id: 1,
            url: "https://example.com".into(),
            path: None,
            size: None,
            height: None,
        }));
        assert!(is_terminal_event(&DownloadEvent::Failed {
            id: 1,
            url: "https://example.com".into(),
            error: "failed".into(),
        }));
        assert!(is_terminal_event(&DownloadEvent::Skipped {
            id: 1,
            path: "/tmp/video.mp4".into(),
            title: None,
            thumbnail_url: None,
            size: None,
            height: None,
        }));
        assert!(is_terminal_event(&DownloadEvent::Cancelled { id: 1 }));
        assert!(!is_terminal_event(&DownloadEvent::Progress {
            id: 1,
            percent: 50.0,
            downloaded: "1 MB".into(),
            total: "2 MB".into(),
            eta: None,
            partial_path: None,
        }));
    }
}
