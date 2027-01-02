use std::collections::HashSet;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use nrl_core::recordings::RecordingItem;

use crate::state::{AppMode, AppState};
use crate::theme::{codec_colors, mode_rx_colors, palette};

fn protocol_to_mode(proto: &str) -> AppMode {
    match proto.trim().to_ascii_uppercase().as_str() {
        "WALL" | "MONITOR" => AppMode::Monitor,
        "FMO" => AppMode::Fmo,
        "DMR" => AppMode::Dmr,
        _ => AppMode::Nrl,
    }
}

pub fn mode_to_proto(mode: AppMode) -> &'static str {
    match mode {
        AppMode::Monitor => "WALL",
        AppMode::Fmo => "FMO",
        AppMode::Dmr => "DMR",
        _ => "NRL",
    }
}

pub fn recordings_for_mode(state: &AppState, mode: AppMode) -> Vec<RecordingItem> {
    let fp = mode_to_proto(mode);
    state
        .recordings
        .iter()
        .filter(|r| r.protocol.eq_ignore_ascii_case(fp))
        .cloned()
        .collect()
}

fn parse_hhmmss_secs(s: &str) -> Option<i32> {
    let t = s.trim();
    let mut parts = t.split(':');
    let h: i32 = parts.next()?.parse().ok()?;
    let m: i32 = parts.next()?.parse().ok()?;
    let sec: i32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(0..24).contains(&h) || !(0..60).contains(&m) || !(0..60).contains(&sec)
    {
        return None;
    }
    Some(h * 3600 + m * 60 + sec)
}

pub enum InlineDeleteAction {
    RecordingOnly(String),
    DmrCall { call_id: String, file_path: String },
    FmoQso { index: usize, file_path: String },
}

fn normalize_callsign_for_match(s: &str) -> String {
    let up = s.trim().to_ascii_uppercase();
    let stripped = up
        .split("·TS")
        .next()
        .unwrap_or(&up)
        .split("_TS")
        .next()
        .unwrap_or(&up);
    stripped
        .replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn callsign_matches(a: &str, b: &str) -> bool {
    let aa = normalize_callsign_for_match(a);
    let bb = normalize_callsign_for_match(b);
    if aa.is_empty() || bb.is_empty() {
        return false;
    }
    if aa == bb {
        return true;
    }
    let ab = aa.split('-').next().unwrap_or("");
    let bbase = bb.split('-').next().unwrap_or("");
    !ab.is_empty() && ab == bbase
}

pub fn match_recording_for_call<'a>(
    recs: &'a [RecordingItem],
    used: &mut HashSet<usize>,
    is_tx: bool,
    callsign: &str,
    hhmmss: &str,
) -> Option<(usize, &'a RecordingItem)> {
    let target_side = if is_tx { "self" } else { "remote" };
    let call_secs = parse_hhmmss_secs(hhmmss)?;
    let mut best: Option<(i32, usize)> = None;
    for (idx, r) in recs.iter().enumerate() {
        if used.contains(&idx) || r.side != target_side {
            continue;
        }
        if !callsign_matches(&r.callsign, callsign) {
            continue;
        }
        let Some(rec_secs) = parse_hhmmss_secs(&r.time) else {
            continue;
        };
        let raw_diff = (rec_secs - call_secs).abs();
        let diff = raw_diff.min(86_400 - raw_diff);
        if diff <= 30 && best.map(|(bd, _)| diff < bd).unwrap_or(true) {
            best = Some((diff, idx));
        }
    }
    let (_, idx) = best?;
    used.insert(idx);
    Some((idx, &recs[idx]))
}

