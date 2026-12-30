//! 動画URLを1件入力してすぐにダウンロードする画面。

use crate::application::i18n::t;
use crate::tf;
use std::path::Path;
use std::sync::Arc;

use gpui_kit::AppContext as _;
use gpui_kit::Focusable as _;
use gpui_kit::IntoElement;
use gpui_kit::ParentElement as _;
use gpui_kit::Styled as _;
use gpui_kit::assets::IconName;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    ActiveTheme as _, IndexPath, Selectable as _, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariants},
    h_flex,
    input::{Input, InputContentType, InputEvent, InputState},
    notification::Notification,
    progress::Progress,
    scroll::ScrollableElement as _,
    select::{SearchableVec, Select, SelectEvent, SelectState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, EventEmitter, Render, SharedString, Subscription, Window, div, px,
};

use crate::application::download::queue::QueueItem;
use crate::application::download::quick::{
    QuickAction, action as quick_action, cancel_visible as quick_cancel_visible, redownload_id,
    requires_authentication, status_label,
};
use crate::application::download::quick_url::{QuickUrlError, validate_quick_url};
use crate::application::files::FileLauncher;
use crate::application::settings::{resolve_audio_priority, resolve_video_priority};
use crate::domain::download::{
    AudioCodecPreset, AudioQuality, Container, DEFAULT_AUDIO, DEFAULT_AUDIO_CONTAINER,
    DEFAULT_CONTAINER, DEFAULT_QUALITY, ItemStatus, Quality, VideoCodecPreset,
    audio_container_from_index, audio_priority_label, compact_url, container_index,
    resolve_container, video_priority_label,
};
use crate::domain::settings::QuickDownloadSettings;
use crate::presentation::codec_editor::{CodecPriorityEditor, render_codec_editor};
use crate::presentation::download::download_manager::DownloadManager;
use crate::presentation::download::queue_view_model::{QueueEvent, QueueModel};
use crate::presentation::download::video_preview::{PreviewSize, VideoPreview};
use crate::presentation::updates::controller::UpdateController;

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub(crate) enum QuickDownloadEvent {
    OpenBatch,
    OpenSettings,
    /// 入力・選択値が変わったため、保存用スナップショットを読み直す。
    Changed,
}

impl EventEmitter<QuickDownloadEvent> for QuickDownloadView {}

pub struct QuickDownloadView {
    queue: Entity<QueueModel>,
    downloads: Entity<DownloadManager>,
    updates: Entity<UpdateController>,
    files: Arc<dyn FileLauncher>,
    url_input: Entity<InputState>,
    destination: Entity<SelectState<SearchableVec<SharedString>>>,
    quality: Entity<SelectState<Vec<&'static str>>>,
    audio: Entity<SelectState<Vec<&'static str>>>,
    container: Entity<SelectState<Vec<&'static str>>>,
    video_codec: Entity<SelectState<Vec<&'static str>>>,
    audio_container: Entity<SelectState<Vec<&'static str>>>,
    audio_codec: Entity<SelectState<Vec<&'static str>>>,
    default_quality: Quality,
    default_audio: AudioQuality,
    default_container: Container,
    default_audio_container: Container,
    details_open: bool,
    /// 起動時の初期値同期と保存値の復元が終わるまで、変更通知を抑止する。
    suppress_changed: bool,
    error_expanded: bool,
    job_id: Option<u64>,
    validation_error: Option<QuickUrlError>,
    action_error: Option<String>,
    video_editor: Entity<CodecPriorityEditor>,
    audio_editor: Entity<CodecPriorityEditor>,
    _subscriptions: Vec<Subscription>,
}

