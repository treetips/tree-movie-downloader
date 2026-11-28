//! ダウンロード結果の動画タイトルを表示する共通要素。

use gpui_kit::component::{ActiveTheme as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::application::download::queue::QueueItem;
use crate::domain::download::display_url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreviewSize {
    Row,
    Card,
}

#[derive(IntoElement)]
pub(crate) struct VideoPreview {
    title: SharedString,
    url: SharedString,
    size: PreviewSize,
    show_url: bool,
}

impl VideoPreview {
    pub(crate) fn from_item(item: &QueueItem, size: PreviewSize) -> Option<Self> {
        let url = SharedString::from(item.url().as_ref());
        let Some(title) = item.title() else {
            if size == PreviewSize::Row {
                return None;
            }
            let title = SharedString::from(display_url(item.url().as_ref()));
            return Some(Self {
                title,
                url,
                size,
                show_url: false,
            });
        };
        let title = SharedString::from(title.as_ref());
        let show_url = size == PreviewSize::Row;
        Some(Self {
            title,
            url,
            size,
            show_url,
        })
    }
}

impl RenderOnce for VideoPreview {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let title = div()
            .text_xs()
            .font_medium()
            .text_color(cx.theme().foreground)
            .truncate()
            .child(self.title)
            .when(self.size == PreviewSize::Card, |this| this.text_sm());
        let text = v_flex()
            .flex_1()
            .min_w_0()
            .gap_0p5()
            .child(title)
            .when(self.show_url, |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .font_family(cx.theme().mono_font_family.clone())
                        .truncate()
                        .child(display_url(self.url.as_ref())),
                )
            });

        h_flex().w_full().items_center().gap_2().child(text)
    }
}