pub fn render_recording_toolbar(
    state: &AppState,
    mode_filter: Option<AppMode>,
    count: usize,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let filter_proto = mode_filter.map(mode_to_proto);
    let rec_enabled = mode_filter
        .map(|m| state.is_mode_recording(m))
        .unwrap_or(true);
    let has_items = count > 0;
    let tag = filter_proto.unwrap_or("ALL");

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .flex_wrap()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when_some(mode_filter, |el, mode| {
                    let (m_fg, m_soft) = mode_rx_colors(mode);
                    el.child(
                        div()
                            .id(SharedString::from(format!("rec-toggle-{tag}")))
                            .px(px(8.0))
                            .py(px(3.5))
                            .rounded_full()
                            .cursor_pointer()
                            .border_1()
                            .bg(if rec_enabled { m_soft } else { p.elevated })
                            .border_color(if rec_enabled { m_fg } else { p.border_soft })
                            .text_size(px(10.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(if rec_enabled { m_fg } else { p.text_muted })
                            .whitespace_nowrap()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_mode_recording(mode, cx);
                            }))
                            .child(if rec_enabled {
                                if zh { "● 录音开" } else { "● REC ON" }
                            } else if zh {
                                "○ 录音关"
                            } else {
                                "○ REC OFF"
                            }),
                    )
                })
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(p.text_muted)
                        .whitespace_nowrap()
                        .child(if zh {
                            format!("{count} 条记录")
                        } else {
                            format!("{count} items")
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .child(
                    div()
                        .id(SharedString::from(format!("rec-dir-{tag}")))
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .bg(p.elevated)
                        .border_1()
                        .border_color(p.border_soft)
                        .text_size(px(10.0))
                        .text_color(p.text_dim)
                        .whitespace_nowrap()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_recordings_folder(cx);
                        }))
                        .child(if zh { "目录" } else { "Folder" }),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("rec-ref-{tag}")))
                        .px(px(7.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .bg(p.elevated)
                        .border_1()
                        .border_color(p.border_soft)
                        .text_size(px(10.0))
                        .text_color(p.text_dim)
                        .whitespace_nowrap()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_recordings(cx);
                        }))
                        .child(if zh { "刷新" } else { "Refresh" }),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("rec-clr-{tag}")))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .border_1()
                        .bg(if has_items { p.tx_soft } else { p.card })
                        .border_color(if has_items { p.tx } else { p.border_soft })
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if has_items { p.tx } else { p.text_muted })
                        .whitespace_nowrap()
                        .when(has_items, |el| el.cursor_pointer())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if has_items {
                                this.delete_all_recordings(mode_filter, cx);
                            }
                        }))
                        .child(if zh { "全部删除" } else { "Delete All" }),
                ),
        )
}

pub fn render_waveform_strip(
    waveform: &[f32],
    max_h: f32,
    color: Hsla,
    is_playing: bool,
) -> Option<impl IntoElement + use<>> {
    if waveform.is_empty() || !waveform.iter().any(|&v| v > 0.08) {
        return None;
    }
    let peak = waveform.iter().copied().fold(0.1_f32, f32::max);
    let bars: Vec<f32> = waveform
        .iter()
        .take(36)
        .map(|&v| ((v / peak).clamp(0.0, 1.0).powf(0.75) * max_h).max(2.0))
        .collect();
    Some(
        div()
            .w_full()
            .h(px(max_h))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .children(bars.into_iter().map(move |h| {
                div()
                    .flex_1()
                    .h(px(h))
                    .rounded(px(1.0))
                    .bg(color)
                    .opacity(if is_playing { 0.95 } else { 0.6 })
            })),
    )
}

