//! アプリ全体の背景画像の状態と表示。

use std::sync::Arc;

use gpui_kit::*;

use crate::application::wallpaper::WallpaperData;
use crate::domain::settings::WallpaperSource;

#[derive(Clone, Debug)]
pub struct WallpaperState {
    pub source: Option<WallpaperSource>,
    pub opacity: f32,
    pub image: Option<Arc<RenderImage>>,
}

/// 背景画像の要素を、親の領域いっぱいに描画する。
pub fn wallpaper_layer(image: Arc<RenderImage>, fit: ObjectFit) -> Div {
    div().size_full().child(WallpaperImage { image, fit })
}

/// デコード済みデータを GPUI 画像へ変換する。
pub fn wallpaper_image_from_data(data: WallpaperData) -> Arc<RenderImage> {
    let rgba = image::RgbaImage::from_raw(data.width, data.height, data.bgra)
        .expect("wallpaper decoder returned an invalid buffer");
    Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
}

struct WallpaperImage {
    image: Arc<RenderImage>,
    fit: ObjectFit,
}

impl Element for WallpaperImage {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) -> Self::PrepaintState {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        _: &mut App,
    ) {
        let image_bounds = self.fit.get_bounds(bounds, self.image.size(0));
        let _ = window.paint_image(
            bounds,
            image_bounds,
            Corners::default(),
            self.image.clone(),
            0,
            false,
        );
    }
}

impl IntoElement for WallpaperImage {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}
