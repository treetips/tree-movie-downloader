//! 設定ページ。アプリ全体の設定と、キュー全体に共通するダウンロード設定を扱う。

use crate::application::i18n::t;
use crate::tf;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{Disableable as _, TestSupportExt as _};
use gpui_kit::component::{
    ActiveTheme as _, Icon, IndexPath, Sizable as _, StyledExt as _, Theme, ThemeMode,
    WindowExt as _,
    alert::Alert,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState},
    group_box::{GroupBox, GroupBoxVariants},
    h_flex,
    hover_card::HoverCard,
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    link::Link,
    notification::Notification,
    radio::{Radio, RadioGroup},
    select::{Select, SelectEvent, SelectState},
    separator::Separator,
    slider::{Slider, SliderEvent, SliderState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::application::services::AppServices;
use crate::application::settings::{
    AppResources, SettingsStore, SoundOption, StagedSettings, WallpaperOption,
    decode_audio_priority, decode_video_priority, normalize_destinations,
};
use crate::domain::app::{APP_DISPLAY_NAME, APP_VERSION};
use crate::domain::settings::{
    AppSettings, AppearanceMode, CookieBrowser, DEFAULT_FILENAME_TEMPLATE, FontScale, Language,
    QuickDownloadSettings, ShuffleInterval, WallpaperSource, WindowSize,
};
use crate::presentation::app_view::{APP_UPDATE_COMPLETED_MESSAGE, app_update_available_message};
use crate::presentation::app_view_model::AppViewModel;
use crate::presentation::settings::theme::{hex_string, parse_hex};
use crate::presentation::updates::controller::{LibraryUpdateState, UpdateController, UpdateState};

/// ファイル名テンプレートで使える変数。
const FILENAME_VARIABLES: [(&str, &str); 11] = [
    ("uploadDate", "アップロード日"),
    ("title", "動画タイトル"),
    ("duration", "再生時間"),
    ("width", "動画の幅"),
    ("height", "動画の高さ"),
    ("vcodec", "映像コーデック"),
    ("fps", "フレームレート"),
    ("acodec", "音声コーデック"),
    ("abr", "音声ビットレート"),
    ("id", "動画ID"),
    ("ext", "ファイル拡張子"),
];
use crate::domain::download::{
    AudioCodec, AudioCodecPreset, Container, DEFAULT_QUALITY, DownloadSettings, Quality,
    RETRY_CHOICES, RETRY_LABELS, VideoCodec, VideoCodecPreset, audio_container_from_index,
    audio_priority_label, video_priority_label,
};
use crate::presentation::download::queue_view_model::{QueueEvent, QueueModel};
use crate::presentation::wallpaper::{WallpaperState, wallpaper_layer};

pub(crate) const DOWNLOAD_QUALITY_CHOICES: [Quality; 4] = [
    Quality::P1080,
    Quality::P720,
    Quality::P480,
    Quality::AudioOnly,
];

#[derive(Clone)]
pub(crate) struct SettingsPageData {
    pub(crate) settings: AppSettings,
    pub(crate) success_sounds: Vec<SoundOption>,
    pub(crate) error_sounds: Vec<SoundOption>,
    pub(crate) wallpapers: Vec<WallpaperOption>,
}

pub(crate) fn load_settings_data(services: &AppServices) -> SettingsPageData {
    let settings = services.settings.load();
    let wallpaper_folder = settings.wallpaper_folder.clone();
    let success_sound_folder = settings.success_sound_folder.clone();
    let error_sound_folder = settings.error_sound_folder.clone();
    SettingsPageData {
        wallpapers: services
            .resources
            .scan_wallpapers(wallpaper_folder.as_deref()),
        settings,
        success_sounds: services
            .resources
            .scan_sounds("success", success_sound_folder.as_deref()),
        error_sounds: services
            .resources
            .scan_sounds("error", error_sound_folder.as_deref()),
    }
}

pub(crate) fn initial_wallpaper_source(
    settings: &AppSettings,
    wallpapers: &[WallpaperOption],
) -> Option<WallpaperSource> {
    let id = settings.wallpaper.as_deref()?;
    wallpapers
        .iter()
        .find(|wallpaper| wallpaper.id == id)
        .map(|wallpaper| wallpaper.source.clone())
}

/// 設定ページが親へ通知するイベント。
#[derive(Clone, Copy, Debug)]
pub(crate) enum SettingsPageEvent {
    /// 表示言語が変更されたため、各画面の表示を更新する。
    LanguageChanged,
}

impl gpui_kit::EventEmitter<SettingsPageEvent> for SettingsPage {}

/// 設定ダイアログの左ナビで切り替えるセクション。About は最下段に固定する。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingsSection {
    General,
    Download,
    Completion,
    About,
}

impl SettingsSection {
    pub(crate) const SETTINGS: [Self; 3] = [Self::General, Self::Download, Self::Completion];

    fn id(self) -> &'static str {
        match self {
            Self::General => "settings-nav-general",
            Self::Download => "settings-nav-download",
            Self::Completion => "settings-nav-completion",
            Self::About => "settings-nav-about",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::General => t("基本設定"),
            Self::Download => t("ダウンロード"),
            Self::Completion => t("変換終了時のアクション"),
            Self::About => "About",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings2,
            Self::Download => IconName::Download,
            Self::Completion => IconName::Bell,
            Self::About => IconName::Info,
        }
    }
}

/// 設定ページの状態。
pub struct SettingsPage {
    queue: Entity<QueueModel>,
    wallpaper_state: Entity<WallpaperState>,
    settings: AppSettings,
    default_destination: String,
    settings_store: Arc<dyn SettingsStore>,
    resources: Arc<dyn AppResources>,

    success_sounds: Vec<SoundOption>,
    error_sounds: Vec<SoundOption>,
    wallpapers: Vec<WallpaperOption>,

    success_select: Entity<SelectState<Vec<SharedString>>>,
    error_select: Entity<SelectState<Vec<SharedString>>>,
    language_select: Entity<SelectState<Vec<SharedString>>>,
    wallpaper_select: Entity<SelectState<Vec<SharedString>>>,
    wallpaper_folder_input: Entity<InputState>,
    success_sound_folder_input: Entity<InputState>,
    error_sound_folder_input: Entity<InputState>,
    interval_select: Entity<SelectState<Vec<SharedString>>>,
    cookie_select: Entity<SelectState<Vec<SharedString>>>,

    opacity_slider: Entity<SliderState>,
    color_picker: Entity<ColorPickerState>,
    hex_input: Entity<InputState>,
    filename_input: Entity<InputState>,
    destination_input: Entity<TextareaState>,
    hex_invalid: bool,
    shuffle_task: Option<Task<()>>,
    save_sender: smol::channel::Sender<StagedSettings>,

    section: SettingsSection,
    tool_versions: [Option<String>; 3],
    update_controller: Entity<UpdateController>,
    view_model: Entity<AppViewModel>,

    _subscriptions: Vec<Subscription>,
}

impl SettingsPage {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        queue: Entity<QueueModel>,
        wallpaper_state: Entity<WallpaperState>,
        services: AppServices,
        data: SettingsPageData,
        save_sender: smol::channel::Sender<StagedSettings>,
        update_controller: Entity<UpdateController>,
        view_model: Entity<AppViewModel>,
        tool_versions: [Option<String>; 3],
        initial_section: SettingsSection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let AppServices {
            settings: settings_store,
            resources,
            default_destination,
            ..
        } = services;
        let SettingsPageData {
            mut settings,
            success_sounds,
            error_sounds,
            wallpapers,
        } = data;
        if !DOWNLOAD_QUALITY_CHOICES
            .iter()
            .any(|choice| choice.index() == settings.quality_index)
        {
            settings.quality_index = DEFAULT_QUALITY.index();
        }
        settings.audio_container_index =
            audio_container_from_index(settings.audio_container_index).index();
        apply_theme(&settings, window, cx);

        if let Some(id) = settings.wallpaper.as_deref()
            && !wallpapers.iter().any(|wallpaper| wallpaper.id == id)
        {
            settings.wallpaper = None;
        }

        let success_labels: Vec<SharedString> = success_sounds
            .iter()
            .map(|sound| SharedString::from(sound.label.clone()))
            .collect();
        let error_labels: Vec<SharedString> = error_sounds
            .iter()
            .map(|sound| SharedString::from(sound.label.clone()))
            .collect();
        let success_index =
            selected_sound_index(settings.success_sound.as_deref(), &success_sounds);
        let error_index = selected_sound_index(settings.error_sound.as_deref(), &error_sounds);

        let language_labels: Vec<SharedString> = Language::ALL
            .iter()
            .map(|language| SharedString::from(t(language.label())))
            .collect();
        let mut wallpaper_labels = vec![SharedString::from(t("背景無し"))];
        wallpaper_labels.extend(
            wallpapers
                .iter()
                .map(|wallpaper| SharedString::from(wallpaper.label.clone())),
        );
        let wallpaper_index = settings
            .wallpaper
            .as_deref()
            .and_then(|id| wallpapers.iter().position(|wallpaper| wallpaper.id == id))
            .map(|index| index + 1)
            .unwrap_or(0);
        let interval_labels: Vec<SharedString> = ShuffleInterval::ALL
            .iter()
            .map(|interval| SharedString::from(t(interval.label())))
            .collect();
        let cookie_labels: Vec<SharedString> = CookieBrowser::ALL
            .iter()
            .map(|browser| SharedString::from(t(browser.label())))
            .collect();