pub fn render_recording_card(
    item: RecordingItem,
    idx: usize,
    id_prefix: &'static str,
    playing_path: Option<&str>,
    hovered_id: Option<&str>,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let is_tx = item.side == "self";
    let has_audio = !item.file_path.trim().is_empty();
    let is_playing = has_audio && playing_path == Some(item.file_path.as_str());
    let is_hovered = hovered_id == Some(item.id.as_str());
    let mode = protocol_to_mode(&item.protocol);
    let (rx_fg, rx_soft) = mode_rx_colors(mode);
    let (dir_fg, dir_bg): (Hsla, Hsla) = if is_tx {
        (p.tx, p.tx_soft)
    } else {
        (p.ok, p.ok_soft)
    };
    let call_fg: Hsla = if is_tx { p.tx } else { rx_fg };
    let (accent_fg, accent_soft): (Hsla, Hsla) = if is_tx {
        (p.tx, p.tx_soft)
    } else {
        (rx_fg, rx_soft)
    };
    let hover_key = item.id.clone();
    let fp_play = item.file_path.clone();
    let del_id = item.id.clone();
    let kb = (item.size_bytes as f64 / 1024.0).max(0.1);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let ts_label = if item.date == today || item.date.is_empty() {
        item.time.clone()
    } else {
        format!("{} {}", item.date, item.time)
    };
    let badge_trimmed = item.badge.trim().to_string();
    let is_uid_badge = badge_trimmed.to_ascii_uppercase().starts_with("UID");
    let is_trailing_badge = is_uid_badge
        || (mode == AppMode::Nrl && !badge_trimmed.is_empty() && !badge_trimmed.starts_with('#'));
    let tag_pill: Option<String> = if !is_trailing_badge && !badge_trimmed.is_empty() {
        Some(badge_trimmed.clone())
    } else if id_prefix == "rec-all" || mode == AppMode::Monitor {
        Some(
            match mode {
                AppMode::Monitor => if zh { "大屏" } else { "WALL" },
                AppMode::Fmo => "FMO",
                AppMode::Dmr => "DMR",
                _ => "NRL",
            }
            .to_string(),
        )
    } else if mode == AppMode::Fmo {
        Some("FMO".to_string())
    } else {
        None
    };
    let codec_display = if !item.codec.trim().is_empty() {
        item.codec.trim().to_string()
    } else {
        match mode {
            AppMode::Fmo => "ADPCM".to_string(),
            AppMode::Dmr => "AMBE+".to_string(),
            _ => "OPUS".to_string(),
        }
    };
    let (c_fg, c_bg, c_bd) = codec_colors(&codec_display);
    let wf_el = if has_audio {
        render_waveform_strip(&item.waveform, 12.0, accent_fg, is_playing)
    } else {
        None
    };

    div()
        .id(SharedString::from(format!("{id_prefix}-card-{idx}")))
        .w_full()
        .flex_shrink_0()
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(9.0))
        .bg(if is_playing {
            accent_soft
        } else if is_tx {
            p.tx_soft
        } else {
            p.elevated
        })
        .border_1()
        .border_color(if is_playing || is_hovered {
            accent_fg
        } else if is_tx {
            p.tx
        } else {
            p.border_soft
        })
        .flex()
        .flex_col()
        .gap(px(4.0))
        .on_hover(cx.listener(move |this, &is_hov, _, cx| {
            if is_hov {
                if this.hovered_recording_id.as_deref() != Some(hover_key.as_str()) {
                    this.hovered_recording_id = Some(hover_key.clone());
                    cx.notify();
                }
            } else if this.hovered_recording_id.as_deref() == Some(hover_key.as_str()) {
                this.hovered_recording_id = None;
                cx.notify();
            }
        }))
        // Row 1: Direction + Channel/Mode pill + 15px bold Callsign + optional UID badge | Timestamp
        .child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(dir_bg)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(dir_fg)
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .child(if is_tx {
                                    if zh { "发射" } else { "TX" }
                                } else if zh {
                                    "接收"
                                } else {
                                    "RX"
                                }),
                        )
                        .when_some(tag_pill, |el, lbl| {
                            el.child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(rx_soft)
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rx_fg)
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .child(lbl),
                            )
                        })
                        .child(
                            div()
                                .text_size(px(15.0))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(call_fg)
                                .whitespace_nowrap()
                                .truncate()
                                .child(item.callsign),
                        )
                        .when(is_trailing_badge, |el| {
                            el.child(
                                div()
                                    .max_w(px(140.0))
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(p.border_soft)
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_uid_badge { rx_fg } else { p.text_dim })
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .truncate()
                                    .child(badge_trimmed),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(p.text_muted)
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .child(ts_label),
                ),
        )
        // Row 2: Channel/Server + Codec pill + Duration/KB | hover-only Play/Stop + Delete
        .child(
            div()
                .h(px(22.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .when(!item.channel.trim().is_empty(), |el| {
                            el.child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(p.text_dim)
                                    .whitespace_nowrap()
                                    .truncate()
                                    .child(item.channel),
                            )
                        })
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(0.5))
                                .rounded(px(4.0))
                                .bg(c_bg)
                                .border_1()
                                .border_color(c_bd)
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c_fg)
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .child(codec_display),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(if is_playing { accent_fg } else { p.text_muted })
                                .font_weight(if is_playing {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .child(if is_playing {
                                    if zh {
                                        format!("播放中 · {:.1}s", item.duration_sec)
                                    } else {
                                        format!("Playing · {:.1}s", item.duration_sec)
                                    }
                                } else if has_audio {
                                    format!("{:.1}s · {:.0} KB", item.duration_sec, kb)
                                } else {
                                    format!("{:.1}s", item.duration_sec)
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .flex_shrink_0()
                        .when(has_audio && (is_hovered || is_playing), |el| {
                            el.child(
                                div()
                                    .id(SharedString::from(format!("{id_prefix}-play-{idx}")))
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(if is_playing { accent_fg } else { p.card })
                                    .border_1()
                                    .border_color(if is_playing { accent_fg } else { p.border_soft })
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_playing {
                                        gpui_kit::rgb(if p.is_light { 0xffffff } else { 0x061019 })
                                            .into()
                                    } else {
                                        p.text
                                    })
                                    .whitespace_nowrap()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.play_or_stop_recording(fp_play.clone(), cx);
                                    }))
                                    .child(if is_playing {
                                        if zh { "■ 停止" } else { "■ Stop" }
                                    } else if zh {
                                        "▶ 播放"
                                    } else {
                                        "▶ Play"
                                    }),
                            )
                        })
                        .when(is_hovered, |el| {
                            el.child(
                                div()
                                    .id(SharedString::from(format!("{id_prefix}-del-{idx}")))
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(p.tx_soft)
                                    .border_1()
                                    .border_color(p.tx)
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.tx)
                                    .whitespace_nowrap()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.delete_recording(del_id.clone(), cx);
                                    }))
                                    .child(if zh { "删除" } else { "Del" }),
                            )
                        }),
                ),
        )
        // Row 3: Rich detail line (NRL server / FMO APRS geo + rig / WALL server)
        .when(!item.detail.trim().is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(10.5))
                    .text_color(p.text_muted)
                    .whitespace_nowrap()
                    .truncate()
                    .child(item.detail),
            )
        })
        // Row 4: Normalized waveform strip (only when clip has real signal)
        .when_some(wf_el, |el, wf| el.child(wf))
}

