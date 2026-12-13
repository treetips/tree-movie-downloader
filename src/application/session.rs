//! 前回のダウンロード状態の保存・復元。

use std::io;

use serde::{Deserialize, Serialize};

/// 前回のダウンロード状態を読み書きする port。
pub trait SessionStore: Send + Sync {
    fn load(&self) -> Option<SessionSnapshot>;

    fn save(&self, snapshot: &SessionSnapshot) -> io::Result<()>;
}

/// キュー全体のスナップショット。`version` は保存形式の版数で、読み込み時に検証する。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub destinations: Vec<String>,
    #[serde(default)]
    pub items: Vec<SessionItem>,
    /// URL追加ダイアログの前回の入力値。
    #[serde(default)]
    pub dialog: Option<SessionDialogState>,
}

/// URL追加ダイアログのスナップショット。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionDialogState {
    #[serde(default)]
    pub quality: usize,
    #[serde(default)]
    pub video_container: usize,
    #[serde(default)]
    pub video_codec: usize,
    #[serde(default)]
    pub audio_container: usize,
    #[serde(default)]
    pub audio_codec: usize,
    #[serde(default)]
    pub destination: String,
    #[serde(default)]
    pub url: String,
}

/// キュー項目1件のスナップショット。
///
/// 進捗率は表示用に保存するが、復元時にそのまま使う前提ではない。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionItem {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub destination: String,
    #[serde(default)]
    pub status: usize,
    #[serde(default)]
    pub progress: f32,
    #[serde(default)]
    pub downloaded: String,
    #[serde(default)]
    pub total: String,
    #[serde(default)]
    pub quality: usize,
    #[serde(default)]
    pub audio: usize,
    #[serde(default)]
    pub container: usize,
    #[serde(default)]
    pub video_codec: usize,
    #[serde(default)]
    pub video_priority: Vec<usize>,
    #[serde(default)]
    pub audio_container: usize,
    #[serde(default)]
    pub audio_codec: usize,
    #[serde(default)]
    pub audio_priority: Vec<usize>,
    #[serde(default)]
    pub attempts: usize,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub timed_out: bool,
    #[serde(default)]
    pub output_path: Option<String>,
    #[serde(default)]
    pub partial_path: Option<String>,
    #[serde(default)]
    pub actual_height: Option<u32>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub single_item: bool,
}
