use gpui_kit::{AnyElement, Context, Hsla, IntoElement, ParentElement, Styled, div, px, rgb, rgba};

use crate::state::{AppMode, AppState};
use crate::theme::palette;
use crate::widgets::spectrum::spectrum_topbar;
use crate::widgets::vu_meter::vu_meter;

/// Adaptive single-row telemetry bar for NRL, FMO, and DMR.
/// Includes callsign badge, compact stats, RX/TX dB meters, and live 6-style waveform on the right.
pub fn render_topbar(state: &AppState, cx: &mut Context<AppState>) -> Option<AnyElement> {
    match state.active_mode {
        AppMode::Nrl => Some(render_nrl_bar(state, cx).into_any_element()),
        AppMode::Monitor => Some(render_monitor_bar(state, cx).into_any_element()),
        AppMode::Fmo => Some(render_fmo_bar(state, cx).into_any_element()),
        AppMode::Dmr => Some(render_dmr_bar(state, cx).into_any_element()),
        AppMode::Rig | AppMode::Serial => None,
    }
}

fn stat_chip(label: &str, value: String, width: f32) -> impl IntoElement {
    let p = palette();
    div()
        .w(px(width))
        .px(px(9.0))
        .py(px(5.0))
        .rounded(px(9.0))
        .bg(p.elevated)
        .border_1()
        .border_color(p.border_soft)
        .flex()
        .flex_col()
        .gap(px(1.0))
        .flex_shrink_0()
        .overflow_hidden()
        .child(
            div()
                .text_size(px(10.0))
                .text_color(p.text_muted)
                .child(label.to_string()),
        )
        .child(
            div()
                .text_xs()
                .font_weight(gpui_kit::FontWeight::BOLD)
                .text_color(p.text)
                .child(value),
        )
}

fn format_db(level: f32) -> String {
    if level <= 0.0001 {
        "-∞ dB".into()
    } else {
        format!("{:.1} dB", 20.0 * level.log10())
    }
}

fn identity_box(label: &str, callsign: String, accent: Hsla, soft: Hsla) -> impl IntoElement {
    let p = palette();
    div()
        .w(px(116.0))
        .px(px(11.0))
        .py(px(6.0))
        .rounded(px(9.0))
        .bg(soft)
        .border_1()
        .border_color(accent)
        .flex()
        .flex_col()
        .flex_shrink_0()
        .overflow_hidden()
        .child(
            div()
                .text_size(px(10.0))
                .text_color(accent)
                .child(label.to_string()),
        )
        .child(
            div()
                .text_sm()
                .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                .text_color(p.text)
                .child(callsign),
        )
}

fn vu_db_box(
    rx_level: f32,
    rx_peak: f32,
    tx_level: f32,
    tx_peak: f32,
    rx_color: Hsla,
    tx_color: Hsla,
) -> impl IntoElement {
    let p = palette();
    div()
        .flex_1()
        .min_w(px(185.0))
        .max_w(px(300.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(9.0))
        .bg(p.elevated)
        .border_1()
        .border_color(p.border_soft)
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .child(
                    div()
                        .w(px(20.0))
                        .text_size(px(10.0))
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .text_color(p.text_muted)
                        .child("RX"),
                )
                .child(div().flex_1().child(vu_meter(rx_level, rx_peak, rx_color, 8.0)))
                .child(
                    div()
                        .w(px(54.0))
                        .flex_shrink_0()
                        .text_size(px(10.0))
                        .text_color(p.text_dim)
                        .child(format_db(rx_level)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.0))
                .child(
                    div()
                        .w(px(20.0))
                        .text_size(px(10.0))
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .text_color(p.text_muted)
                        .child("TX"),
                )
                .child(div().flex_1().child(vu_meter(tx_level, tx_peak, tx_color, 8.0)))
                .child(
                    div()
                        .w(px(54.0))
                        .flex_shrink_0()
                        .text_size(px(10.0))
                        .text_color(p.text_dim)
                        .child(format_db(tx_level)),
                ),
        )
}

