use std::time::Instant;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled, div, px,
};

use crate::state::AppState;
use crate::theme::palette;

const HOLD_THRESHOLD_MS: u128 = 400;

#[derive(Default)]
pub struct HybridPttState {
    pressed_at: Option<Instant>,
    started_from_idle: bool,
}

impl HybridPttState {
    pub fn on_down(&mut self, currently_tx: bool) -> Option<bool> {
        if currently_tx {
            self.pressed_at = None;
            self.started_from_idle = false;
            Some(false) // tap while TX -> stop locked TX
        } else {
            self.pressed_at = Some(Instant::now());
            self.started_from_idle = true;
            Some(true) // immediate start
        }
    }

    pub fn on_up(&mut self) -> Option<bool> {
        if !self.started_from_idle {
            return None;
        }
        let elapsed = self
            .pressed_at
            .map(|t| t.elapsed().as_millis())
            .unwrap_or(0);
        self.pressed_at = None;
        self.started_from_idle = false;
        if elapsed >= HOLD_THRESHOLD_MS {
            Some(false) // hold released -> stop
        } else {
            None // short tap -> keep locked TX
        }
    }
}

/// Ergonomic desktop console PTT dock:
/// Left side displays TX/RX state, target hint, and compact TX level meter;
/// Right side holds a fixed-width (~236px) tactile hybrid PTT button (never stretched full-width).
#[allow(clippy::too_many_arguments)]
pub fn render_ptt_dock(
    id: &'static str,
    proto: &'static str,
    is_tx: bool,
    enabled: bool,
    accent: Hsla,
    status_title: String,
    status_sub: String,
    tx_level: f32,
    btn_idle: String,
    btn_tx: String,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let bg = if !enabled {
        p.elevated
    } else if is_tx {
        p.tx
    } else {
        accent
    };
    let text_color: Hsla = if !enabled {
        p.text_muted
    } else if is_tx || p.is_light {
        gpui_kit::rgb(0xffffff).into()
    } else {
        gpui_kit::rgb(0x061019).into()
    };

    let lvl = tx_level.clamp(0.0, 1.0);

    div()
        .w_full()
        .px(px(14.0))
        .py(px(10.0))
        .rounded(px(12.0))
        .bg(p.card)
        .border_1()
        .border_color(if is_tx { p.tx } else { p.border })
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        // Left: status dot + stacked title / sub / compact TX level bar
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(10.0))
                        .h(px(10.0))
                        .rounded_full()
                        .flex_shrink_0()
                        .bg(if is_tx {
                            p.tx
                        } else if enabled {
                            p.ok
                        } else {
                            p.offline
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .child(
                            div()
                                .whitespace_nowrap()
                                .truncate()
                                .text_sm()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(if is_tx { p.tx } else { p.text })
                                .child(status_title),
                        )
                        .child(
                            div()
                                .whitespace_nowrap()
                                .truncate()
                                .text_size(px(11.0))
                                .text_color(p.text_muted)
                                .child(status_sub),
                        )
                        // Compact TX level meter stacked cleanly under text
                        .child(
                            div()
                                .w(px(120.0))
                                .h(px(4.0))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(if p.is_light {
                                    gpui_kit::rgba(0x0f172a1a)
                                } else {
                                    gpui_kit::rgba(0xffffff14)
                                })
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .w(px(
                                            (120.0 * if is_tx { lvl.max(0.06) } else { lvl })
                                                .clamp(0.0, 120.0),
                                        ))
                                        .bg(if is_tx { p.tx } else { accent }),
                                ),
                        ),
                ),
        )
        // Right: ergonomic tactile hybrid PTT button
        .child(
            div()
                .id(id)
                .min_w(px(164.0))
                .px(px(18.0))
                .h(px(42.0))
                .flex_shrink_0()
                .whitespace_nowrap()
                .rounded(px(11.0))
                .bg(bg)
                .border_1()
                .border_color(if is_tx {
                    gpui_kit::Hsla::from(gpui_kit::rgb(0xff9a94))
                } else if enabled {
                    gpui_kit::Hsla::from(gpui_kit::rgba(0xffffff38))
                } else {
                    p.border_soft
                })
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                .text_color(text_color)
                .cursor(if enabled {
                    gpui_kit::CursorStyle::PointingHand
                } else {
                    gpui_kit::CursorStyle::OperationNotAllowed
                })
                .opacity(if enabled { 1.0 } else { 0.45 })
                .when(enabled, |el| {
                    el.on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.on_ptt_mouse_down(proto, cx);
                        }),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.on_ptt_mouse_up(proto, cx);
                        }),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.on_ptt_mouse_up(proto, cx);
                        }),
                    )
                })
                .child(if is_tx { btn_tx } else { btn_idle }),
        )
}