impl QuickDownloadView {
    /// 表示言語の変更に合わせて、プルダウンの選択肢を作り直す。
    pub fn relabel_language(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.quality.read(cx).selected_index(cx);
        self.quality.update(cx, |state, cx| {
            state.set_items(
                Quality::ALL.map(|item| t(item.label())).to_vec(),
                window,
                cx,
            );
            state.set_selected_index(selected, window, cx);
        });
        let selected = self.audio.read(cx).selected_index(cx);
        self.audio.update(cx, |state, cx| {
            state.set_items(
                AudioQuality::ALL.map(|item| t(item.label())).to_vec(),
                window,
                cx,
            );
            state.set_selected_index(selected, window, cx);
        });
        let selected = self.container.read(cx).selected_index(cx);
        self.container.update(cx, |state, cx| {
            state.set_items(
                Container::VIDEO.map(|item| t(item.label())).to_vec(),
                window,
                cx,
            );
            state.set_selected_index(selected, window, cx);
        });
        let selected = self.video_codec.read(cx).selected_index(cx);
        self.video_codec.update(cx, |state, cx| {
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
        let selected = self.audio_container.read(cx).selected_index(cx);
        self.audio_container.update(cx, |state, cx| {
            state.set_items(
                Container::AUDIO.map(|item| t(item.label())).to_vec(),
                window,
                cx,
            );
            state.set_selected_index(selected, window, cx);
        });
        let selected = self.audio_codec.read(cx).selected_index(cx);
        self.audio_codec.update(cx, |state, cx| {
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
        cx.notify();
    }

    fn emit_changed(&self, cx: &mut Context<Self>) {
        if !self.suppress_changed {
            cx.emit(QuickDownloadEvent::Changed);
        }
    }

    /// 現在の入力・選択値を保存用にまとめる。
    pub(crate) fn saved_settings(&self, cx: &Context<Self>) -> QuickDownloadSettings {
        // 行番号ではなく画面に表示中の選択値を保存する（保存先一覧が古い場合も表示と一致させる）。
        let destination = self
            .destination
            .read(cx)
            .selected_value()
            .map(|value| value.to_string())
            .or_else(|| {
                self.destination
                    .read(cx)
                    .selected_index(cx)
                    .and_then(|index| self.queue.read(cx).destinations().get(index.row).cloned())
            });
        let container_index = self
            .container
            .read(cx)
            .selected_index(cx)
            .and_then(|index| Container::VIDEO.get(index.row).copied())
            .map(|container| container.index());
        let audio_container_index = self
            .audio_container
            .read(cx)
            .selected_index(cx)
            .and_then(|index| Container::AUDIO.get(index.row).copied())
            .map(|container| container.index());
        QuickDownloadSettings {
            url: self.url_input.read(cx).value().to_string(),
            destination,
            quality_index: Some(self.selected_quality(cx).index()),
            audio_index: Some(self.selected_audio(cx).index()),
            container_index,
            video_codec_preset_index: self
                .video_codec
                .read(cx)
                .selected_index(cx)
                .map(|index| index.row),
            audio_container_index,
            audio_codec_preset_index: self
                .audio_codec
                .read(cx)
                .selected_index(cx)
                .map(|index| index.row),
            details_open: Some(self.details_open),
        }
    }

    /// 保存されていた入力・選択値を復元する。保存値が無い項目はダウンロード初期値を使う。
    pub(crate) fn restore_saved(
        &mut self,
        saved: &QuickDownloadSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let settings = *self.queue.read(cx).settings();
        self.default_quality = settings.quality();
        self.default_audio = settings.audio();
        self.default_container = settings.container();
        self.default_audio_container = settings.audio_container();

        self.url_input.update(cx, |state, cx| {
            state.set_value(saved.url.clone(), window, cx)
        });

        let destinations = self.queue.read(cx).destinations().to_vec();
        let destination_index = saved
            .destination
            .as_ref()
            .and_then(|destination| destinations.iter().position(|item| item == destination))
            .unwrap_or(0);
        let destination_labels: Vec<SharedString> =
            destinations.iter().map(SharedString::from).collect();
        self.destination.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(destination_labels), window, cx);
            state.set_selected_index(Some(IndexPath::new(destination_index)), window, cx);
        });

        let quality = saved
            .quality_index
            .map(Quality::from_index)
            .unwrap_or(settings.quality());
        self.quality.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(quality.index())), window, cx);
        });
        let audio = saved
            .audio_index
            .map(AudioQuality::from_index)
            .unwrap_or(settings.audio());
        self.audio.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(audio.index())), window, cx);
        });
        let container = saved
            .container_index
            .map(Container::from_index)
            .unwrap_or(settings.container());
        let container_row = container_index(&Container::VIDEO, container, DEFAULT_CONTAINER);
        let container_labels: Vec<&'static str> = Container::VIDEO
            .iter()
            .map(|item| t(item.label()))
            .collect();
        self.container.update(cx, |state, cx| {
            state.set_items(container_labels, window, cx);
            state.set_selected_index(Some(IndexPath::new(container_row)), window, cx);
        });
        let video_preset = saved
            .video_codec_preset_index
            .map(VideoCodecPreset::from_index)
            .unwrap_or_else(|| VideoCodecPreset::from_index(settings.video_codec_preset_index()));
        self.video_codec.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(video_preset.index())), window, cx);
        });
        let audio_container = saved
            .audio_container_index
            .map(audio_container_from_index)
            .unwrap_or(settings.audio_container());
        self.audio_container.update(cx, |state, cx| {
            state.set_selected_index(
                Some(IndexPath::new(container_index(
                    &Container::AUDIO,
                    audio_container,
                    DEFAULT_AUDIO_CONTAINER,
                ))),
                window,
                cx,
            );
        });
        let audio_preset = saved
            .audio_codec_preset_index
            .map(AudioCodecPreset::from_index)
            .unwrap_or_else(|| AudioCodecPreset::from_index(settings.audio_codec_preset_index()));
        self.audio_codec.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(audio_preset.index())), window, cx);
        });
        self.details_open = saved.details_open.unwrap_or(true);
        self.suppress_changed = false;
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        queue: Entity<QueueModel>,
        downloads: Entity<DownloadManager>,
        updates: Entity<UpdateController>,
        files: Arc<dyn FileLauncher>,
        video_editor: Entity<CodecPriorityEditor>,
        audio_editor: Entity<CodecPriorityEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let url_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://www.youtube.com/watch?v=...")
        });
        let destination_labels: Vec<SharedString> = queue
            .read(cx)
            .destinations()
            .iter()
            .map(SharedString::from)
            .collect();
        let destination = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(destination_labels),
                Some(IndexPath::new(0)),
                window,
                cx,
            )
            .searchable(true)
        });
        let (default_quality, default_audio) = {
            let settings = queue.read(cx).settings();
            (settings.quality(), settings.audio())
        };
        let quality = cx.new(|cx| {
            SelectState::new(
                Quality::ALL.map(|item| t(item.label())).to_vec(),
                Some(IndexPath::new(default_quality.index())),
                window,
                cx,
            )
        });
        let audio = cx.new(|cx| {
            SelectState::new(
                AudioQuality::ALL.map(|item| t(item.label())).to_vec(),
                Some(IndexPath::new(default_audio.index())),
                window,
                cx,
            )
        });
        let settings_container = queue.read(cx).settings().container();
        let container_options = Container::VIDEO;
        let selected_container_index =
            container_index(&Container::VIDEO, settings_container, DEFAULT_CONTAINER);
        let container_labels = container_options
            .iter()
            .map(|container| t(container.label()))
            .collect::<Vec<_>>();
        let container = cx.new(|cx| {
            SelectState::new(
                container_labels,
                Some(IndexPath::new(selected_container_index)),
                window,
                cx,
            )
        });
        let settings_snapshot = *queue.read(cx).settings();
        let video_codec = cx.new(|cx| {
            SelectState::new(
                VideoCodecPreset::ALL
                    .iter()
                    .map(|preset| t(preset.label()))
                    .collect(),
                Some(IndexPath::new(settings_snapshot.video_codec_preset_index())),
                window,
                cx,
            )
        });
        let audio_container = cx.new(|cx| {
            SelectState::new(
                Container::AUDIO.map(|item| t(item.label())).to_vec(),
                Some(IndexPath::new(container_index(
                    &Container::AUDIO,
                    settings_snapshot.audio_container(),
                    DEFAULT_AUDIO_CONTAINER,
                ))),
                window,
                cx,
            )
        });
        let audio_codec = cx.new(|cx| {
            SelectState::new(
                AudioCodecPreset::ALL
                    .iter()
                    .map(|preset| t(preset.label()))
                    .collect(),
                Some(IndexPath::new(settings_snapshot.audio_codec_preset_index())),
                window,
                cx,
            )
        });

        let queue_subscription = cx.observe(&queue, |this, _, cx| {
            // 非同期に削除された項目を追い続けないよう、消えた識別子は追跡から外す。
            if let Some(id) = this.job_id
                && this.queue.read(cx).item(id).is_none()
            {
                this.job_id = None;
            }
            cx.notify();
        });
        let updates = updates.clone();
        let update_subscription = cx.observe(&updates, |_, _, cx| cx.notify());
        let input_subscription =
            cx.subscribe_in(&url_input, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.validation_error = None;
                    this.action_error = None;
                    this.error_expanded = false;
                    this.emit_changed(cx);
                    cx.notify();
                }
            });
        let quality_subscription = cx.subscribe_in(
            &quality,
            window,
            |this, _, event: &SelectEvent<Vec<&'static str>>, window, cx| {
                let SelectEvent::Confirm(Some(label)) = event else {
                    return;
                };
                let quality = Quality::ALL
                    .iter()
                    .copied()
                    .find(|quality| t(quality.label()) == *label)
                    .unwrap_or(DEFAULT_QUALITY);
                this.sync_container(quality, window, cx);
                this.emit_changed(cx);
            },
        );
        let destination_subscription = cx.subscribe_in(
            &destination,
            window,
            |this, _, event: &SelectEvent<SearchableVec<SharedString>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(Some(_))) {
                    this.emit_changed(cx);
                }
            },
        );
        let audio_subscription = cx.subscribe_in(
            &audio,
            window,
            |this, _, event: &SelectEvent<Vec<&'static str>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(Some(_))) {
                    this.emit_changed(cx);
                }
            },
        );
        let container_subscription = cx.subscribe_in(
            &container,
            window,
            |this, _, event: &SelectEvent<Vec<&'static str>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(Some(_))) {
                    this.emit_changed(cx);
                }
            },
        );
        let video_codec_subscription = cx.subscribe_in(
            &video_codec,
            window,
            |this, _, event: &SelectEvent<Vec<&'static str>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(Some(_))) {
                    this.emit_changed(cx);
                }
            },
        );
        let audio_container_subscription = cx.subscribe_in(
            &audio_container,
            window,
            |this, _, event: &SelectEvent<Vec<&'static str>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(Some(_))) {
                    this.emit_changed(cx);
                }
            },
        );
        let audio_codec_subscription = cx.subscribe_in(
            &audio_codec,
            window,
            |this, _, event: &SelectEvent<Vec<&'static str>>, _, cx| {
                if matches!(event, SelectEvent::Confirm(Some(_))) {
                    this.emit_changed(cx);
                }
            },
        );
        let defaults_subscription = cx.subscribe_in(
            &queue,
            window,
            |this, _, event: &QueueEvent, window, cx| match event {
                QueueEvent::QualityDefaultChanged(quality) => {
                    this.sync_quality_default(*quality, window, cx);
                }
                QueueEvent::ContainerDefaultChanged(container) => {
                    this.sync_container_default(*container, window, cx);
                }
                QueueEvent::AudioContainerDefaultChanged(container) => {
                    this.sync_audio_container_default(*container, window, cx);
                }
                QueueEvent::Changed => this.sync_download_defaults(window, cx),
            },
        );

        Self {
            queue,
            downloads,
            updates,
            files,
            url_input,
            destination,
            quality,
            audio,
            container,
            video_codec,
            audio_container,
            audio_codec,
            default_quality,
            default_audio,
            default_container: settings_container,
            default_audio_container: settings_snapshot.audio_container(),
            details_open: true,
            suppress_changed: true,
            error_expanded: false,
            job_id: None,
            validation_error: None,
            action_error: None,
            video_editor,
            audio_editor,
            _subscriptions: vec![
                queue_subscription,
                update_subscription,
                input_subscription,
                quality_subscription,
                destination_subscription,
                audio_subscription,
                container_subscription,
                video_codec_subscription,
                audio_container_subscription,
                audio_codec_subscription,
                defaults_subscription,
            ],
        }
    }

    pub fn focus_url(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.url_input.focus_handle(cx).focus(window, cx);
    }

    pub fn sync_download_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (quality, audio, container, audio_container) = {
            let settings = self.queue.read(cx).settings();
            (
                settings.quality(),
                settings.audio(),
                settings.container(),
                settings.audio_container(),
            )
        };
        if quality != self.default_quality {
            self.sync_quality_default(quality, window, cx);
        }
        if audio != self.default_audio {
            self.sync_audio_default(audio, window, cx);
        }
        if container != self.default_container {
            self.sync_container_default(container, window, cx);
        }
        if audio_container != self.default_audio_container {
            self.sync_audio_container_default(audio_container, window, cx);
        }
    }

    pub fn sync_destinations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let labels: Vec<SharedString> = self
            .queue
            .read(cx)
            .destinations()
            .iter()
            .map(SharedString::from)
            .collect();
        let before = self
            .destination
            .read(cx)
            .selected_value()
            .map(|value| value.to_string());
        let selected = self
            .destination
            .read(cx)
            .selected_value()
            .cloned()
            .and_then(|selected| labels.iter().position(|label| *label == selected))
            .unwrap_or(0);
        let after = labels.get(selected).map(|value| value.to_string());
        self.destination.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(labels), window, cx);
            state.set_selected_index(Some(IndexPath::new(selected)), window, cx);
        });
        if before.is_some() && before != after {
            self.emit_changed(cx);
        }
    }

    fn current_job(&self, cx: &Context<Self>) -> Option<QueueItem> {
        self.job_id
            .and_then(|id| self.queue.read(cx).item(id).cloned())
    }

    fn action(&self, cx: &Context<Self>) -> QuickAction {
        let job = self.current_job(cx);
        let url = self.url_input.read(cx).value();
        let has_completed_url = redownload_id(self.queue.read(cx).items(), &url).is_some();
        quick_action(job.as_ref(), &url, has_completed_url)
    }

    pub fn run_primary_action(&mut self, updating: bool, cx: &mut Context<Self>) {
        match self.action(cx) {
            QuickAction::Pause => self.pause_current(cx),
            QuickAction::Retry | QuickAction::Resume | QuickAction::StartQueued => {
                self.resume_current(updating, cx)
            }
            QuickAction::Start | QuickAction::Redownload => self.start(updating, cx),
        }
    }

    fn pause_current(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.job_id else {
            return;
        };
        let result = self
            .downloads
            .update(cx, |manager, cx| manager.pause_item(id, cx));
        self.action_error = result.err();
        self.error_expanded = false;
        cx.notify();
    }

    /// 主操作とは別に、実行中・一時停止・開始待ちの項目をキャンセルする。
    pub fn cancel_current(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.job_id else {
            return;
        };
        let result = self
            .downloads
            .update(cx, |manager, cx| manager.cancel_item(id, cx));
        match result {
            Ok(()) => {
                // 実行中の項目は停止イベントで一時停止になるため、追跡はその完了に任せる。
                if self.queue.read(cx).item(id).is_none() {
                    self.job_id = None;
                }
                self.action_error = None;
            }
            Err(error) => self.action_error = Some(error),
        }
        self.error_expanded = false;
        cx.notify();
    }

    pub fn resume_current(&mut self, updating: bool, cx: &mut Context<Self>) {
        let Some(id) = self.job_id else {
            return;
        };
        let retryable = self.queue.read(cx).item(id).is_some_and(|item| {
            matches!(
                item.status(),
                ItemStatus::Queued | ItemStatus::Failed | ItemStatus::Paused
            )
        });
        if !retryable {
            return;
        }
        if updating || self.queue.read(cx).active_item().is_some() {
            cx.notify();
            return;
        }
        self.validation_error = None;
        self.action_error = None;
        self.queue.update(cx, |model, cx| {
            model.retry(id);
            cx.emit(QueueEvent::Changed);
            cx.notify();
        });
        if !self
            .downloads
            .update(cx, |manager, cx| manager.start_item(id, cx))
        {
            self.action_error =
                Some(t("開始できませんでした。一括ダウンロードから開始してください。").into());
        }
        self.error_expanded = false;
        cx.notify();
    }

    fn start(&mut self, updating: bool, cx: &mut Context<Self>) {
        let value = self.url_input.read(cx).value();
        let url = match validate_quick_url(&value) {
            Ok(url) => url,
            Err(error) => {
                self.validation_error = Some(error);
                self.action_error = None;
                cx.notify();
                return;
            }
        };
        if updating || self.queue.read(cx).active_item().is_some() {
            cx.notify();
            return;
        }
        let redownload_id = if self.queue.read(cx).has_url(&url) {
            let id = redownload_id(self.queue.read(cx).items(), &url);
            let Some(id) = id else {
                self.validation_error = None;
                self.action_error = Some(t("このURLはすでにキューに追加されています。").into());
                cx.notify();
                return;
            };
            Some(id)
        } else {
            None
        };

        let quality = self
            .quality
            .read(cx)
            .selected_index(cx)
            .map(|index| Quality::from_index(index.row))
            .unwrap_or(DEFAULT_QUALITY);
        let audio = self
            .audio
            .read(cx)
            .selected_index(cx)
            .map(|index| AudioQuality::from_index(index.row))
            .unwrap_or(DEFAULT_AUDIO);
        let settings = *self.queue.read(cx).settings();
        let container = self
            .container
            .read(cx)
            .selected_index(cx)
            .and_then(|index| Container::VIDEO.get(index.row).copied())
            .unwrap_or(DEFAULT_CONTAINER);
        let video_preset_index = self
            .video_codec
            .read(cx)
            .selected_index(cx)
            .map(|index| index.row)
            .unwrap_or(0);
        let video_custom = if video_preset_index == VideoCodecPreset::Custom.index() {
            let mut list = self.video_editor.read(cx).priority.clone();
            for index in 0..7 {
                if !list.contains(&index) {
                    list.push(index);
                }
            }
            let mut array = [0usize; 7];
            array.copy_from_slice(&list[..7]);
            array
        } else {
            *settings.video_codec_custom_priority()
        };
        let video_priority = resolve_video_priority(video_preset_index, &video_custom);
        let video_codec = video_priority[0];
        let audio_container = self
            .audio_container
            .read(cx)
            .selected_index(cx)
            .and_then(|index| Container::AUDIO.get(index.row).copied())
            .unwrap_or(settings.audio_container());
        let audio_preset_index = self
            .audio_codec
            .read(cx)
            .selected_index(cx)
            .map(|index| index.row)
            .unwrap_or(0);
        let audio_custom = if audio_preset_index == AudioCodecPreset::Custom.index() {
            let mut list = self.audio_editor.read(cx).priority.clone();
            for index in 0..7 {
                if !list.contains(&index) {
                    list.push(index);
                }
            }
            let mut array = [0usize; 7];
            array.copy_from_slice(&list[..7]);
            array
        } else {
            *settings.audio_codec_custom_priority()
        };
        let audio_priority = resolve_audio_priority(audio_preset_index, &audio_custom);
        let audio_codec = audio_priority[0];
        let destination = self
            .destination
            .read(cx)
            .selected_index(cx)
            .and_then(|index| self.queue.read(cx).destinations().get(index.row).cloned())
            .unwrap_or_default();

        let redownload = redownload_id.is_some();
        let id = self.queue.update(cx, |model, cx| {
            let id = match redownload_id {
                Some(id) => model.replace_completed_single_url(
                    id,
                    &url,
                    quality,
                    audio,
                    container,
                    video_codec,
                    video_priority,
                    audio_container,
                    audio_codec,
                    audio_priority,
                    &destination,
                )?,
                None => model.add_single_url_with(
                    &url,
                    quality,
                    audio,
                    container,
                    video_codec,
                    video_priority,
                    audio_container,
                    audio_codec,
                    audio_priority,
                    &destination,
                )?,
            };
            cx.emit(QueueEvent::Changed);
            cx.notify();
            Some(id)
        });
        let Some(id) = id else {
            self.action_error = Some(t("URLをキューに追加できませんでした。").into());
            cx.notify();
            return;
        };
        self.job_id = Some(id);
        self.validation_error = None;
        self.action_error = None;
        self.error_expanded = false;

        let started = if redownload {
            self.downloads
                .update(cx, |manager, cx| manager.start_forced_item(id, cx))
        } else {
            self.downloads
                .update(cx, |manager, cx| manager.start_item(id, cx))
        };
        if !started {
            if redownload {
                self.job_id = Some(id);
                self.action_error = Some(
                    t("再ダウンロードを開始できませんでした。キューに残しているため、後から開始できます。")
                        .into(),
                );
            } else {
                self.queue.update(cx, |model, cx| {
                    model.remove(id);
                    cx.emit(QueueEvent::Changed);
                    cx.notify();
                });
                self.job_id = None;
                self.action_error =
                    Some(t("ダウンロードを開始できませんでした。もう一度お試しください。").into());
            }
        }
        cx.notify();
    }

    fn selected_quality(&self, cx: &Context<Self>) -> Quality {
        self.quality
            .read(cx)
            .selected_value()
            .copied()
            .and_then(|label| {
                Quality::ALL
                    .iter()
                    .copied()
                    .find(|quality| t(quality.label()) == label)
            })
            .unwrap_or(self.default_quality)
    }

    fn selected_audio(&self, cx: &Context<Self>) -> AudioQuality {
        self.audio
            .read(cx)
            .selected_value()
            .copied()
            .and_then(|label| {
                AudioQuality::ALL
                    .iter()
                    .copied()
                    .find(|audio| t(audio.label()) == label)
            })
            .unwrap_or(self.default_audio)
    }

    fn selected_container(&self, cx: &Context<Self>) -> Container {
        let quality = self.selected_quality(cx);
        self.container
            .read(cx)
            .selected_value()
            .copied()
            .and_then(|label| {
                Container::ALL
                    .iter()
                    .copied()
                    .find(|container| t(container.label()) == label)
            })
            .unwrap_or_else(|| resolve_container(quality, None, self.default_container))
    }

    fn selected_audio_container(&self, cx: &Context<Self>) -> Container {
        self.audio_container
            .read(cx)
            .selected_index(cx)
            .and_then(|index| Container::AUDIO.get(index.row).copied())
            .unwrap_or(self.default_audio_container)
    }

    fn sync_quality_default(
        &mut self,
        quality: Quality,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let should_apply = self.selected_quality(cx) == self.default_quality;
        self.default_quality = quality;
        if should_apply {
            self.quality.update(cx, |state, cx| {
                state.set_selected_index(Some(IndexPath::new(quality.index())), window, cx);
            });
            self.sync_container(quality, window, cx);
            self.emit_changed(cx);
        }
    }

    fn sync_audio_default(
        &mut self,
        audio: AudioQuality,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let should_apply = self.selected_audio(cx) == self.default_audio;
        self.default_audio = audio;
        if should_apply {
            self.audio.update(cx, |state, cx| {
                state.set_selected_index(Some(IndexPath::new(audio.index())), window, cx);
            });
            self.emit_changed(cx);
        }
    }

    fn sync_container_default(
        &mut self,
        container: Container,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let quality = self.selected_quality(cx);
        let previous_default = resolve_container(quality, None, self.default_container);
        let should_apply = self.selected_container(cx) == previous_default;
        self.default_container = container;
        if should_apply {
            self.set_container_selection(
                quality,
                resolve_container(quality, None, container),
                window,
                cx,
            );
            self.emit_changed(cx);
        }
    }

    fn sync_audio_container_default(
        &mut self,
        container: Container,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.selected_audio_container(cx);
        let should_apply = current == self.default_audio_container;
        self.default_audio_container = container;
        if should_apply {
            self.audio_container.update(cx, |state, cx| {
                state.set_selected_index(
                    Some(IndexPath::new(container_index(
                        &Container::AUDIO,
                        container,
                        DEFAULT_AUDIO_CONTAINER,
                    ))),
                    window,
                    cx,
                );
            });
            self.emit_changed(cx);
        }
    }

    fn sync_container(&mut self, quality: Quality, window: &mut Window, cx: &mut Context<Self>) {
        let settings_container = self.queue.read(cx).settings().container();
        let current = self
            .container
            .read(cx)
            .selected_value()
            .copied()
            .and_then(|label| {
                Container::ALL
                    .iter()
                    .copied()
                    .find(|container| t(container.label()) == label)
            });
        self.set_container_selection(
            quality,
            resolve_container(quality, current, settings_container),
            window,
            cx,
        );
    }

    fn set_container_selection(
        &mut self,
        quality: Quality,
        selected: Container,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let _ = quality;
        let options = Container::VIDEO;
        // 「映像なし」のとき解決される音声用コンテナでは、映像コンテナの選択を上書きしない。
        let Some(selected) = options.iter().position(|container| *container == selected) else {
            return;
        };
        let labels: Vec<&'static str> = options
            .iter()
            .map(|container| t(container.label()))
            .collect();
        self.container.update(cx, |state, cx| {
            state.set_items(labels, window, cx);
            state.set_selected_index(Some(IndexPath::new(selected)), window, cx);
        });
    }

    fn render_page(&self, updating: bool, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let job = self.current_job(cx);
        let busy = job
            .as_ref()
            .is_some_and(|item| item.status() == ItemStatus::Downloading);
        let input_url = self.url_input.read(cx).value();
        let retrying_same_url = job.as_ref().is_some_and(|item| {
            matches!(
                item.status(),
                ItemStatus::Queued | ItemStatus::Failed | ItemStatus::Paused
            ) && item.url().as_ref() == input_url.trim()
        });
        // 保存値の復元が終わるまでは入力を受け付けない（復元で入力が消えるのを防ぐ）。
        let settings_disabled = busy || retrying_same_url || self.suppress_changed;
        let other_running = !busy && self.queue.read(cx).active_item().is_some();
        let action = self.action(cx);
        let validation_error = self.validation_error;
        let action_error = self.action_error.clone();
        let details_open = self.details_open;
        let max_width = cx.theme().font_size * 45.0;

        v_flex()
            .size_full()
            .items_center()
            .overflow_y_scrollbar()
            .id("quick-scroll")
            .child(
                v_flex()
                    .w_full()
                    .max_w(max_width)
                    .p_8()
                    .gap_6()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_lg()
                                    .font_semibold()
                                    .child(t("かんたんダウンロード")),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(t("動画URLを1件貼り付けて、保存先を確認するだけで始められます。")),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .child(div().text_sm().font_medium().child("URL"))
                            .child(
                                Input::new(&self.url_input)
                                    .id("quick-url")
                                    .aria_label(t("動画URL"))
                                    .content_type(InputContentType::Url)
                                    .w_full()
                                    .disabled(settings_disabled),
                            )
                            .when_some(validation_error, |this, error| {
                                this.child(
                                    h_flex()
                                        .items_start()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_1()
                                                .text_sm()
                                                .text_color(cx.theme().danger)
                                                .child(error.message()),
                                        )
                                        .when(error == QuickUrlError::Collection, |row| {
                                            row.child(
                                                Button::new("quick-open-batch")
                                                    .small()
                                                    .outline()
                                                    .label(t("一括ダウンロードを開く"))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        cx.emit(QuickDownloadEvent::OpenBatch);
                                                        this.validation_error = None;
                                                        cx.notify();
                                                    })),
                                            )
                                        }),
                                )
                            }),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .child(div().text_sm().font_medium().child(t("保存先")))
                            .child(
                                Select::new(&self.destination)
                                    .id("quick-destination")
                                    .accessibility_label(t("保存先"))
                                    .w_full()
                                    .icon(IconName::Search)
                                    .search_placeholder(t("保存先を検索"))
                                    .highlight_matches(true)
                                    .disabled(settings_disabled),
                            ),
                    )
                    .child(
                        Button::new("quick-details")
                            .ghost()
                            .selected(details_open)
                            .toggled(details_open)
                            .icon(if details_open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .label(t("詳細設定"))
                            .disabled(settings_disabled)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.details_open = !this.details_open;
                                this.emit_changed(cx);
                                cx.notify();
                            })),
                    )
                    .when(details_open, |this| {
                        this.child(
                            v_flex()
                                .w_full()
                                .gap_3()
                                .child(
                                    h_flex()
                                        .gap_3()
                                        .child(
                                            v_flex()
                                                .w_full()
                                                .min_w_0()
                                                .gap_1()
                                                .child(div().text_xs().font_medium().child(t("画質")))
                                                .child(
                                                    Select::new(&self.quality)
                                                        .id("quick-quality")
                                                        .accessibility_label(t("画質"))
                                                        .w_full()
                                                        .disabled(settings_disabled),
                                                ),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .h(if self.video_codec
                                            .read(cx)
                                            .selected_index(cx)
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
                                                .child(
                                                    Select::new(&self.container)
                                                        .id("quick-container")
                                                        .accessibility_label(t("映像コンテナ"))
                                                        .w_full()
                                                        .disabled(settings_disabled),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(
                                                            Container::VIDEO[
                                                                self.container
                                                                    .read(cx)
                                                                    .selected_index(cx)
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
                                                .child(
                                                    Select::new(&self.video_codec)
                                                        .id("quick-video-codec")
                                                        .accessibility_label(t("映像コーデック"))
                                                        .w_full()
                                                        .disabled(settings_disabled),
                                                )
                                                .child(
                                                    v_flex()
                                                        .text_xs()
                                                        .gap_0()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child({
                                                            let index = self
                                                                .video_codec
                                                                .read(cx)
                                                                .selected_index(cx)
                                                                .map(|index| index.row)
                                                                .unwrap_or(0);
                                                            div().child(
                                                                VideoCodecPreset::from_index(index)
                                                                    .description(),
                                                            )
                                                        })
                                                        .child({
                                                            let index = self
                                                                .video_codec
                                                                .read(cx)
                                                                .selected_index(cx)
                                                                .map(|index| index.row)
                                                                .unwrap_or(0);
                                                            div().child(video_priority_label(
                                                                &VideoCodecPreset::from_index(index)
                                                                    .priority(),
                                                            ))
                                                        })
                                                        .when(
                                                            self.video_codec
                                                                .read(cx)
                                                                .selected_index(cx)
                                                                .map(|index| index.row)
                                                                .unwrap_or(0)
                                                                == VideoCodecPreset::Custom.index(),
                                                            |editor_area| {
                                                                editor_area.child(render_codec_editor(
                                                                    &self.video_editor, cx,
                                                                ))
                                                            },
                                                        ),
                                                ),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .h(if self.audio_codec
                                            .read(cx)
                                            .selected_index(cx)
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
                                                .child(
                                                    Select::new(&self.audio_container)
                                                        .id("quick-audio-container")
                                                        .accessibility_label(t("音声コンテナ"))
                                                        .w_full()
                                                        .disabled(settings_disabled),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(
                                                            Container::AUDIO[
                                                                self.audio_container
                                                                    .read(cx)
                                                                    .selected_index(cx)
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
                                                .child(
                                                    Select::new(&self.audio_codec)
                                                        .id("quick-audio-codec")
                                                        .accessibility_label(t("音声コーデック"))
                                                        .w_full()
                                                        .disabled(settings_disabled),
                                                )
                                                .child(
                                                    v_flex()
                                                        .text_xs()
                                                        .gap_0()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child({
                                                            let index = self
                                                                .audio_codec
                                                                .read(cx)
                                                                .selected_index(cx)
                                                                .map(|index| index.row)
                                                                .unwrap_or(0);
                                                            div().child(
                                                                AudioCodecPreset::from_index(index)
                                                                    .description(),
                                                            )
                                                        })
                                                        .child({
                                                            let index = self
                                                                .audio_codec
                                                                .read(cx)
                                                                .selected_index(cx)
                                                                .map(|index| index.row)
                                                                .unwrap_or(0);
                                                            div().child(audio_priority_label(
                                                                &AudioCodecPreset::from_index(index)
                                                                    .priority(),
                                                            ))
                                                        })
                                                        .when(
                                                            self.audio_codec
                                                                .read(cx)
                                                                .selected_index(cx)
                                                                .map(|index| index.row)
                                                                .unwrap_or(0)
                                                                == AudioCodecPreset::Custom.index(),
                                                            |editor_area| {
                                                                editor_area.child(render_codec_editor(
                                                                    &self.audio_editor, cx,
                                                                ))
                                                            },
                                                        ),
                                                ),
                                        ),
                                ),
                        )
                    })
                    .when_some(action_error, |this, error| {
                        this.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().danger)
                                .child(error),
                        )
                    })
                    .when(other_running || updating, |this| {
                        this.child(
                            div()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(if updating {
                                    t("更新処理中はダウンロードを開始できません。")
                                } else {
                                    t("別のダウンロードが実行中です。完了後に開始してください。")
                                }),
                        )
                    })
                    .child(
                        Button::new("quick-start")
                            .primary()
                            .large()
                            .font_semibold()
                            .w_full()
                            .label(action.label())
                            .tooltip(if updating {
                                t("更新処理中は開始できません")
                            } else if other_running {
                                t("別のダウンロードが実行中です")
                            } else {
                                "⌘Enter"
                            })
                            .disabled(updating || other_running)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run_primary_action(updating, cx);
                            })),
                    )
                    .when(quick_cancel_visible(job.as_ref()), |this| {
                        this.child(
                            Button::new("quick-cancel")
                                .outline()
                                .danger()
                                .w_full()
                                .icon(IconName::X)
                                .label(t("キャンセル"))
                                .tooltip(t("ダウンロードを中止して一時停止（次回開始時に再開）"))
                                .disabled(updating)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_current(cx);
                                })),
                        )
                    })
                    .child(self.render_job(job.as_ref(), cx)),
            )
            .into_any_element()
    }

    fn render_job(&self, job: Option<&QueueItem>, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(job) = job else {
            return v_flex()
                .p_4()
                .gap_1()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_sm()
                        .font_medium()
                        .text_color(cx.theme().muted_foreground)
                        .child(t("ダウンロードすると、ここに進捗が表示されます。")),
                )
                .into_any_element();
        };

        let status = job.status();
        let progress = job.progress().clamp(0.0, 100.0);
        let mut panel = v_flex()
            .w_full()
            .p_4()
            .gap_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_medium()
                            .child(compact_url(job.url())),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_medium()
                            .text_color(status_color(status, cx))
                            .child(status_label(job)),
                    ),
            );

        if status == ItemStatus::Downloading {
            panel = panel
                .child(
                    Progress::new(("quick-progress", job.id()))
                        .value(progress)
                        .loading(job.is_total_unknown())
                        .color(cx.theme().primary),
                )
                .child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{progress:.0}%"))
                        .child(format!("{} / {}", job.downloaded(), job.total()))
                        .when_some(job.eta(), |this, eta| {
                            this.child(SharedString::from(eta.as_ref()))
                        }),
                );
        }

        if status == ItemStatus::Failed {
            let error = job
                .error()
                .cloned()
                .unwrap_or_else(|| t("ダウンロードに失敗しました。").into());
            let short_error = error.lines().next().unwrap_or(&error).to_string();
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(short_error),
            );
            if error.contains('\n') {
                panel = panel.child(
                    Button::new("quick-error-details")
                        .xsmall()
                        .ghost()
                        .label(if self.error_expanded {
                            t("詳細を隠す")
                        } else {
                            t("詳細を表示")
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.error_expanded = !this.error_expanded;
                            cx.notify();
                        })),
                );
            }
            if self.error_expanded {
                panel = panel.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(SharedString::from(error.as_ref())),
                );
            }
            if requires_authentication(&error) {
                panel = panel.child(
                    Button::new("quick-open-settings")
                        .small()
                        .outline()
                        .icon(IconName::Settings2)
                        .label(t("ブラウザのCookieを設定"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.emit(QuickDownloadEvent::OpenSettings);
                            this.error_expanded = false;
                            cx.notify();
                        })),
                );
            }
        }

        if matches!(status, ItemStatus::Completed | ItemStatus::Skipped) {
            if let Some(preview) = VideoPreview::from_item(job, PreviewSize::Card) {
                panel = panel.child(preview);
            }
            let output_path = job.output_path().map(str::to_string);
            let folder = output_path
                .as_deref()
                .and_then(|path| Path::new(path).parent())
                .map(|path| path.to_string_lossy().into_owned())
                .unwrap_or_else(|| job.destination().to_string());
            let files = self.files.clone();
            let mut actions = h_flex().gap_2();
            if let Some(path) = output_path {
                let play_path = path.clone();
                let play_files = files.clone();
                actions = actions.child(
                    Button::new(("quick-play", job.id()))
                        .icon(IconName::Play)
                        .label(t("再生"))
                        .on_click(move |_, window, cx| {
                            let window_handle = window.window_handle();
                            let play_files = play_files.clone();
                            let play_path = play_path.clone();
                            cx.spawn(async move |cx| {
                                let result = cx
                                    .background_spawn(async move {
                                        play_files.open_output_file(&play_path)
                                    })
                                    .await;
                                if let Err(error) = result {
                                    cx.update_window(window_handle, |_, window, cx| {
                                        window.push_notification(
                                            Notification::error(tf!(
                                                "ファイルを再生できませんでした: {}",
                                                error
                                            )),
                                            cx,
                                        );
                                    })
                                    .ok();
                                }
                            })
                            .detach();
                        }),
                );
            }
            actions = actions.child(
                Button::new(("quick-open-folder", job.id()))
                    .icon(IconName::FolderOpen)
                    .label(t("保存先を開く"))
                    .on_click(move |_, window, cx| {
                        let window_handle = window.window_handle();
                        let files = files.clone();
                        let folder = folder.clone();
                        cx.spawn(async move |cx| {
                            let result = cx
                                .background_spawn(async move { files.open_output_folder(&folder) })
                                .await;
                            if let Err(error) = result {
                                cx.update_window(window_handle, |_, window, cx| {
                                    window.push_notification(
                                        Notification::error(tf!(
                                            "保存先を開けませんでした: {}",
                                            error
                                        )),
                                        cx,
                                    );
                                })
                                .ok();
                            }
                        })
                        .detach();
                    }),
            );
            panel = panel.child(actions);
        }

        panel.into_any_element()
    }
}