        let success_select = cx.new(|cx| {
            SelectState::new(
                success_labels,
                success_index.map(IndexPath::new),
                window,
                cx,
            )
        });
        let error_select = cx
            .new(|cx| SelectState::new(error_labels, error_index.map(IndexPath::new), window, cx));
        let language_select = cx.new(|cx| {
            SelectState::new(
                language_labels,
                Some(IndexPath::new(settings.language.index())),
                window,
                cx,
            )
        });
        let wallpaper_select = cx.new(|cx| {
            SelectState::new(
                wallpaper_labels,
                Some(IndexPath::new(wallpaper_index)),
                window,
                cx,
            )
        });
        let wallpaper_folder_input =
            cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(settings.wallpaper_folder.clone().unwrap_or_else(|| {
                        resources.default_wallpaper_folder().display().to_string()
                    }))
                    .placeholder(t("空欄時はOSの写真フォルダ"))
            });
        let success_sound_folder_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.success_sound_folder.clone().unwrap_or_default())
                .placeholder(t("空欄時はOSのミュージックフォルダ"))
        });
        let error_sound_folder_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.error_sound_folder.clone().unwrap_or_default())
                .placeholder(t("空欄時はOSのミュージックフォルダ"))
        });
        let initial_wallpaper = settings
            .wallpaper
            .as_deref()
            .and_then(|id| wallpapers.iter().find(|wallpaper| wallpaper.id == id))
            .map(|wallpaper| wallpaper.source.clone());
        wallpaper_state.update(cx, |state, _| {
            state.source = initial_wallpaper;
            state.image = None;
            state.opacity = settings.wallpaper_opacity.clamp(0.0, 1.0);
        });

        let interval_select = cx.new(|cx| {
            SelectState::new(
                interval_labels,
                Some(IndexPath::new(settings.wallpaper_interval.index())),
                window,
                cx,
            )
        });
        let cookie_select = cx.new(|cx| {
            SelectState::new(
                cookie_labels,
                Some(IndexPath::new(settings.cookies_from_browser.index())),
                window,
                cx,
            )
        });

        let opacity_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(1.0)
                .step(0.01)
                .default_value(settings.wallpaper_opacity.clamp(0.0, 1.0))
        });

        let initial_color = settings
            .background_color
            .as_deref()
            .and_then(parse_hex)
            .unwrap_or(cx.theme().background);
        let color_picker =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(initial_color));
        let hex_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(hex_string(initial_color))
                .placeholder("#FFFFFF")
        });
        let filename_input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(settings.filename_template.clone())
                .placeholder("${title}.${ext}")
        });

        let initial_destinations =
            normalize_destinations(&settings.destinations.join("\n"), &default_destination);
        settings.destinations = initial_destinations.clone();
        let destination_text = initial_destinations.join("\n");
        let destination_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .default_value(destination_text)
                .placeholder("/Users/yourname/Movies\n/Volumes/Archive/Movies")
        });
        let destination_subscription = cx.subscribe_in(
            &destination_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    this.persist_destinations(window, cx);
                }
            },
        );
        queue.update(cx, |model, _| {
            crate::application::settings::apply_download_settings(model, &settings);
        });

        let success_subscription = cx.subscribe_in(
            &success_select,
            window,
            |this, state, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if !matches!(event, SelectEvent::Confirm(_)) {
                    return;
                }
                let Some(index) = state.read(cx).selected_index(cx) else {
                    return;
                };
                let Some(sound) = this.success_sounds.get(index.row) else {
                    return;
                };
                this.settings.success_sound = Some(sound.id.clone());
                this.save(window, cx);
                cx.notify();
            },
        );
        let error_subscription = cx.subscribe_in(
            &error_select,
            window,
            |this, state, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if !matches!(event, SelectEvent::Confirm(_)) {
                    return;
                }
                let Some(index) = state.read(cx).selected_index(cx) else {
                    return;
                };
                let Some(sound) = this.error_sounds.get(index.row) else {
                    return;
                };
                this.settings.error_sound = Some(sound.id.clone());
                this.save(window, cx);
                cx.notify();
            },
        );
        let language_subscription = cx.subscribe_in(
            &language_select,
            window,
            |this, state, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if !matches!(event, SelectEvent::Confirm(_)) {
                    return;
                }
                let Some(index) = state.read(cx).selected_index(cx) else {
                    return;
                };
                this.settings.language = Language::from_index(index.row);
                crate::application::i18n::set_language(this.settings.language);
                this.relabel_language(window, cx);
                this.save(window, cx);
                cx.emit(SettingsPageEvent::LanguageChanged);
                cx.refresh_windows();
                cx.notify();
            },
        );
        let wallpaper_subscription = cx.subscribe_in(
            &wallpaper_select,
            window,
            |this, state, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if !matches!(event, SelectEvent::Confirm(_)) {
                    return;
                }
                let Some(index) = state.read(cx).selected_index(cx) else {
                    return;
                };
                this.settings.wallpaper = if index.row == 0 {
                    None
                } else {
                    this.wallpapers
                        .get(index.row - 1)
                        .map(|wallpaper| wallpaper.id.clone())
                };
                let source = this
                    .settings
                    .wallpaper
                    .as_deref()
                    .and_then(|id| this.wallpapers.iter().find(|wallpaper| wallpaper.id == id))
                    .map(|wallpaper| wallpaper.source.clone());
                this.wallpaper_state.update(cx, |state, cx| {
                    state.source = source;
                    state.image = None;
                    cx.notify();
                });
                this.save(window, cx);
                cx.notify();
            },
        );
        let wallpaper_folder_subscription = cx.subscribe_in(
            &wallpaper_folder_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    this.apply_wallpaper_folder(&text, window, cx);
                }
            },
        );
        let success_sound_folder_subscription = cx.subscribe_in(
            &success_sound_folder_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    this.apply_sound_folder(true, &text, window, cx);
                }
            },
        );
        let error_sound_folder_subscription = cx.subscribe_in(
            &error_sound_folder_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let text = input.read(cx).value().to_string();
                    this.apply_sound_folder(false, &text, window, cx);
                }
            },
        );
        let interval_subscription = cx.subscribe_in(
            &interval_select,
            window,
            |this, state, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if !matches!(event, SelectEvent::Confirm(_)) {
                    return;
                }
                let Some(index) = state.read(cx).selected_index(cx) else {
                    return;
                };
                this.settings.wallpaper_interval = ShuffleInterval::from_index(index.row);
                this.save(window, cx);
                this.restart_wallpaper_shuffle(window, cx);
                cx.notify();
            },
        );
        let cookie_subscription = cx.subscribe_in(
            &cookie_select,
            window,
            |this, state, event: &SelectEvent<Vec<SharedString>>, window, cx| {
                if !matches!(event, SelectEvent::Confirm(_)) {
                    return;
                }
                let Some(index) = state.read(cx).selected_index(cx) else {
                    return;
                };
                this.settings.cookies_from_browser = CookieBrowser::from_index(index.row);
                this.save(window, cx);
                cx.notify();
            },
        );
        let slider_subscription = cx.subscribe_in(
            &opacity_slider,
            window,
            |this, _, event: &SliderEvent, window, cx| {
                let (value, released) = match event {
                    SliderEvent::Change(value) => (value.end(), false),
                    SliderEvent::Release(value) => (value.end(), true),
                };
                this.settings.wallpaper_opacity = value.clamp(0.0, 1.0);
                this.wallpaper_state.update(cx, |state, cx| {
                    state.opacity = value.clamp(0.0, 1.0);
                    cx.notify();
                });
                if released {
                    this.save(window, cx);
                }
                cx.notify();
            },
        );
        let color_subscription = cx.subscribe_in(
            &color_picker,
            window,
            |this, _, event: &ColorPickerEvent, window, cx| {
                let ColorPickerEvent::Change(value) = event;
                if let Some(color) = value {
                    let hex = hex_string(*color);
                    this.settings.background_color = Some(hex.clone());
                    this.hex_invalid = false;
                    this.hex_input
                        .update(cx, |input, cx| input.set_value(hex, window, cx));
                    Theme::update(cx, |theme| theme.colors.background = *color);
                    this.save(window, cx);
                    cx.notify();
                }
            },
        );
        let hex_subscription = cx.subscribe_in(
            &hex_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    if this.hex_invalid {
                        this.hex_invalid = false;
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => {
                    let text = this.hex_input.read(cx).value();
                    if let Some(color) = parse_hex(&text) {
                        let hex = hex_string(color);
                        this.hex_invalid = false;
                        this.settings.background_color = Some(hex.clone());
                        this.color_picker
                            .update(cx, |picker, cx| picker.set_value(color, window, cx));
                        this.hex_input
                            .update(cx, |input, cx| input.set_value(hex, window, cx));
                        Theme::update(cx, |theme| theme.colors.background = color);
                        this.save(window, cx);
                        cx.notify();
                    } else {
                        this.hex_invalid = true;
                        let fallback = this.current_background_hex(cx);
                        this.hex_input
                            .update(cx, |input, cx| input.set_value(fallback, window, cx));
                        cx.notify();
                    }
                }
                _ => {}
            },
        );

        let filename_subscription = cx.subscribe_in(
            &filename_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    this.settings.filename_template = input.read(cx).value().to_string();
                    this.save(window, cx);
                    cx.notify();
                }
            },
        );

        let update_subscription = cx.observe(&update_controller, |_, _, cx| cx.notify());

        Self {
            queue,
            wallpaper_state,
            settings,
            default_destination,
            settings_store,
            resources,
            success_sounds,
            error_sounds,
            wallpapers,
            success_select,
            error_select,
            language_select,
            wallpaper_select,
            wallpaper_folder_input,
            success_sound_folder_input,
            error_sound_folder_input,
            interval_select,
            cookie_select,
            opacity_slider,
            color_picker,
            hex_input,
            filename_input,
            destination_input,
            hex_invalid: false,
            shuffle_task: None,
            save_sender,
            section: initial_section,
            tool_versions,
            update_controller,
            view_model,
            _subscriptions: vec![
                success_subscription,
                error_subscription,
                language_subscription,
                wallpaper_subscription,
                wallpaper_folder_subscription,
                success_sound_folder_subscription,
                error_sound_folder_subscription,
                interval_subscription,
                cookie_subscription,
                slider_subscription,
                color_subscription,
                hex_subscription,
                filename_subscription,
                destination_subscription,
                update_subscription,
            ],
        }
    }

    /// OSのフォルダ選択ダイアログを開き、選ばれたフォルダを適用する。
    fn choose_wallpaper_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t("背景画像フォルダを選択").into()),
        });
        let view = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let text = path.display().to_string();
            let _ = view.update_in(cx, |this, window, cx| {
                this.wallpaper_folder_input.update(cx, |input, cx| {
                    input.set_value(text.clone(), window, cx);
                });
                this.apply_wallpaper_folder(&text, window, cx);
            });
        })
        .detach();
    }

    /// 背景画像フォルダを設定して一覧を再読み込みする。空欄は既定フォルダを意味する。
    fn apply_wallpaper_folder(
        &mut self,
        folder_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = match folder_text.trim() {
            "" => None,
            text => Some(text.to_string()),
        };
        if let Some(folder) = &folder {
            let expanded = expand_home_folder(folder);
            if !expanded.is_dir() {
                window.push_notification(
                    Notification::warning(tf!("背景画像フォルダが見つかりません: {}", folder)),
                    cx,
                );
                return;
            }
        }
        if self.settings.wallpaper_folder != folder {
            self.settings.wallpaper_folder = folder.clone();
            self.save(window, cx);
        }
        self.wallpapers = self.resources.scan_wallpapers(folder.as_deref());
        self.reconcile_wallpaper_selection(window, cx);
        window.push_notification(
            Notification::success(tf!(
                "背景画像の一覧を更新しました（{}件）",
                self.wallpapers.len()
            )),
            cx,
        );
        cx.notify();
    }

    /// OSのフォルダ選択ダイアログを開き、選ばれたサウンドフォルダを適用する。
    fn choose_sound_folder(&mut self, success: bool, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = if success {
            t("成功時のサウンドフォルダを選択")
        } else {
            t("失敗時のサウンドフォルダを選択")
        };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        let view = cx.entity().downgrade();
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let text = path.display().to_string();
            let _ = view.update_in(cx, |this, window, cx| {
                if success {
                    this.success_sound_folder_input.update(cx, |input, cx| {
                        input.set_value(text.clone(), window, cx);
                    });
                } else {
                    this.error_sound_folder_input.update(cx, |input, cx| {
                        input.set_value(text.clone(), window, cx);
                    });
                }
                this.apply_sound_folder(success, &text, window, cx);
            });
        })
        .detach();
    }

    /// サウンドフォルダを設定して一覧を再読み込みする。空欄は既定フォルダを意味する。
    fn apply_sound_folder(
        &mut self,
        success: bool,
        folder_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = match folder_text.trim() {
            "" => None,
            text => Some(text.to_string()),
        };
        if let Some(folder) = &folder {
            let expanded = expand_home_folder(folder);
            if !expanded.is_dir() {
                let message = if success {
                    tf!("成功時のサウンドフォルダが見つかりません: {}", folder)
                } else {
                    tf!("失敗時のサウンドフォルダが見つかりません: {}", folder)
                };
                window.push_notification(Notification::warning(message), cx);
                return;
            }
        }
        let (changed, count) = if success {
            if self.settings.success_sound_folder != folder {
                self.settings.success_sound_folder = folder.clone();
                self.save(window, cx);
            }
            self.success_sounds = self.resources.scan_sounds("success", folder.as_deref());
            let changed = reconcile_sound_selection(
                &self.success_sounds,
                &mut self.settings.success_sound,
                &self.success_select,
                window,
                cx,
            );
            (changed, self.success_sounds.len())
        } else {
            if self.settings.error_sound_folder != folder {
                self.settings.error_sound_folder = folder.clone();
                self.save(window, cx);
            }
            self.error_sounds = self.resources.scan_sounds("error", folder.as_deref());
            let changed = reconcile_sound_selection(
                &self.error_sounds,
                &mut self.settings.error_sound,
                &self.error_select,
                window,
                cx,
            );
            (changed, self.error_sounds.len())
        };
        if changed {
            self.save(window, cx);
        }
        let message = if success {
            tf!("成功時のサウンド一覧を更新しました（{}件）", count)
        } else {
            tf!("失敗時のサウンド一覧を更新しました（{}件）", count)
        };
        window.push_notification(Notification::success(message), cx);
        cx.notify();
    }

    /// 再読み込み後の壁紙一覧に現在の選択が無い場合、サンプル画像へ戻す。
    fn reconcile_wallpaper_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let valid = self
            .settings
            .wallpaper
            .as_deref()
            .is_some_and(|id| self.wallpapers.iter().any(|wallpaper| wallpaper.id == id));
        let mut changed = false;
        if !valid {
            changed = self.settings.wallpaper.is_some();
            self.settings.wallpaper = None;
        }
        let mut wallpaper_labels = vec![SharedString::from(t("背景無し"))];
        wallpaper_labels.extend(
            self.wallpapers
                .iter()
                .map(|wallpaper| SharedString::from(wallpaper.label.clone())),
        );
        Self::replace_select_items(&self.wallpaper_select, wallpaper_labels, window, cx);
        let index = self
            .settings
            .wallpaper
            .as_deref()
            .and_then(|id| {
                self.wallpapers
                    .iter()
                    .position(|wallpaper| wallpaper.id == id)
            })
            .map(|position| position + 1)
            .unwrap_or(0);
        self.wallpaper_select.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(index)), window, cx);
        });
        let source = self
            .settings
            .wallpaper
            .as_deref()
            .and_then(|id| self.wallpapers.iter().find(|wallpaper| wallpaper.id == id))
            .map(|wallpaper| wallpaper.source.clone());
        self.wallpaper_state.update(cx, |state, cx| {
            // ソースが変わったときだけ画像をクリアする。同じ画像の再読み込みでは
            // 差分検知で再デコードが走らず、プレビューが空のままになるため。
            if state.source != source {
                state.image = None;
            }
            state.source = source;
            cx.notify();
        });
        if changed {
            self.save(window, cx);
        }
    }

    /// 表示言語の変更を、プルダウンの選択肢へ反映する。
    pub fn relabel_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Self::replace_select_items(
            &self.language_select,
            Language::ALL
                .iter()
                .map(|language| SharedString::from(t(language.label())))
                .collect(),
            window,
            cx,
        );
        let mut wallpaper_labels = vec![SharedString::from(t("背景無し"))];
        wallpaper_labels.extend(
            self.wallpapers
                .iter()
                .map(|wallpaper| SharedString::from(wallpaper.label.clone())),
        );
        Self::replace_select_items(&self.wallpaper_select, wallpaper_labels, window, cx);
        Self::replace_select_items(
            &self.interval_select,
            ShuffleInterval::ALL
                .iter()
                .map(|interval| SharedString::from(t(interval.label())))
                .collect(),
            window,
            cx,
        );
        Self::replace_select_items(
            &self.cookie_select,
            CookieBrowser::ALL
                .iter()
                .map(|browser| SharedString::from(t(browser.label())))
                .collect(),
            window,
            cx,
        );
        cx.notify();
    }

    /// 選択中インデックスを保ったまま、プルダウンの選択肢を差し替える。
    fn replace_select_items(
        select: &Entity<SelectState<Vec<SharedString>>>,
        labels: Vec<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = select.read(cx).selected_index(cx);
        select.update(cx, |state, cx| {
            state.set_items(labels, window, cx);
            state.set_selected_index(selected, window, cx);
        });
    }

    /// システムの外観が変わったとき、自動モードならテーマを追従させる。
    pub fn apply_system_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.appearance != AppearanceMode::Auto {
            return;
        }
        apply_theme(&self.settings, window, cx);
        self.sync_background_controls(window, cx);
        cx.notify();
    }

    fn persist_destinations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.destination_input.read(cx).value().to_string();
        let paths = normalize_destinations(&text, &self.default_destination);
        self.settings.destinations = paths.clone();
        self.queue
            .update(cx, |model, _| model.set_destinations(paths));
        self.save(window, cx);
        cx.notify();
    }

    fn sort_destinations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.destination_input.read(cx).value().to_string();
        let mut paths = normalize_destinations(&text, &self.default_destination);
        if paths.len() < 2 {
            return;
        }
        paths.sort_by_key(|path| path.to_lowercase());
        let sorted = paths.join("\n");
        self.destination_input.update(cx, |input, cx| {
            input.set_value(sorted, window, cx);
        });
        self.persist_destinations(window, cx);
    }

    pub fn restart_wallpaper_shuffle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shuffle_task = None;
        if !self.settings.wallpaper_random {
            return;
        }

        let view = cx.entity().downgrade();
        self.shuffle_task = Some(cx.spawn_in(window, async move |_, cx| {
            loop {
                let duration = view
                    .update(cx, |this, _| this.settings.wallpaper_interval.duration())
                    .ok();
                let Some(duration) = duration else {
                    break;
                };
                cx.background_executor().timer(duration).await;
                if view
                    .update_in(cx, |this, window, cx| {
                        this.shuffle_wallpaper(window, cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn shuffle_wallpaper(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options: Vec<_> = self
            .wallpapers
            .iter()
            .enumerate()
            .filter(|(_, wallpaper)| matches!(wallpaper.source, WallpaperSource::User(_)))
            .collect();
        if options.len() < 2 {
            return;
        }

        let current = self.settings.wallpaper.as_deref();
        let current_index = options
            .iter()
            .position(|(_, wallpaper)| Some(wallpaper.id.as_str()) == current);
        let offset = random_index(options.len() - usize::from(current_index.is_some()));
        let position = match current_index {
            Some(index) => (index + 1 + offset) % options.len(),
            None => offset,
        };
        let (index, option) = options[position];
        self.settings.wallpaper = Some(option.id.clone());
        self.wallpaper_state.update(cx, |state, cx| {
            state.source = Some(option.source.clone());
            state.image = None;
            cx.notify();
        });
        self.wallpaper_select.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(index + 1)), window, cx);
        });
        self.save(window, cx);
        cx.notify();
    }

    fn reset_filename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.filename_template = DEFAULT_FILENAME_TEMPLATE.to_string();
        self.filename_input.update(cx, |input, cx| {
            input.set_value(self.settings.filename_template.clone(), window, cx)
        });
        self.save(window, cx);
        cx.notify();
    }

    fn model_settings(&self, cx: &App) -> DownloadSettings {
        *self.queue.read(cx).settings()
    }

    fn update_queue(&mut self, cx: &mut Context<Self>, update: impl FnOnce(&mut QueueModel)) {
        self.queue.update(cx, |model, _| update(model));
        cx.notify();
    }

    fn update_download_defaults(
        &mut self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut QueueModel),
        event: QueueEvent,
    ) {
        self.queue.update(cx, |model, cx| {
            update(model);
            cx.emit(event);
        });
        cx.notify();
    }

    pub(crate) fn set_window_size(&mut self, size: WindowSize) {
        self.settings.window_size = Some(size);
    }

    pub(crate) fn set_quick_download(&mut self, quick_download: QuickDownloadSettings) {
        self.settings.quick_download = quick_download;
    }

    fn save(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        let revision = self.settings_store.stage(&self.settings);
        let staged = StagedSettings {
            settings: self.settings.clone(),
            revision,
        };
        let _ = self.save_sender.try_send(staged);
    }

    fn set_appearance(
        &mut self,
        appearance: AppearanceMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.appearance = appearance;
        apply_theme(&self.settings, window, cx);
        self.sync_background_controls(window, cx);
        self.save(window, cx);
        cx.notify();
    }

    fn set_font_scale(&mut self, scale: FontScale, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.font_scale = scale;
        Theme::update(cx, |theme| theme.font_size = px(scale.px()));
        self.save(window, cx);
        cx.notify();
    }

    fn reset_background(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.background_color = None;
        apply_theme(&self.settings, window, cx);
        self.sync_background_controls(window, cx);
        self.save(window, cx);
        cx.notify();
    }

    fn current_background_hex(&self, cx: &App) -> String {
        self.settings
            .background_color
            .as_deref()
            .and_then(parse_hex)
            .map(hex_string)
            .unwrap_or_else(|| hex_string(cx.theme().background))
    }

    fn sync_background_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let color = self
            .settings
            .background_color
            .as_deref()
            .and_then(parse_hex)
            .unwrap_or(cx.theme().background);
        let hex = hex_string(color);
        self.color_picker
            .update(cx, |picker, cx| picker.set_value(color, window, cx));
        self.hex_input
            .update(cx, |input, cx| input.set_value(hex, window, cx));
        self.hex_invalid = false;
    }

    fn play_selected(
        &self,
        options: &[SoundOption],
        selected: &Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(option) = selected
            .as_deref()
            .and_then(|id| options.iter().find(|option| option.id == id))
            .or_else(|| options.first())
        else {
            window.push_notification(
                Notification::warning(t("再生できるサウンドがありません")),
                cx,
            );
            return;
        };

        if let Err(error) = self.resources.play_sound(&option.path) {
            window.push_notification(
                Notification::error(tf!("サウンドを再生できませんでした: {}", error)),
                cx,
            );
        }
    }

    fn selected_wallpaper(&self) -> Option<&WallpaperOption> {
        self.settings
            .wallpaper
            .as_deref()
            .and_then(|id| self.wallpapers.iter().find(|wallpaper| wallpaper.id == id))
    }

    fn wallpaper_preview(&self, cx: &App) -> AnyElement {
        let opacity = self.settings.wallpaper_opacity.clamp(0.0, 1.0);
        let Some(wallpaper) = self.selected_wallpaper() else {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(t("背景無し")),
                )
                .into_any_element();
        };

        let state = self.wallpaper_state.read(cx);
        let image = state
            .image
            .clone()
            .filter(|_| state.source.as_ref() == Some(&wallpaper.source));
        if let Some(image) = image {
            wallpaper_layer(image, ObjectFit::Contain)
                .opacity(opacity)
                .into_any_element()
        } else {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(t("画像を読み込めませんでした")),
                )
                .into_any_element()
        }
    }
    /// 映像コーデックのカスタム優先順位に追加・削除する。
    fn toggle_video_codec(
        &mut self,
        codec: VideoCodec,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = &mut self.settings.video_codec_custom_priority;
        if enabled {
            if !list.contains(&codec.index()) {
                list.push(codec.index());
            }
        } else {
            list.retain(|index| *index != codec.index());
        }
        let priority = decode_video_priority(list);
        self.settings.video_codec_index = priority[0].index();
        let preset_index = self.settings.video_codec_preset_index;
        let custom = self.settings.video_codec_custom_priority.clone();
        self.update_download_defaults(
            cx,
            |model| {
                model.set_video_codec_preset(preset_index, priority, &custom);
            },
            QueueEvent::Changed,
        );
        self.save(window, cx);
        cx.notify();
    }

    /// 音声コーデックのカスタム優先順位に追加・削除する。
    fn toggle_audio_codec(
        &mut self,
        codec: AudioCodec,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = &mut self.settings.audio_codec_custom_priority;
        if enabled {
            if !list.contains(&codec.index()) {
                list.push(codec.index());
            }
        } else {
            list.retain(|index| *index != codec.index());
        }
        let priority = decode_audio_priority(list);
        self.settings.audio_codec_index = priority[0].index();
        let preset_index = self.settings.audio_codec_preset_index;
        let custom = self.settings.audio_codec_custom_priority.clone();
        self.update_download_defaults(
            cx,
            |model| {
                model.set_audio_codec_preset(preset_index, priority, &custom);
            },
            QueueEvent::Changed,
        );
        self.save(window, cx);
        cx.notify();
    }

    /// 映像コーデックのカスタム優先順位を1つ移動する。
    fn move_video_codec(
        &mut self,
        codec: VideoCodec,
        up: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = &mut self.settings.video_codec_custom_priority;
        let position = match list.iter().position(|index| *index == codec.index()) {
            Some(position) => position,
            None => return,
        };
        let target = if up {
            match position.checked_sub(1) {
                Some(target) => target,
                None => return,
            }
        } else {
            match list.get(position + 1) {
                Some(_) => position + 1,
                None => return,
            }
        };
        list.swap(position, target);
        let priority = decode_video_priority(list);
        self.settings.video_codec_index = priority[0].index();
        let preset_index = self.settings.video_codec_preset_index;
        let custom = self.settings.video_codec_custom_priority.clone();
        self.update_download_defaults(
            cx,
            |model| {
                model.set_video_codec_preset(preset_index, priority, &custom);
            },
            QueueEvent::Changed,
        );
        self.save(window, cx);
        cx.notify();
    }

    /// 音声コーデックのカスタム優先順位を1つ移動する。
    fn move_audio_codec(
        &mut self,
        codec: AudioCodec,
        up: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = &mut self.settings.audio_codec_custom_priority;
        let position = match list.iter().position(|index| *index == codec.index()) {
            Some(position) => position,
            None => return,
        };
        let target = if up {
            match position.checked_sub(1) {
                Some(target) => target,
                None => return,
            }
        } else {
            match list.get(position + 1) {
                Some(_) => position + 1,
                None => return,
            }
        };
        list.swap(position, target);
        let priority = decode_audio_priority(list);
        self.settings.audio_codec_index = priority[0].index();
        let preset_index = self.settings.audio_codec_preset_index;
        let custom = self.settings.audio_codec_custom_priority.clone();
        self.update_download_defaults(
            cx,
            |model| {
                model.set_audio_codec_preset(preset_index, priority, &custom);
            },
            QueueEvent::Changed,
        );
        self.save(window, cx);
        cx.notify();
    }
}