fn render_nrl_bar(state: &AppState, cx: &mut Context<AppState>) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let s = &state.nrl_snapshot;
    let connected = s.connection == "connected";
    let is_tx = state.is_mode_tx(AppMode::Nrl);
    let callsign = if connected {
        format!("{}-{}", state.config.callsign, state.config.ssid)
    } else {
        "-".into()
    };

    div()
        .w_full()
        .px(px(14.0))
        .py(px(7.0))
        .bg(p.card)
        .border_b_1()
        .border_color(p.border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(identity_box(
            if zh { "NRL 本机呼号" } else { "NRL Callsign" },
            callsign,
            p.nrl,
            p.nrl_soft,
        ))
        .child(stat_chip(
            if zh { "延迟" } else { "Latency" },
            format!("{} ms", if connected { s.latency_ms } else { 0 }),
            64.0,
        ))
        .child(stat_chip(
            if zh { "抖动" } else { "Jitter" },
            format!("{} ms", if connected { s.jitter_ms } else { 0 }),
            64.0,
        ))
        .child(stat_chip(
            if zh { "丢包" } else { "Loss" },
            format!("{:.1}%", if connected { s.packet_loss } else { 0.0 }),
            60.0,
        ))
        .child(stat_chip(
            if zh { "队列" } else { "Queue" },
            format!("{}", if connected { s.queued_frames } else { 0 }),
            50.0,
        ))
        .child(vu_db_box(
            s.rx_level,
            state.nrl_rx_peak,
            s.tx_level,
            state.nrl_tx_peak,
            p.fmo,
            p.nrl,
        ))
        .child(
            div().flex_1().min_w(px(260.0)).child(spectrum_topbar(
                "top-nrl-spec",
                AppMode::Nrl,
                &state.nrl_spectrum,
                state.spectrum_style,
                if is_tx { p.tx } else { p.nrl },
                zh,
                cx,
            )),
        )
}

fn render_fmo_bar(state: &AppState, cx: &mut Context<AppState>) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let f = &state.fmo;
    let is_tx = state.is_mode_tx(AppMode::Fmo);

    div()
        .w_full()
        .px(px(14.0))
        .py(px(7.0))
        .bg(p.card)
        .border_b_1()
        .border_color(p.border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(identity_box(
            if zh { "FMO 呼号" } else { "FMO Callsign" },
            if f.callsign.is_empty() {
                "-".into()
            } else {
                f.callsign.clone()
            },
            p.fmo,
            p.fmo_soft,
        ))
        .child(stat_chip(
            if zh { "延迟" } else { "Latency" },
            format!("{} ms", f.latency_ms),
            64.0,
        ))
        .child(stat_chip(
            if zh { "抖动" } else { "Jitter" },
            format!("{} ms", f.jitter_ms),
            64.0,
        ))
        .child(stat_chip(
            if zh { "丢包" } else { "Loss" },
            format!("{:.1}%", f.packet_loss),
            60.0,
        ))
        .child(stat_chip(
            if zh { "收/发帧" } else { "RX/TX" },
            format!("{}/{}", f.rx_frames, f.tx_frames),
            86.0,
        ))
        .child(vu_db_box(
            f.rx_level,
            state.fmo_rx_peak,
            f.tx_level,
            state.fmo_tx_peak,
            p.fmo,
            p.nrl,
        ))
        .child(
            div().flex_1().min_w(px(260.0)).child(spectrum_topbar(
                "top-fmo-spec",
                AppMode::Fmo,
                &state.fmo_spectrum,
                state.spectrum_style,
                if is_tx { p.tx } else { p.fmo },
                zh,
                cx,
            )),
        )
}

fn render_dmr_bar(state: &AppState, cx: &mut Context<AppState>) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let snap = &state.dmr_snapshot;
    let cfg = &snap.config;
    let connected = snap.connection == "connected";
    let is_tx = state.is_mode_tx(AppMode::Dmr);
    let callsign = if cfg.callsign.trim().is_empty() {
        "-".into()
    } else {
        cfg.callsign.clone()
    };

    div()
        .w_full()
        .px(px(14.0))
        .py(px(7.0))
        .bg(p.card)
        .border_b_1()
        .border_color(p.border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(identity_box(
            if zh { "DMR 呼号" } else { "DMR Callsign" },
            callsign,
            p.dmr,
            p.dmr_soft,
        ))
        .child(stat_chip(
            if zh { "延迟" } else { "Latency" },
            format!("{} ms", if connected { snap.latency_ms } else { 0 }),
            60.0,
        ))
        .child(stat_chip(
            if zh { "抖动" } else { "Jitter" },
            format!("{} ms", if connected { snap.jitter_ms } else { 0 }),
            60.0,
        ))
        .child(stat_chip(
            if zh { "丢包" } else { "Loss" },
            format!("{:.1}%", if connected { snap.packet_loss } else { 0.0 }),
            58.0,
        ))
        .child(stat_chip(
            if zh { "收/发帧" } else { "RX/TX" },
            format!("{}/{}", snap.rx_frames, snap.tx_frames),
            78.0,
        ))
        .child(vu_db_box(
            state.dmr_rx_level,
            state.dmr_rx_peak,
            state.dmr_tx_level,
            state.dmr_tx_peak,
            p.dmr,
            p.nrl,
        ))
        .child(
            div().flex_1().min_w(px(260.0)).child(spectrum_topbar(
                "top-dmr-spec",
                AppMode::Dmr,
                &state.dmr_spectrum,
                state.spectrum_style,
                if is_tx { p.tx } else { p.dmr },
                zh,
                cx,
            )),
        )
}

