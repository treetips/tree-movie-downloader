//! 具象実装の組み立て。

use std::sync::Arc;

use crate::application::download::engine::{CompletionReporter, DownloadEngine, ThumbnailLoader};
use crate::application::download::playlist::PlaylistLoader;
use crate::application::files::FileLauncher;
use crate::application::services::AppServices;
use crate::application::settings::{AppResources, SettingsStore};
use crate::application::tools::ManagedTools;
use crate::application::updates::AppUpdater;
use crate::application::wallpaper::WallpaperDecoder;
use crate::infrastructure::file_actions::MacFileLauncher;
use crate::infrastructure::playlist::HttpPlaylistLoader;
use crate::infrastructure::session::JsonSessionStore;
use crate::infrastructure::settings::{FileAppResources, JsonSettingsStore, default_downloads_dir};
use crate::infrastructure::thumbnail::HttpThumbnailLoader;
use crate::infrastructure::tools::GitHubManagedTools;
use crate::infrastructure::updater::GitHubAppUpdater;
use crate::infrastructure::wallpaper::ImageWallpaperDecoder;
use crate::infrastructure::yt_dlp::{OsCompletionReporter, YtDlpEngine};

pub(crate) fn build_services() -> AppServices {
    let settings: Arc<dyn SettingsStore> = Arc::new(JsonSettingsStore::new());
    let resources: Arc<dyn AppResources> = Arc::new(FileAppResources::new());
    let tools: Arc<dyn ManagedTools> = Arc::new(GitHubManagedTools::new());
    let app_updater: Arc<dyn AppUpdater> = Arc::new(GitHubAppUpdater::new());
    let download_engine: Arc<dyn DownloadEngine> = Arc::new(YtDlpEngine::new());
    let completion_reporter: Arc<dyn CompletionReporter> = Arc::new(OsCompletionReporter::new(
        settings.clone(),
        resources.clone(),
    ));
    let files: Arc<dyn FileLauncher> = Arc::new(MacFileLauncher::new());
    let thumbnails: Arc<dyn ThumbnailLoader> = Arc::new(HttpThumbnailLoader::new());
    let playlist_loader: Arc<dyn PlaylistLoader> = Arc::new(HttpPlaylistLoader::new());
    let wallpaper_decoder: Arc<dyn WallpaperDecoder> = Arc::new(ImageWallpaperDecoder::new());

    let services = AppServices {
        settings,
        session: Arc::new(JsonSessionStore::new()),
        resources,
        tools,
        app_updater,
        download_engine,
        completion_reporter,
        files,
        thumbnails,
        playlist_loader,
        wallpaper_decoder,
        default_destination: default_downloads_dir(),
    };
    let settings_for_warmup = services.settings.clone();
    std::thread::spawn(move || {
        let _ = settings_for_warmup.load();
    });
    services
}