impl SettingsPage {
    /// セクション切り替え。設定アイコンと About アイコンから開く場合に使う。
    #[cfg(test)]
    pub(crate) fn section(&self) -> SettingsSection {
        self.section
    }

    pub(crate) fn select_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.section = section;
        cx.notify();
    }

    pub(crate) fn set_tool_versions(
        &mut self,
        versions: [Option<String>; 3],
        cx: &mut Context<Self>,
    ) {
        self.tool_versions = versions;
        cx.notify();
    }

    fn is_running(&self, cx: &App) -> bool {
        self.view_model.read(cx).running()
    }

    fn can_start_update(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_running(cx) {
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

    fn check_for_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.update_controller
            .update(cx, |controller, cx| controller.check_manually(window, cx));
    }

    fn open_app_update_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_update(window, cx) {
            return;
        }
        self.update_controller.update(cx, |controller, cx| {
            controller.open_app_update_dialog(window, cx)
        });
    }

    fn open_library_update_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_update(window, cx) {
            return;
        }
        self.update_controller.update(cx, |controller, cx| {
            controller.open_library_update_dialog(window, cx)
        });
    }

    fn retry_app_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_update(window, cx) {
            return;
        }
        self.update_controller
            .update(cx, |controller, cx| controller.retry_app(window, cx));
    }

    fn retry_library_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_start_update(window, cx) {
            return;
        }
        self.update_controller
            .update(cx, |controller, cx| controller.retry_libraries(window, cx));
    }

    fn sidebar_button(&self, section: SettingsSection, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.section == section;
        let tile_color = match section {
            SettingsSection::General => cx.theme().primary,
            SettingsSection::Download => cx.theme().blue,
            SettingsSection::Completion => cx.theme().warning,
            SettingsSection::About => cx.theme().muted_foreground,
        };
        h_flex()
            .id(section.id())
            .test_support()
            .w_full()
            .h(px(36.))
            .px_2()
            .gap_3()
            .items_center()
            .rounded(px(8.))
            .cursor_pointer()
            .when(selected, |this| {
                this.bg(cx.theme().tokens.sidebar_accent)
                    .text_color(cx.theme().sidebar_accent_foreground)
            })
            .when(!selected, |this| {
                this.hover(|this| this.bg(cx.theme().tokens.sidebar_accent.opacity(0.6)))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_section(section, cx);
            }))
            .child(
                div()
                    .size_7()
                    .flex_shrink_0()
                    .rounded(px(7.))
                    .bg(tile_color)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(section.icon()).xsmall().text_color(white())),
            )
            .child(
                div()
                    .text_sm()
                    .when(selected, |this| this.font_medium())
                    .text_color(if selected {
                        cx.theme().sidebar_accent_foreground
                    } else {
                        cx.theme().sidebar_foreground
                    })
                    .child(section.label()),
            )
            .into_any_element()
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w(px(230.))
            .flex_shrink_0()
            .h_full()
            .gap_1()
            .p_3()
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .bg(cx.theme().tokens.sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .px_2()
                    .pt_2()
                    .pb_4()
                    .child(
                        img("images/icon-tree-01.png")
                            .w(px(36.))
                            .h(px(36.))
                            .rounded(px(8.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(div().text_sm().font_medium().child(APP_DISPLAY_NAME))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("v{APP_VERSION}")),
                            ),
                    ),
            )
            .children(
                SettingsSection::SETTINGS
                    .iter()
                    .map(|section| self.sidebar_button(*section, cx)),
            )
            .child(div().flex_1())
            .child(self.sidebar_button(SettingsSection::About, cx))
    }

    fn render_completion_section(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let sound_enabled = self.settings.play_sound;
        v_flex()
                                    .gap_2()
                                                                        .child(
                                        settings_group(cx)
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        Checkbox::new("notify-on-complete")
                                                            .checked(
                                                                self.settings.notify_on_complete,
                                                            )
                                                            .label(t("OSの通知を表示する"))
                                                            .on_change(cx.listener(
                                                                |this, checked, window, cx| {
                                                                    this.settings
                                                                        .notify_on_complete =
                                                                        *checked;
                                                                    this.save(window, cx);
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                    .child(info_popover(
                                                        "notify-info",
                                                        t("OS内蔵の通知を表示します。通知の表示はOS側の権限設定が別途必要になります。"),
                                                    )),
                                            )
                                            .child(
                                                Checkbox::new("play-sound")
                                                    .checked(self.settings.play_sound)
                                                    .label(t("サウンドを再生する"))
                                                    .on_change(cx.listener(
                                                        |this, checked, window, cx| {
                                                            this.settings.play_sound = *checked;
                                                            this.save(window, cx);
                                                            cx.notify();
                                                        },
                                                    )),
                                            )
                                            .child(setting_row(
                                                t("成功時のサウンドフォルダ"),
                                                h_flex()
                                                    .w_full()
                                                    .gap_2()
                                                    .items_center()
                                                    .child(
                                                        div().flex_1().min_w_0().child(
                                                            Input::new(&self.success_sound_folder_input)
                                                                .aria_label(t("成功時のサウンドフォルダ"))
                                                                .disabled(!sound_enabled)
                                                                .w_full(),
                                                        ),
                                                    )
                                                    .child(
                                                        Button::new("choose-success-sound-folder")
                                                            .small()
                                                            .ghost()
                                                            .icon(IconName::FolderOpen)
                                                            .label(t("選択"))
                                                            .disabled(!sound_enabled)
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.choose_sound_folder(true, window, cx);
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        Button::new("refresh-success-sounds")
                                                            .small()
                                                            .ghost()
                                                            .icon(IconName::RefreshCw)
                                                            .label(t("反映"))
                                                            .tooltip(t(
                                                                "フォルダを再読み込みして成功時のサウンド一覧を更新",
                                                            ))
                                                            .disabled(!sound_enabled)
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    let text = this
                                                                        .success_sound_folder_input
                                                                        .read(cx)
                                                                        .value()
                                                                        .to_string();
                                                                    this.apply_sound_folder(true, &text, window, cx);
                                                                }),
                                                            ),
                                                    ),
                                                Some(info_popover(
                                                    "success-sound-folder-info",
                                                    t("成功時のサウンドを置くフォルダを選べます。空欄時はOSのミュージックフォルダ配下のsuccessフォルダを使います。フォルダにファイルを追加・削除したときは「反映」を押すと一覧が更新されます。対応形式は MP3・WAV・FLAC・M4A・AAC・OGG・AIFF・CAF です。サウンドファイルが無い場合はサンプルサウンドが使われます。"),
                                                )),
                                            ))
                                            .child(setting_row(
                                                t("成功時のサウンド"),
                                                h_flex()
                                                    .w_full()
                                                    .gap_2()
                                                    .items_center()
                                                    .child(
                                                        div().flex_1().min_w_0().child(
                                                            Select::new(&self.success_select)
                                                                .w_full()
                                                                .disabled(
                                                                    !sound_enabled
                                                                        || self.settings.success_random,
                                                                ),
                                                        ),
                                                    )
                                                    .child(
                                                        Checkbox::new("success-random")
                                                            .label(t("ランダム"))
                                                            .checked(self.settings.success_random)
                                                            .disabled(!sound_enabled)
                                                            .on_change(cx.listener(
                                                                |this, checked, window, cx| {
                                                                    this.settings.success_random =
                                                                        *checked;
                                                                    this.save(window, cx);
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        Button::new("play-success")
                                                            .ghost()
                                                            .icon(IconName::Play)
                                                            .tooltip(t("成功時のサウンドを再生"))
                                                            .accessibility_label(
                                                                t("成功時のサウンドを再生"),
                                                            )
                                                            .disabled(
                                                                !sound_enabled
                                                                    || self.settings.success_random,
                                                            )
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.play_selected(
                                                                        &this.success_sounds,
                                                                        &this.settings.success_sound,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                    ),
                                                Some(info_popover(
                                                    "success-sound-info",
                                                    t("「成功時のサウンドフォルダ」で選んだフォルダ内のサウンドが表示されます。サウンドファイルが無い場合はサンプルサウンドが使われます。"),
                                                )),
                                            ))
                                            .child(setting_row(
                                                t("失敗時のサウンドフォルダ"),
                                                h_flex()
                                                    .w_full()
                                                    .gap_2()
                                                    .items_center()
                                                    .child(
                                                        div().flex_1().min_w_0().child(
                                                            Input::new(&self.error_sound_folder_input)
                                                                .aria_label(t("失敗時のサウンドフォルダ"))
                                                                .disabled(!sound_enabled)
                                                                .w_full(),
                                                        ),
                                                    )
                                                    .child(
                                                        Button::new("choose-error-sound-folder")
                                                            .small()
                                                            .ghost()
                                                            .icon(IconName::FolderOpen)
                                                            .label(t("選択"))
                                                            .disabled(!sound_enabled)
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.choose_sound_folder(false, window, cx);
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        Button::new("refresh-error-sounds")
                                                            .small()
                                                            .ghost()
                                                            .icon(IconName::RefreshCw)
                                                            .label(t("反映"))
                                                            .tooltip(t(
                                                                "フォルダを再読み込みして失敗時のサウンド一覧を更新",
                                                            ))
                                                            .disabled(!sound_enabled)
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    let text = this
                                                                        .error_sound_folder_input
                                                                        .read(cx)
                                                                        .value()
                                                                        .to_string();
                                                                    this.apply_sound_folder(false, &text, window, cx);
                                                                }),
                                                            ),
                                                    ),
                                                Some(info_popover(
                                                    "error-sound-folder-info",
                                                    t("失敗時のサウンドを置くフォルダを選べます。空欄時はOSのミュージックフォルダ配下のerrorフォルダを使います。フォルダにファイルを追加・削除したときは「反映」を押すと一覧が更新されます。対応形式は MP3・WAV・FLAC・M4A・AAC・OGG・AIFF・CAF です。サウンドファイルが無い場合はサンプルサウンドが使われます。"),
                                                )),
                                            ))
                                            .child(setting_row(
                                                t("失敗時のサウンド"),
                                                h_flex()
                                                    .w_full()
                                                    .gap_2()
                                                    .items_center()
                                                    .child(
                                                        div().flex_1().min_w_0().child(
                                                            Select::new(&self.error_select)
                                                                .w_full()
                                                                .disabled(
                                                                    !sound_enabled
                                                                        || self.settings.error_random,
                                                                ),
                                                        ),
                                                    )
                                                    .child(
                                                        Checkbox::new("error-random")
                                                            .label(t("ランダム"))
                                                            .checked(self.settings.error_random)
                                                            .disabled(!sound_enabled)
                                                            .on_change(cx.listener(
                                                                |this, checked, window, cx| {
                                                                    this.settings.error_random =
                                                                        *checked;
                                                                    this.save(window, cx);
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        Button::new("play-error")
                                                            .ghost()
                                                            .icon(IconName::Play)
                                                            .tooltip(t("失敗時のサウンドを再生"))
                                                            .accessibility_label(
                                                                t("失敗時のサウンドを再生"),
                                                            )
                                                            .disabled(
                                                                !sound_enabled
                                                                    || self.settings.error_random,
                                                            )
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.play_selected(
                                                                        &this.error_sounds,
                                                                        &this.settings.error_sound,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            )),
                                                    ),
                                                Some(info_popover(
                                                    "error-sound-info",
                                                    t("「失敗時のサウンドフォルダ」で選んだフォルダ内のサウンドが表示されます。サウンドファイルが無い場合はサンプルサウンドが使われます。"),
                                                )),
                                            )),
                                    )
    }

    fn render_general_section(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let preview_color = self
            .settings
            .background_color
            .as_deref()
            .and_then(parse_hex)
            .unwrap_or(cx.theme().background);
        let wallpaper_opacity = self.settings.wallpaper_opacity.clamp(0.0, 1.0);
        v_flex()
                                    .gap_2()
                                                                        .child(
                                        settings_group(cx)
                                            .child(setting_row(
                                                t("外観モード"),
                                                RadioGroup::horizontal("appearance")
                                                    .children(
                                                        AppearanceMode::ALL
                                                            .map(|item| t(item.label())),
                                                    )
                                                    .selected_index(Some(
                                                        self.settings.appearance.index(),
                                                    ))
                                                    .on_change(cx.listener(
                                                        |this, index, window, cx| {
                                                            this.set_appearance(
                                                                AppearanceMode::from_index(*index),
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                                None,
                                            ))
                                            .child(setting_row(
                                                t("言語"),
                                                v_flex()
                                                    .w_full()
                                                    .gap_1()
                                                    .child(
                                                        Select::new(&self.language_select)
                                                            .w_full(),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(
                                                                cx.theme().muted_foreground,
                                                            )
                                                            .child(
                                                                t("表示言語は即時に反映されます。"),
                                                            ),
                                                    ),
                                                Some(info_popover(
                                                    "language-info",
                                                    t("表示言語を切り替えます。画面の表示は直ちに切り替わります。"),
                                                )),
                                            ))
                                            .child(setting_row(
                                                t("文字の大きさ"),
                                                RadioGroup::horizontal("font-scale")
                                                    .children(FontScale::ALL.map(|item| t(item.label())))
                                                    .selected_index(Some(
                                                        self.settings.font_scale.index(),
                                                    ))
                                                    .on_change(cx.listener(
                                                        |this, index, window, cx| {
                                                            this.set_font_scale(
                                                                FontScale::from_index(*index),
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                                None,
                                            ))
                                            .child(setting_row(
                                                t("背景画像フォルダ"),
                                                h_flex()
                                                    .w_full()
                                                    .gap_2()
                                                    .items_center()
                                                    .child(
                                                        div().flex_1().min_w_0().child(
                                                            Input::new(&self.wallpaper_folder_input)
                                                                .aria_label(t("背景画像フォルダ"))
                                                                .w_full(),
                                                        ),
                                                    )
                                                    .child(
                                                        Button::new("choose-wallpaper-folder")
                                                            .small()
                                                            .ghost()
                                                            .icon(IconName::FolderOpen)
                                                            .label(t("選択"))
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    this.choose_wallpaper_folder(
                                                                        window, cx,
                                                                    );
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        Button::new("refresh-wallpapers")
                                                            .small()
                                                            .ghost()
                                                            .icon(IconName::RefreshCw)
                                                            .label(t("反映"))
                                                            .tooltip(t(
                                                                "フォルダを再読み込みして背景画像一覧を更新",
                                                            ))
                                                            .on_click(cx.listener(
                                                                |this, _, window, cx| {
                                                                    let text = this
                                                                        .wallpaper_folder_input
                                                                        .read(cx)
                                                                        .value()
                                                                        .to_string();
                                                                    this.apply_wallpaper_folder(
                                                                        &text, window, cx,
                                                                    );
                                                                },
                                                            )),
                                                    ),
                                                Some(info_popover(
                                                    "wallpaper-folder-info",
                                                    t("背景画像を置くフォルダを選べます。空欄時はOSの写真フォルダを使います。フォルダにファイルを追加・削除したときは「反映」を押すと一覧が更新されます。対応形式は JPG・JPEG・PNG・WebP・JXL です。"),
                                                )),
                                            ))
                                            .child(setting_row(
                                                t("背景画像"),
                                                Select::new(&self.wallpaper_select)
                                                    .w_full()
                                                    .disabled(self.settings.wallpaper_random),
                                                Some(info_popover(
                                                    "wallpaper-info",
                                                    t("「背景画像フォルダ」で選んだフォルダ内の画像が表示されます。対応形式は JPG・JPEG・PNG・WebP・JXL です。"),
                                                )),
                                            ))
                                            .child(setting_row(
                                                t("背景画像のシャッフル"),
                                                h_flex()
                                                    .w_full()
                                                    .gap_2()
                                                    .items_center()
                                                    .child(
                                                        div().w(px(200.)).child(
                                                            Select::new(&self.interval_select)
                                                                .w_full()
                                                                .disabled(
                                                                    !self
                                                                        .settings
                                                                        .wallpaper_random,
                                                                ),
                                                        ),
                                                    )
                                                    .child(
                                                        Checkbox::new("wallpaper-random")
                                                            .label(t("ランダム"))
                                                            .checked(
                                                                self.settings.wallpaper_random,
                                                            )
                                                            .on_change(cx.listener(
                                                                |this, checked, window, cx| {
                                                                    this.settings.wallpaper_random =
                                                                        *checked;
                                                                    this.save(window, cx);
                                                                    this.restart_wallpaper_shuffle(
                                                                        window, cx,
                                                                    );
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    ),
                                                None,
                                            ))
                                            .child(setting_row(
                                                t("背景画像の不透明度"),
                                                h_flex()
                                                    .w_full()
                                                    .gap_3()
                                                    .items_center()
                                                    .child(
                                                        div().flex_1().min_w_0().child(
                                                            Slider::new(&self.opacity_slider)
                                                                .horizontal()
                                                                .w_full(),
                                                        ),
                                                    )
                                                    .child(
                                                        div()
                                                            .w_12()
                                                            .text_xs()
                                                            .text_right()
                                                            .text_color(
                                                                cx.theme().muted_foreground,
                                                            )
                                                            .child(format!(
                                                                "{:.0}%",
                                                                wallpaper_opacity * 100.0
                                                            )),
                                                    ),
                                                Some(info_popover(
                                                    "opacity-info",
                                                    t("背景画像の不透明度を調節できます。100%で背景画像がそのまま表示されます。"),
                                                )),
                                            ))
                                            .child(setting_row_top(
                                                t("プレビュー"),
                                                div()
                                                    .relative()
                                                    .w_full()
                                                    .h(px(160.))
                                                    .rounded(cx.theme().radius_lg)
                                                    .overflow_hidden()
                                                    .border_1()
                                                    .border_color(cx.theme().border)
                                                    .bg(preview_color)
                                                    .child(self.wallpaper_preview(cx)),
                                                None,
                                            ))
                                            .child(setting_row(
                                                t("背景色"),
                                                v_flex()
                                                    .w_full()
                                                    .gap_1()
                                                    .child(
                                                        h_flex()
                                                            .w_full()
                                                            .gap_2()
                                                            .items_center()
                                                            .child(
                                                                ColorPicker::new(&self.color_picker)
                                                                    .accessibility_label(t("背景色")),
                                                            )
                                                            .child(
                                                                div().w(px(120.)).child(
                                                                    Input::new(&self.hex_input)
                                                                        .aria_label(t("背景色の16進数"))
                                                                        .border_color(
                                                                            if self.hex_invalid {
                                                                                cx.theme().danger
                                                                            } else {
                                                                                cx.theme().input
                                                                            },
                                                                        )
                                                                        .w_full(),
                                                                ),
                                                            )
                                                            .child(
                                                                Button::new("reset-background")
                                                                    .ghost()
                                                                    .icon(IconName::RotateCcw)
                                                                    .tooltip(t("背景色を初期値に戻す"))
                                                                    .accessibility_label(
                                                                        t("背景色を初期値に戻す"),
                                                                    )
                                                                    .on_click(cx.listener(
                                                                        |this, _, window, cx| {
                                                                            this.reset_background(
                                                                                window, cx,
                                                                            );
                                                                        },
                                                                    )),
                                                            ),
                                                    )
                                                    .when(self.hex_invalid, |this| {
                                                        this.child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(cx.theme().danger)
                                                                .child(
                                                                    t("色の形式が正しくありません（例: #FFFFFF）"),
                                                                ),
                                                        )
                                                    }),
                                                Some(info_popover(
                                                    "background-color-info",
                                                    t("背景画像は縦横比を維持するため、余白ができることがあります。その余白部分の色が背景色になります。"),
                                                )),
                                            ))
                                    )
    }

    fn render_download_section(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.model_settings(cx);
        v_flex()
                                    .gap_2()
                                                                        .child(
                                        settings_group(cx)
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(
                                                        t("画質と音質は、一括ダウンロード画面の各行のメニュー、URL追加ダイアログ、かんたんダウンロードの詳細設定で変更できます。"),
                                                    ),
                                            )
                                            .child(setting_row(
                                                t("ファイル名ルール"),
                                                v_flex()
                                                    .w_full()
                                                    .gap_1()
                                                    .child(
                                                        h_flex()
                                                            .w_full()
                                                            .gap_2()
                                                            .items_center()
                                                            .child(
                                                                div().flex_1().min_w_0().child(
                                                                    Input::new(&self.filename_input)
                                                                        .aria_label(t("ファイル名ルール"))
                                                                        .w_full(),
                                                                ),
                                                            )
                                                            .child(
                                                                Button::new("reset-filename")
                                                                    .small()
                                                                    .ghost()
                                                                    .icon(IconName::RotateCcw)
                                                                    .label(t("リセット"))
                                                                    .on_click(cx.listener(
                                                                        |this, _, window, cx| {
                                                                            this.reset_filename(
                                                                                window, cx,
                                                                            );
                                                                        },
                                                                    )),
                                                            ),
                                                    )
                                                    .child(
                                                        h_flex()
                                                            .gap_2()
                                                            .items_start()
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(
                                                                        cx.theme().muted_foreground,
                                                                    )
                                                                    .child(t("プレビュー")),
                                                            )
                                                            .child(
                                                                div()
                                                                    .flex_1()
                                                                    .min_w_0()
                                                                    .text_xs()
                                                                    .font_family(
                                                                        cx.theme()
                                                                            .mono_font_family
                                                                            .clone(),
                                                                    )
                                                                    .child(preview_filename(
                                                                        &self.settings
                                                                            .filename_template,
                                                                    )),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(
                                                                cx.theme().muted_foreground,
                                                            )
                                                            .child(
                                                                t("プレビューはサンプル値です。実際のダウンロード時にはyt-dlpの出力テンプレートへ変換します。"),
                                                            ),
                                                    ),
                                                None,
                                            ))
                                            .child(setting_row(
                                                t("変数一覧"),
                                                filename_variables_table(cx),
                                                None,
                                            ))
                                            .child(setting_row_top(
                                                t("ダウンロード初期値"),
                                                v_flex()
                                                    .w_full()
                                                    .gap_2()
                                                    .child(download_default_row(
                                                        t("画質"),
                                                        RadioGroup::horizontal("quality")
                                                            .children(DOWNLOAD_QUALITY_CHOICES.map(
                                                                |quality| {
                                                                    download_default_radio(
                                                                        t(quality.label()),
                                                                        None,
                                                                    )
                                                                },
                                                            ))
                                                            .selected_index(Some(
                                                                DOWNLOAD_QUALITY_CHOICES
                                                                    .iter()
                                                                    .position(|quality| {
                                                                        *quality == settings.quality()
                                                                    })
                                                                    .unwrap_or(0),
                                                            ))
                                                            .on_change(cx.listener(
                                                                |this, index, window, cx| {
                                                                    let quality: Quality =
                                                                        DOWNLOAD_QUALITY_CHOICES[*index];
                                                                    this.settings.quality_index =
                                                                        quality.index();
                                                                    this.update_download_defaults(
                                                                        cx,
                                                                        |model| {
                                                                            model.set_quality(quality);
                                                                        },
                                                                         QueueEvent::QualityDefaultChanged(quality),
                                                                    );
                                                                    this.save(window, cx);
                                                                },
                                                            )),
                                                    ))
                                                    .child(download_default_row(
                                                        t("映像コンテナ"),
                                                        RadioGroup::horizontal("video_container")
                                                            .children(Container::VIDEO.map(|container| {
                                                                download_default_radio(
                                                                    t(container.label()),
                                                                    Some(t(container.description())),
                                                                )
                                                            }))
                                                            .selected_index(Some(
                                                                Container::VIDEO
                                                                    .iter()
                                                                    .position(|container| {
                                                                        *container == settings.container()
                                                                    })
                                                                    .unwrap_or(0),
                                                            ))
                                                            .on_change(cx.listener(
                                                                |this, index, window, cx| {
                                                                    let container: Container =
                                                                        Container::VIDEO[*index];
                                                                    this.settings.container_index =
                                                                        container.index();
                                                                    this.update_download_defaults(
                                                                        cx,
                                                                        |model| {
                                                                            model.set_container(container);
                                                                        },
                                                                        QueueEvent::ContainerDefaultChanged(container),
                                                                    );
                                                                    this.save(window, cx);
                                                                },
                                                            )),
                                                    ))
                                                    .child(download_default_row(
                                                        t("映像コーデック"),
                                                        v_flex()
                                                            .w_full()
                                                            .gap_1()
                                                            .child(
                                                                RadioGroup::horizontal("video_codec_preset")
                                                                    .children(VideoCodecPreset::ALL.map(|preset| {
                                                                        download_default_radio(t(preset.label()), None)
                                                                    }))
                                                                    .selected_index(Some(
                                                                        VideoCodecPreset::from_index(self.settings.video_codec_preset_index).index(),
                                                                    ))
                                                                    .on_change(cx.listener(
                                                                        |this, index, window, cx| {
                                                                            let preset: VideoCodecPreset = VideoCodecPreset::ALL[*index];
                                                                            this.settings.video_codec_preset_index = preset.index();
                                                                            let priority = preset.priority();
                                                                            this.settings.video_codec_index = priority[0].index();
                                                                            this.settings.video_codec_custom_priority = priority.iter().map(|c| c.index()).collect();
                                                                            let custom = this.settings.video_codec_custom_priority.clone();
                                                                            this.update_download_defaults(cx, |model| {
                                                                                model.set_video_codec_preset(preset.index(), priority, &custom);
                                                                            }, QueueEvent::Changed);
                                                                            this.save(window, cx);
                                                                        },
                                                                    )),
                                                            )
                                                            .child(
                                                                v_flex()
                                                                    .text_xs()
                                                                    .text_color(cx.theme().muted_foreground)
                                                                    .child(
                                                                        div().child(
                                                                            VideoCodecPreset::from_index(
                                                                                self.settings.video_codec_preset_index,
                                                                            )
                                                                            .description(),
                                                                        ),
                                                                    )
                                                                    .child(
                                                                        div().child(video_priority_label(
                                                                            &VideoCodecPreset::from_index(
                                                                                self.settings.video_codec_preset_index,
                                                                            )
                                                                            .priority(),
                                                                        )),
                                                                    ),
                                                            )
                                                            .when(
                                                                VideoCodecPreset::from_index(self.settings.video_codec_preset_index) == VideoCodecPreset::Custom,
                                                                |row| {
                                                                    let priority = decode_video_priority(&self.settings.video_codec_custom_priority);
                                                                    let rows: Vec<AnyElement> = VideoCodec::ALL
                                                                        .iter()
                                                                        .map(|codec| {
                                                                            let index = priority
                                                                                .iter()
                                                                                .position(|c| c == codec)
                                                                                .unwrap_or(usize::MAX);
                                                                            let enabled = index != usize::MAX;
                                                                            let codec_id = format!("video-codec-priority-{}", codec.label());
                                                                            let row_id = codec_id.clone();
                                                                            let cb_id = codec_id.clone();
                                                                            let target = codec;
                                                                            codec_priority_row(
                                                                                &*Box::leak(row_id.into_boxed_str()),
                                                                                index > 0,
                                                                                enabled && index + 1 < VideoCodec::ALL.len(),
                                                                                Checkbox::new(&*Box::leak(cb_id.into_boxed_str()))
                                                                                    .checked(enabled)
                                                                                    .label(t(codec.label()))
                                                                                    .on_change(cx.listener(move |this, checked, window, cx| {
                                                                                        this.toggle_video_codec(*target, *checked, window, cx);
                                                                                    })),
                                                                                cx.listener(move |this, _, window, cx| {
                                                                                    this.move_video_codec(*target, true, window, cx);
                                                                                }),
                                                                                cx.listener(move |this, _, window, cx| {
                                                                                    this.move_video_codec(*target, false, window, cx);
                                                                                }),
                                                                            )
                                                                            .into_any_element()
                                                                        })
                                                                        .collect();
                                                                    row.child(v_flex().w_full().gap_1().children(rows))
                                                                },
                                                            ),
                                                    ))
                                                    .child(download_default_row(
                                                        t("音声コンテナ"),
                                                        RadioGroup::horizontal("audio_container")
                                                            .children(Container::AUDIO.map(|container| {
                                                                download_default_radio(
                                                                    t(container.label()),
                                                                    Some(t(container.description())),
                                                                )
                                                            }))
                                                            .selected_index(Some(
                                                                Container::AUDIO
                                                                    .iter()
                                                                    .position(|container| {
                                                                        *container == audio_container_from_index(self.settings.audio_container_index)
                                                                    })
                                                                    .unwrap_or(0),
                                                            ))
                                                            .on_change(cx.listener(
                                                                |this, index, window, cx| {
                                                                    let container: Container =
                                                                        Container::AUDIO[*index];
                                                                    this.settings.audio_container_index =
                                                                        container.index();
                                                                    this.update_download_defaults(
                                                                        cx,
                                                                        |model| {
                                                                            model.set_audio_container(container);
                                                                        },
                                                                        QueueEvent::AudioContainerDefaultChanged(container),
                                                                    );
                                                                    this.save(window, cx);
                                                                },
                                                            )),
                                                    ))
                                                    .child(download_default_row(
                                                        t("音声コーデック"),
                                                        v_flex()
                                                            .w_full()
                                                            .gap_1()
                                                            .child(
                                                                RadioGroup::horizontal("audio_codec_preset")
                                                                    .children(AudioCodecPreset::ALL.map(|preset| {
                                                                        download_default_radio(t(preset.label()), None)
                                                                    }))
                                                                    .selected_index(Some(
                                                                        AudioCodecPreset::from_index(self.settings.audio_codec_preset_index).index(),
                                                                    ))
                                                                    .on_change(cx.listener(
                                                                        |this, index, window, cx| {
                                                                            let preset: AudioCodecPreset = AudioCodecPreset::ALL[*index];
                                                                            this.settings.audio_codec_preset_index = preset.index();
                                                                            let priority = preset.priority();
                                                                            this.settings.audio_codec_index = priority[0].index();
                                                                            this.settings.audio_codec_custom_priority = priority.iter().map(|c| c.index()).collect();
                                                                            let custom = this.settings.audio_codec_custom_priority.clone();
                                                                            this.update_download_defaults(cx, |model| {
                                                                                model.set_audio_codec_preset(preset.index(), priority, &custom);
                                                                            }, QueueEvent::Changed);
                                                                            this.save(window, cx);
                                                                        },
                                                                    )),
                                                            )
                                                            .child(
                                                                v_flex()
                                                                    .text_xs()
                                                                    .text_color(cx.theme().muted_foreground)
                                                                    .child(
                                                                        div().child(
                                                                            AudioCodecPreset::from_index(
                                                                                self.settings.audio_codec_preset_index,
                                                                            )
                                                                            .description(),
                                                                        ),
                                                                    )
                                                                    .child(
                                                                        div().child(audio_priority_label(
                                                                            &AudioCodecPreset::from_index(
                                                                                self.settings.audio_codec_preset_index,
                                                                            )
                                                                            .priority(),
                                                                        )),
                                                                    ),
                                                            )
                                                            .when(
                                                                AudioCodecPreset::from_index(self.settings.audio_codec_preset_index) == AudioCodecPreset::Custom,
                                                                |row| {
                                                                    let priority = decode_audio_priority(&self.settings.audio_codec_custom_priority);
                                                                    let rows: Vec<AnyElement> = AudioCodec::ALL
                                                                        .iter()
                                                                        .map(|codec| {
                                                                            let index = priority
                                                                                .iter()
                                                                                .position(|c| c == codec)
                                                                                .unwrap_or(usize::MAX);
                                                                            let enabled = index != usize::MAX;
                                                                            let codec_id = format!("audio-codec-priority-{}", codec.label());
                                                                            let row_id = codec_id.clone();
                                                                            let cb_id = codec_id.clone();
                                                                            let target = codec;
                                                                            codec_priority_row(
                                                                                &*Box::leak(row_id.into_boxed_str()),
                                                                                index > 0,
                                                                                enabled && index + 1 < AudioCodec::ALL.len(),
                                                                                Checkbox::new(&*Box::leak(cb_id.into_boxed_str()))
                                                                                    .checked(enabled)
                                                                                    .label(t(codec.label()))
                                                                                    .on_change(cx.listener(move |this, checked, window, cx| {
                                                                                        this.toggle_audio_codec(*target, *checked, window, cx);
                                                                                    })),
                                                                                cx.listener(move |this, _, window, cx| {
                                                                                    this.move_audio_codec(*target, true, window, cx);
                                                                                }),
                                                                                cx.listener(move |this, _, window, cx| {
                                                                                    this.move_audio_codec(*target, false, window, cx);
                                                                                }),
                                                                            )
                                                                            .into_any_element()
                                                                        })
                                                                        .collect();
                                                                    row.child(v_flex().w_full().gap_1().children(rows))
                                                                },
                                                            ),
                                                    ))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(
                                                                cx.theme().muted_foreground,
                                                            )
                                                            .child(
                                                                t("URLを追加する際の初期値を上記に設定します。"),
                                                            ),
                                                    ),
                                                None,
                                            ))
                                            .child(setting_row(
                                                t("保存先"),
                                                v_flex()
                                                    .w_full()
                                                    .gap_2()
                                                    .child(
                                                        Textarea::new(&self.destination_input)
                                                            .aria_label(t("保存先フォルダ"))
                                                            .w_full()
                                                            .h(px(140.)),
                                                    )
                                                    .child(
                                                        h_flex()
                                                            .gap_2()
                                                            .items_center()
                                                            .child(
                                                                Button::new("sort-destinations")
                                                                    .small()
                                                                    .ghost()
                                                                    .icon(IconName::ArrowDownAZ)
                                                                    .label(t("パス順に並べ替え"))
                                                                    .on_click(cx.listener(
                                                                        |this, _, window, cx| {
                                                                            this.sort_destinations(
                                                                                window, cx,
                                                                            );
                                                                        },
                                                                    )),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(
                                                                cx.theme().muted_foreground,
                                                            )
                                                            .child(
                                                                t("1行に1件、保存先フォルダのフルパスを入力してください。OS標準のダウンロードフォルダは常に先頭に表示され、この欄には表示されません。"),
                                                            ),
                                                    ),
                                                None,
                                            ))
                                            .child(setting_row(
                                                t("自動リトライ"),
                                                v_flex()
                                                    .w_full()
                                                    .gap_1()
                                                    .child(
                                                        RadioGroup::horizontal("retries")
                                                            .children(RETRY_LABELS.map(t))
                                                            .selected_index(Some(
                                                                settings.retry_index(),
                                                            ))
                                                            .on_change(cx.listener(
                                                                |this, index, window, cx| {
                                                                    let retries = RETRY_CHOICES
                                                                        .get(*index)
                                                                        .copied()
                                                                        .unwrap_or(3);
                                                                    this.settings.retries = retries;
                                                                    this.update_queue(cx, |model| {
                                                                        model.set_retries(retries);
                                                                    });
                                                                    this.save(window, cx);
                                                                },
                                                            )),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(
                                                                cx.theme().muted_foreground,
                                                            )
                                                            .child(tf!(
                                                                "待機時間を空けて、最大{}回まで再試行します。",
                                                                settings.retries()
                                                            )),
                                                    ),
                                                None,
                                            ))
                                            .child(setting_row(
                                                t("ブラウザのCookie"),
                                                v_flex()
                                                    .w_full()
                                                    .gap_1()
                                                    .child(
                                                        Select::new(&self.cookie_select).w_full(),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(
                                                                cx.theme().muted_foreground,
                                                            )
                                                            .child(
                                                                t("YouTubeで「ログインして確認」と表示されたときに使います。ログイン済みのブラウザを選んでください。"),
                                                            ),
                                                    ),
                                                Some(info_popover(
                                                    "cookie-info",
                                                    t("ブラウザに保存されたCookieをyt-dlpへ渡します。macOSの権限により読み取れない場合は、環境変数 YT_DLP_COOKIES_FROM_BROWSER も利用できます。Safariはフルディスクアクセスが必要です。"),
                                                )),
                                            ))
                                    )
    }

    fn render_about_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let yt_dlp_version = self.tool_versions[0]
            .clone()
            .unwrap_or_else(|| t("未取得").to_string());
        let ffmpeg_version = self.tool_versions[1]
            .clone()
            .unwrap_or_else(|| t("未取得").to_string());
        let deno_version = self.tool_versions[2]
            .clone()
            .unwrap_or_else(|| t("未取得").to_string());
        let (update_state, library_state, checking, installing) = {
            let controller = self.update_controller.read(cx);
            (
                controller.state().clone(),
                controller.library_state().clone(),
                controller.is_checking() || controller.is_library_checking(),
                controller.is_installing() || controller.is_library_installing(),
            )
        };
        // 更新の確認とインストールを1つのボタンに統合する。位置は従来の
        // インストールボタンがあった操作行に固定する。
        let update_action = match &update_state {
            UpdateState::Available(_) => Button::new("install-app-update-about")
                .primary()
                .flex_1()
                .label(t("インストール"))
                .disabled(checking || installing)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_app_update_dialog(window, cx);
                })),
            _ => Button::new("check-update")
                .flex_1()
                .label(t("アップデートを確認"))
                .loading(checking)
                .disabled(checking || installing)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.check_for_updates(window, cx);
                })),
        };
        let relaunch_action = match &update_state {
            UpdateState::Installed { .. } => Some(
                Button::new("relaunch-app-update-about")
                    .success()
                    .flex_1()
                    .label(t("再起動"))
                    .disabled(self.is_running(cx) || checking || installing)
                    .tooltip(t("ダウンロード中は再起動できません"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.update_controller
                            .update(cx, |controller, cx| controller.relaunch(window, cx));
                    })),
            ),
            UpdateState::Failed(_) => Some(
                Button::new("retry-app-update-about")
                    .flex_1()
                    .label(t("再実行"))
                    .disabled(checking || installing)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.retry_app_update(window, cx);
                    })),
            ),
            _ => None,
        };
        let library_update_action = match &library_state {
            LibraryUpdateState::Available(_) => Some(
                Button::new("install-library-update-about")
                    .primary()
                    .flex_1()
                    .label(t("インストール"))
                    .disabled(checking || installing)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_library_update_dialog(window, cx);
                    })),
            ),
            LibraryUpdateState::Failed(_) => Some(
                Button::new("retry-library-update-about")
                    .flex_1()
                    .label(t("再実行"))
                    .disabled(checking || installing)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.retry_library_update(window, cx);
                    })),
            ),
            _ => None,
        };
        h_flex().size_full().justify_center().child(
            div()
                .id("about-scroll")
                .w_full()
                .max_w(px(680.))
                .h_full()
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .gap_6()
                        .px_6()
                        .py_8()
                        .child(about_section(
                            t("アプリケーション"),
                            v_flex()
                                .gap_2()
                                .child(
                                    v_flex()
                                        .items_start()
                                        .gap_2()
                                        .child(
                                            img("images/icon-tree-01.png")
                                                .w(px(72.))
                                                .h(px(80.))
                                                .object_fit(ObjectFit::Contain),
                                        )
                                        .child(
                                            div().text_xl().font_semibold().child(APP_DISPLAY_NAME),
                                        ),
                                )
                                .child(about_row(t("バージョン"), APP_VERSION.to_string(), cx))
                                .child(about_row(
                                    "GitHub",
                                    Link::new("about-github")
                                        .href("https://github.com/treetips/tree-movie-downloader")
                                        .child("https://github.com/treetips/tree-movie-downloader"),
                                    cx,
                                ))
                                .child(about_row(
                                    "Copyright",
                                    "Copyright @2026 treetips555",
                                    cx,
                                ))
                                .child(about_row("yt-dlp", yt_dlp_version, cx))
                                .child(about_row("ffmpeg", ffmpeg_version, cx))
                                .child(about_row("Deno", deno_version, cx)),
                            cx,
                        ))
                        .child(Separator::horizontal())
                        .child(about_section(
                            t("アップデート"),
                            v_flex()
                                .gap_4()
                                .child(
                            h_flex()
                                .w_full()
                                .items_start()
                                .gap_4()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_2()
                                        .child(div().text_sm().font_medium().child(t("アプリ更新")))
                                        .children(match &update_state {
                                    UpdateState::Idle => None,
                                    UpdateState::Checking => Some(
                                        Alert::info(
                                            "about-app-update-alert",
                                            t("アプリの更新を確認しています…"),
                                        )
                                        .w_full(),
                                    ),
                                    UpdateState::UpToDate => Some(
                                        Alert::success(
                                            "about-app-update-alert",
                                            t("アプリは最新です。"),
                                        )
                                        .w_full(),
                                    ),
                                    UpdateState::CheckFailed(message) => Some(
                                        Alert::error(
                                            "about-app-update-alert",
                                            tf!("アプリの更新を確認できませんでした。{}", message),
                                        )
                                        .w_full(),
                                    ),
                                    UpdateState::Available(info) => Some(
                                        Alert::warning(
                                            "about-app-update-alert",
                                            app_update_available_message(&info.version),
                                        )
                                        .w_full(),
                                    ),
                                    UpdateState::Installing(phase) => Some(
                                        Alert::info(
                                            "about-app-update-alert",
                                            tf!("アプリをインストール中: {}", phase.label()),
                                        )
                                        .w_full(),
                                    ),
                                    UpdateState::Installed { .. } => Some(
                                        Alert::success(
                                            "about-app-update-alert",
                                            t(APP_UPDATE_COMPLETED_MESSAGE),
                                        )
                                        .w_full(),
                                    ),
                                    UpdateState::Failed(message) => Some(
                                        Alert::error(
                                            "about-app-update-alert",
                                            tf!("アプリのインストールに失敗しました。{}", message),
                                        )
                                        .w_full(),
                                    ),
                                }),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_2()
                                    .child(div().text_sm().font_medium().child(t("ライブラリ更新")))
                                    .children(match &library_state {
                                    LibraryUpdateState::Idle => None,
                                    LibraryUpdateState::Checking => Some(
                                        Alert::info(
                                            "about-library-update-alert",
                                            t("ライブラリの更新を確認しています…"),
                                        )
                                        .w_full(),
                                    ),
                                    LibraryUpdateState::UpToDate => Some(
                                        Alert::success(
                                            "about-library-update-alert",
                                            t("ライブラリは最新です。"),
                                        )
                                        .w_full(),
                                    ),
                                    LibraryUpdateState::CheckFailed(message) => Some(
                                        Alert::error(
                                            "about-library-update-alert",
                                            tf!("ライブラリの更新を確認できませんでした。{}", message),
                                        )
                                        .w_full(),
                                    ),
                                    LibraryUpdateState::Available(entries) => Some(
                                        Alert::warning(
                                            "about-library-update-alert",
                                            tf!(
                                                "{} をアップデートできます。",
                                                entries
                                                    .iter()
                                                    .map(|entry| format!(
                                                        "{} {}",
                                                        entry.name, entry.version
                                                    ))
                                                    .collect::<Vec<_>>()
                                                    .join("、")
                                            ),
                                        )
                                        .w_full(),
                                    ),
                                    LibraryUpdateState::Installing(phase) => Some(
                                        Alert::info(
                                            "about-library-update-alert",
                                            tf!("ライブラリをインストール中: {}", phase.label()),
                                        )
                                        .w_full(),
                                    ),
                                    LibraryUpdateState::Failed(message) => Some(
                                        Alert::error(
                                            "about-library-update-alert",
                                            tf!("ライブラリのインストールに失敗しました。{}", message),
                                        )
                                        .w_full(),
                                    ),
                                }),
                            )
                        )
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .child(update_action)
                                .children(library_update_action)
                                .children(relaunch_action),
                        ),
                            cx,
                        )),
                ),
        )
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let section_content: AnyElement = match self.section {
            SettingsSection::General => self.render_general_section(cx).into_any_element(),
            SettingsSection::Download => self.render_download_section(cx).into_any_element(),
            SettingsSection::Completion => self.render_completion_section(cx).into_any_element(),
            SettingsSection::About => self.render_about_section(cx).into_any_element(),
        };
        let content: AnyElement = if self.section == SettingsSection::About {
            section_content
        } else {
            div()
                .id("settings-scroll")
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap_8()
                        .px_8()
                        .py_8()
                        .child(section_content),
                )
                .into_any_element()
        };

        h_flex()
            .size_full()
            .child(self.render_sidebar(cx))
            .child(div().flex_1().min_w_0().min_h_0().h_full().child(content))
    }
}

