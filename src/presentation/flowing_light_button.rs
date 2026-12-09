//! 次の操作を案内するボタンの流光枠と、実行中の行を目立たせる流光枠。
//!
//! Google の流光デザイン（Gemini のグラデーション枠のように、青から紫の
//! グラデーションが流れる表現）を、ボタンの周囲や行の周囲に回す。

use std::time::Duration;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

/// 流光枠の太さ。
const FLOWING_BORDER_WIDTH: Pixels = px(3.0);
/// 流光が1周する時間。
const FLOWING_DURATION: Duration = Duration::from_secs(4);
/// グラデーションの始点色。`#217bfe`。
pub(crate) const FLOWING_BLUE: Hsla = hsla(0.5988, 0.9910, 0.5627, 1.0);
/// グラデーションの中間色。`#078efb`。
const FLOWING_SKY: Hsla = hsla(0.5745, 0.9683, 0.5059, 1.0);
/// グラデーションの終点色。`#ac87eb`。
const FLOWING_PURPLE: Hsla = hsla(0.7283, 0.7143, 0.7255, 1.0);
/// 流光が巡る色の並び。
const FLOWING_COLORS: [Hsla; 3] = [FLOWING_BLUE, FLOWING_SKY, FLOWING_PURPLE];

/// 流光枠で子要素を囲むラッパー。
///
/// 強調しないときは透明な枠だけを確保し、見た目と大きさを変えない。
/// 強調するときは枠をアニメーションするグラデーションにする。
/// 動きの不要な設定ではGPUIのアニメーション基盤がアニメーションを
/// スケジュールせず開始状態のまま描画するため、静止したグラデーションになる。
#[derive(IntoElement)]
pub(crate) struct FlowingLightFrame {
    animation_id: ElementId,
    highlighted: bool,
    border_width: Pixels,
    radius: Pixels,
    shadow: bool,
    child: AnyElement,
}

impl FlowingLightFrame {
    /// `id` はアニメーションの識別子のもとになる文字列。
    pub(crate) fn new(
        id: impl Into<SharedString>,
        highlighted: bool,
        child: impl IntoElement,
    ) -> Self {
        Self::with_radius(id, highlighted, px(0.), child)
    }

    pub(crate) fn with_radius(
        id: impl Into<SharedString>,
        highlighted: bool,
        radius: Pixels,
        child: impl IntoElement,
    ) -> Self {
        Self {
            animation_id: ElementId::from(format!("{}-flowing-light", id.into())),
            highlighted,
            border_width: FLOWING_BORDER_WIDTH,
            radius,
            shadow: true,
            child: child.into_any_element(),
        }
    }

    /// 強調しないときも枠の厚みを確保せず、通常の描画にする。
    pub(crate) fn flat(self) -> Self {
        Self {
            border_width: px(0.),
            ..self
        }
    }

    /// 枠の外側に影を付けない。
    pub(crate) fn without_shadow(self) -> Self {
        Self {
            shadow: false,
            ..self
        }
    }
}

impl RenderOnce for FlowingLightFrame {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let border_width = if self.highlighted {
            self.border_width
        } else {
            FLOWING_BORDER_WIDTH
        };
        let frame = div().p(border_width).rounded(self.radius + border_width);

        if !self.highlighted {
            return frame.child(self.child).into_any_element();
        }

        // 子要素の塗りが半透明でもグラデーションが内部まで透けないよう、
        // 不透明な背景で背後を覆う。
        let inner = div()
            .rounded(self.radius)
            .overflow_hidden()
            .bg(cx.theme().background)
            .child(self.child);

        let frame = frame.child(inner);
        let frame = if self.shadow {
            frame.shadow_sm()
        } else {
            frame
        };

        frame
            .with_animation(
                self.animation_id,
                Animation::new(FLOWING_DURATION).repeat(),
                |this, delta| this.bg(flowing_background(delta)),
            )
            .into_any_element()
    }
}

/// ボタンを流光枠で囲むラッパー。
///
/// ボタンは角丸の流光枠で囲み、強調しないときは透明な枠だけを確保して
/// ボタンの大きさを変えない。
#[derive(IntoElement)]
pub(crate) struct FlowingLightButton {
    frame: FlowingLightFrame,
}

impl FlowingLightButton {
    /// `id` は包むボタンの識別子。アニメーションの識別子はここから導く。
    pub(crate) fn new(id: &'static str, highlighted: bool, child: impl IntoElement) -> Self {
        Self {
            frame: FlowingLightFrame::with_radius(id, highlighted, px(0.), child),
        }
    }
}

impl RenderOnce for FlowingLightButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut frame = self.frame;
        if frame.radius == px(0.) {
            frame.radius = cx.theme().radius;
        }
        <FlowingLightFrame as RenderOnce>::render(frame, window, cx)
    }
}

/// 位相 `delta`（0.0〜1.0）での流光グラデーション。
///
/// 色は青・空色・紫を巡り、角度は1周で360度回るため、端点では滑らかにつながる。
fn flowing_background(delta: f32) -> Background {
    linear_gradient(
        135.0 + delta * 360.0,
        linear_color_stop(flowing_color(delta), 0.0),
        linear_color_stop(flowing_color(delta + 0.5), 1.0),
    )
}

/// 位相 `phase` での色。巡回するため 1.0 は 0.0 と同じ色になる。
fn flowing_color(phase: f32) -> Hsla {
    let scaled = phase.rem_euclid(1.0) * FLOWING_COLORS.len() as f32;
    let index = scaled.floor() as usize % FLOWING_COLORS.len();
    let next = (index + 1) % FLOWING_COLORS.len();
    lerp_hsla(FLOWING_COLORS[index], FLOWING_COLORS[next], scaled.fract())
}

fn lerp_hsla(from: Hsla, to: Hsla, t: f32) -> Hsla {
    Hsla {
        h: from.h + (to.h - from.h) * t,
        s: from.s + (to.s - from.s) * t,
        l: from.l + (to.l - from.l) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

#[cfg(test)]
mod tests {
    use super::{FLOWING_BLUE, FLOWING_COLORS, FLOWING_SKY, flowing_color, lerp_hsla};

    #[test]
    fn flowing_color_wraps_at_one_cycle() {
        assert_eq!(flowing_color(0.0), FLOWING_BLUE);
        assert_eq!(flowing_color(1.0), FLOWING_BLUE);
        assert_eq!(flowing_color(2.5), flowing_color(0.5));
    }

    #[test]
    fn flowing_color_interpolates_between_palette_entries() {
        let middle = flowing_color(0.5 / FLOWING_COLORS.len() as f32);
        assert_eq!(middle, lerp_hsla(FLOWING_BLUE, FLOWING_SKY, 0.5));
    }
}
