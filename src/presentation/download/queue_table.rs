//! サイトごとに分かれたダウンロードキュー。

use crate::application::i18n::t;
use crate::tf;
use std::path::Path;
use std::sync::Arc;

use gpui_kit::AppContext as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, StyledExt as _, WindowExt as _,
    button::{Button, ButtonVariant, ButtonVariants},
    h_flex,
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem},
    notification::Notification,
    progress::Progress,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::application::download::queue::QueueItem;
use crate::application::files::FileLauncher;
use crate::application::settings::{resolve_audio_priority, resolve_video_priority};
use crate::domain::download::{
    AudioCodecPreset, Container, ItemStatus, Quality, Site, VideoCodecPreset, audio_priority_label,
    compact_url, display_url, video_priority_label,
};
use crate::presentation::codec_editor::{
    CodecChangeCallback, CodecPriorityEditor, render_codec_editor_with,
};
use crate::presentation::download::activity_log::{logs_as_text, render_site_logs};
use crate::presentation::download::download_manager::DownloadManager;
use crate::presentation::download::queue_view_model::{QueueEvent, QueueModel};
use crate::presentation::download::video_preview::{PreviewSize, VideoPreview};
use crate::presentation::flowing_light_button::FlowingLightFrame;

const W_STATUS: f32 = 72.;
const W_URL: f32 = 210.;
const W_QUALITY: f32 = 132.;
const W_CONTAINER: f32 = 132.;
const W_VIDEO_CODEC: f32 = 152.;
const W_AUDIO_CONTAINER: f32 = 140.;
const W_AUDIO_CODEC: f32 = 152.;
const W_DESTINATION: f32 = 156.;
const W_PROGRESS: f32 = 88.;
/// 「444.9 KB」と「/ 444.9 KB」を2行で折り返さずに表示できる幅。
const W_SIZE: f32 = 76.;
const W_ACTIONS_1: f32 = 168.;
const W_ACTIONS_2: f32 = 168.;
const TABLE_WIDTH: f32 = W_STATUS
    + W_URL
    + W_QUALITY
    + W_CONTAINER
    + W_VIDEO_CODEC
    + W_AUDIO_CONTAINER
    + W_AUDIO_CODEC
    + W_DESTINATION
    + W_PROGRESS
    + W_SIZE
    + W_ACTIONS_1
    + W_ACTIONS_2;

struct SiteControls {
    running: bool,
    updating: bool,
    files: Arc<dyn FileLauncher>,
}

/// サイトごとのキュー表を組み立てる。
pub fn render_queue(
    model: &Entity<QueueModel>,
    downloads: &Entity<DownloadManager>,
    running: bool,
    updating: bool,
    files: Arc<dyn FileLauncher>,
    cx: &mut App,
) -> AnyElement {
    let (items, destinations) = {
        let model = model.read(cx);
        (model.items().to_vec(), model.destinations().to_vec())
    };

    let mut sections = Vec::new();
    for site in Site::ALL {
        let site_items: Vec<QueueItem> = items
            .iter()
            .filter(|item| item.site() == site)
            .cloned()
            .collect();
        if site_items.is_empty() {
            continue;
        }
        sections.push(site_section(
            model.clone(),
            downloads.clone(),
            SiteControls {
                running,
                updating,
                files: files.clone(),
            },
            site,
            site_items,
            &destinations,
            cx,
        ));
    }

    v_flex()
        .w_full()
        .min_w(px(TABLE_WIDTH))
        .gap_4()
        .children(sections)
        .into_any_element()
}

fn can_start_site(site_running: bool, has_startable: bool, updating: bool) -> bool {
    !updating && (site_running || has_startable)
}