fn expand_home_folder(path: &str) -> std::path::PathBuf {
    if path == "~" {
        return std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
    }
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return std::path::PathBuf::from(home).join(rest);
    }
    std::path::PathBuf::from(path)
}

fn about_section(name: &'static str, content: impl IntoElement, cx: &App) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_center()
        .gap_6()
        .child(
            div()
                .w_24()
                .flex_shrink_0()
                .flex()
                .items_center()
                .text_sm()
                .font_medium()
                .text_color(cx.theme().muted_foreground)
                .child(name),
        )
        .child(div().flex_1().min_w_0().child(content))
}

fn about_row(label: &'static str, value: impl IntoElement, cx: &App) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_start()
        .gap_4()
        .child(
            div()
                .w_24()
                .flex_shrink_0()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(div().flex_1().min_w_0().text_sm().child(value))
}
pub(crate) fn random_index(bound: usize) -> usize {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.subsec_nanos() as usize % bound)
        .unwrap_or(0)
}

pub(crate) fn apply_theme(settings: &AppSettings, window: &mut Window, cx: &mut App) {
    let mode = match settings.appearance {
        AppearanceMode::Auto => match window.appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
            _ => ThemeMode::Light,
        },
        AppearanceMode::Light => ThemeMode::Light,
        AppearanceMode::Dark => ThemeMode::Dark,
    };
    Theme::change(mode, Some(window), cx);
    let background = settings
        .background_color
        .as_deref()
        .and_then(parse_hex)
        .unwrap_or_else(|| default_background(mode));
    Theme::update(cx, |theme| {
        theme.font_size = px(settings.font_scale.px());
        theme.colors.background = background;
    });
}