impl Render for QuickDownloadView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let updating = {
            let updates = self.updates.read(cx);
            updates.is_installing() || updates.is_library_installing()
        };
        self.render_page(updating, cx)
    }
}

fn status_color(status: ItemStatus, cx: &gpui_kit::App) -> gpui_kit::Hsla {
    match status {
        ItemStatus::Completed => cx.theme().success,
        ItemStatus::Failed => cx.theme().danger,
        ItemStatus::Paused => cx.theme().warning,
        ItemStatus::Skipped => cx.theme().muted_foreground,
        _ => cx.theme().primary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::download::{DEFAULT_AUDIO, DEFAULT_CONTAINER, DEFAULT_QUALITY};

    fn job(status: ItemStatus, url: &str) -> QueueItem {
        let mut model = QueueModel::new("/tmp".to_string());
        let id = model
            .add_single_url(
                url,
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add URL");
        let site = model.item(id).expect("job").site();
        match status {
            ItemStatus::Downloading => model.take_item_for_site(site, id).expect("start"),
            ItemStatus::Failed => {
                model.fail_item(id, "failed");
                model.item(id).expect("job").clone()
            }
            ItemStatus::Paused => {
                model.take_item_for_site(site, id).expect("start");
                model.pause_item(id);
                model.item(id).expect("job").clone()
            }
            ItemStatus::Completed => {
                model.complete_item(id, Some("/tmp/video.mkv"));
                model.item(id).expect("job").clone()
            }
            ItemStatus::Skipped => {
                model.skip_already_downloaded(id, "/tmp/video.mkv", None, None);
                model.item(id).expect("job").clone()
            }
            ItemStatus::Queued => model.item(id).expect("job").clone(),
        }
    }

    #[test]
    fn action_labels_follow_the_current_job() {
        assert_eq!(QuickAction::Start.label(), "ダウンロード");
        assert_eq!(QuickAction::Redownload.label(), "再ダウンロード");
        assert_eq!(QuickAction::Pause.label(), "一時停止する");
        assert_eq!(QuickAction::Resume.label(), "再開");
        assert_eq!(QuickAction::StartQueued.label(), "開始");
        assert_eq!(QuickAction::Retry.label(), "再試行");
    }

    #[test]
    fn downloading_jobs_pause_and_paused_jobs_resume() {
        let downloading = job(ItemStatus::Downloading, "https://example.com/a");
        assert_eq!(
            quick_action(Some(&downloading), "https://example.com/a", false),
            QuickAction::Pause
        );
        assert!(quick_cancel_visible(Some(&downloading)));

        let paused = job(ItemStatus::Paused, "https://example.com/a");
        assert_eq!(
            quick_action(Some(&paused), "https://example.com/a", false),
            QuickAction::Resume
        );
        assert!(quick_cancel_visible(Some(&paused)));

        let queued = job(ItemStatus::Queued, "https://example.com/a");
        assert_eq!(
            quick_action(Some(&queued), "https://example.com/a", false),
            QuickAction::StartQueued
        );
        assert!(quick_cancel_visible(Some(&queued)));

        let completed = job(ItemStatus::Completed, "https://example.com/a");
        assert!(!quick_cancel_visible(Some(&completed)));
    }

    #[test]
    fn completed_urls_can_be_found_even_when_they_are_not_the_current_job() {
        let mut model = QueueModel::new("/tmp".to_string());
        let first = model
            .add_single_url(
                "https://example.com/a",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add first URL");
        model.complete_item(first, Some("/tmp/a.mkv"));
        model
            .add_single_url(
                "https://example.com/b",
                DEFAULT_QUALITY,
                DEFAULT_AUDIO,
                DEFAULT_CONTAINER,
                "/tmp",
            )
            .expect("add second URL");

        assert_eq!(
            redownload_id(model.items(), "https://example.com/a"),
            Some(first)
        );
        assert_eq!(redownload_id(model.items(), "https://example.com/b"), None);
    }

    #[test]
    fn download_phases_are_derived_from_progress() {
        assert_eq!(
            status_label(&job(ItemStatus::Downloading, "https://example.com/a")),
            "取得中"
        );
        assert_eq!(
            status_label(&job(ItemStatus::Failed, "https://example.com/a")),
            "失敗"
        );
        assert_eq!(
            status_label(&job(ItemStatus::Completed, "https://example.com/a")),
            "完了"
        );
        assert_eq!(
            status_label(&job(ItemStatus::Skipped, "https://example.com/a")),
            "保存済み"
        );
    }

    #[test]
    fn authentication_errors_offer_the_cookie_settings() {
        assert!(requires_authentication(
            "ERROR: Sign in to confirm you’re not a bot"
        ));
        assert!(requires_authentication("YouTubeの認証が必要です"));
        assert!(!requires_authentication(
            "HTTP Error 429: Too Many Requests"
        ));
    }
}
