//! 壁紙ファイルの読み込みと画像デコード。

use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::Path;

use crate::application::wallpaper::{WallpaperData, WallpaperDecoder};
use image::ImageDecoder as _;

const MAX_WALLPAPER_BYTES: u64 = 64 * 1024 * 1024;
const MAX_WALLPAPER_DIMENSION: u32 = 16_384;
const MAX_WALLPAPER_ALLOCATION: u64 = 512 * 1024 * 1024;

pub struct ImageWallpaperDecoder;

impl ImageWallpaperDecoder {
    pub fn new() -> Self {
        Self
    }
}

impl WallpaperDecoder for ImageWallpaperDecoder {
    fn decode_standard(&self, bytes: &[u8]) -> Result<WallpaperData, String> {
        if bytes.len() as u64 > MAX_WALLPAPER_BYTES {
            return Err("壁紙画像のサイズが64MBを超えています。".into());
        }
        let mut reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|error| format!("壁紙画像を読み込めません: {error}"))?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_WALLPAPER_DIMENSION);
        limits.max_image_height = Some(MAX_WALLPAPER_DIMENSION);
        limits.max_alloc = Some(MAX_WALLPAPER_ALLOCATION);
        reader.limits(limits);
        let decoder = reader
            .into_decoder()
            .map_err(|error| format!("壁紙画像のデコーダーを作成できません: {error}"))?;
        let image = image::DynamicImage::from_decoder(decoder)
            .map_err(|error| format!("壁紙画像をデコードできません: {error}"))?;
        decode_dynamic_image(image)
    }

    fn decode_user(&self, path: &Path) -> Result<WallpaperData, String> {
        let metadata = fs::metadata(path)
            .map_err(|error| format!("壁紙画像の情報を読み取れません: {error}"))?;
        if metadata.len() > MAX_WALLPAPER_BYTES {
            return Err("壁紙画像のサイズが64MBを超えています。".into());
        }
        if is_jxl(path) {
            let file =
                File::open(path).map_err(|error| format!("壁紙画像を開けません: {error}"))?;
            let mut decoder = jxl_oxide::integration::JxlDecoder::new(file)
                .map_err(|error| format!("JXL壁紙を読み込めません: {error}"))?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(MAX_WALLPAPER_DIMENSION);
            limits.max_image_height = Some(MAX_WALLPAPER_DIMENSION);
            limits.max_alloc = Some(MAX_WALLPAPER_ALLOCATION);
            decoder
                .set_limits(limits)
                .map_err(|error| format!("JXL壁紙の寸法またはメモリ量が大きすぎます: {error}"))?;
            let image = image::DynamicImage::from_decoder(decoder)
                .map_err(|error| format!("JXL壁紙をデコードできません: {error}"))?;
            return decode_dynamic_image(image);
        }

        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|mut file| file.read_to_end(&mut bytes))
            .map_err(|error| format!("壁紙画像を読み込めません: {error}"))?;
        self.decode_standard(&bytes)
    }
}

fn decode_dynamic_image(image: image::DynamicImage) -> Result<WallpaperData, String> {
    if image.width() > MAX_WALLPAPER_DIMENSION || image.height() > MAX_WALLPAPER_DIMENSION {
        return Err("壁紙画像の寸法が大きすぎます。".into());
    }
    Ok(WallpaperData {
        width: image.width(),
        height: image.height(),
        bgra: rgba_to_bgra(image.to_rgba8()).into_raw(),
    })
}

fn is_jxl(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("jxl"))
}

/// GPUIの画像バッファはBGRA順のため、RGBAから変換する。
fn rgba_to_bgra(mut rgba: image::RgbaImage) -> image::RgbaImage {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn detects_jxl_extension_case_insensitively() {
        assert!(is_jxl(Path::new("wallpaper.jxl")));
        assert!(is_jxl(Path::new("wallpaper.JXL")));
        assert!(!is_jxl(Path::new("wallpaper.jpg")));
        assert!(!is_jxl(Path::new("wallpaper")));
    }

    #[test]
    fn converts_rgba_to_bgra_for_gpui() {
        use image::{Rgba, RgbaImage};

        let rgba = RgbaImage::from_pixel(1, 1, Rgba([10, 20, 30, 40]));
        let bgra = rgba_to_bgra(rgba);

        assert_eq!(bgra.get_pixel(0, 0).0, [30, 20, 10, 40]);
    }

    #[test]
    fn decodes_standard_wallpapers_to_bgra() {
        use std::io::Cursor;

        let source = image::RgbaImage::from_pixel(2, 1, image::Rgba([10, 20, 30, 40]));
        let mut png = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(source)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("encode wallpaper");

        let data = ImageWallpaperDecoder::new()
            .decode_standard(&png.into_inner())
            .expect("decode wallpaper");

        assert_eq!(data.width, 2);
        assert_eq!(data.height, 1);
        assert_eq!(data.bgra, vec![30, 20, 10, 40, 30, 20, 10, 40]);
    }
}