fn default_background(mode: ThemeMode) -> Hsla {
    parse_hex(if mode.is_dark() { "#1E1E1E" } else { "#FFFFFF" })
        .expect("default background is a valid hex color")
}

/// 再読み込み後のサウンド一覧に現在の選択が無い場合、先頭のサンプルサウンドへ戻す。
fn reconcile_sound_selection(
    options: &[SoundOption],
    selected: &mut Option<String>,
    select: &Entity<SelectState<Vec<SharedString>>>,
    window: &mut Window,
    cx: &mut Context<SettingsPage>,
) -> bool {
    let valid = selected
        .as_deref()
        .is_some_and(|id| options.iter().any(|option| option.id == id));
    let mut changed = false;
    if !valid {
        let fallback = options.first().map(|option| option.id.clone());
        changed = *selected != fallback;
        *selected = fallback;
    }
    let labels: Vec<SharedString> = options
        .iter()
        .map(|sound| SharedString::from(sound.label.clone()))
        .collect();
    SettingsPage::replace_select_items(select, labels, window, cx);
    let index = selected_sound_index(selected.as_deref(), options);
    select.update(cx, |state, cx| {
        state.set_selected_index(index.map(IndexPath::new), window, cx);
    });
    changed
}

fn selected_sound_index(selected: Option<&str>, options: &[SoundOption]) -> Option<usize> {
    selected
        .and_then(|id| options.iter().position(|option| option.id == id))
        .or_else(|| (!options.is_empty()).then_some(0))
}

