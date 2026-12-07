//! TreeMovieDownloader — yt-dlp を GUI で扱うデスクトップアプリ。

mod application;
#[cfg(test)]
mod architecture;
mod composition;
mod domain;
mod infrastructure;
mod presentation;

use std::borrow::Cow;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::application::i18n::set_language;
use crate::composition::build_services;
use crate::domain::settings::{AppSettings, WindowSize};
use crate::presentation::app_view::{
    AddUrls, AppView, CheckForUpdates, QuitApp, RetryFailed, StartOrPause, app_menus,
};

const ICON_PNG: &[u8] = include_bytes!("../assets/images/icon-tree-01.png");
const DEFAULT_WINDOW_WIDTH: f32 = 1280.0;
const DEFAULT_WINDOW_HEIGHT: f32 = 820.0;
const MIN_WINDOW_WIDTH: f32 = 1120.0;
const MIN_WINDOW_HEIGHT: f32 = 700.0;
const MAX_WINDOW_WIDTH: f32 = 7680.0;
const MAX_WINDOW_HEIGHT: f32 = 4320.0;

fn window_dimensions(settings: &AppSettings) -> (f32, f32) {
    let saved = settings.window_size.unwrap_or(WindowSize {
        width: DEFAULT_WINDOW_WIDTH,
        height: DEFAULT_WINDOW_HEIGHT,
    });
    let size = saved.sanitized(
        MIN_WINDOW_WIDTH,
        MIN_WINDOW_HEIGHT,
        MAX_WINDOW_WIDTH,
        MAX_WINDOW_HEIGHT,
        DEFAULT_WINDOW_WIDTH,
        DEFAULT_WINDOW_HEIGHT,
    );
    (size.width, size.height)
}

/// アプリのアセット。GPUI Kitのアイコンカタログに、アプリアイコンを追加する。
struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path {
            "images/icon-tree-01.png" => {
                return Ok(Some(Cow::Borrowed(ICON_PNG)));
            }
            "images/wallpaper/wallpaper1.jpg" => {
                return Ok(Some(Cow::Borrowed(include_bytes!(
                    "../assets/images/wallpaper/wallpaper1.jpg"
                ))));
            }
            "images/wallpaper/wallpaper2.jpg" => {
                return Ok(Some(Cow::Borrowed(include_bytes!(
                    "../assets/images/wallpaper/wallpaper2.jpg"
                ))));
            }
            "images/wallpaper/wallpaper3.jpg" => {
                return Ok(Some(Cow::Borrowed(include_bytes!(
                    "../assets/images/wallpaper/wallpaper3.jpg"
                ))));
            }
            _ => {}
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::AllAssets.list(path)?;
        for asset in [
            "images/icon-tree-01.png",
            "images/wallpaper/wallpaper1.jpg",
            "images/wallpaper/wallpaper2.jpg",
            "images/wallpaper/wallpaper3.jpg",
        ] {
            if asset.starts_with(path) {
                paths.push(asset.into());
            }
        }
        Ok(paths)
    }
}

#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use objc2::{AnyThread as _, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let bytes = ICON_PNG;
    // SAFETY: `bytes` is a static slice valid for `bytes.len()` bytes, and
    // `initWithBytes:length:` copies that data into the retained `NSData`.
    let data = unsafe {
        NSData::initWithBytes_length(
            NSData::alloc(),
            bytes.as_ptr().cast::<std::ffi::c_void>(),
            bytes.len(),
        )
    };
    let Some(icon) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return;
    };
    let application = NSApplication::sharedApplication(main_thread);
    // SAFETY: AppKit is accessed on the main thread with a valid retained image.
    unsafe {
        application.setApplicationIconImage(Some(&icon));
    }
}

#[cfg(not(target_os = "macos"))]
fn set_dock_icon() {}

fn main() {
    let services = build_services();
    let updater = services.app_updater.clone();
    std::thread::spawn(move || updater.cleanup_backups());
    gpui_kit::application()
        .with_assets(AppAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let settings = services.settings.load();
            set_language(settings.language);
            if cfg!(debug_assertions) {
                set_dock_icon();
            }

            cx.on_action(|_: &CheckForUpdates, cx| {
                let Some(window) = cx.active_window() else {
                    return;
                };
                let _ = window.update(cx, |root, window, cx| {
                    let Ok(view) = root.downcast::<AppView>() else {
                        return;
                    };
                    view.update(cx, |view, cx| view.check_for_updates(window, cx));
                });
            });
            let quit_services = services.clone();
            cx.on_action(move |_: &QuitApp, cx| {
                let _ = quit_services.settings.flush();
                cx.quit();
            });

            cx.bind_keys([
                KeyBinding::new("cmd-n", AddUrls, None),
                KeyBinding::new("cmd-enter", StartOrPause, None),
                KeyBinding::new("cmd-shift-r", RetryFailed, None),
                KeyBinding::new("cmd-q", QuitApp, None),
            ]);

            cx.set_menus(app_menus());

            let (window_width, window_height) = window_dimensions(&settings);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(120.), px(90.)),
                    size(px(window_width), px(window_height)),
                ))),
                window_min_size: Some(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT))),
                ..TitleBar::window_options()
            };

            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| AppView::new(window, services, cx))
            })
            .expect("failed to open window");
        });
}
