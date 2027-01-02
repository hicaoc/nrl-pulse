use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, CursorStyle, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, KeyDownEvent,
    KeyUpEvent, MouseButton, ParentElement, Render, StatefulInteractiveElement, Styled, Window,
    WindowControlArea, div, px, rgb, rgba,
};

use crate::state::{AppMode, AppState};
use crate::theme::palette;

/// Standalone, borderless, always-on-top floating PTT window (`WindowKind::PopUp`).
/// Follows the active mode (NRL / FMO / DMR / RIG) automatically and can be dragged
/// freely across the entire screen via any non-button area (`WindowControlArea::Drag`).
pub struct FloatingPttWindow {
    state: Entity<AppState>,
}

impl FloatingPttWindow {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }

    fn key_matches_ptt(&self, key: &str, s: &AppState) -> bool {
        let target = s.config.ptt_key.trim().to_lowercase();
        let k = key.trim().to_lowercase();
        if target.is_empty() || target == "space" {
            k == "space" || k == " "
        } else {
            k == target
        }
    }
}

impl Render for FloatingPttWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let zh = s.zh();
        let mode = s.active_mode;
        crate::theme::set_active_preset(s.theme_for_mode(mode));
        let p = palette();
        let is_tx = s.is_mode_tx(mode);
        let proto = s.active_proto_str();

        let (mode_label, accent, speaker, online_text, enabled) = match mode {
            AppMode::Nrl | AppMode::Monitor | AppMode::Serial => {
                let online = s.nrl_snapshot.connection == "connected";
                let spk = if is_tx {
                    format!("{}-{}", s.config.callsign, s.config.ssid)
                } else if !s.nrl_snapshot.active_speaker.is_empty() {
                    s.nrl_snapshot.active_speaker.clone()
                } else {
                    "—".into()
                };
                (
                    "NRL",
                    p.nrl,
                    spk,
                    if online {
                        if zh { "在线" } else { "Online" }
                    } else if zh {
                        "离线"
                    } else {
                        "Offline"
                    },
                    online,
                )
            }
            AppMode::Fmo => {
                let online = s.fmo.mqtt_state == "connected";
                let spk = if is_tx {
                    s.fmo.callsign.clone()
                } else if !s.fmo.active_speaker.is_empty() {
                    s.fmo.active_speaker.clone()
                } else {
                    "—".into()
                };
                (
                    "FMO",
                    p.fmo,
                    spk,
                    if online {
                        if zh { "在线" } else { "Online" }
                    } else if zh {
                        "离线"
                    } else {
                        "Offline"
                    },
                    online,
                )
            }
            AppMode::Dmr => {
                let online = s.dmr_snapshot.connection == "connected";
                let slot = s.dmr_snapshot.config.slot;
                let tg = if slot == 1 {
                    s.dmr_snapshot.config.slot1_talkgroup
                } else {
                    s.dmr_snapshot.config.slot2_talkgroup
                };
                let spk = format!("TS{slot} · TG{tg}");
                (
                    "DMR",
                    p.dmr,
                    spk,
                    if online {
                        if zh { "在线" } else { "Online" }
                    } else if zh {
                        "离线"
                    } else {
                        "Offline"
                    },
                    online,
                )
            }
            AppMode::Rig => (
                "RIG",
                p.rig,
                format!("{} {}", s.rig.mode, s.rig.frequency_hz / 1_000),
                if s.rig.demo_mode { "DEMO" } else { "HW" },
                true,
            ),
        };

        let dial_border: Hsla = if is_tx {
            rgb(0xffa09a).into()
        } else {
            rgba(0xffffff44).into()
        };

        div()
            .size_full()
            .p(px(12.0))
            .rounded(px(18.0))
            .bg(rgba(0x0b1524f2))
            .border_1()
            .border_color(if is_tx { p.tx } else { accent })
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .overflow_hidden()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.is_held {
                    return;
                }
                let matched = this.key_matches_ptt(&ev.keystroke.key, this.state.read(cx));
                if matched {
                    this.state.update(cx, |s, cx| {
                        let proto = s.active_proto_str();
                        s.set_tx_proto(proto, true, cx);
                    });
                }
            }))
            .on_key_up(cx.listener(|this, ev: &KeyUpEvent, _, cx| {
                let matched = this.key_matches_ptt(&ev.keystroke.key, this.state.read(cx));
                if matched {
                    this.state.update(cx, |s, cx| {
                        let proto = s.active_proto_str();
                        s.set_tx_proto(proto, false, cx);
                    });
                }
            }))
            // Header: left draggable title area + right close button (outside Drag area)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(
                        div()
                            .id("float-ptt-drag-header")
                            .flex_1()
                            .min_w_0()
                            .py(px(2.0))
                            .window_control_area(WindowControlArea::Drag)
                            .cursor(CursorStyle::OpenHand)
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .child("⋮⋮"),
                            )
                            .child(
                                div()
                                    .w(px(8.0))
                                    .h(px(8.0))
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
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(accent)
                                    .overflow_hidden()
                                    .child(format!("{mode_label} · {online_text}")),
                            ),
                    )
                    .child(
                        div()
                            .id("float-ptt-close")
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .flex_shrink_0()
                            .bg(p.elevated)
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(p.text_dim)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.state.update(cx, |s, cx| {
                                    s.floating_ptt_open = false;
                                    cx.notify();
                                });
                                window.remove_window();
                            }))
                            .child("×"),
                    ),
            )
            // Middle row: draggable left gutter + glowing circular PTT dial + draggable right gutter
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .child(
                        div()
                            .id("float-ptt-drag-left")
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag)
                            .cursor(CursorStyle::OpenHand),
                    )
                    .child(
                        div()
                            .id("float-ptt-dial")
                            .w(px(110.0))
                            .h(px(110.0))
                            .rounded_full()
                            .flex_shrink_0()
                            .bg(if is_tx {
                                p.tx
                            } else if enabled {
                                accent
                            } else {
                                p.elevated
                            })
                            .border_2()
                            .border_color(dial_border)
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .cursor(if enabled {
                                CursorStyle::PointingHand
                            } else {
                                CursorStyle::OperationNotAllowed
                            })
                            .when(enabled, |el| {
                                el.on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.state.update(cx, |s, cx| s.on_ptt_mouse_down(proto, cx));
                                    }),
                                )
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.state.update(cx, |s, cx| s.on_ptt_mouse_up(proto, cx));
                                    }),
                                )
                                .on_mouse_up_out(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        this.state.update(cx, |s, cx| s.on_ptt_mouse_up(proto, cx));
                                    }),
                                )
                            })
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(if is_tx {
                                        rgb(0xffffff).into()
                                    } else if enabled {
                                        rgb(0x061019).into()
                                    } else {
                                        p.text_muted
                                    })
                                    .child(mode_label),
                            )
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_tx {
                                        rgb(0xffe0de).into()
                                    } else if enabled {
                                        rgb(0x0a1c2b).into()
                                    } else {
                                        p.text_muted
                                    })
                                    .child(if is_tx {
                                        if zh { "发射中 · 点停" } else { "TX · Stop" }
                                    } else if zh {
                                        "按住 / 单击"
                                    } else {
                                        "Hold / Tap"
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id("float-ptt-drag-right")
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag)
                            .cursor(CursorStyle::OpenHand),
                    ),
            )
            // Bottom draggable speaker & hint strip
            .child(
                div()
                    .id("float-ptt-drag-bottom")
                    .w_full()
                    .window_control_area(WindowControlArea::Drag)
                    .cursor(CursorStyle::OpenHand)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text)
                            .overflow_hidden()
                            .child(speaker),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(p.text_muted)
                            .child(if zh {
                                "按住边缘或顶部可拖动"
                            } else {
                                "Drag edge or top to move"
                            }),
                    ),
            )
    }
}
