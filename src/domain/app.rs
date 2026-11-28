//! アプリの表示名とバージョン。

pub const APP_DIR_NAME: &str = "tree-movie-downloader";
pub const APP_NAME: &str = "TreeMovieDownloader";
pub const APP_DISPLAY_NAME: &str = "Tree Movie Downloader";
pub const APP_VERSION: &str = match option_env!("TMD_APP_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
