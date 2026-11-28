//! 管理ツールの配布・準備・更新に関する契約。

use serde::Deserialize;

pub const YT_DLP: &str = "yt-dlp";
pub const FFMPEG: &str = "ffmpeg";
pub const DENO: &str = "deno";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ToolEntry {
    pub name: String,
    pub version: String,
    pub platform: String,
    pub url: String,
    pub sha256: String,
    #[serde(default)]
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BootstrapEvent {
    Checking,
    Downloading {
        tool: String,
        received: u64,
        total: Option<u64>,
        step: usize,
        steps: usize,
    },
    Installing {
        tool: String,
        step: usize,
        steps: usize,
    },
    Ready,
    Failed(String),
}

pub trait ManagedTools: Send + Sync {
    fn bootstrap(&self, events: smol::channel::Sender<BootstrapEvent>);

    fn check_updates(&self) -> Result<Vec<ToolEntry>, String>;

    fn install_updates(
        &self,
        entries: Vec<ToolEntry>,
        events: smol::channel::Sender<BootstrapEvent>,
    );

    fn installed_version(&self, name: &str) -> Option<String>;
}
