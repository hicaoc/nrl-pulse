use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Bounds, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Pixels, Render, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, px, rgb,
    rgba,
};

use crate::state::{AppMode, AppState, SpectrumStyle};
use crate::theme::palette;
use crate::widgets::spectrum::{
    paint_bars, paint_curve, paint_led, paint_mirror, paint_waterfall, render_arta_full_panel,
};

/// Standalone native GPUI pop-out window dedicated to a single mode (NRL / WALL / FMO / DMR).
/// Each mode opens its own independent window and keeps its own style selection without
/// mutating shared `AppState` during render or clicks.
pub fn spectrum_window_title(mode: AppMode, zh: bool) -> &'static str {
    match mode {
        AppMode::Nrl => {
            if zh {
                "NRL互联 · NRL 频谱"
            } else {
                "NRL Pulse · NRL Spectrum"
            }
        }
        AppMode::Monitor => {
            if zh {
                "NRL互联 · WALL 监听频谱"
            } else {
                "NRL Pulse · WALL Monitor Spectrum"
            }
        }
        AppMode::Fmo => {
            if zh {
                "NRL互联 · FMO 频谱"
            } else {
                "NRL Pulse · FMO Spectrum"
            }
        }
        AppMode::Dmr => {
            if zh {
                "NRL互联 · DMR 频谱"
            } else {
                "NRL Pulse · DMR Spectrum"
            }
        }
        _ => {
            if zh {
                "NRL互联 · 频谱"
            } else {
                "NRL Pulse · Spectrum"
            }
        }
    }
}

pub struct SpectrumPopupWindow {
    state: Entity<AppState>,
    mode: AppMode,
    style: SpectrumStyle,
    last_zh: Option<bool>,
    last_render_at: Option<std::time::Instant>,
    measured_hz: f32,
}

impl SpectrumPopupWindow {
    pub fn new(state: Entity<AppState>, mode: AppMode, cx: &mut Context<Self>) -> Self {
        let initial_style = state.read(cx).spectrum_style;
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            mode,
            style: initial_style,
            last_zh: None,
            last_render_at: None,
            measured_hz: 0.0,
        }
    }
}

fn format_db_short(level: f32) -> String {
    if level <= 0.0001 {
        "-∞ dB".into()
    } else {
        format!("{:.1} dB", 20.0 * level.log10())
    }
}