fn render_monitor_bar(state: &AppState, cx: &mut Context<AppState>) -> impl IntoElement + use<> {
    use std::sync::atomic::Ordering;

    let p = palette();
    let zh = state.zh();
    let mon = &state.monitor;
    let wall_accent: Hsla = p.wall;
    let wall_soft: Hsla = p.wall_soft;
    let active_count = mon.rooms.iter().filter(|r| r.active).count();
    let local_sub_count = mon.subscribed_keys.len();
    let audio_enabled = mon.audio_enabled.load(Ordering::Relaxed);
    let audio_live = audio_enabled && mon.audio_pulse_s > 0.0;

    let status_val = if local_sub_count > 0 {
        if zh {
            format!("收听 {local_sub_count} 房")
        } else {
            format!("{local_sub_count} Rooms")
        }
    } else if mon.connected {
        if zh {
            "大屏待机".into()
        } else {
            "Standby".into()
        }
    } else if zh {
        "未连接".into()
    } else {
        "Offline".into()
    };

    let (aud_dot, aud_text): (Hsla, &str) = if !audio_enabled {
        (
            p.text_muted,
            if zh { "监控音频已静音" } else { "Monitor Audio Muted" },
        )
    } else if audio_live {
        (
            p.ok,
            if zh { "监听音频输出中" } else { "Audio Live" },
        )
    } else {
        (
            wall_accent,
            if zh { "大屏收听待机" } else { "Standby" },
        )
    };

    div()
        .w_full()
        .px(px(14.0))
        .py(px(7.0))
        .bg(p.card)
        .border_b_1()
        .border_color(p.border)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(identity_box(
            if zh { "WALL 监听" } else { "WALL Monitor" },
            status_val,
            wall_accent,
            wall_soft,
        ))
        .child(stat_chip(
            if zh { "讲话中" } else { "Speaking" },
            format!("{active_count}"),
            58.0,
        ))
        .child(stat_chip(
            if zh { "收听中" } else { "Subs" },
            format!("{local_sub_count}/{}", mon.total_subs),
            64.0,
        ))
        .child(stat_chip(
            if zh { "在线设备" } else { "Devices" },
            format!("{}", mon.online_devices),
            68.0,
        ))
        .child(
            div()
                .flex_1()
                .min_w(px(185.0))
                .max_w(px(290.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(9.0))
                .bg(p.elevated)
                .border_1()
                .border_color(p.border_soft)
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .child(
                            div()
                                .w(px(20.0))
                                .text_size(px(10.0))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(p.text_muted)
                                .child("RX"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .child(vu_meter(mon.rx_level, mon.rx_peak, wall_accent, 8.0)),
                        )
                        .child(
                            div()
                                .w(px(54.0))
                                .flex_shrink_0()
                                .text_size(px(10.0))
                                .text_color(p.text_dim)
                                .child(format_db(mon.rx_level)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.0))
                        .child(
                            div()
                                .w(px(20.0))
                                .text_size(px(10.0))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(p.text_muted)
                                .child(if zh { "状态" } else { "AUD" }),
                        )
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(aud_dot),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(p.text_dim)
                                .child(aud_text),
                        ),
                ),
        )
        .child(
            div().flex_1().min_w(px(260.0)).child(spectrum_topbar(
                "top-wall-spec",
                AppMode::Monitor,
                &mon.spectrum,
                state.spectrum_style,
                wall_accent,
                zh,
                cx,
            )),
        )
}
