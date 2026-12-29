//! Presentation へ渡す application service の契約。

use std::sync::Arc;

use crate::application::download::engine::{CompletionReporter, DownloadEngine, ThumbnailLoader};
use crate::application::download::playlist::PlaylistLoader;
use crate::application::files::FileLauncher;
use crate::application::session::SessionStore;
use crate::application::settings::{AppResources, SettingsStore};
use crate::application::tools::ManagedTools;
use crate::application::updates::AppUpdater;
use crate::application::wallpaper::WallpaperDecoder;

#[derive(Clone)]
pub(crate) struct AppServices {
    pub(crate) settings: Arc<dyn SettingsStore>,
    pub(crate) session: Arc<dyn SessionStore>,
    pub(crate) resources: Arc<dyn AppResources>,
    pub(crate) tools: Arc<dyn ManagedTools>,
    pub(crate) app_updater: Arc<dyn AppUpdater>,
    pub(crate) download_engine: Arc<dyn DownloadEngine>,
    pub(crate) completion_reporter: Arc<dyn CompletionReporter>,
    pub(crate) files: Arc<dyn FileLauncher>,
    pub(crate) thumbnails: Arc<dyn ThumbnailLoader>,
    pub(crate) playlist_loader: Arc<dyn PlaylistLoader>,
    pub(crate) wallpaper_decoder: Arc<dyn WallpaperDecoder>,
    pub(crate) default_destination: String,
}