#[allow(clippy::too_many_arguments)]
pub fn render_inline_recording_bar(
    rec: &RecordingItem,
    idx: usize,
    id_prefix: &'static str,
    playing_path: Option<&str>,
    is_hovered: bool,
    accent: Hsla,
    soft: Hsla,
    zh: bool,
    delete_action: InlineDeleteAction,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let is_playing = playing_path == Some(rec.file_path.as_str());
    let kb = (rec.size_bytes as f64 / 1024.0).max(0.1);
    let fp_play = rec.file_path.clone();

    let wf_el = render_waveform_strip(&rec.waveform, 12.0, accent, is_playing);

    div()
        .w_full()
        .mt(px(3.0))
        .pt(px(5.0))
        .border_t_1()
        .border_color(p.border_soft)
        .flex()
        .flex_col()
        .gap(px(4.0))
        .when_some(wf_el, |el, wf| el.child(wf))
        .child(
            div()
                .h(px(22.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .px(px(5.0))
                        .py(px(1.0))
                        .rounded(px(4.0))
                        .bg(if is_playing { soft } else { p.card })
                        .text_size(px(9.5))
                        .font_weight(if is_playing {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if is_playing { accent } else { p.text_muted })
                        .whitespace_nowrap()
                        .child(if is_playing {
                            if zh {
                                format!("播放中 · {:.0} KB", kb)
                            } else {
                                format!("Playing · {:.0} KB", kb)
                            }
                        } else {
                            format!("WAV · {:.0} KB", kb)
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .when(is_hovered || is_playing, |el| {
                            el.child(
                                div()
                                    .id(SharedString::from(format!("{id_prefix}-play-{idx}")))
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(if is_playing { accent } else { p.card })
                                    .border_1()
                                    .border_color(if is_playing { accent } else { p.border_soft })
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_playing {
                                        gpui_kit::rgb(if p.is_light { 0xffffff } else { 0x061019 })
                                            .into()
                                    } else {
                                        p.text
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.play_or_stop_recording(fp_play.clone(), cx);
                                    }))
                                    .child(if is_playing {
                                        if zh { "■ 停止" } else { "■ Stop" }
                                    } else if zh {
                                        "▶ 播放"
                                    } else {
                                        "▶ Play"
                                    }),
                            )
                        })
                        .when(is_hovered, |el| {
                            el.child(
                                div()
                                    .id(SharedString::from(format!("{id_prefix}-del-{idx}")))
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(p.tx_soft)
                                    .border_1()
                                    .border_color(p.tx)
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.tx)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        match &delete_action {
                                            InlineDeleteAction::RecordingOnly(fp) => {
                                                this.delete_recording(fp.clone(), cx);
                                            }
                                            InlineDeleteAction::DmrCall { call_id, file_path } => {
                                                this.dmr_delete_call(
                                                    call_id.clone(),
                                                    Some(file_path.clone()),
                                                    cx,
                                                );
                                            }
                                            InlineDeleteAction::FmoQso { index, file_path } => {
                                                this.fmo_delete_qso(
                                                    *index,
                                                    Some(file_path.clone()),
                                                    cx,
                                                );
                                            }
                                        }
                                    }))
                                    .child(if zh { "删除" } else { "Del" }),
                            )
                        }),
                ),
        )
}