/// カスタム優先順位の1行（チェックボックス・ラベル・上下ボタン）。
#[allow(clippy::too_many_arguments)]
fn codec_priority_row(
    id: &'static str,
    move_up: bool,
    move_down: bool,
    checked: impl IntoElement,
    on_up: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_down: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    h_flex()
        .w_full()
        .items_center()
        .gap_2()
        .child(checked)
        .child(
            Button::new(format!("{id}-up"))
                .ghost()
                .xsmall()
                .icon(IconName::ChevronUp)
                .disabled(!move_up)
                .on_click(on_up),
        )
        .child(
            Button::new(format!("{id}-down"))
                .ghost()
                .xsmall()
                .icon(IconName::ChevronDown)
                .disabled(!move_down)
                .on_click(on_down),
        )
}

fn download_default_row(label: &'static str, content: impl IntoElement) -> impl IntoElement {
    h_flex()
        .w_full()
        .gap_3()
        .items_center()
        .child(div().w(px(80.)).flex_shrink_0().text_sm().child(label))
        .child(content)
}

fn download_default_radio(label: &'static str, strength: Option<&'static str>) -> Radio {
    let radio = Radio::new(label).w(px(120.));

    if let Some(strength) = strength {
        radio.accessibility_label(label).tooltip(strength).child(
            h_flex()
                .gap_1()
                .items_center()
                .child(div().child(label))
                .child(Icon::new(IconName::Info).xsmall()),
        )
    } else {
        radio.label(label)
    }
}

