//! カスタムコーデック優先順位の共通エディタ。

use crate::application::i18n::t;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::Disableable as _;
use gpui_kit::component::{
    Sizable as _,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    h_flex, v_flex,
};
use gpui_kit::*;

use crate::domain::download::{AudioCodec, VideoCodec};

/// カスタム優先順位の変更通知。
pub(crate) type CodecChangeCallback = Arc<dyn Fn(&[usize], &mut App) + Send + Sync>;

/// カスタム優先順位エディタを描画する（固定高さ）。
pub(crate) fn render_codec_editor(editor: &Entity<CodecPriorityEditor>, cx: &App) -> AnyElement {
    render_codec_editor_with(editor, cx, None)
}

/// 変更のたびに `on_change` を呼ぶエディタ（キュー表の行編集用）。
pub(crate) fn render_codec_editor_with(
    editor: &Entity<CodecPriorityEditor>,
    cx: &App,
    on_change: Option<&CodecChangeCallback>,
) -> AnyElement {
    let labels = editor.read(cx).labels();
    let rows: Vec<AnyElement> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let checked = editor.read(cx).priority.contains(&index);
            let id = format!("codec-priority-inline-{}", index);
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .child(
                    Checkbox::new(id.clone())
                        .checked(checked)
                        .label(*label)
                        .on_click({
                            let editor = editor.clone();
                            let on_change = on_change.cloned();
                            move |checked, _, cx| {
                                editor.update(cx, |state, cx| {
                                    state.toggle(index, *checked);
                                    cx.notify();
                                });
                                if let Some(callback) = &on_change {
                                    let priority = editor.read(cx).priority.clone();
                                    callback(&priority, cx);
                                }
                            }
                        }),
                )
                .child(
                    Button::new(format!("{id}-up"))
                        .ghost()
                        .xsmall()
                        .icon(IconName::ChevronUp)
                        .disabled(!checked || index == 0)
                        .on_click({
                            let editor = editor.clone();
                            let on_change = on_change.cloned();
                            move |_, _, cx| {
                                editor.update(cx, |state, cx| {
                                    state.move_item(index, true);
                                    cx.notify();
                                });
                                if let Some(callback) = &on_change {
                                    let priority = editor.read(cx).priority.clone();
                                    callback(&priority, cx);
                                }
                            }
                        }),
                )
                .child(
                    Button::new(format!("{id}-down"))
                        .ghost()
                        .xsmall()
                        .icon(IconName::ChevronDown)
                        .disabled(!checked)
                        .on_click({
                            let editor = editor.clone();
                            let on_change = on_change.cloned();
                            move |_, _, cx| {
                                editor.update(cx, |state, cx| {
                                    state.move_item(index, false);
                                    cx.notify();
                                });
                                if let Some(callback) = &on_change {
                                    let priority = editor.read(cx).priority.clone();
                                    callback(&priority, cx);
                                }
                            }
                        }),
                )
                .into_any_element()
        })
        .collect();
    v_flex()
        .w_full()
        .h(px(150.))
        .gap_0()
        .children(rows)
        .into_any_element()
}

/// カスタムコーデック優先順位エディタの状態。
pub(crate) struct CodecPriorityEditor {
    pub(crate) video: bool,
    pub(crate) priority: Vec<usize>,
}

impl CodecPriorityEditor {
    pub(crate) fn new(video: bool) -> Self {
        Self {
            video,
            priority: (0..7).collect(),
        }
    }

    fn labels(&self) -> Vec<&'static str> {
        if self.video {
            VideoCodec::ALL
                .iter()
                .map(|codec| t(codec.label()))
                .collect()
        } else {
            AudioCodec::ALL
                .iter()
                .map(|codec| t(codec.label()))
                .collect()
        }
    }

    pub(crate) fn toggle(&mut self, index: usize, enabled: bool) {
        if enabled {
            if !self.priority.contains(&index) {
                self.priority.push(index);
            }
        } else {
            self.priority.retain(|value| *value != index);
        }
    }

    pub(crate) fn move_item(&mut self, index: usize, up: bool) {
        let position = match self.priority.iter().position(|value| *value == index) {
            Some(position) => position,
            None => return,
        };
        let target = if up {
            match position.checked_sub(1) {
                Some(target) => target,
                None => return,
            }
        } else {
            match self.priority.get(position + 1) {
                Some(_) => position + 1,
                None => return,
            }
        };
        self.priority.swap(position, target);
    }
}
