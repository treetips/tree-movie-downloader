//! ドメインのサムネイルデータを GPUI 画像へ変換する。
//!
//! 描画側のサムネイル表示は廃止済みだが、取得とデータ保持は残しているため、
//! 画像変換の型だけが残っている。

use std::sync::Arc;

use gpui_kit::{Image, ImageFormat};

use crate::domain::download::{ThumbnailData, ThumbnailFormat};

/// 取得したサムネイルを描画用の画像データとして保持する。
/// 表示は廃止済みのため、現在は参照されていない。
#[allow(dead_code)]
#[derive(Clone)]
pub(crate) struct Thumbnail {
    preview: Arc<Image>,
    full: Arc<Image>,
    width: u32,
    height: u32,
}

#[allow(dead_code)]
impl Thumbnail {
    pub(crate) fn from_data(data: &ThumbnailData) -> Self {
        Self {
            preview: Arc::new(Image::from_bytes(
                thumbnail_image_format(data.preview_format),
                data.preview.clone(),
            )),
            full: Arc::new(Image::from_bytes(
                thumbnail_image_format(data.format),
                data.full.clone(),
            )),
            width: data.width,
            height: data.height,
        }
    }

    pub(crate) fn preview(&self) -> Arc<Image> {
        self.preview.clone()
    }

    pub(crate) fn full(&self) -> Arc<Image> {
        self.full.clone()
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

fn thumbnail_image_format(format: ThumbnailFormat) -> ImageFormat {
    match format {
        ThumbnailFormat::Png => ImageFormat::Png,
        ThumbnailFormat::Jpeg => ImageFormat::Jpeg,
        ThumbnailFormat::Webp => ImageFormat::Webp,
        ThumbnailFormat::Gif => ImageFormat::Gif,
        ThumbnailFormat::Bmp => ImageFormat::Bmp,
        ThumbnailFormat::Tiff => ImageFormat::Tiff,
        ThumbnailFormat::Ico => ImageFormat::Ico,
        ThumbnailFormat::Pnm => ImageFormat::Pnm,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_separate_preview_and_full_formats() {
        for (full_format, expected_image_format) in [
            (ThumbnailFormat::Jpeg, ImageFormat::Jpeg),
            (ThumbnailFormat::Webp, ImageFormat::Webp),
            (ThumbnailFormat::Gif, ImageFormat::Gif),
        ] {
            let thumbnail = Thumbnail::from_data(&ThumbnailData {
                preview: b"preview".to_vec(),
                preview_format: ThumbnailFormat::Png,
                full: b"full".to_vec(),
                format: full_format,
                width: 320,
                height: 180,
            });

            assert_eq!(thumbnail.preview().format, ImageFormat::Png);
            assert_eq!(thumbnail.full().format, expected_image_format);
        }
    }
}
