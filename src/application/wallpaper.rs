//! 壁紙の読み込み・デコード契約。

use std::path::Path;

#[derive(Clone, Debug)]
pub struct WallpaperData {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

pub trait WallpaperDecoder: Send + Sync {
    fn decode_standard(&self, bytes: &[u8]) -> Result<WallpaperData, String>;

    fn decode_user(&self, path: &Path) -> Result<WallpaperData, String>;
}
