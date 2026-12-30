//! アプリケーションのルートビュー。ツールバー、キュー、ログ、ステータスバーを組み立てる。

use crate::application::i18n::t;
use crate::tf;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::Focusable as _;
use gpui_kit::InteractiveElement as _;
use gpui_kit::assets::IconName;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IndexPath, Selectable as _, Sizable as _, StyledExt as _, TitleBar,
    WindowExt as _,
    button::{Button, ButtonCustomVariant, ButtonVariant, ButtonVariants},
    h_flex,
    input::{Textarea, TextareaState},
    menu::{DropdownMenu as _, PopupMenuItem},
    notification::Notification,
    progress::{Progress, ProgressCircle},
    select::{SearchableVec, Select, SelectState},
    separator::Separator,
    spinner::Spinner,
    status_bar::StatusBar,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::application::download::playlist::{playlist_fetch_url, single_video_fallback_url};
use crate::application::files::FileLauncher;
use crate::application::services::AppServices;
use crate::application::session::{SessionDialogState, SessionSnapshot};
use crate::application::settings::{
    StagedSettings, apply_download_settings, normalize_destinations, resolve_audio_priority,
    resolve_video_priority,
};
use crate::application::tools::{DENO, FFMPEG, YT_DLP};
use crate::application::wallpaper::WallpaperDecoder;
use crate::domain::app::{APP_DISPLAY_NAME, APP_NAME};
use crate::domain::download::{
    AudioCodecPreset, Container, DEFAULT_AUDIO_CONTAINER, DEFAULT_CONTAINER, DEFAULT_QUALITY,
    ItemStatus, Quality, VideoCodecPreset, audio_priority_label, container_index, is_http_url,
    video_priority_label,
};
use crate::domain::settings::{QuickDownloadSettings, WallpaperSource, WindowSize};
use crate::presentation::app_view_model::{AppViewModel, Page};
use crate::presentation::codec_editor::{CodecPriorityEditor, render_codec_editor};
use crate::presentation::download::download_manager::DownloadManager;
use crate::presentation::download::queue_table::render_queue;
use crate::presentation::download::queue_view_model::{QueueEvent, QueueModel};
use crate::presentation::flowing_light_button::{FlowingLightButton, FlowingLightFrame};
use crate::presentation::quick_download::{QuickDownloadEvent, QuickDownloadView};
use crate::presentation::settings::page::{
    SettingsPage, SettingsPageData, SettingsPageEvent, SettingsSection, apply_theme,
    initial_wallpaper_source, load_settings_data,
};
use crate::presentation::tools::bootstrap::{BootstrapPhase, ToolBootstrap};
use crate::presentation::updates::controller::{
    InstallAvailableUpdates, LibraryUpdateState, UpdateController, UpdateState,
};
use crate::presentation::wallpaper::{WallpaperState, wallpaper_image_from_data, wallpaper_layer};

gpui_kit::actions!([AddUrls, StartOrPause, RetryFailed, CheckForUpdates, QuitApp]);

/// メニューバーを現在の表示言語で組み立てる。
pub(crate) fn app_menus() -> [Menu; 1] {
    [Menu::new(APP_NAME).items([
        MenuItem::action(t("アップデートを確認"), CheckForUpdates),
        MenuItem::separator(),
        MenuItem::action(t("終了"), QuitApp),
    ])]
}

