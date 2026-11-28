//! アプリ本体更新の契約。

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub url: String,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
}

impl Version {
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        let value = value.strip_prefix('v').unwrap_or(value);
        let mut parts = value.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallEvent {
    Downloading {
        received: u64,
        total: Option<u64>,
    },
    Verifying,
    Extracting,
    Placing,
    Installed {
        app: PathBuf,
        rollback: AppPlacement,
    },
    Revealed {
        app: PathBuf,
    },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPlacement {
    pub(crate) target: PathBuf,
    pub(crate) destination: PathBuf,
    pub(crate) target_backup: Option<PathBuf>,
    pub(crate) destination_backup: Option<PathBuf>,
}

impl AppPlacement {
    #[cfg(test)]
    pub(crate) fn test_for_relaunch(destination: PathBuf) -> Self {
        Self {
            target: destination.clone(),
            destination,
            target_backup: None,
            destination_backup: None,
        }
    }
}

pub trait AppUpdater: Send + Sync {
    fn check_for_update(&self) -> Result<Option<UpdateInfo>, String>;

    fn install_update(&self, info: UpdateInfo, events: smol::channel::Sender<InstallEvent>);

    fn launch_app(&self, app: &Path) -> Result<(), String>;

    fn restore(&self, placement: &AppPlacement) -> Result<(), String>;

    fn cleanup_backups(&self);
}