pub fn render_recordings_panel(
    state: &AppState,
    mode_filter: Option<AppMode>,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let filter_proto = mode_filter.map(mode_to_proto);
    let rec_enabled = mode_filter
        .map(|m| state.is_mode_recording(m))
        .unwrap_or(true);

    let items: Vec<_> = state
        .recordings
        .iter()
        .filter(|r| match filter_proto {
            Some(fp) => r.protocol.eq_ignore_ascii_case(fp),
            None => true,
        })
        .cloned()
        .collect();
    let count = items.len();
    let playing_path = state.playing_recording_path.clone();
    let hovered_id = state.hovered_recording_id.clone();

    let (scroll_id, card_prefix) = match mode_filter {
        Some(AppMode::Nrl) => ("rec-scroll-nrl", "rec-nrl"),
        Some(AppMode::Monitor) => ("rec-scroll-wall", "rec-wall"),
        Some(AppMode::Fmo) => ("rec-scroll-fmo", "rec-fmo"),
        Some(AppMode::Dmr) => ("rec-scroll-dmr", "rec-dmr"),
        _ => ("rec-scroll-all", "rec-all"),
    };

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(render_recording_toolbar(state, mode_filter, count, cx))
        .child(
            div()
                .id(scroll_id)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .when(items.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_shrink_0()
                            .p(px(14.0))
                            .rounded(px(10.0))
                            .bg(p.elevated)
                            .border_1()
                            .border_color(p.border_soft)
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(if rec_enabled {
                                if zh {
                                    "暂无通话记录。通话结束后会自动保存在这里。"
                                } else {
                                    "No call records yet. Completed calls will appear here."
                                }
                            } else if zh {
                                "当前模式录音已关闭，点击上方「录音关」即可开启。"
                            } else {
                                "Recording is disabled for this mode. Click REC OFF to enable."
                            }),
                    )
                })
                .children(items.into_iter().enumerate().map(|(i, item)| {
                    render_recording_card(
                        item,
                        i,
                        card_prefix,
                        playing_path.as_deref(),
                        hovered_id.as_deref(),
                        zh,
                        cx,
                    )
                })),
        )
}