pub struct AppView {
    tool_bootstrap: Entity<ToolBootstrap>,
    update_controller: Entity<UpdateController>,
    files: Arc<dyn FileLauncher>,
    tool_versions: [Option<String>; 3],
    wallpaper_decoder: Arc<dyn WallpaperDecoder>,
    queue: Entity<QueueModel>,
    downloads: Entity<DownloadManager>,
    quick_download: Entity<QuickDownloadView>,
    wallpaper: Entity<WallpaperState>,
    settings_page: Option<Entity<SettingsPage>>,
    settings_ready: bool,
    settings_data: Option<SettingsPageData>,
    codec_editor_video: Entity<CodecPriorityEditor>,
    codec_editor_audio: Entity<CodecPriorityEditor>,
    settings_save_sender: smol::channel::Sender<StagedSettings>,
    _settings_save_task: Task<()>,
    window_size_save_task: Option<Task<()>>,
    quick_save_task: Option<Task<()>>,
    services: AppServices,
    session_save_sender: smol::channel::Sender<SessionSnapshot>,
    _session_save_task: Task<()>,
    add_dialog: Option<SessionDialogState>,
    add_dialog_restored: bool,
    add_dialog_opened: bool,
    resolving_urls: bool,
    url_input: Entity<TextareaState>,
    add_quality: Entity<SelectState<Vec<&'static str>>>,
    add_video_container: Entity<SelectState<Vec<&'static str>>>,
    add_video_codec: Entity<SelectState<Vec<&'static str>>>,
    add_audio_container: Entity<SelectState<Vec<&'static str>>>,
    add_audio_codec: Entity<SelectState<Vec<&'static str>>>,
    add_destination: Entity<SelectState<SearchableVec<SharedString>>>,
    view_model: Entity<AppViewModel>,
    wallpaper_source: Option<WallpaperSource>,
    wallpaper_image: Option<Arc<RenderImage>>,
    wallpaper_previous_image: Option<Arc<RenderImage>>,
    wallpaper_transition: u64,
    wallpaper_generation: u64,
    wallpaper_initialized: bool,
    wallpaper_task: Option<Task<()>>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl AppView {
    pub fn new(window: &mut Window, services: AppServices, cx: &mut Context<Self>) -> Self {
        Self::new_inner(window, services, true, cx)
    }

    /// background_checks が false のときは実スレッドを使う更新確認と
    /// ツール準備を開始しない。テスト基盤は他スレッドからのwakeを
    /// 非決定的として検出するため、UIテストでは false を使う。
    fn new_inner(
        window: &mut Window,
        services: AppServices,
        background_checks: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let codec_editor_video = cx.new(|_| CodecPriorityEditor::new(true));
        let codec_editor_audio = cx.new(|_| CodecPriorityEditor::new(false));
        let (settings_save_sender, save_receiver) = smol::channel::unbounded::<StagedSettings>();
        let save_store = services.settings.clone();
        let save_view = cx.entity().downgrade();
        let settings_save_task = cx.spawn_in(window, async move |_, cx| {
            while let Ok(mut staged) = save_receiver.recv().await {
                while let Ok(newer) = save_receiver.try_recv() {
                    staged = newer;
                }
                let store = save_store.clone();
                let result = cx.background_spawn(async move { store.save(staged) }).await;
                if let Err(error) = result {
                    let _ = save_view.update_in(cx, |_, window, cx| {
                        window.push_notification(
                            Notification::error(tf!("設定を保存できませんでした: {}", error)),
                            cx,
                        );
                    });
                }
            }
        });
        let tools = services.tools.clone();
        let wallpaper_decoder = services.wallpaper_decoder.clone();
        let tool_bootstrap = cx.new(|_| ToolBootstrap::new(tools.clone()));
        if background_checks {
            tool_bootstrap.update(cx, |bootstrap, cx| bootstrap.start(cx));
        }
        let update_controller =
            cx.new(|_| UpdateController::with_ports(services.app_updater.clone(), tools.clone()));
        if background_checks {
            update_controller.update(cx, |controller, cx| controller.check_background(window, cx));
        }
        let update_subscription = cx.observe(&update_controller, |_, _, cx| cx.notify());
        let tools_for_versions = tools.clone();
        let view_for_versions = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let versions = cx
                .background_spawn(async move {
                    [
                        tools_for_versions.installed_version(YT_DLP),
                        tools_for_versions.installed_version(FFMPEG),
                        tools_for_versions.installed_version(DENO),
                    ]
                })
                .await;
            let _ = view_for_versions.update(cx, |view, cx| {
                view.tool_versions = versions.clone();
                if let Some(page) = &view.settings_page {
                    page.update(cx, |page, cx| page.set_tool_versions(versions.clone(), cx));
                }
                cx.notify();
            });
        })
        .detach();
        let library_update_controller = update_controller.clone();
        let bootstrap_subscription = cx.observe(&tool_bootstrap, move |_, bootstrap, cx| {
            cx.notify();
            let phase = bootstrap.read(cx).phase().clone();
            match phase {
                BootstrapPhase::Ready => {
                    library_update_controller.update(cx, |controller, cx| {
                        controller.check_libraries_background(cx);
                    });
                }
                BootstrapPhase::Failed(_) => {
                    library_update_controller.update(cx, |controller, cx| {
                        controller.mark_library_check_unavailable(cx);
                    });
                }
                _ => {}
            }
        });
        let queue = cx.new(|_| QueueModel::new(services.default_destination.clone()));
        // 前回のダウンロード状態を復元する（取得中だった行は一時停止で戻る）。
        let mut saved_session_json: Option<String> = None;
        let mut add_dialog: Option<SessionDialogState> = None;
        if let Some(snapshot) = services.session.load() {
            queue.update(cx, |model, _| model.restore(&snapshot));
            add_dialog = snapshot.dialog.clone();
            saved_session_json = serde_json::to_string(&queue.read(cx).snapshot()).ok();
        }
        let add_dialog_restored = add_dialog.is_some();
        let session_store = services.session.clone();
        let (session_save_sender, session_save_receiver) =
            smol::channel::unbounded::<SessionSnapshot>();
        let session_store_for_save = session_store.clone();
        let mut last_saved_session_json = saved_session_json;
        let session_save_task = cx.spawn_in(window, async move |_, cx| {
            while let Ok(mut snapshot) = session_save_receiver.recv().await {
                while let Ok(newer) = session_save_receiver.try_recv() {
                    snapshot = newer;
                }
                let Ok(json) = serde_json::to_string(&snapshot) else {
                    continue;
                };
                if last_saved_session_json.as_deref() == Some(json.as_str()) {
                    continue;
                }
                let store = session_store_for_save.clone();
                match cx
                    .background_spawn(async move { store.save(&snapshot) })
                    .await
                {
                    Ok(()) => last_saved_session_json = Some(json),
                    Err(error) => {
                        eprintln!("セッションの保存に失敗しました: {error}");
                    }
                }
            }
        });
        let running = queue.read(cx).active_item().is_some();
        let view_model = cx.new(|_| AppViewModel::new(running));
        let url_input = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder(
                "https://www.youtube.com/watch?v=...\nhttps://www.youtube.com/@channel",
            )
        });
        let add_quality = cx.new(|cx| {
            SelectState::new(
                Quality::ALL.map(|item| t(item.label())).to_vec(),
                Some(IndexPath::new(DEFAULT_QUALITY.index())),
                window,
                cx,
            )
        });
        let add_video_codec = cx.new(|cx| {
            SelectState::new(
                VideoCodecPreset::ALL
                    .iter()
                    .map(|preset| t(preset.label()))
                    .collect(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let add_audio_container = cx.new(|cx| {
            SelectState::new(
                Container::AUDIO.map(|item| t(item.label())).to_vec(),
                Some(IndexPath::new(container_index(
                    &Container::AUDIO,
                    queue.read(cx).settings().audio_container(),
                    DEFAULT_AUDIO_CONTAINER,
                ))),
                window,
                cx,
            )
        });
        let add_audio_codec = cx.new(|cx| {
            SelectState::new(
                AudioCodecPreset::ALL
                    .iter()
                    .map(|preset| t(preset.label()))
                    .collect(),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let wallpaper = cx.new(|_| WallpaperState {
            source: None,
            opacity: 1.0,
            image: None,
        });
        let view_for_settings = cx.entity().downgrade();
        let services_for_settings = services.clone();
        cx.spawn_in(window, async move |_, cx| {
            let data = cx
                .background_spawn(async move { load_settings_data(&services_for_settings) })
                .await;
            let _ = view_for_settings.update_in(cx, |view, window, cx| {
                view.apply_startup_settings(data, window, cx);
            });
        })
        .detach();
        let downloads = cx.new(|_| {
            DownloadManager::new(
                queue.clone(),
                services.download_engine.clone(),
                services.completion_reporter.clone(),
                services.settings.clone(),
                services.thumbnails.clone(),
            )
        });
        let video_editor = codec_editor_video.clone();
        let audio_editor = codec_editor_audio.clone();
        let quick_download = cx.new(|cx| {
            QuickDownloadView::new(
                queue.clone(),
                downloads.clone(),
                update_controller.clone(),
                services.files.clone(),
                video_editor,
                audio_editor,
                window,
                cx,
            )
        });
        let quick_subscription =
            cx.subscribe_in(&quick_download, window, |this, _, event, window, cx| {
                match event {
                    QuickDownloadEvent::OpenBatch => {
                        this.view_model
                            .update(cx, |model, _| model.set_page(Page::Batch));
                    }
                    QuickDownloadEvent::OpenSettings => {
                        this.open_settings_dialog(SettingsSection::General, window, cx);
                    }
                    QuickDownloadEvent::Changed => {
                        let saved = this
                            .quick_download
                            .update(cx, |view, cx| view.saved_settings(cx));
                        this.persist_quick_download(saved, cx);
                    }
                }
                cx.notify();
            });
        let settings_container = queue.read(cx).settings().container();
        let video_container_index =
            container_index(&Container::VIDEO, settings_container, DEFAULT_CONTAINER);
        let add_video_container = cx.new(|cx| {
            SelectState::new(
                Container::VIDEO.map(|item| t(item.label())).to_vec(),
                Some(IndexPath::new(video_container_index)),
                window,
                cx,
            )
        });
        let destination_labels: Vec<SharedString> = queue
            .read(cx)
            .destinations()
            .iter()
            .map(SharedString::from)
            .collect();
        let add_destination = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(destination_labels),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
            .searchable(true)
        });

        if let Some(dialog) = &add_dialog {
            url_input.update(cx, |state, cx| {
                state.set_value(dialog.url.clone(), window, cx);
            });
            let selections: [(&Entity<SelectState<Vec<&'static str>>>, usize); 5] = [
                (&add_quality, dialog.quality.min(Quality::ALL.len() - 1)),
                (
                    &add_video_container,
                    dialog.video_container.min(Container::VIDEO.len() - 1),
                ),
                (
                    &add_video_codec,
                    dialog.video_codec.min(VideoCodecPreset::ALL.len() - 1),
                ),
                (
                    &add_audio_container,
                    dialog.audio_container.min(Container::AUDIO.len() - 1),
                ),
                (
                    &add_audio_codec,
                    dialog.audio_codec.min(AudioCodecPreset::ALL.len() - 1),
                ),
            ];
            for (select, row) in selections {
                select.update(cx, |state, cx| {
                    state.set_selected_index(Some(IndexPath::new(row)), window, cx);
                });
            }
        }
        let subscription = cx.subscribe(&queue, move |this, queue_entity, event, cx| {
            let running = this.queue.read(cx).active_item().is_some();
            this.view_model
                .update(cx, |model, _| model.set_running(running));
            if matches!(event, QueueEvent::Changed) {
                let mut snapshot = queue_entity.read(cx).snapshot();
                snapshot.dialog = this.add_dialog.clone();
                let _ = this.session_save_sender.try_send(snapshot);
            }
            cx.notify();
        });

        let wallpaper_subscription = cx.observe(&wallpaper, |_, _, cx| cx.notify());
        let downloads_subscription = cx.observe(&downloads, |_, _, cx| cx.notify());

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let window_bounds_subscription = cx.observe_window_bounds(window, |this, window, cx| {
            this.persist_window_size(window, cx);
        });

        Self {
            tool_bootstrap,
            update_controller,
            files: services.files.clone(),
            tool_versions: [None, None, None],
            wallpaper_decoder,
            queue,
            downloads,
            quick_download,
            wallpaper,
            settings_page: None,
            settings_ready: false,
            settings_data: None,
            codec_editor_video,
            codec_editor_audio,
            settings_save_sender,
            _settings_save_task: settings_save_task,
            window_size_save_task: None,
            quick_save_task: None,
            session_save_sender,
            _session_save_task: session_save_task,
            add_dialog,
            add_dialog_restored,
            add_dialog_opened: false,
            resolving_urls: false,
            services,
            url_input,
            add_quality,
            add_video_container,
            add_video_codec,
            add_audio_container,
            add_audio_codec,
            add_destination,
            view_model,
            wallpaper_source: None,
            wallpaper_image: None,
            wallpaper_previous_image: None,
            wallpaper_transition: 0,
            wallpaper_generation: 0,
            wallpaper_initialized: false,
            wallpaper_task: None,
            focus_handle,
            _subscriptions: vec![
                subscription,
                wallpaper_subscription,
                downloads_subscription,
                quick_subscription,
                bootstrap_subscription,
                update_subscription,
                window_bounds_subscription,
            ],
        }
    }

    fn apply_startup_settings(
        &mut self,
        mut data: SettingsPageData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !crate::presentation::settings::page::DOWNLOAD_QUALITY_CHOICES
            .iter()
            .any(|choice| choice.index() == data.settings.quality_index)
        {
            data.settings.quality_index = DEFAULT_QUALITY.index();
        }
        data.settings.destinations = normalize_destinations(
            &data.settings.destinations.join("\n"),
            &self.services.default_destination,
        );
        let wallpaper_source = initial_wallpaper_source(&data.settings, &data.wallpapers);

        self.queue.update(cx, |model, cx| {
            apply_download_settings(model, &data.settings);
            cx.emit(QueueEvent::Changed);
            cx.notify();
        });
        apply_theme(&data.settings, window, cx);
        self.wallpaper.update(cx, |state, cx| {
            state.source = wallpaper_source;
            state.opacity = data.settings.wallpaper_opacity;
            state.image = None;
            cx.notify();
        });
        let video_priority = data.settings.video_codec_custom_priority.clone();
        let audio_priority = data.settings.audio_codec_custom_priority.clone();
        self.codec_editor_video.update(cx, |editor, cx| {
            editor.priority = video_priority;
            cx.notify();
        });
        self.codec_editor_audio.update(cx, |editor, cx| {
            editor.priority = audio_priority;
            cx.notify();
        });
        let quick_saved = data.settings.quick_download.clone();
        self.settings_data = Some(data);
        self.settings_ready = true;
        self.quick_download
            .update(cx, |view, cx| view.restore_saved(&quick_saved, window, cx));
        if !self.add_dialog_restored {
            self.sync_add_dialog_from_settings(window, cx);
        }
        self.restart_wallpaper_shuffle(cx);
        self.persist_window_size(window, cx);
        cx.notify();
    }

    fn persist_window_size(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let WindowBounds::Windowed(bounds) = window.window_bounds() else {
            return;
        };
        let size = WindowSize {
            width: bounds.size.width.as_f32(),
            height: bounds.size.height.as_f32(),
        };
        let settings = {
            let Some(data) = self.settings_data.as_mut() else {
                return;
            };
            if data.settings.window_size == Some(size) {
                return;
            }
            data.settings.window_size = Some(size);
            let mut settings = self
                .services
                .settings
                .cached()
                .unwrap_or_else(|| data.settings.clone());
            settings.window_size = Some(size);
            settings
        };
        if let Some(page) = self.settings_page.as_ref() {
            page.update(cx, |page, _| page.set_window_size(size));
        }
        let _ = self.services.settings.stage(&settings);

        self.window_size_save_task = None;
        let view = cx.entity().downgrade();
        self.window_size_save_task = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = view.update(cx, |view, cx| view.queue_window_size_save(cx));
        }));
    }

    fn queue_window_size_save(&mut self, _cx: &mut Context<Self>) {
        let Some(data) = self.settings_data.as_ref() else {
            return;
        };
        let Some(size) = data.settings.window_size else {
            return;
        };
        let mut settings = self
            .services
            .settings
            .cached()
            .unwrap_or_else(|| data.settings.clone());
        settings.window_size = Some(size);
        let revision = self.services.settings.stage(&settings);
        let _ = self
            .settings_save_sender
            .try_send(StagedSettings { settings, revision });
    }

    fn persist_quick_download(&mut self, saved: QuickDownloadSettings, cx: &mut Context<Self>) {
        if let Some(data) = self.settings_data.as_mut() {
            if data.settings.quick_download == saved {
                return;
            }
            data.settings.quick_download = saved.clone();
        } else if self
            .services
            .settings
            .cached()
            .is_some_and(|settings| settings.quick_download == saved)
        {
            return;
        }
        if let Some(page) = self.settings_page.as_ref() {
            page.update(cx, |page, _| page.set_quick_download(saved.clone()));
        }
        let Some(mut settings) = self.services.settings.cached().or_else(|| {
            self.settings_data
                .as_ref()
                .map(|data| data.settings.clone())
        }) else {
            return;
        };
        settings.quick_download = saved;
        let _ = self.services.settings.stage(&settings);

        self.quick_save_task = None;
        let view = cx.entity().downgrade();
        self.quick_save_task = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = view.update(cx, |view, cx| view.queue_quick_save(cx));
        }));
    }

    fn queue_quick_save(&mut self, _cx: &mut Context<Self>) {
        let saved = self
            .settings_data
            .as_ref()
            .map(|data| data.settings.quick_download.clone())
            .or_else(|| {
                self.services
                    .settings
                    .cached()
                    .map(|settings| settings.quick_download)
            });
        let Some(saved) = saved else {
            return;
        };
        let Some(mut settings) = self.services.settings.cached().or_else(|| {
            self.settings_data
                .as_ref()
                .map(|data| data.settings.clone())
        }) else {
            return;
        };
        settings.quick_download = saved;
        let revision = self.services.settings.stage(&settings);
        let _ = self
            .settings_save_sender
            .try_send(StagedSettings { settings, revision });
    }

    fn restart_wallpaper_shuffle(&mut self, cx: &mut Context<Self>) {
        self.wallpaper_task = None;
        let Some(data) = self.settings_data.as_ref() else {
            return;
        };
        if !data.settings.wallpaper_random {
            return;
        }
        let interval = data.settings.wallpaper_interval;
        let view = cx.entity().downgrade();
        self.wallpaper_task = Some(cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(interval.duration()).await;
                if view
                    .update(cx, |view, cx| view.shuffle_wallpaper(cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn shuffle_wallpaper(&mut self, cx: &mut Context<Self>) {
        let Some(data) = self.settings_data.as_mut() else {
            return;
        };
        let options: Vec<_> = data
            .wallpapers
            .iter()
            .filter(|wallpaper| matches!(wallpaper.source, WallpaperSource::User(_)))
            .collect();
        if options.len() < 2 {
            return;
        }
        let current = data.settings.wallpaper.as_deref();
        let current_index = options
            .iter()
            .position(|wallpaper| Some(wallpaper.id.as_str()) == current);
        let offset = crate::presentation::settings::page::random_index(
            options.len() - usize::from(current_index.is_some()),
        );
        let position = match current_index {
            Some(index) => (index + 1 + offset) % options.len(),
            None => offset,
        };
        let option = options[position];
        data.settings.wallpaper = Some(option.id.clone());
        self.wallpaper.update(cx, |state, cx| {
            state.source = Some(option.source.clone());
            state.image = None;
            cx.notify();
        });
        let settings = data.settings.clone();
        let revision = self.services.settings.stage(&settings);
        let staged = StagedSettings { settings, revision };
        let _ = self.settings_save_sender.try_send(staged);
        cx.notify();
    }

    /// 表示言語の変更を、各画面のプルダウンへ反映する。
    fn relabel_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.add_quality.read(cx).selected_index(cx);
        self.add_quality.update(cx, |state, cx| {
            state.set_items(
                Quality::ALL.map(|item| t(item.label())).to_vec(),
                window,
                cx,
            );
            state.set_selected_index(selected, window, cx);
        });
        let selected = self.add_video_container.read(cx).selected_index(cx);
        self.add_video_container.update(cx, |state, cx| {
            state.set_items(
                Container::VIDEO.map(|item| t(item.label())).to_vec(),
                window,
                cx,
            );
            state.set_selected_index(selected, window, cx);
        });
        let selected = self.add_video_codec.read(cx).selected_index(cx);
        self.add_video_codec.update(cx, |state, cx| {
            state.set_items(
                VideoCodecPreset::ALL
                    .iter()
                    .map(|preset| t(preset.label()))
                    .collect(),
                window,
                cx,
            );
            state.set_selected_index(selected, window, cx);
        });
        let selected = self.add_audio_container.read(cx).selected_index(cx);
        self.add_audio_container.update(cx, |state, cx| {
            state.set_items(
                Container::AUDIO.map(|item| t(item.label())).to_vec(),
                window,
                cx,
            );
            state.set_selected_index(selected, window, cx);
        });
        let selected = self.add_audio_codec.read(cx).selected_index(cx);
        self.add_audio_codec.update(cx, |state, cx| {
            state.set_items(
                AudioCodecPreset::ALL
                    .iter()
                    .map(|preset| t(preset.label()))
                    .collect(),
                window,
                cx,
            );
            state.set_selected_index(selected, window, cx);
        });
        self.quick_download
            .update(cx, |view, cx| view.relabel_language(window, cx));
        cx.set_menus(app_menus());
        cx.refresh_windows();
        cx.notify();
    }

    fn tools_ready(&self, cx: &App) -> bool {
        self.settings_ready && self.tool_bootstrap.read(cx).is_ready()
    }

    fn ensure_settings_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_page.is_some() {
            return;
        }
        self.wallpaper_task = None;
        let Some(data) = self.settings_data.clone() else {
            return;
        };
        let page = cx.new(|cx| {
            SettingsPage::new(
                self.queue.clone(),
                self.wallpaper.clone(),
                self.services.clone(),
                data,
                self.settings_save_sender.clone(),
                self.update_controller.clone(),
                self.view_model.clone(),
                self.tool_versions.clone(),
                SettingsSection::General,
                window,
                cx,
            )
        });
        page.update(cx, |page, cx| page.restart_wallpaper_shuffle(window, cx));
        let appearance_subscription = window.observe_window_appearance({
            let page = page.clone();
            move |window, cx| {
                page.update(cx, |page, cx| {
                    page.apply_system_appearance(window, cx);
                });
            }
        });
        let language_subscription = cx.subscribe_in(
            &page,
            window,
            |this, _, event: &SettingsPageEvent, window, cx| {
                if matches!(event, SettingsPageEvent::LanguageChanged) {
                    this.relabel_language(window, cx);
                }
            },
        );
        self.settings_page = Some(page);
        self._subscriptions
            .extend([appearance_subscription, language_subscription]);
        cx.notify();
    }

    fn page(&self, cx: &App) -> Page {
        self.view_model.read(cx).page()
    }

    fn running(&self, cx: &App) -> bool {
        self.view_model.read(cx).running()
    }

    fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.view_model.update(cx, |model, _| model.set_page(page));
        cx.notify();
    }

    /// メニューバー・Aboutから手動の更新確認を開始する。
    pub fn check_for_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tools_ready(cx) {
            return;
        }
        self.update_controller
            .update(cx, |controller, cx| controller.check_manually(window, cx));
    }

    /// 設定ダイアログを開く。About アイコンからは About を選択状態で開く。
    fn open_settings_dialog(
        &mut self,
        section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        self.ensure_settings_page(window, cx);
        let Some(page) = self.settings_page.clone() else {
            return;
        };
        page.update(cx, |page, cx| page.select_section(section, cx));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .p_0()
                .width(px(980.))
                .centered()
                .child(div().h(px(640.)).child(page.clone()))
        });
    }

    fn is_updating(&self, cx: &Context<Self>) -> bool {
        let controller = self.update_controller.read(cx);
        controller.is_installing() || controller.is_library_installing()
    }

    fn can_start_update(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.running(cx) {
            window.push_notification(
                Notification::warning(t(
                    "実行中のダウンロードを停止してから更新を開始してください。",
                )),
                cx,
            );
            return false;
        }
        true
    }

    fn open_update_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_update(window, cx) {
            return;
        }
        self.update_controller.update(cx, |controller, cx| {
            controller.open_available_dialog(window, cx)
        });
    }

    fn install_dialog_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_update(window, cx) {
            return;
        }
        self.update_controller.update(cx, |controller, cx| {
            controller.install_dialog_updates(window, cx)
        });
    }

    fn retry_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_update(window, cx) {
            return;
        }
        self.update_controller
            .update(cx, |controller, cx| controller.retry(window, cx));
    }

    fn toggle_running(&mut self, cx: &mut Context<Self>) {
        let updating = self.is_updating(cx);
        if updating {
            return;
        }
        if self.page(cx) == Page::Quick {
            self.quick_download
                .update(cx, |view, cx| view.run_primary_action(false, cx));
        } else {
            self.downloads
                .update(cx, |manager, cx| manager.toggle_all(cx));
        }
    }

    /// 完了・スキップ以外の項目をすべて開始する。
    fn start_pending(&mut self, cx: &mut Context<Self>) {
        if self.running(cx) || self.is_updating(cx) {
            return;
        }
        self.downloads
            .update(cx, |manager, cx| manager.start_pending_sites(cx));
    }

    /// 実行中のダウンロードをすべて一時停止する。
    fn pause_all_downloads(&mut self, cx: &mut Context<Self>) {
        if self.is_updating(cx) {
            return;
        }
        self.downloads
            .update(cx, |manager, cx| manager.pause_all(cx));
    }

    /// 一時停止（中断）中の項目数。
    fn paused_count(&self, cx: &App) -> usize {
        self.queue
            .read(cx)
            .items()
            .iter()
            .filter(|item| item.status() == ItemStatus::Paused)
            .count()
    }

    /// 一時停止中の項目をまとめてキャンセルする。
    ///
    /// 対象が複数あるときだけ確認ダイアログを表示する。
    fn open_cancel_queue_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_updating(cx) {
            return;
        }
        let count = self.paused_count(cx);
        if count == 0 {
            return;
        }
        if count == 1 {
            self.downloads.update(cx, |manager, cx| {
                manager.cancel_paused_all(cx);
            });
            return;
        }
        let downloads = self.downloads.clone();
        window.open_alert_dialog(cx, move |alert, _, dialog_cx| {
            let downloads = downloads.clone();
            alert
                .icon(
                    Icon::new(IconName::X)
                        .small()
                        .text_color(dialog_cx.theme().danger),
                )
                .title(t("ダウンロードをキャンセルしますか？"))
                .description(tf!("中断した{}件をキャンセルします。部分ファイルは削除されます。取得中・待機中・完了・失敗・スキップの項目とダウンロード済みのファイルは残ります。", count))
                .show_cancel(true)
                .centered()
                .ok_text(t("キャンセルする"))
                .cancel_text(t("やめる"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    downloads.update(cx, |manager, cx| {
                        manager.cancel_paused_all(cx);
                    });
                    true
                })
        });
    }

    fn retry_failed(&mut self, cx: &mut Context<Self>) {
        if self.page(cx) == Page::Quick {
            let updating = self.is_updating(cx);
            self.quick_download
                .update(cx, |view, cx| view.resume_current(updating, cx));
            return;
        }
        if self.running(cx) {
            return;
        }
        self.queue.update(cx, |model, cx| {
            if model.retry_failed() > 0 {
                cx.emit(QueueEvent::Changed);
                cx.notify();
            }
        });
    }

    fn open_add_urls_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running(cx) {
            window.push_notification(Notification::warning(t("実行中はURLを追加できません")), cx);
            return;
        }
        // 画質・コンテナ・コーデックは前回の選択を保持する（リセットしない）。
        let destination_labels: Vec<SharedString> = self
            .queue
            .read(cx)
            .destinations()
            .iter()
            .map(SharedString::from)
            .collect();
        let previous_row = self
            .add_destination
            .read(cx)
            .selected_index(cx)
            .map(|index| index.row);
        let restored_row = if !self.add_dialog_opened {
            self.add_dialog.as_ref().and_then(|dialog| {
                destination_labels
                    .iter()
                    .position(|label| *label == dialog.destination)
            })
        } else {
            None
        };
        let selected_row = restored_row
            .or_else(|| previous_row.filter(|row| *row < destination_labels.len()))
            .unwrap_or(0);
        self.add_dialog_opened = true;
        self.add_destination = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(destination_labels),
                Some(IndexPath::new(selected_row)),
                window,
                cx,
            )
            .searchable(true)
        });
        let model = self.queue.clone();
        let textarea = self.url_input.clone();
        let add_quality_select = self.add_quality.clone();
        let add_video_container_select = self.add_video_container.clone();
        let add_video_codec_select = self.add_video_codec.clone();
        let add_audio_container_select = self.add_audio_container.clone();
        let add_audio_codec_select = self.add_audio_codec.clone();
        let add_destination_select = self.add_destination.clone();
        let app_view = cx.entity();
        let video_editor = self.codec_editor_video.clone();
        let audio_editor = self.codec_editor_audio.clone();
        let focus_requested = std::cell::Cell::new(false);

        window.open_dialog(cx, move |dialog, window, dialog_cx| {
            let add_model = model.clone();
            let add_textarea = textarea.clone();
            let confirm_quality = add_quality_select.clone();
            let confirm_video_container = add_video_container_select.clone();
            let confirm_video_codec = add_video_codec_select.clone();
            let confirm_audio_container = add_audio_container_select.clone();
            let confirm_audio_codec = add_audio_codec_select.clone();
            let confirm_destination = add_destination_select.clone();
            let confirm_view = app_view.clone();
            let video_editor = video_editor.clone();
            let audio_editor = audio_editor.clone();

            if !focus_requested.replace(true) {
                textarea.focus_handle(dialog_cx).focus(window, dialog_cx);
            }

            dialog
                .title(t("URLを追加"))
                .width(px(960.))
                .centered()
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            div()
                                .text_sm()
                                .font_medium()
                                .child(t("URLを複数行入力すると一気にダウンロードキューに登録できます")),
                        )
                        .child(Textarea::new(&textarea).h(px(150.)))
                        .child(
                            h_flex()
                                .gap_3()
                                .child(
                                    v_flex()
                                        .w(px(180.))
                                        .min_w_0()
                                        .gap_1()
                                        .child(div().text_xs().font_medium().child(t("画質")))
                                        .child(Select::new(&add_quality_select).w_full()),
                                ),
                        )
                        .child(
                            h_flex()
                                .h(if add_video_codec_select
                                    .read(dialog_cx)
                                    .selected_index(dialog_cx)
                                    .map(|index| index.row)
                                    .unwrap_or(0)
                                    == VideoCodecPreset::Custom.index()
                                {
                                    px(260.)
                                } else {
                                    px(100.)
                                })
                                .gap_3()
                                .items_start()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(div().text_xs().font_medium().child(t("映像コンテナ")))
                                        .child(Select::new(&add_video_container_select).w_full())
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(dialog_cx.theme().muted_foreground)
                                                .child(
                                                    Container::VIDEO[
                                                        add_video_container_select
                                                            .read(dialog_cx)
                                                            .selected_index(dialog_cx)
                                                            .map(|index| index.row)
                                                            .unwrap_or(0)
                                                    ]
                                                    .description(),
                                                ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .justify_start()
                                        .gap_1()
                                        .child(div().text_xs().font_medium().child(t("映像コーデック")))
                                        .child(Select::new(&add_video_codec_select).w_full())
                                        .child(
                                            v_flex()
                                                .text_xs()
                                                .gap_0()
                                                .text_color(dialog_cx.theme().muted_foreground)
                                                .child({
                                                    let index = add_video_codec_select
                                                        .read(dialog_cx)
                                                        .selected_index(dialog_cx)
                                                        .map(|index| index.row)
                                                        .unwrap_or(0);
                                                    div().child(VideoCodecPreset::from_index(index).description())
                                                })
                                                .child({
                                                    let index = add_video_codec_select
                                                        .read(dialog_cx)
                                                        .selected_index(dialog_cx)
                                                        .map(|index| index.row)
                                                        .unwrap_or(0);
                                                    div().child(video_priority_label(
                                                        &VideoCodecPreset::from_index(index).priority(),
                                                    ))
                                                })
                                                .when(
                                                    add_video_codec_select
                                                        .read(dialog_cx)
                                                        .selected_index(dialog_cx)
                                                        .map(|index| index.row)
                                                        .unwrap_or(0)
                                                        == VideoCodecPreset::Custom.index(),
                                                    |editor_area| {
                                                        editor_area.child(render_codec_editor(
                                                            &video_editor,
                                                            dialog_cx,
                                                        ))
                                                    },
                                                ),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .h(if add_audio_codec_select
                                    .read(dialog_cx)
                                    .selected_index(dialog_cx)
                                    .map(|index| index.row)
                                    .unwrap_or(0)
                                    == AudioCodecPreset::Custom.index()
                                {
                                    px(260.)
                                } else {
                                    px(100.)
                                })
                                .gap_3()
                                .items_start()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_1()
                                        .child(div().text_xs().font_medium().child(t("音声コンテナ")))
                                        .child(Select::new(&add_audio_container_select).w_full())
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(dialog_cx.theme().muted_foreground)
                                                .child(
                                                    Container::AUDIO[
                                                        add_audio_container_select
                                                            .read(dialog_cx)
                                                            .selected_index(dialog_cx)
                                                            .map(|index| index.row)
                                                            .unwrap_or(0)
                                                    ]
                                                    .description(),
                                                ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .justify_start()
                                        .gap_1()
                                        .child(div().text_xs().font_medium().child(t("音声コーデック")))
                                        .child(Select::new(&add_audio_codec_select).w_full())
                                        .child(
                                            v_flex()
                                                .text_xs()
                                                .gap_0()
                                                .text_color(dialog_cx.theme().muted_foreground)
                                                .child({
                                                    let index = add_audio_codec_select
                                                        .read(dialog_cx)
                                                        .selected_index(dialog_cx)
                                                        .map(|index| index.row)
                                                        .unwrap_or(0);
                                                    div().child(AudioCodecPreset::from_index(index).description())
                                                })
                                                .child({
                                                    let index = add_audio_codec_select
                                                        .read(dialog_cx)
                                                        .selected_index(dialog_cx)
                                                        .map(|index| index.row)
                                                        .unwrap_or(0);
                                                    div().child(audio_priority_label(
                                                        &AudioCodecPreset::from_index(index).priority(),
                                                    ))
                                                })
                                                .when(
                                                    add_audio_codec_select
                                                        .read(dialog_cx)
                                                        .selected_index(dialog_cx)
                                                        .map(|index| index.row)
                                                        .unwrap_or(0)
                                                        == AudioCodecPreset::Custom.index(),
                                                    |editor_area| {
                                                        editor_area.child(render_codec_editor(
                                                            &audio_editor,
                                                            dialog_cx,
                                                        ))
                                                    },
                                                ),
                                        ),
                                ),
                        )
                        .child(
                            v_flex()
                                .w_full()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_medium()
                                        .child(t("ダウンロード先")),
                                )
                                .child(
                                    Select::new(&add_destination_select)
                                        .w_full()
                                        .icon(IconName::Search)
                                        .search_placeholder(t("保存先を検索"))
                                        .highlight_matches(true)
                                        .accessibility_label(t("ダウンロード先")),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(dialog_cx.theme().muted_foreground)
                                        .child(
                                            t("http:// または https:// で始まるURLを1行に1件ずつ貼り付けてください。動画・チャンネル・プレイリストに対応します。これらで始まらない行は追加しません。YouTubeの再生リストURL（list= 付きの動画URLを含む）は、再生リスト内の各動画URLに展開して追加します。同じURLは重複して追加できません。"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(dialog_cx.theme().muted_foreground)
                                        .child(
                                            t("選択した画質・音質・コンテナ・ダウンロード先が、入力したすべてのURLに適用されます。画質で「映像なし」を選ぶと、コンテナは音声用（m4a・mp3・opus・flac）に切り替わります。"),
                                        ),
                                ),
                        ),
                )
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cancel-add")
                                .label(t("キャンセル"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("confirm-add")
                                .primary()
                                .label(t("キューに追加"))
                                .on_click(move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                                    if confirm_view.read(cx).running(cx) {
                                        window.push_notification(
                                            Notification::warning(t("実行中はURLを追加できません")),
                                            cx,
                                        );
                                        return;
                                    }
                                    if confirm_view.read(cx).resolving_urls {
                                        window.push_notification(
                                            Notification::info(t("再生リストを取得しています…")),
                                            cx,
                                        );
                                        return;
                                    }
                                    let value = add_textarea.read(cx).value();
                                    if value.trim().is_empty() {
                                        window.push_notification(
                                            Notification::warning(
                                                t("http:// または https:// で始まるURLを1行に1件入力してください"),
                                            ),
                                            cx,
                                        );
                                        return;
                                    }

                                    let quality = confirm_quality
                                        .read(cx)
                                        .selected_index(cx)
                                        .map(|index| Quality::from_index(index.row))
                                        .unwrap_or(DEFAULT_QUALITY);
                                    let audio = confirm_view.read(cx).queue.read(cx).settings().audio();
                                    let video_container = confirm_video_container
                                        .read(cx)
                                        .selected_index(cx)
                                        .and_then(|index| Container::VIDEO.get(index.row).copied())
                                        .unwrap_or(DEFAULT_CONTAINER);
                                    let video_priority_index = confirm_video_codec
                                        .read(cx)
                                        .selected_index(cx)
                                        .map(|index| index.row)
                                        .unwrap_or(0);
                                    if video_priority_index == VideoCodecPreset::Custom.index() {
                                        let priority = confirm_view.read(cx).codec_editor_video.read(cx).priority.clone();
                                        confirm_view.update(cx, |this, cx| {
                                            this.apply_codec_priority_from_list(true, &priority, cx);
                                        });
                                    }
                                    let video_priority = resolve_video_priority(
                                        video_priority_index,
                                        &confirm_view
                                            .read(cx)
                                            .settings_data
                                            .as_ref()
                                            .map(|data| data.settings.video_codec_custom_priority.clone())
                                            .unwrap_or_default(),
                                    );
                                    let video_codec = video_priority[0];
                                    let audio_container = confirm_audio_container
                                        .read(cx)
                                        .selected_index(cx)
                                        .and_then(|index| Container::AUDIO.get(index.row).copied())
                                        .unwrap_or(DEFAULT_AUDIO_CONTAINER);
                                    let audio_priority_index = confirm_audio_codec
                                        .read(cx)
                                        .selected_index(cx)
                                        .map(|index| index.row)
                                        .unwrap_or(0);
                                    if audio_priority_index == AudioCodecPreset::Custom.index() {
                                        let priority = confirm_view.read(cx).codec_editor_audio.read(cx).priority.clone();
                                        confirm_view.update(cx, |this, cx| {
                                            this.apply_codec_priority_from_list(false, &priority, cx);
                                        });
                                    }
                                    let audio_priority = resolve_audio_priority(
                                        audio_priority_index,
                                        &confirm_view
                                            .read(cx)
                                            .settings_data
                                            .as_ref()
                                            .map(|data| data.settings.audio_codec_custom_priority.clone())
                                            .unwrap_or_default(),
                                    );
                                    let audio_codec = audio_priority[0];
                                    let destination = confirm_destination
                                        .read(cx)
                                        .selected_index(cx)
                                        .and_then(|index| {
                                            add_model
                                                .read(cx)
                                                .destinations()
                                                .get(index.row)
                                                .cloned()
                                        })
                                        .unwrap_or_default();
                                    let input_urls: Vec<String> = value
                                        .lines()
                                        .map(str::trim)
                                        .filter(|line| is_http_url(line))
                                        .map(str::to_string)
                                        .collect();
                                    let has_playlist = input_urls
                                        .iter()
                                        .any(|url| playlist_fetch_url(url).is_some());
                                    confirm_view.update(cx, |this, _cx| {
                                        this.add_dialog = Some(SessionDialogState {
                                            quality: quality.index(),
                                            video_container: Container::VIDEO
                                                .iter()
                                                .position(|container| *container == video_container)
                                                .unwrap_or(0),
                                            video_codec: video_priority_index,
                                            audio_container: Container::AUDIO
                                                .iter()
                                                .position(|container| *container == audio_container)
                                                .unwrap_or(0),
                                            audio_codec: audio_priority_index,
                                            destination: destination.clone(),
                                            url: value.to_string(),
                                        });
                                        if has_playlist {
                                            this.resolving_urls = true;
                                        }
                                    });

                                    if has_playlist {
                                        let loader =
                                            confirm_view.read(cx).services.playlist_loader.clone();
                                        let cookies_from_browser = {
                                            let view = confirm_view.read(cx);
                                            view.services
                                                .settings
                                                .cached()
                                                .or_else(|| {
                                                    view.settings_data
                                                        .as_ref()
                                                        .map(|data| data.settings.clone())
                                                })
                                                .unwrap_or_default()
                                                .cookies_from_browser
                                                .yt_dlp_value()
                                                .map(str::to_string)
                                        };
                                        let task_view = confirm_view.downgrade();
                                        let task_model = add_model.clone();
                                        let window_handle = window.window_handle();
                                        window.close_dialog(cx);
                                        window.push_notification(
                                            Notification::info(t("再生リストを取得しています…")),
                                            cx,
                                        );
                                        cx.spawn(async move |cx| {
                                            let (expanded, failures) = cx
                                                .background_spawn(async move {
                                                    let mut expanded = Vec::new();
                                                    let mut seen = HashSet::new();
                                                    let mut seen_input = HashSet::new();
                                                    let mut failures = Vec::new();
                                                    for url in input_urls
                                                        .into_iter()
                                                        .filter(|url| seen_input.insert(url.clone()))
                                                    {
                                                        if playlist_fetch_url(&url).is_some() {
                                                            match loader.load_video_urls(
                                                                &url,
                                                                cookies_from_browser.as_deref(),
                                                            ) {
                                                                Ok(urls) => {
                                                                    for url in urls {
                                                                        if seen.insert(url.clone())
                                                                        {
                                                                            expanded.push(url);
                                                                        }
                                                                    }
                                                                }
                                                                Err(error) => {
                                                                    if let Some(fallback) =
                                                                        single_video_fallback_url(
                                                                            &url,
                                                                        )
                                                                        && seen.insert(fallback.clone())
                                                                    {
                                                                        expanded.push(fallback);
                                                                    }
                                                                    failures.push(error);
                                                                }
                                                            }
                                                        } else if seen.insert(url.clone()) {
                                                            expanded.push(url);
                                                        }
                                                    }
                                                    (expanded, failures)
                                                })
                                                .await;
                                            let expanded_text = expanded.join("\n");
                                            let _ = cx.update_window(
                                                window_handle,
                                                |_, window, cx| {
                                                    let allowed = task_view
                                                        .read_with(cx, |view, cx| !view.running(cx))
                                                        .unwrap_or(false);
                                                    let added = if !allowed
                                                        || expanded_text.trim().is_empty()
                                                    {
                                                        0
                                                    } else {
                                                        task_model.update(cx, |model, cx| {
                                                            let added = model.add_urls_with(
                                                                &expanded_text,
                                                                quality,
                                                                audio,
                                                                video_container,
                                                                video_codec,
                                                                video_priority,
                                                                audio_container,
                                                                audio_codec,
                                                                audio_priority,
                                                                &destination,
                                                            );
                                                            if added > 0 {
                                                                cx.emit(QueueEvent::Changed);
                                                                cx.notify();
                                                            }
                                                            added
                                                        })
                                                    };
                                                    let _ = task_view.update(cx, |this, cx| {
                                                        this.resolving_urls = false;
                                                        cx.notify();
                                                    });
                                                    if !allowed {
                                                        window.push_notification(
                                                            Notification::warning(t(
                                                                "実行中はURLを追加できません",
                                                            )),
                                                            cx,
                                                        );
                                                    } else if added == 0 {
                                                        let message = failures
                                                            .first()
                                                            .cloned()
                                                            .unwrap_or_else(|| {
                                                                t(
                                                                    "追加できるURLがありません。URLの形式や重複を確認してください。",
                                                                )
                                                                .to_string()
                                                            });
                                                        window.push_notification(
                                                            Notification::warning(message),
                                                            cx,
                                                        );
                                                    } else if failures.is_empty() {
                                                        window.push_notification(
                                                            Notification::success(tf!(
                                                                "{}件をキューに追加しました。画質などを確認して「開始する」を押してください。",
                                                                added
                                                            )),
                                                            cx,
                                                        );
                                                    } else {
                                                        window.push_notification(
                                                            Notification::warning(tf!(
                                                                "{}件をキューに追加しました。{}件の再生リストを取得できませんでした（{}）",
                                                                added,
                                                                failures.len(),
                                                                failures[0]
                                                            )),
                                                            cx,
                                                        );
                                                    }
                                                },
                                            );
                                        })
                                        .detach();
                                        return;
                                    }

                                    let added = add_model.update(cx, |model, cx| {
                                        let added = model.add_urls_with(
                                            &value,
                                            quality,
                                            audio,
                                            video_container,
                                            video_codec,
                                            video_priority,
                                            audio_container,
                                            audio_codec,
                                            audio_priority,
                                            &destination,
                                        );
                                        if added > 0 {
                                            cx.emit(QueueEvent::Changed);
                                            cx.notify();
                                        }
                                        added
                                    });

                                    if added == 0 {
                                        window.push_notification(
                                            Notification::warning(
                                                t("追加できるURLがありません。URLの形式や重複を確認してください。"),
                                            ),
                                            cx,
                                        );
                                        return;
                                    }

                                    window.close_dialog(cx);
                                    window.push_notification(
                                        Notification::success(tf!("{}件をキューに追加しました。画質などを確認して「開始する」を押してください。", added)),
                                        cx,
                                    );
                                }),
                        ),
                )
        });
    }

    /// 設定の既定値をURL追加ダイアログへ反映する（起動時の初期表示用）。
    fn sync_add_dialog_from_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = *self.queue.read(cx).settings();
        self.add_quality.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(settings.quality().index())), window, cx);
        });
        let selected = container_index(&Container::VIDEO, settings.container(), DEFAULT_CONTAINER);
        let labels: Vec<&'static str> = Container::VIDEO.iter().map(|c| t(c.label())).collect();
        self.add_video_container.update(cx, |state, cx| {
            state.set_items(labels, window, cx);
            state.set_selected_index(Some(IndexPath::new(selected)), window, cx);
        });
        self.add_video_codec.update(cx, |state, cx| {
            state.set_items(
                VideoCodecPreset::ALL
                    .iter()
                    .map(|preset| t(preset.label()))
                    .collect(),
                window,
                cx,
            );
            state.set_selected_index(
                Some(IndexPath::new(
                    self.settings_data
                        .as_ref()
                        .map(|data| data.settings.video_codec_preset_index)
                        .unwrap_or(0),
                )),
                window,
                cx,
            );
        });
        self.add_audio_container.update(cx, |state, cx| {
            state.set_items(
                Container::AUDIO.map(|item| t(item.label())).to_vec(),
                window,
                cx,
            );
            state.set_selected_index(
                Some(IndexPath::new(container_index(
                    &Container::AUDIO,
                    settings.audio_container(),
                    DEFAULT_AUDIO_CONTAINER,
                ))),
                window,
                cx,
            );
        });
        self.add_audio_codec.update(cx, |state, cx| {
            state.set_items(
                AudioCodecPreset::ALL
                    .iter()
                    .map(|preset| t(preset.label()))
                    .collect(),
                window,
                cx,
            );
            state.set_selected_index(
                Some(IndexPath::new(
                    self.settings_data
                        .as_ref()
                        .map(|data| data.settings.audio_codec_preset_index)
                        .unwrap_or(0),
                )),
                window,
                cx,
            );
        });
    }

    fn open_clear_queue_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.running(cx) {
            return;
        }
        let model = self.queue.clone();
        let app_view = cx.entity();

        window.open_alert_dialog(cx, move |alert, _, dialog_cx| {
            let clear_model = model.clone();
            let confirm_view = app_view.clone();

            alert
                .icon(
                    Icon::new(IconName::ListX)
                        .small()
                        .text_color(dialog_cx.theme().danger),
                )
                .title(t("キューを空にしますか？"))
                .description(
                    t("待機中・失敗・完了を含むすべての項目がキューから削除されます。ダウンロード済みのファイルは削除されません。"),
                )
                .show_cancel(true)
                .centered()
                .ok_text(t("空にする"))
                .cancel_text(t("キャンセル"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    if confirm_view.read(cx).running(cx) {
                        window.push_notification(
                            Notification::warning(t("実行中はキューを空にできません")),
                            cx,
                        );
                        return false;
                    }
                    clear_model.update(cx, |model, cx| {
                        model.clear();
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                    });
                    true
                })
        });
    }

    /// 完了・スキップの項目だけをまとめて削除する確認ダイアログ。
    fn open_remove_completed_and_skipped_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.running(cx) || self.is_updating(cx) {
            return;
        }
        let count = self
            .queue
            .read(cx)
            .items()
            .iter()
            .filter(|item| item.status().is_completed_or_skipped())
            .count();
        if count == 0 {
            return;
        }
        let model = self.queue.clone();
        let app_view = cx.entity();

        window.open_alert_dialog(cx, move |alert, _, dialog_cx| {
            let clear_model = model.clone();
            let confirm_view = app_view.clone();

            alert
                .icon(
                    Icon::new(IconName::Eraser)
                        .small()
                        .text_color(dialog_cx.theme().danger),
                )
                .title(t("完了・スキップのキューを削除しますか？"))
                .description(tf!(
                    "完了・スキップした{}件の項目がキューから削除されます。ダウンロード済みのファイルは削除されません。",
                    count
                ))
                .show_cancel(true)
                .centered()
                .ok_text(t("削除する"))
                .cancel_text(t("やめる"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    if confirm_view.read(cx).running(cx) {
                        window.push_notification(
                            Notification::warning(t("実行中はキューを削除できません")),
                            cx,
                        );
                        return false;
                    }
                    clear_model.update(cx, |model, cx| {
                        model.clear_completed_and_skipped();
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                    });
                    true
                })
        });
    }

    /// 画面上部のページ切り替えメニュー。
    fn render_top_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page(cx);

        h_flex()
            .h_12()
            .px_4()
            .gap_1()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(self.nav_button(
                "nav-batch",
                Page::Batch,
                t("一括ダウンロード"),
                IconName::ListVideo,
                page,
                cx,
            ))
            .child(self.nav_button(
                "nav-quick",
                Page::Quick,
                t("かんたんダウンロード"),
                IconName::Zap,
                page,
                cx,
            ))
    }

    fn nav_button(
        &self,
        id: &'static str,
        target: Page,
        label: &'static str,
        icon: IconName,
        current: Page,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .ghost()
            .selected(target == current)
            .icon(Icon::new(icon).small())
            .label(label)
            .accessibility_label(if target == current {
                tf!("{}（現在の画面）", label)
            } else {
                label.to_string()
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_page(target, window, cx);
            }))
    }

    fn open_page(&mut self, target: Page, window: &mut Window, cx: &mut Context<Self>) {
        let changed = self.page(cx) != target;
        if changed {
            self.set_page(target, cx);
        }
        if changed && target == Page::Quick {
            self.quick_download
                .update(cx, |view, cx| view.sync_download_defaults(window, cx));
            self.quick_download
                .update(cx, |view, cx| view.sync_destinations(window, cx));
            self.quick_download
                .update(cx, |view, cx| view.focus_url(window, cx));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_batch_page(
        &self,
        total: usize,
        completed: usize,
        failed: usize,
        skipped: usize,
        overall: f32,
        empty: bool,
        finished: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .size_full()
            .child(self.render_toolbar(empty, cx))
            .child(
                div().flex_1().min_h_0().child(
                    self.render_queue(total, completed, failed, skipped, overall, finished, cx),
                ),
            )
    }

    fn render_quick_page(&self, _: &mut Context<Self>) -> AnyElement {
        self.quick_download.clone().into_any_element()
    }

    fn render_title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new().child(
            h_flex()
                .flex_1()
                .items_center()
                .gap_2()
                .px_3()
                .child(
                    Icon::new(IconName::Clapperboard)
                        .small()
                        .text_color(cx.theme().primary),
                )
                .child(div().text_sm().font_semibold().child(APP_DISPLAY_NAME))
                .child(div().flex_1())
                .child(
                    Button::new("title-settings")
                        .ghost()
                        .icon(IconName::Settings2)
                        .tooltip(t("設定"))
                        .accessibility_label(t("設定"))
                        .disabled(!self.settings_ready)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings_dialog(SettingsSection::General, window, cx);
                        })),
                )
                .child(
                    Button::new("title-about")
                        .ghost()
                        .icon(IconName::Info)
                        .tooltip("About")
                        .accessibility_label("About")
                        .disabled(!self.settings_ready)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_settings_dialog(SettingsSection::About, window, cx);
                        })),
                ),
        )
    }

    /// ヘッダー下の右上に重ねる更新通知。
    fn render_update_area(&self, cx: &mut Context<Self>) -> AnyElement {
        let (
            state,
            library_state,
            available_label,
            no_update_visible,
            app_visible,
            library_visible,
        ) = {
            let controller = self.update_controller.read(cx);
            (
                controller.state().clone(),
                controller.library_state().clone(),
                controller.available_update_label(),
                controller.no_update_visible(),
                controller.is_app_update_notification_visible(),
                controller.is_library_update_notification_visible(),
            )
        };
        let state = if app_visible {
            state
        } else {
            UpdateState::Idle
        };
        let library_state = if library_visible {
            library_state
        } else {
            LibraryUpdateState::Idle
        };

        let mut update_available = false;
        let (tint, opacity, content): (Hsla, f32, AnyElement) = if state.is_checking()
            || library_state.is_checking()
        {
            let color = cx.theme().muted_foreground;
            (
                cx.theme().muted,
                0.12,
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        ProgressCircle::new("update-checking")
                            .loading(true)
                            .size_5()
                            .color(color)
                            .accessibility_label(t("アップデートを確認中")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .child(t("アップデートを確認中")),
                    )
                    .into_any_element(),
            )
        } else if let Some((label, percent, color)) = match (&state, &library_state) {
            (UpdateState::Installing(phase), _) => Some((
                phase.status_label().to_string(),
                phase.percent(),
                cx.theme().blue,
            )),
            (_, LibraryUpdateState::Installing(phase)) => {
                Some((phase.status_label(), phase.percent(), cx.theme().primary))
            }
            _ => None,
        } {
            let mut row = h_flex()
                .items_center()
                .gap_2()
                .child(
                    ProgressCircle::new("update-install-progress")
                        .loading(percent.is_none())
                        .value(percent.unwrap_or(0.0))
                        .size_5()
                        .color(color)
                        .accessibility_label(t("アップデートのインストール進捗")),
                )
                .child(div().text_sm().font_medium().child(label));
            if let Some(percent) = percent {
                row = row.child(
                    div()
                        .min_w_10()
                        .text_right()
                        .text_sm()
                        .font_medium()
                        .text_color(cx.theme().foreground)
                        .child(format!("{percent:.0}%")),
                );
            }
            (color, 0.12, row.into_any_element())
        } else if matches!(&state, UpdateState::Failed(_))
            || matches!(&library_state, LibraryUpdateState::Failed(_))
        {
            let color = cx.theme().danger;
            (
                color,
                0.12,
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(Self::update_status_icon(IconName::CircleAlert, color))
                    .child(div().text_sm().font_medium().child(t("インストールに失敗")))
                    .child(
                        Self::update_action_button(
                            "retry-update-title",
                            t("再実行"),
                            ButtonVariant::Danger,
                        )
                        .disabled(self.running(cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.retry_update(window, cx);
                        })),
                    )
                    .child(self.update_close_button(cx))
                    .into_any_element(),
            )
        } else if let UpdateState::Installed { .. } = &state {
            let color = cx.theme().success;
            (
                color,
                0.12,
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(Self::update_status_icon(IconName::CircleCheck, color))
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .child(t("アップデートが完了しました")),
                    )
                    .child(
                        Self::update_action_button(
                            "relaunch-update-title",
                            t("再起動"),
                            ButtonVariant::Success,
                        )
                        .disabled(self.running(cx))
                        .tooltip(t("ダウンロード中は再起動できません"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.update_controller
                                .update(cx, |controller, cx| controller.relaunch(window, cx));
                        })),
                    )
                    .child(self.update_close_button(cx))
                    .into_any_element(),
            )
        } else if let Some(label) = available_label {
            update_available = true;
            let color = cx.theme().blue;
            (
                color,
                0.12,
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(Self::update_status_icon(IconName::Download, color))
                    .child(div().text_sm().font_medium().child(label))
                    .child(
                        Self::update_action_button(
                            "update-area-install",
                            t("インストール"),
                            ButtonVariant::Primary,
                        )
                        .disabled(self.running(cx))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_update_dialog(window, cx);
                        })),
                    )
                    .child(self.update_close_button(cx))
                    .into_any_element(),
            )
        } else if no_update_visible {
            (
                cx.theme().muted,
                0.05,
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(Self::update_status_icon(
                        IconName::CircleCheck,
                        cx.theme().success,
                    ))
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .child(t("アップデートは有りません")),
                    )
                    .child(self.update_close_button(cx))
                    .into_any_element(),
            )
        } else {
            return div().into_any_element();
        };

        let border_color = if update_available {
            tint.opacity(0.0)
        } else {
            tint.opacity(0.35)
        };
        let pill = h_flex()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .min_h_9()
            .rounded_full()
            .border_1()
            .border_color(border_color)
            .bg(tint.opacity(opacity))
            .text_color(cx.theme().foreground)
            .shadow_sm()
            .child(content);

        // アップデートがあるときだけ流光の縁で囲む。強調しないときは
        // 透明な枠だけを確保し、ピルの見た目と大きさを変えない。
        FlowingLightFrame::with_radius("update-area", update_available, px(18.), pill)
            .into_any_element()
    }

    fn update_close_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("dismiss-update-notification")
            .small()
            .icon(IconName::Close)
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(cx.theme().muted.opacity(0.6))
                    .foreground(cx.theme().foreground)
                    .hover(cx.theme().muted.opacity(0.25))
                    .active(cx.theme().muted.opacity(0.4)),
            )
            .rounded_full()
            .p_0()
            .tooltip(t("閉じる"))
            .accessibility_label(t("閉じる"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.update_controller
                    .update(cx, |controller, cx| controller.dismiss_notification(cx));
            }))
    }

    fn update_status_icon(icon: IconName, color: Hsla) -> impl IntoElement {
        h_flex()
            .size_7()
            .flex_shrink_0()
            .justify_center()
            .rounded_full()
            .bg(color.opacity(0.18))
            .child(Icon::new(icon).text_color(color))
    }

    fn update_action_button(
        id: &'static str,
        label: &'static str,
        variant: ButtonVariant,
    ) -> Button {
        Button::new(id)
            .small()
            .with_variant(variant)
            .label(label)
            .font_semibold()
            .rounded_full()
            .shadow_none()
    }

    /// 初回起動時など、ツールが揃うまでのダウンロード画面。
    fn render_tool_bootstrap(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = self.tool_bootstrap.read(cx).phase().clone();
        let failed = matches!(phase, BootstrapPhase::Failed(_));

        let detail: AnyElement = match &phase {
            BootstrapPhase::Checking => h_flex()
                .items_center()
                .gap_2()
                .child(Spinner::new().small().color(cx.theme().primary))
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(t("配布情報を確認しています…")),
                )
                .into_any_element(),
            BootstrapPhase::Downloading {
                tool,
                received,
                total,
                step,
                steps,
            } => {
                let percent = total
                    .filter(|total| *total > 0)
                    .map(|total| (*received as f32 / total as f32) * 100.0)
                    .unwrap_or(0.0);
                let amount = match total.filter(|total| *total > 0) {
                    Some(total) => format!("{} / {}", format_bytes(*received), format_bytes(total)),
                    None => format_bytes(*received),
                };
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_medium()
                                    .child(tf!("{} をダウンロードしています", tool)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{step} / {steps}")),
                            ),
                    )
                    .child(
                        Progress::new(("tools-download", *step))
                            .value(percent)
                            .loading(total.is_none())
                            .accessibility_label(t("ツールのダウンロード進捗")),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(amount),
                    )
                    .into_any_element()
            }
            BootstrapPhase::Installing { tool, step, steps } => v_flex()
                .gap_2()
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_medium()
                                .child(tf!("{} を配置しています…", tool)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("{step} / {steps}")),
                        ),
                )
                .child(
                    Progress::new(("tools-install", *step))
                        .loading(true)
                        .accessibility_label(t("ツールの配置進捗")),
                )
                .into_any_element(),
            BootstrapPhase::Failed(message) => v_flex()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().danger.opacity(0.35))
                .bg(cx.theme().danger.opacity(0.08))
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Icon::new(IconName::CircleAlert)
                                .small()
                                .text_color(cx.theme().danger),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_medium()
                                .text_color(cx.theme().danger)
                                .child(t("準備に失敗しました")),
                        ),
                )
                .child(div().text_sm().child(message.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(t("ネットワーク接続を確認して、再試行してください。")),
                )
                .into_any_element(),
            BootstrapPhase::Ready => h_flex().into_any_element(),
        };

        let retry = failed.then(|| {
            Button::new("retry-tools")
                .primary()
                .label(t("再試行"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.tool_bootstrap.update(cx, |bootstrap, cx| {
                        bootstrap.retry(cx);
                    });
                }))
        });

        h_flex().size_full().justify_center().items_center().p_8().child(
            v_flex()
                .w(px(560.))
                .max_w_full()
                .gap_5()
                .p_8()
                .rounded_xl()
                .border_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().popover)
                .child(
                    h_flex()
                        .items_start()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size_10()
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(cx.theme().primary.opacity(0.12))
                                .child(
                                    Icon::new(IconName::Download)
                                        .small()
                                        .text_color(cx.theme().primary),
                                ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_lg()
                                        .font_semibold()
                                        .child(t("動画ツールを準備しています")),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(
                                            t("yt-dlp・ffmpeg・Deno のうち、未準備・更新対象のツールを GitHub Releases から取得します。日常の更新確認とは分けて扱い、更新の自動インストールはしません。"),
                                        ),
                                ),
                        ),
                )
                .child(detail)
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(t("準備が完了すると自動的にメイン画面へ進みます。")),
                        )
                        .children(retry),
                ),
        )
    }

    fn can_add_urls(running: bool) -> bool {
        AppViewModel::can_add_urls(running)
    }

    fn can_delete_all_queue(running: bool, empty: bool, updating: bool) -> bool {
        AppViewModel::can_delete_all_queue(running, empty, updating)
    }

    fn can_remove_completed_and_skipped(running: bool, has_target: bool, updating: bool) -> bool {
        AppViewModel::can_remove_completed_and_skipped(running, has_target, updating)
    }

    fn can_copy_incomplete_urls(has_target: bool, updating: bool) -> bool {
        AppViewModel::can_copy_incomplete_urls(has_target, updating)
    }

    fn can_start_queue(running: bool, has_startable: bool) -> bool {
        AppViewModel::can_start_queue(running, has_startable)
    }

    fn add_button_highlighted(empty: bool, running: bool) -> bool {
        AppViewModel::add_button_highlighted(empty, running)
    }

    fn start_button_highlighted(running: bool, has_startable: bool, updating: bool) -> bool {
        AppViewModel::start_button_highlighted(running, has_startable, updating)
    }

    fn render_toolbar(&self, empty: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.running(cx);
        let updating = self.is_updating(cx);
        let paused = self.paused_count(cx);
        let interrupted = paused > 0;
        let can_delete_all = Self::can_delete_all_queue(running, empty, updating);
        let can_remove_completed = Self::can_remove_completed_and_skipped(
            running,
            self.queue.read(cx).has_completed_or_skipped(),
            updating,
        );
        let can_copy_incomplete =
            Self::can_copy_incomplete_urls(self.queue.read(cx).has_incomplete(), updating);
        let can_open_bulk = can_delete_all || can_remove_completed || can_copy_incomplete;
        let bulk_queue = self.queue.clone();
        let bulk_view = cx.entity();
        let has_startable = self.queue.read(cx).has_startable();
        let can_start = Self::can_start_queue(running, has_startable) && !updating;
        let start_highlighted = Self::start_button_highlighted(running, has_startable, updating);
        let can_suspend = !updating && running;
        let can_cancel = !updating && interrupted;

        h_flex()
            .h_12()
            .px_4()
            .gap_2()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(Self::add_urls_button(
                "add-urls",
                running,
                Self::add_button_highlighted(empty, running),
                cx,
            ))
            .child(Self::start_queue_button(can_start, start_highlighted, cx))
            .child(
                Button::new("suspend-queue")
                    .icon(IconName::Pause)
                    .label(t("中断する"))
                    .tooltip(
                        t("全てのダウンロード処理を一時中断します。\n中断したキューは再開することができます。"),
                    )
                    .disabled(!can_suspend)
                    .on_click(cx.listener(|this, _, _, cx| this.pause_all_downloads(cx))),
            )
            .child(
                Button::new("cancel-queue")
                    .outline()
                    .danger()
                    .icon(IconName::X)
                    .label(t("キャンセルする"))
                    .tooltip(
                        t("中断したキューを対象に、\nダウンロード時に作成された一時ファイルを極力削除してキューから削除します。"),
                    )
                    .disabled(!can_cancel)
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.open_cancel_queue_dialog(window, cx)
                        }),
                    ),
            )
            .child(
                Button::new("bulk-actions")
                    .icon(IconName::ChevronDown)
                    .label(t("一括操作"))
                    .tooltip(t("キューをまとめて操作します。"))
                    .disabled(!can_open_bulk)
                    .dropdown_menu(move |menu, _, _| {
                        let all_view = bulk_view.clone();
                        let remove_view = bulk_view.clone();
                        let copy_queue = bulk_queue.clone();
                        menu.item(
                            PopupMenuItem::new(t("キューを全削除する"))
                                .icon(IconName::ListX)
                                .disabled(!can_delete_all)
                                .on_click(move |_, window, cx| {
                                    all_view.update(cx, |this, cx| {
                                        this.open_clear_queue_dialog(window, cx);
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new(t("完了・スキップのキューを削除"))
                                .icon(IconName::Eraser)
                                .disabled(!can_remove_completed)
                                .on_click(move |_, window, cx| {
                                    remove_view.update(cx, |this, cx| {
                                        this.open_remove_completed_and_skipped_dialog(window, cx);
                                    });
                                }),
                        )
                        .item(
                            PopupMenuItem::new(t("未完了のキューのURLをコピー"))
                                .icon(IconName::Copy)
                                .disabled(!can_copy_incomplete)
                                .on_click(move |_, window, cx| {
                                    let urls = copy_queue.read(cx).incomplete_urls();
                                    if urls.is_empty() {
                                        return;
                                    }
                                    let count = urls.len();
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        urls.join("\n"),
                                    ));
                                    window.push_notification(
                                        Notification::success(tf!(
                                            "{}件のURLをクリップボードにコピーしました",
                                            count
                                        )),
                                        cx,
                                    );
                                }),
                        )
                    }),
            )
    }

    /// 流光ボタンの地（黒）の上で使う、塗りを持たないボタンの見た目。
    fn flowing_light_button_variant(cx: &App) -> ButtonCustomVariant {
        let white = hsla(0.0, 0.0, 1.0, 1.0);
        ButtonCustomVariant::new(cx)
            .foreground(white)
            .hover(white.opacity(0.08))
            .active(white.opacity(0.16))
    }

    fn start_queue_button(
        can_start: bool,
        highlighted: bool,
        cx: &mut Context<Self>,
    ) -> FlowingLightButton {
        let mut button = Button::new("start-queue")
            .icon(IconName::Play)
            .label(t("開始する"))
            .tooltip(t("完了・スキップ以外のキューを開始します。"))
            .disabled(!can_start);

        // 流光で強調するときはボタン自身の塗りを消し、黒い地と虹色の縁に任せる。
        // 文字とアイコンは白にし、ホバー・押下は白の薄い重ねで示す。
        // 呼び出し元では highlighted は can_start と同じ条件で渡される。
        button = if highlighted {
            button
                .custom(Self::flowing_light_button_variant(cx))
                .large()
                .font_semibold()
        } else {
            button
        };

        FlowingLightButton::new(
            "start-queue",
            highlighted,
            button.on_click(cx.listener(|this, _, _, cx| this.start_pending(cx))),
        )
    }

    fn add_urls_button(
        id: &'static str,
        running: bool,
        highlighted: bool,
        cx: &mut Context<Self>,
    ) -> FlowingLightButton {
        let can_add = Self::can_add_urls(running);
        let text_color = cx.theme().green;

        FlowingLightButton::new(
            id,
            highlighted,
            Button::new(id)
                .icon(IconName::Plus)
                .label(t("URLを追加…"))
                .tooltip(if running {
                    t("実行中はURLを追加できません")
                } else {
                    t("URLを追加（⌘N）")
                })
                .disabled(!can_add)
                .when(can_add, |this| {
                    if highlighted {
                        this.custom(Self::flowing_light_button_variant(cx))
                            .large()
                            .font_semibold()
                    } else {
                        this.secondary().large().font_bold().text_color(text_color)
                    }
                })
                .on_click(cx.listener(|this, _, window, cx| this.open_add_urls_dialog(window, cx))),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_queue(
        &self,
        total: usize,
        completed: usize,
        failed: usize,
        skipped: usize,
        overall: f32,
        finished: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let content: AnyElement = if total == 0 {
            render_empty_queue(self.running(cx), cx).into_any_element()
        } else {
            render_queue(
                &self.queue,
                &self.downloads,
                self.running(cx),
                self.is_updating(cx),
                self.files.clone(),
                cx,
            )
        };

        v_flex()
            .size_full()
            .child(
                h_flex()
                    .h_11()
                    .px_4()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_1()
                            .child(
                                Icon::new(IconName::ListVideo)
                                    .xsmall()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .child(tf!("{}件のキュー", total)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(tf!("{}/{} 完了", completed, total)),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            gpui_kit::component::progress::Progress::new("queue-overall")
                                .value(if finished { 100.0 } else { overall })
                                .color(if finished {
                                    if failed > 0 {
                                        cx.theme().danger
                                    } else if skipped == total {
                                        cx.theme().warning
                                    } else {
                                        cx.theme().success
                                    }
                                } else {
                                    cx.theme().primary
                                })
                                .small(),
                        ),
                    )
                    .child(
                        div()
                            .w_10()
                            .text_xs()
                            .text_right()
                            .text_color(if finished {
                                cx.theme().foreground
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(if finished {
                                t("終了").to_string()
                            } else {
                                format!("{overall:.0}%")
                            }),
                    ),
            )
            .child(
                div()
                    .id("queue-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .child(content),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn render_status_bar(
        &self,
        running: bool,
        total: usize,
        completed: usize,
        failed: usize,
        active_count: usize,
        active_url: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (status_color, status_label) = if running {
            (cx.theme().success, t("実行中"))
        } else {
            (cx.theme().muted_foreground, t("待機中"))
        };

        let center = match active_url {
            Some(url) if active_count > 1 => div()
                .max_w(px(560.))
                .truncate()
                .text_color(cx.theme().muted_foreground)
                .child(tf!("{}サイトで取得中: {}", active_count, url))
                .into_any_element(),
            Some(url) => div()
                .max_w(px(560.))
                .truncate()
                .text_color(cx.theme().muted_foreground)
                .child(tf!("取得中: {}", url))
                .into_any_element(),
            None if total == 0 => div()
                .text_color(cx.theme().muted_foreground)
                .child(t("キューは空です"))
                .into_any_element(),
            None => div()
                .text_color(cx.theme().muted_foreground)
                .child(t("待機中"))
                .into_any_element(),
        };

        StatusBar::new()
            .left(
                h_flex()
                    .items_center()
                    .gap_1p5()
                    .child(div().size_2().rounded_full().bg(status_color))
                    .child(div().font_medium().child(status_label)),
            )
            .left(Separator::vertical())
            .left(tf!("完了 {} / {}", completed, total))
            .left(Separator::vertical())
            .left(tf!("失敗 {}", failed))
            .child(center)
    }
}

fn render_empty_queue(running: bool, cx: &mut Context<AppView>) -> impl IntoElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_3()
        .text_center()
        .child(
            Icon::new(IconName::ListVideo)
                .size_10()
                .text_color(cx.theme().muted_foreground),
        )
        .child(div().text_sm().font_medium().child(t("キューは空です")))
        .child(AppView::add_urls_button(
            "empty-add-urls",
            running,
            AppView::add_button_highlighted(true, running),
            cx,
        ))
}

fn format_bytes(value: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = value as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub(crate) const APP_UPDATE_COMPLETED_MESSAGE: &str =
    "アプリの更新が完了しました。再起動すると適用されます。";

pub(crate) fn app_update_available_message(version: &str) -> String {
    tf!("アプリを v{} にアップデートできます。", version)
}

impl AppView {
    fn start_wallpaper_load(&mut self, source: WallpaperSource, cx: &mut Context<Self>) {
        self.wallpaper_previous_image = self.wallpaper_image.take();
        self.wallpaper_image = None;
        self.wallpaper_source = Some(source.clone());
        self.wallpaper_generation = self.wallpaper_generation.wrapping_add(1);
        let generation = self.wallpaper_generation;

        let decoder = self.wallpaper_decoder.clone();
        let wallpaper = self.wallpaper.clone();
        let view = cx.entity().downgrade();
        cx.spawn(async move |_, cx| {
            let source_for_load = source.clone();
            let source_for_check = source.clone();
            let data = cx
                .background_spawn(async move {
                    let WallpaperSource::User(path) = &source_for_load;
                    let data = decoder.decode_user(path);
                    data.map(wallpaper_image_from_data)
                })
                .await;
            let Ok(image) = data else {
                return;
            };
            let _ = view.update(cx, |view, cx| {
                if view.wallpaper_source.as_ref() != Some(&source_for_check)
                    || view.wallpaper_generation != generation
                {
                    return;
                }
                view.wallpaper_image = Some(image.clone());
                wallpaper.update(cx, |state, cx| {
                    state.image = Some(image);
                    cx.notify();
                });
                cx.notify();
            });
        })
        .detach();
    }
    /// 編集中のリストから優先順位を反映する。
    fn apply_codec_priority_from_list(
        &mut self,
        video: bool,
        list: &[usize],
        cx: &mut Context<Self>,
    ) {
        let mut padded = list.to_vec();
        for index in 0..7 {
            if !padded.contains(&index) {
                padded.push(index);
            }
        }
        let mut array = [0usize; 7];
        array.copy_from_slice(&padded[..7]);
        self.apply_codec_priority(video, array, cx);
    }

    /// カスタム優先順位を設定とキューへ反映する。
    fn apply_codec_priority(&mut self, video: bool, priority: [usize; 7], cx: &mut Context<Self>) {
        let Some(data) = self.settings_data.as_mut() else {
            return;
        };
        if video {
            data.settings.video_codec_custom_priority = priority.to_vec();
        } else {
            data.settings.audio_codec_custom_priority = priority.to_vec();
        }
        if video {
            data.settings.video_codec_preset_index = VideoCodecPreset::Custom.index();
        } else {
            data.settings.audio_codec_preset_index = AudioCodecPreset::Custom.index();
        }
        let video_preset = data.settings.video_codec_preset_index;
        let audio_preset = data.settings.audio_codec_preset_index;
        let video_custom = data.settings.video_codec_custom_priority.clone();
        let audio_custom = data.settings.audio_codec_custom_priority.clone();
        self.queue.update(cx, |model, cx| {
            model.set_video_codec_preset(
                video_preset,
                resolve_video_priority(video_preset, &video_custom),
                &video_custom,
            );
            model.set_audio_codec_preset(
                audio_preset,
                resolve_audio_priority(audio_preset, &audio_custom),
                &audio_custom,
            );
            cx.emit(QueueEvent::Changed);
            cx.notify();
        });
    }
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (total, completed, failed, skipped, overall, active_count, active_url, finished) = {
            let model = self.queue.read(cx);
            let active = model.active_item();
            (
                model.items().len(),
                model.completed_count(),
                model.failed_count(),
                model.skipped_count(),
                model.overall_progress(),
                model.active_count(),
                active.map(|item| SharedString::from(item.url().as_ref())),
                model.is_finished(),
            )
        };
        let running = self.running(cx);
        let empty = total == 0;
        let page = self.page(cx);
        let tools_ready = self.tools_ready(cx);
        let page_content: AnyElement = match page {
            Page::Batch => self
                .render_batch_page(
                    total, completed, failed, skipped, overall, empty, finished, cx,
                )
                .into_any_element(),
            Page::Quick => self.render_quick_page(cx),
        };

        let wallpaper = self.wallpaper.read(cx).clone();
        // ツール準備中は背景画像のデコードを後回しにし、ダウンロード開始を優先する。
        let source_changed = tools_ready && self.wallpaper_source != wallpaper.source;
        let start_fade = self.wallpaper_initialized && source_changed;
        if source_changed {
            if let Some(source) = wallpaper.source.clone() {
                self.start_wallpaper_load(source, cx);
            } else {
                self.wallpaper_previous_image = self.wallpaper_image.take();
                self.wallpaper_image = None;
                self.wallpaper_source = None;
            }
            if start_fade {
                self.wallpaper_transition += 1;
            }
        }
        self.wallpaper_initialized = true;

        let animate = self.wallpaper_transition > 0;
        let fade = |el: Div, name: &'static str, direction: f32| {
            let animation =
                Animation::new(Duration::from_millis(400)).with_easing(|t| t * t * (3.0 - 2.0 * t));
            el.with_animation(
                ElementId::NamedInteger(name.into(), self.wallpaper_transition),
                animation,
                move |el, delta| {
                    let opacity = if direction > 0.0 { delta } else { 1.0 - delta };
                    el.opacity(opacity)
                },
            )
            .into_any_element()
        };

        let previous = self.wallpaper_previous_image.clone().map(|image| {
            let layer = wallpaper_layer(image, ObjectFit::Contain);
            if animate {
                fade(layer, "wallpaper-fade-out", -1.0)
            } else {
                layer.into_any_element()
            }
        });
        let current = self.wallpaper_image.clone().map(|image| {
            let layer = wallpaper_layer(image, ObjectFit::Contain);
            if animate {
                fade(layer, "wallpaper-fade-in", 1.0)
            } else {
                layer.into_any_element()
            }
        });
        let wallpaper_layers = if tools_ready && (previous.is_some() || current.is_some()) {
            Some(
                div()
                    .size_full()
                    .when_some(previous, |this, layer| {
                        this.child(div().absolute().inset_0().child(layer))
                    })
                    .when_some(current, |this, layer| {
                        this.child(div().absolute().inset_0().child(layer))
                    })
                    .into_any_element(),
            )
        } else {
            None
        };

        v_flex()
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .track_focus(&self.focus_handle)
            .key_context("tree-movie-downloader")
            .on_action(cx.listener(|this, _: &AddUrls, window, cx| {
                if !this.tools_ready(cx) {
                    return;
                }
                if !window.has_active_dialog(cx) {
                    if this.page(cx) == Page::Quick {
                        this.quick_download
                            .update(cx, |view, cx| view.focus_url(window, cx));
                    } else {
                        if this.page(cx) != Page::Batch {
                            this.view_model
                                .update(cx, |model, _| model.set_page(Page::Batch));
                            cx.notify();
                        }
                        this.open_add_urls_dialog(window, cx);
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &StartOrPause, window, cx| {
                if !this.tools_ready(cx) || window.has_active_dialog(cx) {
                    return;
                }
                this.toggle_running(cx);
            }))
            .on_action(cx.listener(|this, _: &RetryFailed, window, cx| {
                if !this.tools_ready(cx) || window.has_active_dialog(cx) {
                    return;
                }
                this.retry_failed(cx);
            }))
            .on_action(
                cx.listener(|this, _: &InstallAvailableUpdates, window, cx| {
                    this.install_dialog_updates(window, cx);
                }),
            )
            .child(self.render_title_bar(cx))
            .when(tools_ready, |this| this.child(self.render_top_menu(cx)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .when_some(wallpaper_layers, |this, layers| {
                        this.child(
                            div()
                                .absolute()
                                .inset_0()
                                .overflow_hidden()
                                .opacity(wallpaper.opacity.clamp(0.0, 1.0))
                                .child(layers),
                        )
                    })
                    .child(div().size_full().child(if tools_ready {
                        page_content
                    } else {
                        self.render_tool_bootstrap(cx).into_any_element()
                    }))
                    .child(
                        h_flex()
                            .absolute()
                            .top_0()
                            .right_3()
                            .h_12()
                            .items_center()
                            .child(self.render_update_area(cx)),
                    ),
            )
            .when(tools_ready, |this| {
                this.child(self.render_status_bar(
                    running,
                    total,
                    completed,
                    failed,
                    active_count,
                    active_url,
                    cx,
                ))
            })
    }
}

#[cfg(test)]
mod tests {

    use gpui_kit::component::TitleBar;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{App, AppContext as _, Entity, TestAppContext};

    use super::{AppView, load_settings_data};
    use crate::presentation::settings::page::SettingsSection;

    /// 設定の保存先だけを一時ディレクトリへ差し替えたサービスを用意する。
    /// 環境変数HOMEには触れないため、他のテストと競合しない。
    fn isolated_services() -> crate::application::services::AppServices {
        let mut services = crate::composition::build_services();
        let dir = std::env::temp_dir().join("tree-movie-downloader-ui-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create test settings dir");
        services.settings = std::sync::Arc::new(
            crate::infrastructure::settings::JsonSettingsStore::with_path(
                dir.join("settings.json"),
            ),
        );
        services.session = std::sync::Arc::new(
            crate::infrastructure::session::JsonSessionStore::with_path(dir.join("session.json")),
        );
        services
    }

    fn current_section(cx: &App, view: &Entity<AppView>) -> Option<SettingsSection> {
        view.read(cx)
            .settings_page
            .as_ref()
            .map(|page| page.read(cx).section())
    }

    #[gpui_kit::test]
    fn settings_dialog_opens_and_switches_sections(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let services = isolated_services();
        let options = gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds::new(
                gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
                gpui_kit::size(gpui_kit::px(1280.), gpui_kit::px(820.)),
            ))),
            ..TitleBar::window_options()
        };
        let opening = cx.update(|cx| {
            gpui_kit::open_window(options, cx, |window, cx| {
                let view = cx.new(|cx| AppView::new_inner(window, services, false, cx));
                // 非同期の初期設定読み込みを待たずに、同期適用して対話可能にする。
                view.update(cx, |view, cx| {
                    let data = load_settings_data(&view.services);
                    view.apply_startup_settings(data, window, cx);
                });
                view
            })
        });
        cx.run_until_parked();
        let (handle, view) = {
            use std::future::Future as _;
            let mut opening = std::pin::pin!(opening);
            match opening
                .as_mut()
                .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
            {
                std::task::Poll::Ready(result) => result.expect("open test window"),
                std::task::Poll::Pending => panic!("open_window task has not finished"),
            }
        };

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(
                window.try_find("settings-nav-about").is_none(),
                "dialog starts closed"
            );

            // Aboutアイコンから開くとAboutが選択状態になる。
            window.click("title-about", cx);
            assert!(
                window
                    .try_find("settings-nav-about")
                    .is_some_and(|found| found.visible()),
                "settings dialog opens"
            );
            assert_eq!(current_section(cx, &view), Some(SettingsSection::About));

            // サイドナビで基本設定へ切り替えるとAbout内容が消える。
            window.click("settings-nav-general", cx);
            assert_eq!(current_section(cx, &view), Some(SettingsSection::General));

            // サイドナビ最下段のAboutでAboutへ戻れる。
            window.click("settings-nav-about", cx);
            assert_eq!(current_section(cx, &view), Some(SettingsSection::About));

            // Escapeで閉じ、設定アイコンからは基本設定が選択状態で開く。
            window.press("escape", cx);
            assert!(
                window.try_find("settings-nav-about").is_none(),
                "dialog closed by escape"
            );
            window.click("title-settings", cx);
            assert!(
                window
                    .try_find("settings-nav-about")
                    .is_some_and(|found| found.visible()),
                "settings dialog reopens"
            );
            assert_eq!(current_section(cx, &view), Some(SettingsSection::General));

            // 背景画像フォルダの「反映」で一覧を再読み込みしても対話を続けられる。
            window.click("refresh-wallpapers", cx);
            assert!(
                window
                    .try_find("settings-nav-about")
                    .is_some_and(|found| found.visible()),
                "dialog stays open after wallpaper refresh"
            );
            assert_eq!(current_section(cx, &view), Some(SettingsSection::General));
        })
        .expect("update test window");
    }
}