fn setting_row(
    label: &'static str,
    controls: impl IntoElement + 'static,
    info: Option<HoverCard>,
) -> AnyElement {
    let mut row = h_flex()
        .w_full()
        .items_center()
        .gap_4()
        .child(div().w(px(160.)).flex_shrink_0().text_sm().child(label))
        .child(div().flex_1().min_w_0().child(controls));
    if let Some(info) = info {
        row = row.child(info);
    }
    row.into_any_element()
}

fn info_popover(id: &'static str, text: &'static str) -> HoverCard {
    HoverCard::new(id)
        .trigger(
            Button::new(SharedString::from(format!("info-trigger-{id}")))
                .ghost()
                .small()
                .icon(IconName::Info)
                .tooltip(t("説明を表示"))
                .accessibility_label(t("説明を表示")),
        )
        .content(move |_, _, cx| {
            div()
                .max_w(px(340.))
                .p_3()
                .text_xs()
                .text_color(cx.theme().popover_foreground)
                .child(text)
        })
}

fn settings_group(cx: &App) -> GroupBox {
    GroupBox::new().fill().content_style(
        StyleRefinement::default()
            .border_1()
            .border_color(cx.theme().border),
    )
}

fn setting_row_top(
    label: &'static str,
    controls: impl IntoElement + 'static,
    info: Option<HoverCard>,
) -> AnyElement {
    let mut row = h_flex()
        .w_full()
        .items_start()
        .gap_4()
        .child(div().w(px(160.)).flex_shrink_0().text_sm().child(label))
        .child(div().flex_1().min_w_0().child(controls));
    if let Some(info) = info {
        row = row.child(info);
    }
    row.into_any_element()
}