impl Render for SpectrumPopupWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = std::time::Instant::now();
        if let Some(prev) = self.last_render_at {
            let dt = now.duration_since(prev).as_secs_f32();
            if dt > 0.001 && dt < 0.25 {
                let inst_hz = 1.0 / dt;
                self.measured_hz = if self.measured_hz <= 1.0 {
                    inst_hz
                } else {
                    self.measured_hz * 0.90 + inst_hz * 0.10
                };
            }
        }
        self.last_render_at = Some(now);

        // Lock this popup window to the refresh rate of the monitor it sits on
        let st_vsync = self.state.clone();
        window.on_next_frame(move |_, cx| {
            st_vsync.update(cx, |s, cx| {
                let _ = s.step_spectrum_vsync();
                cx.notify();
            });
        });

        let mode = self.mode;
        crate::theme::set_active_preset(self.state.read(cx).theme_for_mode(mode));
        let p = palette();
        let style = self.style;
        let zh = self.state.read(cx).zh();
        if self.last_zh != Some(zh) {
            self.last_zh = Some(zh);
            window.set_window_title(spectrum_window_title(mode, zh));
        }
        let s = self.state.read(cx);

        let (
            display,
            peaks,
            history,
            wf_phase,
            rx_level,
            tx_level,
            is_tx,
            mode_tag,
            badge_label,
            speaker,
            accent,
            badge_bg,
        ): (_, _, _, f32, f32, f32, bool, &'static str, &'static str, String, Hsla, Hsla) =
            match mode {
            AppMode::Monitor => {
                let sub_count = s.monitor.subscribed_keys.len();
                let active_room = s
                    .monitor
                    .rooms
                    .iter()
                    .find(|r| s.monitor.subscribed_keys.contains(&r.room_key) && r.active)
                    .or_else(|| {
                        s.monitor
                            .rooms
                            .iter()
                            .find(|r| s.monitor.subscribed_keys.contains(&r.room_key))
                    });
                let spk = if let Some(r) = active_room {
                    let st = r.speaker_text();
                    if !st.is_empty() {
                        st
                    } else if !r.room_name.is_empty() {
                        r.room_name.clone()
                    } else if zh {
                        format!("房间 {}", r.room_id)
                    } else {
                        format!("Room {}", r.room_id)
                    }
                } else if sub_count > 0 {
                    if zh {
                        format!("监听 {sub_count} 房")
                    } else {
                        format!("{sub_count} Rooms")
                    }
                } else if zh {
                    "大屏待机".into()
                } else {
                    "IDLE".into()
                };
                (
                    s.monitor.spectrum.display,
                    s.monitor.spectrum.peaks,
                    s.monitor.spectrum.history.iter().copied().collect::<Vec<_>>(),
                    s.monitor.spectrum.waterfall_phase(),
                    s.monitor.rx_level,
                    0.0_f32,
                    false,
                    "WALL",
                    if zh { "WALL 监听频谱" } else { "WALL Spectrum" },
                    spk,
                    rgb(0x06b6d4).into(),
                    rgba(0x06b6d424).into(),
                )
            }
            AppMode::Fmo => {
                let tx = s.is_mode_tx(AppMode::Fmo);
                let spk = if !s.fmo.active_speaker.is_empty() {
                    s.fmo.active_speaker.clone()
                } else if !s.fmo.callsign.is_empty() {
                    s.fmo.callsign.clone()
                } else if zh {
                    "待机".into()
                } else {
                    "IDLE".into()
                };
                (
                    s.fmo_spectrum.display,
                    s.fmo_spectrum.peaks,
                    s.fmo_spectrum.history.iter().copied().collect::<Vec<_>>(),
                    s.fmo_spectrum.waterfall_phase(),
                    s.fmo.rx_level,
                    s.fmo.tx_level,
                    tx,
                    "FMO",
                    if zh { "FMO 频谱" } else { "FMO Spectrum" },
                    spk,
                    if tx { p.tx } else { p.fmo },
                    if tx { p.tx_soft } else { p.fmo_soft },
                )
            }
            AppMode::Dmr => {
                let tx = s.is_mode_tx(AppMode::Dmr);
                let snap = &s.dmr_snapshot;
                let cfg = &snap.config;
                let slot = if cfg.slot == 1 { 1 } else { 2 };
                let active_spk = if slot == 1 {
                    snap.active_slot1.as_ref().map(|c| c.speaker.clone())
                } else {
                    snap.active_slot2.as_ref().map(|c| c.speaker.clone())
                };
                let spk = active_spk.filter(|v| !v.is_empty()).unwrap_or_else(|| {
                    let tg = if slot == 1 {
                        cfg.slot1_talkgroup
                    } else {
                        cfg.slot2_talkgroup
                    };
                    format!("TS{slot} · TG{tg}")
                });
                (
                    s.dmr_spectrum.display,
                    s.dmr_spectrum.peaks,
                    s.dmr_spectrum.history.iter().copied().collect::<Vec<_>>(),
                    s.dmr_spectrum.waterfall_phase(),
                    s.dmr_rx_level,
                    s.dmr_tx_level,
                    tx,
                    "DMR",
                    if zh { "DMR 频谱" } else { "DMR Spectrum" },
                    spk,
                    if tx { p.tx } else { p.dmr },
                    if tx { p.tx_soft } else { p.dmr_soft },
                )
            }
            _ => {
                let tx = s.is_mode_tx(AppMode::Nrl);
                let spk = if !s.nrl_snapshot.active_speaker.is_empty() {
                    if s.nrl_snapshot.active_speaker_ssid > 0 {
                        format!(
                            "{}-{}",
                            s.nrl_snapshot.active_speaker, s.nrl_snapshot.active_speaker_ssid
                        )
                    } else {
                        s.nrl_snapshot.active_speaker.clone()
                    }
                } else if s.nrl_snapshot.connection == "connected" {
                    format!("{}-{}", s.config.callsign, s.config.ssid)
                } else if zh {
                    "未连接".into()
                } else {
                    "IDLE".into()
                };
                (
                    s.nrl_spectrum.display,
                    s.nrl_spectrum.peaks,
                    s.nrl_spectrum.history.iter().copied().collect::<Vec<_>>(),
                    s.nrl_spectrum.waterfall_phase(),
                    s.nrl_snapshot.rx_level,
                    s.nrl_snapshot.tx_level,
                    tx,
                    "NRL",
                    if zh { "NRL 频谱" } else { "NRL Spectrum" },
                    spk,
                    if tx { p.tx } else { p.nrl },
                    if tx { p.tx_soft } else { p.nrl_soft },
                )
            }
        };

        let mut style_pills = Vec::with_capacity(SpectrumStyle::ALL.len());
        for (idx, &st) in SpectrumStyle::ALL.iter().enumerate() {
            let active = st == style;
            let mut active_bg = accent;
            active_bg.a = 0.24;
            style_pills.push(
                div()
                    .id(SharedString::from(format!("pop-style-{idx}")))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(5.0))
                    .cursor_pointer()
                    .border_1()
                    .bg(if active { active_bg } else { rgba(0xffffff08).into() })
                    .border_color(if active { accent } else { rgba(0xffffff14).into() })
                    .text_size(px(11.0))
                    .font_weight(if active {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { accent } else { rgb(0xa1a1aa).into() })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.style = st;
                        cx.notify();
                    }))
                    .child(st.label(zh)),
            );
        }

        let title = if zh {
            format!("3D 频谱衰减瀑布图 · {mode_tag} ({speaker})")
        } else {
            format!("Cumulative Spectral Decay · {mode_tag} ({speaker})")
        };
        let mut footer_left = if is_tx {
            if zh {
                format!("NRL互联 · {mode_tag} 发射中 · {speaker}")
            } else {
                format!("NRL Pulse · {mode_tag} TX · {speaker}")
            }
        } else if zh {
            format!("NRL互联 · {mode_tag} · 8 kHz 语音")
        } else {
            format!("NRL Pulse · {mode_tag} · 8 kHz Voice")
        };
        if self.measured_hz >= 10.0 {
            footer_left.push_str(&format!(" · {:.0} Hz VSync", self.measured_hz.round()));
        }

        let body = if style == SpectrumStyle::Waterfall3D {
            render_arta_full_panel(display, history, wf_phase, title, footer_left, mode_tag, zh)
                .into_any_element()
        } else {
            div()
                .size_full()
                .bg(rgb(0x000000))
                .p(px(16.0))
                .child(
                    canvas(
                        move |_, _, _| {},
                        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| match style {
                            SpectrumStyle::Bars => {
                                paint_bars(window, bounds, &display, &peaks, accent)
                            }
                            SpectrumStyle::Mirror => {
                                paint_mirror(window, bounds, &display, &peaks, accent)
                            }
                            SpectrumStyle::Led => {
                                paint_led(window, bounds, &display, &peaks, accent)
                            }
                            SpectrumStyle::Curve => {
                                paint_curve(window, bounds, &display, &peaks, accent)
                            }
                            SpectrumStyle::Waterfall => {
                                paint_waterfall(window, bounds, &display, &history, wf_phase, accent)
                            }
                            SpectrumStyle::Waterfall3D => {}
                        },
                    )
                    .size_full(),
                )
                .into_any_element()
        };

        div()
            .size_full()
            .bg(rgb(0x000000))
            .flex()
            .flex_col()
            .overflow_hidden()
            // Compact fixed-layout dark toolbar
            .child(
                div()
                    .w_full()
                    .h(px(38.0))
                    .px(px(12.0))
                    .bg(rgb(0x080c12))
                    .border_b_1()
                    .border_color(rgb(0x1e293b))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .px(px(8.0))
                            .py(px(3.0))
                            .rounded(px(5.0))
                            .bg(badge_bg)
                            .border_1()
                            .border_color(accent)
                            .flex_shrink_0()
                            .text_size(px(11.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(accent)
                            .child(badge_label),
                    )
                    .child(
                        div()
                            .w(px(1.0))
                            .h(px(16.0))
                            .flex_shrink_0()
                            .bg(rgb(0x1e293b)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(4.0))
                            .flex_shrink_0()
                            .children(style_pills),
                    )
                    .child(div().flex_1().min_w(px(8.0)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .flex_shrink_0()
                            .child(
                                div()
                                    .w(px(78.0))
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .text_size(px(11.0))
                                    .text_color(rgb(0x94a3b8))
                                    .child(format!("RX {}", format_db_short(rx_level))),
                            )
                            .when(mode != AppMode::Monitor, |el| {
                                el.child(
                                    div()
                                        .w(px(78.0))
                                        .flex_shrink_0()
                                        .overflow_hidden()
                                        .text_size(px(11.0))
                                        .text_color(rgb(0x94a3b8))
                                        .child(format!("TX {}", format_db_short(tx_level))),
                                )
                            })
                            .child(
                                div()
                                    .w(px(110.0))
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .bg(if is_tx {
                                        rgba(0xef444433)
                                    } else {
                                        rgba(0xffffff12)
                                    })
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_tx {
                                        rgb(0xf87171)
                                    } else {
                                        rgb(0xe2e8f0)
                                    })
                                    .child(if is_tx {
                                        format!("TX · {speaker}")
                                    } else {
                                        speaker
                                    }),
                            ),
                    ),
            )
            // Main full-bleed black display
            .child(div().flex_1().min_h_0().w_full().child(body))
    }
}