fn site_section(
    model: Entity<QueueModel>,
    downloads: Entity<DownloadManager>,
    controls: SiteControls,
    site: Site,
    items: Vec<QueueItem>,
    destinations: &[String],
    cx: &mut App,
) -> AnyElement {
    let SiteControls {
        running,
        updating,
        files,
    } = controls;
    let active = items
        .iter()
        .filter(|item| item.status() == ItemStatus::Downloading)
        .count();
    let site_running = active > 0;
    let has_startable = items.iter().any(|item| item.status().is_startable());
    let can_start = can_start_site(site_running, has_startable, updating);
    let logs = model.read(cx).logs_for_site(site);
    let log_count = logs.len();
    let log_expanded = downloads.read(cx).log_expanded(site);
    let log_toggle_downloads = downloads.clone();
    let log_clear_model = model.clone();
    let log_menu_model = model.clone();
    let toggle_downloads = downloads.clone();
    let clear_model = model.clone();
    let clear_downloads = downloads.clone();
    let row_downloads = downloads.clone();

    let header = h_flex()
        .h(px(38.))
        .px_3()
        .gap_2()
        .items_center()
        .bg(cx.theme().table_head)
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_color(cx.theme().foreground)
                .child(t(site.label())),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(tf!("{}件", items.len())),
        )
        .when(active > 0, |this| {
            this.child(
                div()
                    .text_xs()
                    .font_medium()
                    .text_color(cx.theme().success)
                    .child(tf!("{}件 取得中", active)),
            )
        })
        .child(div().flex_1())
        .child(
            Button::new(SharedString::from(format!("site-toggle-{}", site.label())))
                .ghost()
                .xsmall()
                .icon(if site_running {
                    Icon::new(IconName::Pause)
                } else {
                    Icon::new(IconName::Play).text_color(if can_start {
                        cx.theme().success
                    } else {
                        cx.theme().muted_foreground
                    })
                })
                .label(if site_running {
                    t("一時停止")
                } else {
                    t("開始")
                })
                .tooltip(if updating {
                    t("更新中は開始・一時停止できません")
                } else if site_running {
                    t("このサイトのダウンロードを一時停止")
                } else {
                    t("このサイトのダウンロードを開始")
                })
                .disabled(!can_start)
                .on_click(move |_, _, cx| {
                    toggle_downloads.update(cx, |manager, cx| {
                        manager.toggle_site(site, cx);
                    });
                }),
        )
        .child(
            Button::new(SharedString::from(format!("site-clear-{}", site.label())))
                .ghost()
                .xsmall()
                .icon(IconName::ListX)
                .label(t("空にする"))
                .tooltip(t("このサイトのキューを空にする"))
                .on_click(move |_, window, cx| {
                    open_clear_site_dialog(
                        clear_model.clone(),
                        clear_downloads.clone(),
                        site,
                        window,
                        cx,
                    );
                }),
        );

    let columns = h_flex()
        .h(px(32.))
        .w_full()
        .pl(px(3.))
        .bg(cx.theme().table_head)
        .border_b_1()
        .border_color(cx.theme().border)
        .children([
            header_cell(t("状態"), W_STATUS, cx),
            flexible_header("URL", W_URL, cx),
            quality_header(model.clone(), site, cx),
            container_header(model.clone(), site, cx),
            video_codec_header(model.clone(), site, cx),
            audio_container_header(model.clone(), site, cx),
            audio_codec_header(model.clone(), site, cx),
            destination_header(model.clone(), site, destinations, cx),
            header_cell(t("進捗"), W_PROGRESS, cx),
            header_cell(t("サイズ"), W_SIZE, cx),
            header_cell(t("操作1"), W_ACTIONS_1, cx),
            header_cell(t("操作2"), W_ACTIONS_2, cx),
        ]);

    let rows: Vec<AnyElement> = items
        .into_iter()
        .map(|item| {
            let video_editor = cx.new(|_| {
                let mut editor = CodecPriorityEditor::new(true);
                editor.priority = item
                    .video_codec_priority()
                    .iter()
                    .map(|codec| codec.index())
                    .collect();
                editor
            });
            let audio_editor = cx.new(|_| {
                let mut editor = CodecPriorityEditor::new(false);
                editor.priority = item
                    .audio_codec_priority()
                    .iter()
                    .map(|codec| codec.index())
                    .collect();
                editor
            });
            queue_row(
                model.clone(),
                item,
                destinations,
                running,
                updating,
                files.clone(),
                row_downloads.clone(),
                RowCodecEditors {
                    video: video_editor,
                    audio: audio_editor,
                },
                cx,
            )
        })
        .collect();

    let log_panel = v_flex()
        .id(SharedString::from(format!(
            "site-log-panel-{}",
            site.label()
        )))
        .w_full()
        .child(
            h_flex()
                .id(SharedString::from(format!(
                    "site-log-toggle-{}",
                    site.label()
                )))
                .w_full()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .cursor_pointer()
                .hover(|this| this.bg(cx.theme().list_hover))
                .on_click(move |_, _, cx| {
                    log_toggle_downloads.update(cx, |manager, cx| {
                        manager.toggle_log(site, cx);
                    });
                })
                .child(
                    Icon::new(IconName::ScrollText)
                        .xsmall()
                        .text_color(cx.theme().muted_foreground),
                )
                .child(div().text_xs().font_medium().child(t("ログ")))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(tf!("{}件", log_count)),
                )
                .child(div().flex_1())
                .child(
                    Button::new(SharedString::from(format!(
                        "site-log-clear-{}",
                        site.label()
                    )))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Eraser)
                    .tooltip(t("このサイトのログをクリア"))
                    .accessibility_label(t("このサイトのログをクリア"))
                    .disabled(log_count == 0)
                    .on_click(move |_, _, cx| {
                        log_clear_model.update(cx, |model, cx| {
                            model.clear_logs_for_site(site);
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    }),
                )
                .child(
                    Icon::new(if log_expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .xsmall()
                    .text_color(cx.theme().muted_foreground),
                ),
        )
        .when(log_expanded, |this| {
            this.child(
                div()
                    .id(SharedString::from(format!(
                        "site-log-scroll-{}",
                        site.label()
                    )))
                    .max_h(px(180.))
                    .overflow_y_scroll()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(render_site_logs(&logs, cx)),
            )
        })
        .context_menu(move |mut menu, _, _| {
            let copy_model = log_menu_model.clone();
            let clear_model = log_menu_model.clone();
            menu = menu.item(
                PopupMenuItem::new(t("ログをコピー"))
                    .icon(IconName::Copy)
                    .disabled(log_count == 0)
                    .on_click(move |_, window, cx| {
                        let logs = copy_model.read(cx).logs_for_site(site);
                        let text = logs_as_text(&logs);
                        if text.is_empty() {
                            return;
                        }
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        window.push_notification(
                            Notification::success(t("ログをクリップボードにコピーしました")),
                            cx,
                        );
                    }),
            );
            menu.item(
                PopupMenuItem::new(t("ログをクリア"))
                    .icon(IconName::Eraser)
                    .disabled(log_count == 0)
                    .on_click(move |_, _, cx| {
                        clear_model.update(cx, |model, cx| {
                            model.clear_logs_for_site(site);
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    }),
            )
        });

    v_flex()
        .w_full()
        .border_1()
        .border_color(cx.theme().border)
        .rounded_md()
        .overflow_hidden()
        .child(header)
        .child(columns)
        .children(rows)
        .child(log_panel)
        .into_any_element()
}

fn open_clear_site_dialog(
    model: Entity<QueueModel>,
    downloads: Entity<DownloadManager>,
    site: Site,
    window: &mut Window,
    cx: &mut App,
) {
    let label = t(site.label());
    window.open_alert_dialog(cx, move |alert, _, dialog_cx| {
        let clear_model = model.clone();
        let clear_downloads = downloads.clone();
        alert
            .icon(
                Icon::new(IconName::ListX)
                    .small()
                    .text_color(dialog_cx.theme().danger),
            )
            .title(tf!("{}のキューを空にしますか？", label))
            .description(tf!("{}の待機中・失敗・完了を含むすべての項目がキューから削除されます。ダウンロード済みのファイルは削除されません。", label))
            .show_cancel(true)
            .centered()
            .ok_text(t("空にする"))
            .cancel_text(t("キャンセル"))
            .ok_variant(ButtonVariant::Danger)
            .on_ok(move |_, _, cx| {
                clear_downloads.update(cx, |manager, _| manager.stop_site(site));
                clear_model.update(cx, |model, cx| {
                    model.clear_site(site);
                    cx.emit(QueueEvent::Changed);
                    cx.notify();
                });
                true
            })
    });
}

#[allow(clippy::too_many_arguments)]
fn queue_row(
    model: Entity<QueueModel>,
    item: QueueItem,
    destinations: &[String],
    running: bool,
    updating: bool,
    files: Arc<dyn FileLauncher>,
    downloads: Entity<DownloadManager>,
    editors: RowCodecEditors,
    cx: &mut App,
) -> AnyElement {
    let border = status_border_color(item.status(), cx);
    let access = settings_access(item.status());
    let row_model = model.clone();
    let video_preset = VideoCodecPreset::from_video_priority(item.video_codec_priority());
    let audio_preset = AudioCodecPreset::from_audio_priority(item.audio_codec_priority());
    let video_custom =
        video_preset == VideoCodecPreset::Custom && access == SettingsAccess::Editable;
    let audio_custom =
        audio_preset == AudioCodecPreset::Custom && access == SettingsAccess::Editable;
    let row_height = if video_custom || audio_custom {
        px(216.)
    } else {
        px(66.)
    };
    let (quality_actual_label, quality_severity) = quality_actual(&item);
    let (container_actual_label, container_severity) = container_actual(&item, false);
    let (audio_container_actual_label, audio_container_severity) = container_actual(&item, true);
    let actions = ItemActions::new(
        running,
        updating,
        item.status(),
        item.output_path().is_some(),
        item.title().is_some(),
    );
    let is_running = item.status() == ItemStatus::Downloading;

    let row = h_flex()
        .w_full()
        .h(row_height)
        .items_center()
        .border_l(px(3.))
        .border_color(border)
        .hover(|this| this.bg(cx.theme().list_hover))
        .child(cell(status_cell(&item, cx), W_STATUS))
        .child(flexible_cell(url_cell(&item, cx), W_URL))
        .child(cell(
            target_actual_cell(
                quality_menu(row_model.clone(), &item, access, cx),
                quality_actual_label,
                quality_severity,
                cx,
            ),
            W_QUALITY,
        ))
        .child(cell(
            target_actual_cell(
                container_menu(row_model.clone(), &item, access, cx),
                container_actual_label,
                container_severity,
                cx,
            ),
            W_CONTAINER,
        ))
        .child(cell(
            video_codec_menu(row_model.clone(), &item, access, editors.video.clone(), cx),
            W_VIDEO_CODEC,
        ))
        .child(cell(
            target_actual_cell(
                audio_container_menu(row_model.clone(), &item, access, cx),
                audio_container_actual_label,
                audio_container_severity,
                cx,
            ),
            W_AUDIO_CONTAINER,
        ))
        .child(cell(
            audio_codec_menu(row_model.clone(), &item, access, editors.audio.clone(), cx),
            W_AUDIO_CODEC,
        ))
        .child(cell(
            destination_menu(row_model.clone(), &item, destinations, access, cx),
            W_DESTINATION,
        ))
        .child(cell(progress_cell(&item, cx), W_PROGRESS))
        .child(cell(size_cell(&item, cx), W_SIZE))
        .child(action_cell(
            primary_actions_cell(&item, downloads, actions),
            W_ACTIONS_1,
        ))
        .child(action_cell(
            secondary_actions_cell(row_model, &item, running, files, actions),
            W_ACTIONS_2,
        ))
        .into_any_element();

    if is_running {
        FlowingLightFrame::new(format!("queue-row-{}", item.id()), true, row)
            .without_shadow()
            .into_any_element()
    } else {
        row
    }
}

fn cell(content: impl IntoElement, width: f32) -> AnyElement {
    div()
        .w(px(width))
        .flex_shrink_0()
        .px_1()
        .min_w_0()
        .child(content)
        .into_any_element()
}

fn action_cell(content: impl IntoElement, width: f32) -> AnyElement {
    div()
        .w(px(width))
        .flex_shrink_0()
        .px_0p5()
        .min_w_0()
        .child(content)
        .into_any_element()
}

/// 余った横幅を吸収するセル。狭いときは最小幅を維持する。
fn flexible_cell(content: impl IntoElement, min_width: f32) -> AnyElement {
    div()
        .flex_1()
        .min_w(px(min_width))
        .px_1()
        .min_w_0()
        .child(content)
        .into_any_element()
}

fn flexible_header(label: &'static str, min_width: f32, cx: &App) -> AnyElement {
    div()
        .flex_1()
        .min_w(px(min_width))
        .px_1()
        .text_xs()
        .font_medium()
        .text_color(cx.theme().foreground)
        .child(label)
        .into_any_element()
}

fn header_cell(label: &'static str, width: f32, cx: &App) -> AnyElement {
    div()
        .w(px(width))
        .flex_shrink_0()
        .px_1()
        .text_xs()
        .font_medium()
        .text_color(cx.theme().foreground)
        .child(label)
        .into_any_element()
}

fn bulk_header(
    label: &'static str,
    width: f32,
    id: &'static str,
    enabled: bool,
    menu: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    cx: &App,
) -> AnyElement {
    h_flex()
        .w(px(width))
        .flex_shrink_0()
        .px_1()
        .justify_between()
        .items_center()
        .gap_1()
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_xs()
                .font_medium()
                .text_color(cx.theme().foreground)
                .child(label),
        )
        .child(
            div().flex_shrink_0().child(
                Button::new(id)
                    .ghost()
                    .xsmall()
                    .label(t("一括"))
                    .icon(IconName::ChevronDown)
                    .tooltip(t("このサイトの待機中の行を一括で変更"))
                    .accessibility_label(t("このサイトの待機中の行を一括で変更"))
                    .disabled(!enabled)
                    .dropdown_menu(menu),
            ),
        )
        .into_any_element()
}

fn quality_header(model: Entity<QueueModel>, site: Site, cx: &App) -> AnyElement {
    let current = model
        .read(cx)
        .items()
        .iter()
        .find(|item| item.site() == site && item.status() == ItemStatus::Queued)
        .map(|item| item.quality());
    let enabled = current.is_some();
    let menu_model = model.clone();
    bulk_header(
        t("画質"),
        W_QUALITY,
        "quality-bulk",
        enabled,
        move |mut menu, _, _| {
            for quality in Quality::ALL {
                let model = menu_model.clone();
                menu = menu.item(
                    PopupMenuItem::new(t(quality.label()))
                        .checked(current == Some(quality))
                        .on_click(move |_, _, cx| {
                            model.update(cx, |model, cx| {
                                model.set_all_quality_for_site(site, quality);
                                cx.emit(QueueEvent::Changed);
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        },
        cx,
    )
}

fn video_codec_header(model: Entity<QueueModel>, site: Site, cx: &App) -> AnyElement {
    let current = model
        .read(cx)
        .items()
        .iter()
        .find(|item| item.site() == site && item.status() == ItemStatus::Queued)
        .map(|item| VideoCodecPreset::from_video_priority(item.video_codec_priority()));
    let enabled = current.is_some();
    let menu_model = model.clone();
    let settings_model = model.clone();
    bulk_header(
        t("映像コーデック"),
        W_VIDEO_CODEC,
        "video-codec-bulk",
        enabled,
        move |mut menu, _, cx| {
            for preset in VideoCodecPreset::ALL {
                let model = menu_model.clone();
                menu = menu.item(preset_menu_item(
                    SharedString::from(t(site.label())),
                    t(preset.label()),
                    t(preset.description()),
                    video_priority_label(&preset.priority()),
                    current == Some(preset),
                    move |cx| {
                        let priority = preset.priority();
                        let custom: Vec<usize> =
                            priority.iter().map(|codec| codec.index()).collect();
                        model.update(cx, |model, cx| {
                            model.set_all_video_preset_for_site(
                                site,
                                preset.index(),
                                priority,
                                &custom,
                            );
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    },
                ));
            }
            let custom: Vec<usize> = settings_model
                .read(cx)
                .settings()
                .video_codec_custom_priority()
                .to_vec();
            let apply_model = menu_model.clone();
            menu = menu.item(PopupMenuItem::new(t("設定のカスタム値を適用")).on_click(
                move |_, _, cx| {
                    let priority =
                        resolve_video_priority(VideoCodecPreset::Custom.index(), &custom);
                    apply_model.update(cx, |model, cx| {
                        model.set_all_video_preset_for_site(
                            site,
                            VideoCodecPreset::Custom.index(),
                            priority,
                            &custom,
                        );
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                    });
                },
            ));
            menu
        },
        cx,
    )
}

fn audio_container_header(model: Entity<QueueModel>, site: Site, cx: &App) -> AnyElement {
    let current = model
        .read(cx)
        .items()
        .iter()
        .find(|item| item.site() == site && item.status() == ItemStatus::Queued)
        .map(|item| item.audio_container());
    let enabled = current.is_some();
    let menu_model = model.clone();
    bulk_header(
        t("音声コンテナ"),
        W_AUDIO_CONTAINER,
        "audio-container-bulk",
        enabled,
        move |mut menu, _, _| {
            for container in Container::AUDIO {
                let model = menu_model.clone();
                menu = menu.item(described_menu_item(
                    SharedString::from(t(site.label())),
                    t(container.label()),
                    t(container.description()),
                    current == Some(container),
                    move |cx| {
                        model.update(cx, |model, cx| {
                            model.set_all_audio_container_for_site(site, container);
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    },
                ));
            }
            menu
        },
        cx,
    )
}

fn audio_codec_header(model: Entity<QueueModel>, site: Site, cx: &App) -> AnyElement {
    let current = model
        .read(cx)
        .items()
        .iter()
        .find(|item| item.site() == site && item.status() == ItemStatus::Queued)
        .map(|item| AudioCodecPreset::from_audio_priority(item.audio_codec_priority()));
    let enabled = current.is_some();
    let menu_model = model.clone();
    let settings_model = model.clone();
    bulk_header(
        t("音声コーデック"),
        W_AUDIO_CODEC,
        "audio-codec-bulk",
        enabled,
        move |mut menu, _, cx| {
            for preset in AudioCodecPreset::ALL {
                let model = menu_model.clone();
                menu = menu.item(preset_menu_item(
                    SharedString::from(t(site.label())),
                    t(preset.label()),
                    t(preset.description()),
                    audio_priority_label(&preset.priority()),
                    current == Some(preset),
                    move |cx| {
                        let priority = preset.priority();
                        let custom: Vec<usize> =
                            priority.iter().map(|codec| codec.index()).collect();
                        model.update(cx, |model, cx| {
                            model.set_all_audio_preset_for_site(
                                site,
                                preset.index(),
                                priority,
                                &custom,
                            );
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    },
                ));
            }
            let custom: Vec<usize> = settings_model
                .read(cx)
                .settings()
                .audio_codec_custom_priority()
                .to_vec();
            let apply_model = menu_model.clone();
            menu = menu.item(PopupMenuItem::new(t("設定のカスタム値を適用")).on_click(
                move |_, _, cx| {
                    let priority =
                        resolve_audio_priority(AudioCodecPreset::Custom.index(), &custom);
                    apply_model.update(cx, |model, cx| {
                        model.set_all_audio_preset_for_site(
                            site,
                            AudioCodecPreset::Custom.index(),
                            priority,
                            &custom,
                        );
                        cx.emit(QueueEvent::Changed);
                        cx.notify();
                    });
                },
            ));
            menu
        },
        cx,
    )
}

fn container_header(model: Entity<QueueModel>, site: Site, cx: &App) -> AnyElement {
    let current = model
        .read(cx)
        .items()
        .iter()
        .find(|item| item.site() == site && item.status() == ItemStatus::Queued)
        .map(|item| item.container());
    let enabled = current.is_some();
    let menu_model = model.clone();
    bulk_header(
        t("映像コンテナ"),
        W_CONTAINER,
        "container-bulk",
        enabled,
        move |mut menu, _, _| {
            for container in Container::VIDEO {
                let model = menu_model.clone();
                menu = menu.item(described_menu_item(
                    SharedString::from(t(site.label())),
                    t(container.label()),
                    t(container.description()),
                    current == Some(container),
                    move |cx| {
                        model.update(cx, |model, cx| {
                            model.set_all_container_for_site(site, container);
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    },
                ));
            }
            menu
        },
        cx,
    )
}

fn destination_header(
    model: Entity<QueueModel>,
    site: Site,
    destinations: &[String],
    cx: &App,
) -> AnyElement {
    let current = model
        .read(cx)
        .items()
        .iter()
        .find(|item| item.site() == site && item.status() == ItemStatus::Queued)
        .map(|item| item.destination().to_string());
    let enabled = current.is_some();
    let menu_model = model.clone();
    let destinations = destinations.to_vec();
    bulk_header(
        t("DLフォルダ"),
        W_DESTINATION,
        "destination-bulk",
        enabled,
        move |mut menu, _, _| {
            for destination in &destinations {
                let model = menu_model.clone();
                let value = destination.clone();
                let checked = current.as_deref() == Some(destination.as_str());
                menu = menu.item(
                    PopupMenuItem::new(destination.clone())
                        .checked(checked)
                        .on_click(move |_, _, cx| {
                            model.update(cx, |model, cx| {
                                model.set_all_destination_for_site(site, &value);
                                cx.emit(QueueEvent::Changed);
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        },
        cx,
    )
}

/// 1行のコーデック優先順位エディタ。
struct RowCodecEditors {
    video: Entity<CodecPriorityEditor>,
    audio: Entity<CodecPriorityEditor>,
}

/// 行の設定を変更できるかどうか。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsAccess {
    /// 待機中で、設定を変更できる。
    Editable,
    /// ダウンロード中で、設定を変更できない。
    Disabled,
    /// 開始済みで、設定は表示のみ。
    ReadOnly,
}

fn settings_access(status: ItemStatus) -> SettingsAccess {
    match status {
        ItemStatus::Queued => SettingsAccess::Editable,
        ItemStatus::Downloading => SettingsAccess::Disabled,
        ItemStatus::Paused | ItemStatus::Completed | ItemStatus::Failed | ItemStatus::Skipped => {
            SettingsAccess::ReadOnly
        }
    }
}

fn status_border_color(status: ItemStatus, cx: &App) -> Hsla {
    match status {
        ItemStatus::Queued => cx.theme().muted_foreground.opacity(0.35),
        ItemStatus::Downloading => cx.theme().primary,
        ItemStatus::Paused => cx.theme().warning,
        ItemStatus::Completed => cx.theme().success,
        ItemStatus::Failed => cx.theme().danger,
        ItemStatus::Skipped => cx.theme().muted_foreground.opacity(0.35),
    }
}

fn status_cell(item: &QueueItem, cx: &App) -> AnyElement {
    let (icon, color) = match item.status() {
        ItemStatus::Queued => (IconName::Clock, cx.theme().muted_foreground),
        ItemStatus::Downloading => (IconName::Download, cx.theme().primary),
        ItemStatus::Paused => (IconName::Pause, cx.theme().warning),
        ItemStatus::Completed => (IconName::CircleCheck, cx.theme().success),
        ItemStatus::Failed => (IconName::CircleX, cx.theme().danger),
        ItemStatus::Skipped => (IconName::SkipForward, cx.theme().muted_foreground),
    };

    h_flex()
        .items_center()
        .gap_1()
        .child(Icon::new(icon).xsmall().text_color(color))
        .child(
            div()
                .text_xs()
                .font_medium()
                .text_color(color)
                .child(t(item.status().label())),
        )
        .when(
            item.status() == ItemStatus::Failed && item.attempts() > 0,
            |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(tf!("{}回", item.attempts())),
                )
            },
        )
        .into_any_element()
}

fn url_cell(item: &QueueItem, cx: &App) -> AnyElement {
    if let Some(preview) = VideoPreview::from_item(item, PreviewSize::Row) {
        return preview.into_any_element();
    }

    v_flex()
        .justify_center()
        .gap_0p5()
        .min_w_0()
        .w_full()
        .child(
            div()
                .text_xs()
                .font_medium()
                .font_family(cx.theme().mono_font_family.clone())
                .truncate()
                .child(display_url(item.url())),
        )
        .when_some(item.error(), |this, error| {
            this.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .truncate()
                    .child(SharedString::from(error.as_ref())),
            )
        })
        .into_any_element()
}

fn quality_menu(
    model: Entity<QueueModel>,
    item: &QueueItem,
    access: SettingsAccess,
    cx: &App,
) -> AnyElement {
    let item_id = item.id();
    let current = item.quality();
    if access == SettingsAccess::ReadOnly {
        return read_only_value(current.short(), cx);
    }

    let disabled = access == SettingsAccess::Disabled;
    let tooltip = if disabled {
        t("ダウンロード中は変更できません")
    } else {
        t("画質を変更")
    };
    let accessibility = if disabled {
        tf!("画質: {}", t(current.label()))
    } else {
        tf!("画質: {}（変更）", t(current.label()))
    };

    Button::new(("quality", item_id))
        .outline()
        .small()
        .w_full()
        .icon(IconName::ChevronDown)
        .label(current.short())
        .tooltip(tooltip)
        .accessibility_label(accessibility)
        .disabled(disabled)
        .dropdown_menu(move |mut menu, _, _| {
            for quality in Quality::ALL {
                let menu_model = model.clone();
                menu = menu.item(
                    PopupMenuItem::new(t(quality.label()))
                        .checked(quality == current)
                        .on_click(move |_, _, cx| {
                            menu_model.update(cx, |model, cx| {
                                model.set_item_quality(item_id, quality);
                                cx.emit(QueueEvent::Changed);
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        })
        .into_any_element()
}

/// プリセット項目を、ホバー時に説明を表示するメニュー項目として組み立てる。
fn preset_menu_item<F>(
    id_key: SharedString,
    label: &'static str,
    description: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    checked: bool,
    on_click: F,
) -> PopupMenuItem
where
    F: Fn(&mut App) + 'static,
{
    let description = description.into();
    let detail = detail.into();
    let id = SharedString::from(format!("codec-preset-{id_key}-{label}"));
    PopupMenuItem::element(move |_, _| {
        let description = description.clone();
        let detail = detail.clone();
        div()
            .id(id.clone())
            .w_full()
            .tooltip(move |window, cx| {
                let description = description.clone();
                let detail = detail.clone();
                gpui_kit::component::tooltip::Tooltip::element(move |_, cx| {
                    v_flex()
                        .gap_0()
                        .child(div().text_xs().child(description.clone()))
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(detail.clone()),
                        )
                })
                .build(window, cx)
            })
            .child(label)
    })
    .checked(checked)
    .on_click(move |_, _, cx| on_click(cx))
}

/// 説明をホバーで表示するメニュー項目。
fn described_menu_item<F>(
    id_key: SharedString,
    label: impl Into<SharedString>,
    description: impl Into<SharedString>,
    checked: bool,
    on_click: F,
) -> PopupMenuItem
where
    F: Fn(&mut App) + 'static,
{
    let label = label.into();
    let description = description.into();
    let id = SharedString::from(format!("described-item-{id_key}-{label}"));
    PopupMenuItem::element(move |_, _| {
        let description = description.clone();
        div()
            .id(id.clone())
            .w_full()
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(description.clone()).build(window, cx)
            })
            .child(label.clone())
    })
    .checked(checked)
    .on_click(move |_, _, cx| on_click(cx))
}

fn video_codec_menu(
    model: Entity<QueueModel>,
    item: &QueueItem,
    access: SettingsAccess,
    editor: Entity<CodecPriorityEditor>,
    cx: &App,
) -> AnyElement {
    let item_id = item.id();
    let preset = VideoCodecPreset::from_video_priority(item.video_codec_priority());
    if access == SettingsAccess::ReadOnly {
        return read_only_value(t(preset.label()), cx);
    }

    let disabled = access == SettingsAccess::Disabled;
    let tooltip = if disabled {
        t("ダウンロード中は変更できません")
    } else {
        t("映像コーデックのプリセットを変更")
    };
    let accessibility = if disabled {
        tf!("映像コーデック: {}", t(preset.label()))
    } else {
        tf!("映像コーデック: {}（変更）", t(preset.label()))
    };
    let menu_model = model.clone();
    let editor_model = editor.clone();

    v_flex()
        .w_full()
        .gap_0()
        .child(
            Button::new(("video-codec-preset", item_id))
                .outline()
                .small()
                .w_full()
                .icon(IconName::ChevronDown)
                .label(t(preset.label()))
                .tooltip(tooltip)
                .accessibility_label(accessibility)
                .disabled(disabled)
                .dropdown_menu(move |mut menu, _, _| {
                    for choice in VideoCodecPreset::ALL {
                        let model = menu_model.clone();
                        let editor = editor_model.clone();
                        menu = menu.item(preset_menu_item(
                            SharedString::from(item_id.to_string()),
                            t(choice.label()),
                            t(choice.description()),
                            video_priority_label(&choice.priority()),
                            choice == preset,
                            move |cx| {
                                let priority = choice.priority();
                                let custom: Vec<usize> = if choice == VideoCodecPreset::Custom {
                                    editor.read(cx).priority.clone()
                                } else {
                                    priority.iter().map(|codec| codec.index()).collect()
                                };
                                let priority = resolve_video_priority(choice.index(), &custom);
                                editor.update(cx, |state, cx| {
                                    state.priority = custom.clone();
                                    cx.notify();
                                });
                                model.update(cx, |model, cx| {
                                    model.set_item_video_preset(
                                        item_id,
                                        choice.index(),
                                        priority,
                                        &custom,
                                    );
                                    cx.emit(QueueEvent::Changed);
                                    cx.notify();
                                });
                            },
                        ));
                    }
                    menu
                }),
        )
        .when(preset == VideoCodecPreset::Custom && !disabled, |this| {
            let callback_model = model.clone();
            let callback: CodecChangeCallback = Arc::new(move |list, cx| {
                let priority = resolve_video_priority(VideoCodecPreset::Custom.index(), list);
                callback_model.update(cx, |model, cx| {
                    model.set_item_video_preset(
                        item_id,
                        VideoCodecPreset::Custom.index(),
                        priority,
                        list,
                    );
                    cx.emit(QueueEvent::Changed);
                    cx.notify();
                });
            });
            this.child(render_codec_editor_with(&editor, cx, Some(&callback)))
        })
        .into_any_element()
}

fn audio_container_menu(
    model: Entity<QueueModel>,
    item: &QueueItem,
    access: SettingsAccess,
    cx: &App,
) -> AnyElement {
    let item_id = item.id();
    let current = item.audio_container();
    if access == SettingsAccess::ReadOnly {
        return read_only_value(t(current.label()), cx);
    }

    let disabled = access == SettingsAccess::Disabled;
    let tooltip = if disabled {
        t("ダウンロード中は変更できません")
    } else {
        t("音声コンテナを変更")
    };
    let accessibility = if disabled {
        tf!("音声コンテナ: {}", t(current.label()))
    } else {
        tf!("音声コンテナ: {}（変更）", t(current.label()))
    };

    Button::new(("audio-container", item_id))
        .outline()
        .small()
        .w_full()
        .icon(IconName::ChevronDown)
        .label(t(current.label()))
        .tooltip(tooltip)
        .accessibility_label(accessibility)
        .disabled(disabled)
        .dropdown_menu(move |mut menu, _, _| {
            for container in Container::AUDIO {
                let menu_model = model.clone();
                menu = menu.item(described_menu_item(
                    SharedString::from(item_id.to_string()),
                    t(container.label()),
                    t(container.description()),
                    container == current,
                    move |cx| {
                        menu_model.update(cx, |model, cx| {
                            model.set_item_audio_container(item_id, container);
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    },
                ));
            }
            menu
        })
        .into_any_element()
}

fn audio_codec_menu(
    model: Entity<QueueModel>,
    item: &QueueItem,
    access: SettingsAccess,
    editor: Entity<CodecPriorityEditor>,
    cx: &App,
) -> AnyElement {
    let item_id = item.id();
    let preset = AudioCodecPreset::from_audio_priority(item.audio_codec_priority());
    if access == SettingsAccess::ReadOnly {
        return read_only_value(t(preset.label()), cx);
    }

    let disabled = access == SettingsAccess::Disabled;
    let tooltip = if disabled {
        t("ダウンロード中は変更できません")
    } else {
        t("音声コーデックのプリセットを変更")
    };
    let accessibility = if disabled {
        tf!("音声コーデック: {}", t(preset.label()))
    } else {
        tf!("音声コーデック: {}（変更）", t(preset.label()))
    };
    let menu_model = model.clone();
    let editor_model = editor.clone();

    v_flex()
        .w_full()
        .gap_0()
        .child(
            Button::new(("audio-codec-preset", item_id))
                .outline()
                .small()
                .w_full()
                .icon(IconName::ChevronDown)
                .label(t(preset.label()))
                .tooltip(tooltip)
                .accessibility_label(accessibility)
                .disabled(disabled)
                .dropdown_menu(move |mut menu, _, _| {
                    for choice in AudioCodecPreset::ALL {
                        let model = menu_model.clone();
                        let editor = editor_model.clone();
                        menu = menu.item(preset_menu_item(
                            SharedString::from(item_id.to_string()),
                            t(choice.label()),
                            t(choice.description()),
                            audio_priority_label(&choice.priority()),
                            choice == preset,
                            move |cx| {
                                let priority = choice.priority();
                                let custom: Vec<usize> = if choice == AudioCodecPreset::Custom {
                                    editor.read(cx).priority.clone()
                                } else {
                                    priority.iter().map(|codec| codec.index()).collect()
                                };
                                let priority = resolve_audio_priority(choice.index(), &custom);
                                editor.update(cx, |state, cx| {
                                    state.priority = custom.clone();
                                    cx.notify();
                                });
                                model.update(cx, |model, cx| {
                                    model.set_item_audio_preset(
                                        item_id,
                                        choice.index(),
                                        priority,
                                        &custom,
                                    );
                                    cx.emit(QueueEvent::Changed);
                                    cx.notify();
                                });
                            },
                        ));
                    }
                    menu
                }),
        )
        .when(preset == AudioCodecPreset::Custom && !disabled, |this| {
            let callback_model = model.clone();
            let callback: CodecChangeCallback = Arc::new(move |list, cx| {
                let priority = resolve_audio_priority(AudioCodecPreset::Custom.index(), list);
                callback_model.update(cx, |model, cx| {
                    model.set_item_audio_preset(
                        item_id,
                        AudioCodecPreset::Custom.index(),
                        priority,
                        list,
                    );
                    cx.emit(QueueEvent::Changed);
                    cx.notify();
                });
            });
            this.child(render_codec_editor_with(&editor, cx, Some(&callback)))
        })
        .into_any_element()
}

fn container_menu(
    model: Entity<QueueModel>,
    item: &QueueItem,
    access: SettingsAccess,
    cx: &App,
) -> AnyElement {
    let item_id = item.id();
    let current = item.container();
    let _quality = item.quality();
    if access == SettingsAccess::ReadOnly {
        return read_only_value(t(current.label()), cx);
    }

    let disabled = access == SettingsAccess::Disabled;
    let tooltip = if disabled {
        t("ダウンロード中は変更できません")
    } else {
        t("映像コンテナを変更")
    };
    let accessibility = if disabled {
        tf!("映像コンテナ: {}", t(current.label()))
    } else {
        tf!("映像コンテナ: {}（変更）", t(current.label()))
    };

    Button::new(("container", item_id))
        .outline()
        .small()
        .w_full()
        .icon(IconName::ChevronDown)
        .label(t(current.label()))
        .tooltip(tooltip)
        .accessibility_label(accessibility)
        .disabled(disabled)
        .dropdown_menu(move |mut menu, _, _| {
            for container in Container::VIDEO {
                let menu_model = model.clone();
                menu = menu.item(described_menu_item(
                    SharedString::from(item_id.to_string()),
                    t(container.label()),
                    t(container.description()),
                    container == current,
                    move |cx| {
                        menu_model.update(cx, |model, cx| {
                            model.set_item_container(item_id, container);
                            cx.emit(QueueEvent::Changed);
                            cx.notify();
                        });
                    },
                ));
            }
            menu
        })
        .into_any_element()
}

fn destination_menu(
    model: Entity<QueueModel>,
    item: &QueueItem,
    destinations: &[String],
    access: SettingsAccess,
    cx: &App,
) -> AnyElement {
    let item_id = item.id();
    let current = item.destination().to_string();
    let label = folder_label(&current);
    if access == SettingsAccess::ReadOnly {
        return read_only_value(label, cx);
    }

    let mut destinations = destinations.to_vec();
    if !destinations.contains(&current) {
        destinations.push(current.clone());
    }
    let disabled = access == SettingsAccess::Disabled;
    let accessibility = if disabled {
        tf!("DLフォルダ: {}", current)
    } else {
        tf!("DLフォルダ: {}（変更）", current)
    };
    let tooltip = if disabled {
        t("ダウンロード中は変更できません").to_string()
    } else {
        current.clone()
    };

    Button::new(("destination", item_id))
        .outline()
        .small()
        .w_full()
        .icon(IconName::ChevronDown)
        .label(label)
        .tooltip(tooltip)
        .accessibility_label(accessibility)
        .disabled(disabled)
        .dropdown_menu(move |mut menu, _, _| {
            for destination in &destinations {
                let menu_model = model.clone();
                let value = destination.clone();
                let checked = current == *destination;
                menu = menu.item(
                    PopupMenuItem::new(destination.clone())
                        .checked(checked)
                        .on_click(move |_, _, cx| {
                            menu_model.update(cx, |model, cx| {
                                model.set_item_destination(item_id, &value);
                                cx.emit(QueueEvent::Changed);
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        })
        .into_any_element()
}

/// 設定を変更できない行で、現在値を表示する。
fn read_only_value(label: impl Into<SharedString>, cx: &App) -> AnyElement {
    div()
        .w_full()
        .min_w_0()
        .truncate()
        .text_xs()
        .text_color(cx.theme().foreground.opacity(0.75))
        .child(label.into())
        .into_any_element()
}

/// 目標と実際の食い違いの度合い。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActualSeverity {
    /// 一致している（または不明）。
    Match,
    /// 1段階の食い違い。
    OneStep,
    /// 2段階以上の食い違い。
    TwoOrMoreSteps,
}

impl ActualSeverity {
    fn from_steps(steps: usize) -> Self {
        match steps {
            0 => Self::Match,
            1 => Self::OneStep,
            _ => Self::TwoOrMoreSteps,
        }
    }
}

/// 画質の段階。標準の高さの段階境界（中間値）で、目標と実際の高さを同じ段階で比べる。
fn quality_tier(height: u32) -> usize {
    match height {
        1440.. => 0,
        900..=1439 => 1,
        600..=899 => 2,
        360..=599 => 3,
        _ => 4,
    }
}

fn quality_severity(target: Quality, actual_height: u32) -> ActualSeverity {
    let Some(target_height) = target.max_height() else {
        return ActualSeverity::Match;
    };
    let steps = quality_tier(target_height).abs_diff(quality_tier(actual_height));
    ActualSeverity::from_steps(steps)
}

fn container_severity(
    options: &[Container],
    target: Container,
    actual: Option<Container>,
) -> ActualSeverity {
    let Some(actual) = actual else {
        return ActualSeverity::TwoOrMoreSteps;
    };
    if actual == target {
        return ActualSeverity::Match;
    }
    let target_index = options.iter().position(|option| *option == target);
    let actual_index = options.iter().position(|option| *option == actual);
    match (target_index, actual_index) {
        (Some(target_index), Some(actual_index)) => {
            ActualSeverity::from_steps(target_index.abs_diff(actual_index))
        }
        _ => ActualSeverity::TwoOrMoreSteps,
    }
}
/// 目標を上段、実際を下段に表示するセル。
/// 食い違いが1段階なら黄色、2段階以上なら赤で実際値を表示する。
fn target_actual_cell(
    target: AnyElement,
    actual: SharedString,
    severity: ActualSeverity,
    cx: &App,
) -> AnyElement {
    v_flex()
        .justify_center()
        .gap_0p5()
        .w_full()
        .min_w_0()
        .child(target_actual_line(t("目標"), target, cx))
        .child(
            h_flex()
                .items_center()
                .gap_1()
                .min_w_0()
                .child(actual_label_cell(t("実際"), cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(match severity {
                            ActualSeverity::Match => cx.theme().muted_foreground,
                            ActualSeverity::OneStep => cx.theme().warning,
                            ActualSeverity::TwoOrMoreSteps => cx.theme().danger,
                        })
                        .child(actual),
                ),
        )
        .into_any_element()
}

fn target_actual_line(label: &'static str, target: AnyElement, cx: &App) -> AnyElement {
    h_flex()
        .items_center()
        .gap_1()
        .min_w_0()
        .child(actual_label_cell(label, cx))
        .child(div().flex_1().min_w_0().child(target))
        .into_any_element()
}

fn actual_label_cell(label: &'static str, cx: &App) -> AnyElement {
    div()
        .whitespace_nowrap()
        .flex_shrink_0()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(label)
        .into_any_element()
}

/// 実際の画質。目標との段階差に応じて食い違いの度合いを返す。
fn quality_actual(item: &QueueItem) -> (SharedString, ActualSeverity) {
    if item.quality() == Quality::AudioOnly {
        let is_audio = item
            .actual_container()
            .is_some_and(|container| container.is_audio());
        return (
            SharedString::from(if is_audio { t("映像なし") } else { "—" }),
            ActualSeverity::Match,
        );
    }
    match item.actual_height() {
        Some(height) => (
            SharedString::from(format!("{height}p")),
            quality_severity(item.quality(), height),
        ),
        None => (SharedString::from("—"), ActualSeverity::Match),
    }
}

/// 実際のコンテナ。対象の画質でない列は — とする。
fn container_actual(item: &QueueItem, audio: bool) -> (SharedString, ActualSeverity) {
    let applicable = if audio {
        item.quality() == Quality::AudioOnly
    } else {
        item.quality() != Quality::AudioOnly
    };
    if !applicable {
        return (SharedString::from("—"), ActualSeverity::Match);
    }
    let Some(actual_label) = item.actual_container_label() else {
        return (SharedString::from("—"), ActualSeverity::Match);
    };
    let (target, options): (Container, &[Container]) = if audio {
        (item.audio_container(), &Container::AUDIO)
    } else {
        (item.container(), &Container::VIDEO)
    };
    let actual = item.actual_container();
    let label = match actual {
        Some(container) => SharedString::from(t(container.label())),
        None => SharedString::from(actual_label),
    };
    (label, container_severity(options, target, actual))
}

fn folder_label(path: &str) -> SharedString {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_string())
        .unwrap_or_else(|| path.to_string())
        .into()
}

fn progress_cell(item: &QueueItem, cx: &App) -> AnyElement {
    let color = match item.status() {
        ItemStatus::Completed => cx.theme().success,
        ItemStatus::Failed => cx.theme().danger,
        ItemStatus::Paused => cx.theme().warning,
        ItemStatus::Skipped => cx.theme().muted_foreground,
        _ => cx.theme().primary,
    };
    let progress = item.progress().clamp(0.0, 100.0);

    v_flex()
        .justify_center()
        .gap_1()
        .w_full()
        .child(
            Progress::new(("queue-progress", item.id()))
                .value(progress)
                .small()
                .color(color),
        )
        .child(
            h_flex()
                .justify_between()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(format!("{progress:.0}%"))
                .when_some(item.eta(), |this, eta| {
                    this.child(SharedString::from(eta.as_ref()))
                }),
        )
        .into_any_element()
}

fn size_cell(item: &QueueItem, cx: &App) -> AnyElement {
    let show_total = !matches!(item.status(), ItemStatus::Completed | ItemStatus::Skipped)
        || item.downloaded() != item.total();
    v_flex()
        .justify_center()
        .w_full()
        .items_end()
        .gap_0p5()
        .child(
            div()
                .whitespace_nowrap()
                .text_xs()
                .text_color(cx.theme().foreground)
                .child(SharedString::from(item.downloaded().as_ref())),
        )
        .when(show_total, |this| {
            this.child(
                div()
                    .whitespace_nowrap()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("/ {}", item.total())),
            )
        })
        .into_any_element()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ItemActions {
    pause_enabled: bool,
    resume_enabled: bool,
    cancel_enabled: bool,
    remove_enabled: bool,
    play_enabled: bool,
    copy_url_enabled: bool,
    copy_title_enabled: bool,
}

impl ItemActions {
    fn new(
        running: bool,
        updating: bool,
        status: ItemStatus,
        has_output_path: bool,
        has_title: bool,
    ) -> Self {
        // スキップ済みはダウンロード実行中であっても削除できる。
        let remove_enabled = status == ItemStatus::Skipped
            || (matches!(
                status,
                ItemStatus::Queued
                    | ItemStatus::Paused
                    | ItemStatus::Failed
                    | ItemStatus::Completed
            ) && !running);
        Self {
            pause_enabled: status == ItemStatus::Downloading,
            resume_enabled: status == ItemStatus::Paused && !updating,
            cancel_enabled: matches!(status, ItemStatus::Downloading | ItemStatus::Queued),
            remove_enabled,
            play_enabled: matches!(status, ItemStatus::Completed | ItemStatus::Skipped)
                && has_output_path,
            copy_url_enabled: true,
            copy_title_enabled: status == ItemStatus::Completed && has_title,
        }
    }
}

fn action_button(id: impl Into<ElementId>) -> Button {
    Button::new(id).xsmall().compact().px_0p5()
}

fn primary_actions_cell(
    item: &QueueItem,
    downloads: Entity<DownloadManager>,
    actions: ItemActions,
) -> AnyElement {
    let pause_downloads = downloads.clone();
    let resume_downloads = downloads.clone();
    let cancel_downloads = downloads.clone();
    let pause_id = item.id();
    let resume_id = item.id();
    let cancel_id = item.id();
    let item_url = compact_url(item.url());

    div()
        .grid()
        .grid_cols(2)
        .w_full()
        .gap_0p5()
        .child(
            action_button(("pause", pause_id))
                .icon(IconName::Pause)
                .label(t("一時停止"))
                .tooltip(t("この項目のダウンロードを一時停止"))
                .accessibility_label(tf!("一時停止: {}", item_url))
                .disabled(!actions.pause_enabled)
                .on_click(move |_, window, cx| {
                    let result = pause_downloads
                        .update(cx, |manager, cx| manager.pause_item(pause_id, cx));
                    if let Err(error) = result {
                        window.push_notification(Notification::error(error), cx);
                    }
                }),
        )
        .child(
            action_button(("resume", resume_id))
                .icon(IconName::Play)
                .label(t("再開"))
                .tooltip(t("この項目のダウンロードを再開"))
                .accessibility_label(tf!("再開: {}", item_url))
                .disabled(!actions.resume_enabled)
                .on_click(move |_, window, cx| {
                    let started = resume_downloads
                        .update(cx, |manager, cx| manager.resume_item(resume_id, cx));
                    if !started {
                        window.push_notification(
                            Notification::warning(
                                t("再開できませんでした。ほかのダウンロードの完了後に再試行してください。"),
                            ),
                            cx,
                        );
                    }
                }),
        )
        .child(
            action_button(("cancel", cancel_id))
                .danger()
                .icon(IconName::X)
                .label(t("キャンセル"))
                .tooltip(t("ダウンロードを中止して一時停止（次回開始時に再開）"))
                .accessibility_label(tf!("キャンセル: {}", item_url))
                .disabled(!actions.cancel_enabled)
                .on_click(move |_, window, cx| {
                    let result = cancel_downloads
                        .update(cx, |manager, cx| manager.cancel_item(cancel_id, cx));
                    if let Err(error) = result {
                        window.push_notification(Notification::error(error), cx);
                    }
                }),
        )
        .into_any_element()
}

fn secondary_actions_cell(
    model: Entity<QueueModel>,
    item: &QueueItem,
    running: bool,
    files: Arc<dyn FileLauncher>,
    actions: ItemActions,
) -> AnyElement {
    let remove_model = model;
    let remove_id = item.id();
    let item_url = compact_url(item.url());
    let copy_url = item.url().to_string();
    let copy_title = item.title().map(ToString::to_string);
    let play_path = item.output_path().map(str::to_string);

    v_flex()
        .w_full()
        .h_full()
        .justify_center()
        .items_end()
        .gap_0p5()
        .child(
            h_flex()
                .gap_0p5()
                .child(
                    action_button(("copy-url", item.id()))
                        .icon(IconName::Copy)
                        .label(t("URLをコピー"))
                        .tooltip(t("URLをコピー"))
                        .accessibility_label(tf!("URLをコピー: {}", item_url))
                        .disabled(!actions.copy_url_enabled)
                        .on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_url.clone()));
                            window.push_notification(
                                Notification::success(t("URLをクリップボードにコピーしました")),
                                cx,
                            );
                        }),
                )
                .child(
                    action_button(("play", item.id()))
                        .icon(IconName::Play)
                        .label(t("再生"))
                        .tooltip(t("既定のアプリで再生"))
                        .accessibility_label(tf!("再生: {}", item_url))
                        .disabled(!actions.play_enabled)
                        .on_click(move |_, window, cx| {
                            let Some(path) = play_path.clone() else {
                                return;
                            };
                            let window_handle = window.window_handle();
                            let files = files.clone();
                            cx.spawn(async move |cx| {
                                let result = cx
                                    .background_spawn(async move { files.open_output_file(&path) })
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
                ),
        )
        .child(
            h_flex()
                .gap_0p5()
                .child(
                    action_button(("copy-title", item.id()))
                        .icon(IconName::Copy)
                        .label(t("タイトルをコピー"))
                        .tooltip(t("タイトルをコピー"))
                        .accessibility_label(tf!("タイトルをコピー: {}", item_url))
                        .disabled(!actions.copy_title_enabled)
                        .on_click(move |_, window, cx| {
                            let Some(title) = copy_title.clone() else {
                                return;
                            };
                            cx.write_to_clipboard(ClipboardItem::new_string(title));
                            window.push_notification(
                                Notification::success(t(
                                    "タイトルをクリップボードにコピーしました",
                                )),
                                cx,
                            );
                        }),
                )
                .child(
                    action_button(("remove", remove_id))
                        .icon(IconName::X)
                        .label(t("削除"))
                        .tooltip(if running && item.status() != ItemStatus::Skipped {
                            t("実行中は削除できません")
                        } else {
                            t("キューから削除")
                        })
                        .accessibility_label(tf!("キューから削除: {}", item_url))
                        .disabled(!actions.remove_enabled)
                        .on_click(move |_, _, cx| {
                            remove_model.update(cx, |model, cx| {
                                model.remove(remove_id);
                                cx.emit(QueueEvent::Changed);
                                cx.notify();
                            });
                        }),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{
        ActualSeverity, ItemActions, ItemStatus, can_start_site, container_severity,
        quality_severity,
    };
    use crate::application::files::FileLauncher;
    use crate::domain::download::{Container, Quality};
    use crate::infrastructure::file_actions::MacFileLauncher;

    fn actions(status: ItemStatus, running: bool) -> (bool, bool, bool, bool, bool, bool, bool) {
        let actions = ItemActions::new(running, false, status, true, true);
        (
            actions.pause_enabled,
            actions.resume_enabled,
            actions.cancel_enabled,
            actions.remove_enabled,
            actions.play_enabled,
            actions.copy_url_enabled,
            actions.copy_title_enabled,
        )
    }

    #[test]
    fn quality_severity_against_the_target_tier() {
        assert_eq!(
            quality_severity(Quality::P1080, 1080),
            ActualSeverity::Match
        );
        assert_eq!(
            quality_severity(Quality::P1080, 1078),
            ActualSeverity::Match
        );
        assert_eq!(
            quality_severity(Quality::P1080, 720),
            ActualSeverity::OneStep
        );
        assert_eq!(
            quality_severity(Quality::P1080, 480),
            ActualSeverity::TwoOrMoreSteps
        );
        assert_eq!(
            quality_severity(Quality::P720, 1080),
            ActualSeverity::OneStep
        );
        assert_eq!(quality_severity(Quality::Best, 480), ActualSeverity::Match);
        assert_eq!(
            quality_severity(Quality::P1080, 2160),
            ActualSeverity::OneStep
        );
    }

    #[test]
    fn container_severity_counts_steps_in_the_option_order() {
        assert_eq!(
            container_severity(&Container::VIDEO, Container::Mkv, Some(Container::Mkv)),
            ActualSeverity::Match
        );
        assert_eq!(
            container_severity(&Container::VIDEO, Container::Mkv, Some(Container::Mp4)),
            ActualSeverity::OneStep
        );
        assert_eq!(
            container_severity(&Container::VIDEO, Container::Mkv, Some(Container::Webm)),
            ActualSeverity::TwoOrMoreSteps
        );
        assert_eq!(
            container_severity(&Container::VIDEO, Container::Mp4, Some(Container::Mp3)),
            ActualSeverity::TwoOrMoreSteps
        );
        assert_eq!(
            container_severity(&Container::VIDEO, Container::Mp4, None),
            ActualSeverity::TwoOrMoreSteps
        );
    }

    #[test]
    fn row_actions_follow_item_status() {
        // (一時停止, 再開, キャンセル, 削除, 再生, URLコピー, タイトルコピー)
        assert_eq!(
            actions(ItemStatus::Queued, false),
            (false, false, true, true, false, true, false)
        );
        assert_eq!(
            actions(ItemStatus::Downloading, false),
            (true, false, true, false, false, true, false)
        );
        assert_eq!(
            actions(ItemStatus::Paused, false),
            (false, true, false, true, false, true, false)
        );
        assert_eq!(
            actions(ItemStatus::Failed, false),
            (false, false, false, true, false, true, false)
        );
        assert_eq!(
            actions(ItemStatus::Completed, false),
            (false, false, false, true, true, true, true)
        );
        assert_eq!(
            actions(ItemStatus::Skipped, false),
            (false, false, false, true, true, true, false)
        );
    }

    #[test]
    fn skipped_items_can_be_removed_while_running() {
        assert_eq!(
            actions(ItemStatus::Skipped, true),
            (false, false, false, true, true, true, false)
        );
    }

    #[test]
    fn running_disables_remove_but_allows_pause_and_cancel() {
        assert_eq!(
            actions(ItemStatus::Downloading, true),
            (true, false, true, false, false, true, false)
        );
        assert_eq!(
            actions(ItemStatus::Paused, true),
            (false, true, false, false, false, true, false)
        );
        assert_eq!(
            actions(ItemStatus::Failed, true),
            (false, false, false, false, false, true, false)
        );
        assert_eq!(
            actions(ItemStatus::Completed, true),
            (false, false, false, false, true, true, true)
        );
        assert_eq!(
            actions(ItemStatus::Queued, true),
            (false, false, true, false, false, true, false)
        );
    }

    #[test]
    fn title_copy_is_only_enabled_after_a_successful_download() {
        for status in [
            ItemStatus::Queued,
            ItemStatus::Downloading,
            ItemStatus::Paused,
            ItemStatus::Failed,
            ItemStatus::Skipped,
            ItemStatus::Completed,
        ] {
            let actions = ItemActions::new(false, false, status, true, true);
            assert!(actions.copy_url_enabled);
            assert_eq!(actions.copy_title_enabled, status == ItemStatus::Completed);
        }
    }

    #[test]
    fn missing_output_or_title_keeps_the_related_actions_disabled() {
        let actions = ItemActions::new(false, false, ItemStatus::Completed, false, false);

        assert!(!actions.play_enabled);
        assert!(!actions.copy_title_enabled);
        assert!(actions.copy_url_enabled);
    }

    #[test]
    fn updating_disables_resume() {
        let actions = ItemActions::new(false, true, ItemStatus::Paused, false, false);
        assert!(!actions.resume_enabled);
    }

    #[test]
    fn updating_disables_site_start_and_pause() {
        assert!(can_start_site(false, true, false));
        assert!(can_start_site(true, false, false));
        assert!(!can_start_site(false, true, true));
        assert!(!can_start_site(true, false, true));
        assert!(!can_start_site(false, false, false));
    }

    #[test]
    fn opening_a_missing_output_file_returns_an_error() {
        let path = std::env::temp_dir().join(format!("tmd-missing-{}.mp4", std::process::id()));
        let files = MacFileLauncher::new();
        assert!(files.open_output_file(path.to_str().unwrap()).is_err());
    }
}