fn filename_variables_table(cx: &App) -> AnyElement {
    let header = h_flex()
        .w_full()
        .bg(cx.theme().muted.opacity(0.45))
        .child(
            div()
                .w(px(160.))
                .px_2()
                .py_1()
                .text_xs()
                .font_semibold()
                .child(t("変数名")),
        )
        .child(
            div()
                .flex_1()
                .px_2()
                .py_1()
                .text_xs()
                .font_semibold()
                .child(t("意味")),
        );

    v_flex()
        .w_full()
        .border_1()
        .border_color(cx.theme().border)
        .rounded_md()
        .overflow_hidden()
        .child(header)
        .children(
            FILENAME_VARIABLES
                .iter()
                .enumerate()
                .map(|(index, (name, meaning))| {
                    h_flex()
                        .w_full()
                        .when(index + 1 < FILENAME_VARIABLES.len(), |this| {
                            this.border_b_1().border_color(cx.theme().border)
                        })
                        .child(
                            div()
                                .w(px(160.))
                                .px_2()
                                .py_1()
                                .text_xs()
                                .font_family(cx.theme().mono_font_family.clone())
                                .child(format!("${{{name}}}")),
                        )
                        .child(div().flex_1().px_2().py_1().text_xs().child(t(meaning)))
                        .into_any_element()
                }),
        )
        .into_any_element()
}

fn preview_filename(template: &str) -> String {
    let mut filename = template.to_string();
    let values = [
        ("uploadDate", "20260907"),
        ("title", "サンプル動画"),
        ("duration", "02h43m04s"),
        ("width", "1280"),
        ("height", "720"),
        ("vcodec", "av01.0.08M.08"),
        ("fps", "60FPS"),
        ("acodec", "opus"),
        ("abr", "136k"),
        ("id", "ZqSsDmJI-3s"),
        ("ext", "mp4"),
    ];
    for (name, value) in values {
        filename = filename.replace(&format!("${{{name}}}"), value);
    }
    if filename.trim().is_empty() {
        t("（ファイル名が空です）").to_string()
    } else {
        filename
    }
}

#[cfg(test)]
mod tests {
    use crate::application::settings::normalize_destinations;

    #[test]
    fn parses_destination_lines() {
        let default = "/tmp";
        let text = format!("/tmp/a\n\n {default} \n/tmp/b\n/tmp/a\n");

        assert_eq!(
            normalize_destinations(&text, "/tmp"),
            vec!["/tmp/a", "/tmp/b"]
        );
    }
}
