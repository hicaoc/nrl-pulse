use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use nrl_core::dmr::state::DmrActiveCall;

use crate::state::{AppMode, AppState, DmrTab, SettingsTab, short_id};
use crate::theme::{codec_colors, palette};
use crate::widgets::hybrid_ptt::render_ptt_dock;
use crate::widgets::recordings::{
    match_recording_for_call, recordings_for_mode, render_recording_toolbar,
    render_waveform_strip,
};
use crate::widgets::vu_meter::vu_meter;

fn format_tg_label(id: u32, name: &str) -> String {
    if name.trim().is_empty() {
        format!("TG {id}")
    } else {
        format!("{} (TG {id})", name.trim())
    }
}

fn parse_dmr_recording_meta(raw: &str) -> (String, Option<u8>, Option<u32>) {
    let mut slot: Option<u8> = None;
    let mut tg_id: Option<u32> = None;
    let mut prefix: Vec<String> = Vec::new();
    for tok in raw.split(['·', '_']) {
        let t = tok.trim();
        if t.is_empty() {
            continue;
        }
        let u = t.to_ascii_uppercase();
        if u == "TS1" {
            slot = Some(1);
        } else if u == "TS2" {
            slot = Some(2);
        } else if let Some(rest) = u.strip_prefix("TG") {
            if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
                tg_id = rest.parse::<u32>().ok();
                continue;
            }
            if slot.is_none() && tg_id.is_none() {
                prefix.push(t.to_string());
            }
        } else if slot.is_none() && tg_id.is_none() {
            prefix.push(t.to_string());
        }
    }
    let speaker = if prefix.len() == 2
        && prefix[0].eq_ignore_ascii_case("DMR")
        && prefix[1].bytes().all(|b| b.is_ascii_digit())
    {
        format!("DMR {}", prefix[1])
    } else if !prefix.is_empty() {
        prefix.join(" ")
    } else {
        raw.trim().to_string()
    };
    (speaker, slot, tg_id)
}

struct UnifiedDmrCall {
    hover_key: String,
    dmr_call_id: Option<String>,
    is_tx: bool,
    slot: Option<u8>,
    speaker: String,
    source_id: u32,
    name: String,
    location: String,
    tg_label: String,
    codec: String,
    duration_sec: f64,
    time_label: String,
    jitter_ms: u32,
    packet_loss: f32,
    audio: Option<nrl_core::recordings::RecordingItem>,
    sort_key: (String, String),
}

fn resolve_tg_name(cfg: &nrl_core::dmr::DmrConfig, id: u32, fallback: &str) -> String {
    if !fallback.trim().is_empty() {
        return fallback.trim().to_string();
    }
    if id == cfg.slot1_talkgroup && !cfg.slot1_name.trim().is_empty() {
        return cfg.slot1_name.trim().to_string();
    }
    if id == cfg.slot2_talkgroup && !cfg.slot2_name.trim().is_empty() {
        return cfg.slot2_name.trim().to_string();
    }
    cfg.favorite_talkgroups
        .iter()
        .find(|t| t.id == id && !t.name.trim().is_empty())
        .map(|t| t.name.trim().to_string())
        .unwrap_or_default()
}

pub fn render_dmr_view(
    state: &AppState,
    tg_input: &Entity<InputState>,
    tg_name_input: &Entity<InputState>,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    let zh = state.zh();
    let snap = &state.dmr_snapshot;
    let cfg = &snap.config;
    let connected = snap.connection == "connected";
    let busy_conn = matches!(
        snap.connection.as_str(),
        "connecting" | "authenticating" | "configuring" | "reconnecting"
    );
    let active_slot = if cfg.slot == 1 { 1 } else { 2 };
    let active_tg = if active_slot == 1 {
        cfg.slot1_talkgroup
    } else {
        cfg.slot2_talkgroup
    };
    let is_tx = state.is_mode_tx(AppMode::Dmr);
    let network_label = state
        .dmr_presets
        .iter()
        .find(|x| x.id == cfg.network_type)
        .map(|x| x.display_name.clone())
        .unwrap_or_else(|| cfg.network_type.to_uppercase());

    // Unified 2-column desktop layout matching NRL & FMO
    // (Identity, Slot/TG stats, dB meters, and 6-style waveform live in topbar.rs)
    div()
        .size_full()
        .flex()
        .flex_row()
        .gap(px(12.0))
        .p(px(12.0))
        // LEFT COLUMN (~60%): Link & Server Stage + TS1/TS2 + PTT Dock + Favorite TGs
        .child(
            div()
                .flex_1()
                .min_w(px(440.0))
                .h_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                // DMR Main Stage & Server Card
                .child(
                    div()
                        .w_full()
                        .p(px(16.0))
                        .rounded(px(16.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(if is_tx { p.tx } else { p.border })
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        // Header row: Connection toggle + quick controls
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("dmr-conn-btn")
                                                .px(px(12.0))
                                                .py(px(5.0))
                                                .rounded_full()
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .bg(if connected {
                                                    p.ok_soft
                                                } else if busy_conn {
                                                    p.warn_soft
                                                } else {
                                                    p.elevated
                                                })
                                                .border_1()
                                                .border_color(if connected {
                                                    p.ok
                                                } else if busy_conn {
                                                    p.warn
                                                } else {
                                                    p.border
                                                })
                                                .text_color(if connected {
                                                    p.ok
                                                } else if busy_conn {
                                                    p.warn
                                                } else {
                                                    p.text_dim
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if this.dmr_snapshot.connection == "connected"
                                                        || matches!(
                                                            this.dmr_snapshot.connection.as_str(),
                                                            "connecting"
                                                                | "authenticating"
                                                                | "configuring"
                                                                | "reconnecting"
                                                        )
                                                    {
                                                        this.disconnect_dmr(cx);
                                                    } else {
                                                        this.connect_dmr(cx);
                                                    }
                                                }))
                                                .child(if connected {
                                                    if zh { "● DMR 已连接" } else { "● DMR Online" }
                                                } else if busy_conn {
                                                    if zh { "◐ 连接中 (点击取消)" } else { "◐ Connecting (Cancel)" }
                                                } else if zh {
                                                    "○ 点击连接 DMR"
                                                } else {
                                                    "○ Connect DMR"
                                                }),
                                        )
                                        .child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .rounded(px(6.0))
                                                .bg(p.dmr_soft)
                                                .text_size(px(11.0))
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .text_color(p.dmr)
                                                .child(network_label.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(
                                            div()
                                                .id("dmr-dual-btn")
                                                .px(px(9.0))
                                                .py(px(4.0))
                                                .rounded(px(7.0))
                                                .cursor_pointer()
                                                .text_xs()
                                                .bg(if cfg.dual_slot_monitor {
                                                    p.dmr_soft
                                                } else {
                                                    p.elevated
                                                })
                                                .border_1()
                                                .border_color(if cfg.dual_slot_monitor {
                                                    p.dmr
                                                } else {
                                                    p.border_soft
                                                })
                                                .text_color(if cfg.dual_slot_monitor {
                                                    p.dmr
                                                } else {
                                                    p.text_dim
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.dmr_toggle_dual_slot(cx);
                                                }))
                                                .child(if zh { "双时隙" } else { "Dual TS" }),
                                        )
                                        .child(
                                            div()
                                                .id("dmr-mute-btn")
                                                .px(px(9.0))
                                                .py(px(4.0))
                                                .rounded(px(7.0))
                                                .cursor_pointer()
                                                .text_xs()
                                                .bg(if !cfg.rx_play {
                                                    p.warn_soft
                                                } else {
                                                    p.elevated
                                                })
                                                .border_1()
                                                .border_color(if !cfg.rx_play {
                                                    p.warn
                                                } else {
                                                    p.border_soft
                                                })
                                                .text_color(if !cfg.rx_play {
                                                    p.warn
                                                } else {
                                                    p.text_dim
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.dmr_toggle_rx_play(cx);
                                                }))
                                                .child(if cfg.rx_play {
                                                    if zh { "静音" } else { "Mute" }
                                                } else if zh {
                                                    "已静音"
                                                } else {
                                                    "Muted"
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id("dmr-settings-btn")
                                                .px(px(9.0))
                                                .py(px(4.0))
                                                .rounded(px(7.0))
                                                .cursor_pointer()
                                                .text_xs()
                                                .bg(p.elevated)
                                                .border_1()
                                                .border_color(p.border_soft)
                                                .text_color(p.text_dim)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.settings_tab = SettingsTab::Dmr;
                                                    this.show_settings_modal = true;
                                                    cx.notify();
                                                }))
                                                .child(if zh { "参数设置" } else { "Settings" }),
                                        ),
                                ),
                        )
                        // Relocated Server & Identity Info Strip
                        .child(
                            div()
                                .px(px(10.0))
                                .py(px(7.0))
                                .rounded(px(9.0))
                                .bg(p.elevated)
                                .border_1()
                                .border_color(p.border_soft)
                                .flex()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(10.0))
                                        .text_xs()
                                        .child(
                                            div()
                                                .text_color(p.text_muted)
                                                .child(if zh { "服务器:" } else { "Server:" }),
                                        )
                                        .child(
                                            div()
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .text_color(p.text)
                                                .child(format!("{}:{}", cfg.server, cfg.port)),
                                        )
                                        .when(cfg.dmr_id > 0, |el| {
                                            el.child(
                                                div()
                                                    .px(px(7.0))
                                                    .py(px(1.0))
                                                    .rounded_full()
                                                    .bg(p.card)
                                                    .text_size(px(11.0))
                                                    .text_color(p.dmr)
                                                    .child(format!(
                                                        "ID {} → {}",
                                                        cfg.dmr_id, snap.computed_essid
                                                    )),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.text_muted)
                                        .child(format!(
                                            "{} · CC{} · {}",
                                            snap.connection, cfg.color_code, network_label
                                        )),
                                ),
                        )
                        // Inline error banner
                        .when(!state.dmr_error.is_empty() || snap.last_error.is_some(), |el| {
                            el.child(
                                div()
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .bg(p.tx_soft)
                                    .border_1()
                                    .border_color(p.tx)
                                    .text_xs()
                                    .text_color(p.tx)
                                    .child(if !state.dmr_error.is_empty() {
                                        state.dmr_error.clone()
                                    } else {
                                        snap.last_error.clone().unwrap_or_default()
                                    }),
                            )
                        })
                        // Dual-Slot TS1 / TS2 cards (unified RX/TX call + actual incoming TG display)
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(10.0))
                                .child(slot_card(
                                    1,
                                    cfg,
                                    cfg.slot1_talkgroup,
                                    &resolve_tg_name(cfg, cfg.slot1_talkgroup, &cfg.slot1_name),
                                    active_slot == 1,
                                    connected,
                                    is_tx && active_slot == 1,
                                    snap.active_slot1.as_ref(),
                                    if is_tx && active_slot == 1 {
                                        state.dmr_tx_level
                                    } else {
                                        state.dmr_rx_slot1
                                    },
                                    p.fmo,
                                    p.fmo_soft,
                                    zh,
                                    cx,
                                ))
                                .child(slot_card(
                                    2,
                                    cfg,
                                    cfg.slot2_talkgroup,
                                    &resolve_tg_name(cfg, cfg.slot2_talkgroup, &cfg.slot2_name),
                                    active_slot == 2,
                                    connected,
                                    is_tx && active_slot == 2,
                                    snap.active_slot2.as_ref(),
                                    if is_tx && active_slot == 2 {
                                        state.dmr_tx_level
                                    } else {
                                        state.dmr_rx_slot2
                                    },
                                    p.dmr,
                                    p.dmr_soft,
                                    zh,
                                    cx,
                                )),
                        )
                        // Compact desktop DMR Hybrid PTT dock
                        .child(render_ptt_dock(
                            "dmr-ptt-main",
                            "dmr",
                            is_tx,
                            connected,
                            p.dmr,
                            if is_tx {
                                format!(
                                    "{} (TS{} · TG{})",
                                    if zh { "正在发射" } else { "Transmitting" },
                                    active_slot,
                                    active_tg
                                )
                            } else if connected {
                                format!(
                                    "{} · TS{} · TG{}",
                                    if zh { "就绪" } else { "Ready" },
                                    active_slot,
                                    active_tg
                                )
                            } else if zh {
                                "请先连接 DMR 服务器".into()
                            } else {
                                "Connect DMR first".into()
                            },
                            format!(
                                "{} {}",
                                if zh { "快捷键" } else { "Hotkey" },
                                state.config.ptt_key
                            ),
                            state.dmr_tx_level,
                            if zh {
                                "按住发射 / 轻按锁定".into()
                            } else {
                                "Hold to TX / Tap Lock".into()
                            },
                            if zh {
                                "发射中 · 轻按结束".into()
                            } else {
                                "TX ON AIR · Stop".into()
                            },
                            cx,
                        )),
                )
                // Bottom Favorite Talk Groups card
                .child(
                    div()
                        .flex_1()
                        .min_h(px(160.0))
                        .p(px(12.0))
                        .rounded(px(14.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(p.dmr)
                                .child(format!(
                                    "{} (TS{})",
                                    if zh {
                                        "常用 Talk Group · 点击切入"
                                    } else {
                                        "Favorite TGs"
                                    },
                                    active_slot
                                )),
                        )
                        .child(
                            div()
                                .id("dmr-fav-scroll")
                                .flex_1()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .children(cfg.favorite_talkgroups.iter().enumerate().map(
                                    |(i, tg)| {
                                        let active = tg.id == active_tg;
                                        let tg_id = tg.id;
                                        let tg_name = tg.name.clone();
                                        let tg_name_for_edit = tg.name.clone();
                                        let is_editing = state.dmr_editing_tg_id == Some(tg_id);
                                        let is_hovered = state.hovered_dmr_tg_id == Some(tg_id);
                                        let tg_in_edit = tg_input.clone();
                                        let tg_name_in_edit = tg_name_input.clone();
                                        div()
                                            .id(short_id("dmr-tg", i))
                                            .h(px(34.0))
                                            .flex_shrink_0()
                                            .px(px(10.0))
                                            .rounded(px(9.0))
                                            .cursor_pointer()
                                            .flex()
                                            .justify_between()
                                            .items_center()
                                            .gap(px(8.0))
                                            .bg(if active { p.dmr_soft } else { p.elevated })
                                            .border_1()
                                            .border_color(if is_editing {
                                                p.nrl
                                            } else if active || is_hovered {
                                                p.dmr
                                            } else {
                                                p.border_soft
                                            })
                                            .on_hover(cx.listener(move |this, &is_hov, _, cx| {
                                                if is_hov {
                                                    if this.hovered_dmr_tg_id != Some(tg_id) {
                                                        this.hovered_dmr_tg_id = Some(tg_id);
                                                        cx.notify();
                                                    }
                                                } else if this.hovered_dmr_tg_id == Some(tg_id) {
                                                    this.hovered_dmr_tg_id = None;
                                                    cx.notify();
                                                }
                                            }))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let slot = if this.dmr_snapshot.config.slot == 1 {
                                                    1
                                                } else {
                                                    2
                                                };
                                                this.dmr_set_tg(
                                                    slot,
                                                    tg_id,
                                                    tg_name.clone(),
                                                    false,
                                                    cx,
                                                );
                                            }))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                                            .text_color(p.text)
                                                            .whitespace_nowrap()
                                                            .truncate()
                                                            .child(if tg.name.is_empty() {
                                                                format!("TG {}", tg.id)
                                                            } else {
                                                                format!("{} (TG {})", tg.name, tg.id)
                                                            }),
                                                    )
                                                    .when(is_editing, |el| {
                                                        el.child(
                                                            div()
                                                                .px(px(5.0))
                                                                .py(px(1.0))
                                                                .rounded(px(4.0))
                                                                .bg(p.nrl_soft)
                                                                .text_size(px(9.5))
                                                                .text_color(p.nrl)
                                                                .flex_shrink_0()
                                                                .child(if zh {
                                                                    "编辑中"
                                                                } else {
                                                                    "Editing"
                                                                }),
                                                        )
                                                    }),
                                            )
                                            .when(is_hovered, |el| {
                                                el.child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(4.0))
                                                        .flex_shrink_0()
                                                        .child(
                                                            div()
                                                                .id(short_id("dmr-tg-edit", i))
                                                                .px(px(6.0))
                                                                .py(px(2.0))
                                                                .rounded(px(5.0))
                                                                .bg(p.card)
                                                                .border_1()
                                                                .border_color(p.border_soft)
                                                                .text_size(px(10.0))
                                                                .text_color(p.text_dim)
                                                                .on_click(cx.listener(
                                                                    move |this, _, window, cx| {
                                                                        cx.stop_propagation();
                                                                        this.dmr_editing_tg_id =
                                                                            Some(tg_id);
                                                                        tg_in_edit.update(
                                                                            cx,
                                                                            |s, cx| {
                                                                                s.set_value(
                                                                                    tg_id.to_string(),
                                                                                    window,
                                                                                    cx,
                                                                                )
                                                                            },
                                                                        );
                                                                        tg_name_in_edit.update(
                                                                            cx,
                                                                            |s, cx| {
                                                                                s.set_value(
                                                                                    tg_name_for_edit
                                                                                        .clone(),
                                                                                    window,
                                                                                    cx,
                                                                                )
                                                                            },
                                                                        );
                                                                        cx.notify();
                                                                    },
                                                                ))
                                                                .child(if zh { "编辑" } else { "Edit" }),
                                                        )
                                                        .child(
                                                            div()
                                                                .id(short_id("dmr-tg-del", i))
                                                                .px(px(6.0))
                                                                .py(px(2.0))
                                                                .rounded(px(5.0))
                                                                .bg(p.card)
                                                                .border_1()
                                                                .border_color(p.border_soft)
                                                                .text_size(px(10.0))
                                                                .text_color(p.tx)
                                                                .on_click(cx.listener(
                                                                    move |this, _, _, cx| {
                                                                        cx.stop_propagation();
                                                                        this.dmr_delete_favorite(
                                                                            tg_id, cx,
                                                                        );
                                                                    },
                                                                ))
                                                                .child(if zh { "删除" } else { "×" }),
                                                        ),
                                                )
                                            })
                                    },
                                )),
                        )
                        .child({
                            let editing_id = state.dmr_editing_tg_id;
                            let tg_in_save = tg_input.clone();
                            let tg_name_in_save = tg_name_input.clone();
                            let tg_in_add = tg_input.clone();
                            let tg_name_in_add = tg_name_input.clone();
                            let tg_in_cancel = tg_input.clone();
                            let tg_name_in_cancel = tg_name_input.clone();
                            let tg_in_set = tg_input.clone();
                            let tg_name_in_set = tg_name_input.clone();
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(div().w(px(108.0)).flex_shrink_0().child(Input::new(tg_input)))
                                .child(div().flex_1().min_w(px(80.0)).child(Input::new(tg_name_input)))
                                .when(editing_id.is_some(), |el| {
                                    el.child(
                                        div()
                                            .id("dmr-save-fav")
                                            .px(px(12.0))
                                            .h(px(34.0))
                                            .flex_shrink_0()
                                            .rounded(px(8.0))
                                            .bg(p.dmr)
                                            .text_color(gpui_kit::rgb(0x061019))
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                let raw = tg_in_save.read(cx).value().to_string();
                                                let digits: String = raw
                                                    .chars()
                                                    .filter(|c| c.is_ascii_digit())
                                                    .collect();
                                                let nm = tg_name_in_save
                                                    .read(cx)
                                                    .value()
                                                    .to_string();
                                                if let Ok(id) = digits.parse::<u32>() {
                                                    this.dmr_save_favorite(editing_id, id, nm, cx);
                                                    tg_in_save.update(cx, |s, cx| {
                                                        s.set_value("", window, cx)
                                                    });
                                                    tg_name_in_save.update(cx, |s, cx| {
                                                        s.set_value("", window, cx)
                                                    });
                                                } else {
                                                    this.set_toast(
                                                        this.tr(
                                                            "请输入有效的 TG 号码",
                                                            "Enter a valid TG ID",
                                                        )
                                                        .to_string(),
                                                        true,
                                                        cx,
                                                    );
                                                }
                                            }))
                                            .child(if zh { "保存" } else { "Save" }),
                                    )
                                    .child(
                                        div()
                                            .id("dmr-cancel-fav")
                                            .px(px(10.0))
                                            .h(px(34.0))
                                            .flex_shrink_0()
                                            .rounded(px(8.0))
                                            .bg(p.elevated)
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .text_color(p.text_dim)
                                            .text_xs()
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.dmr_editing_tg_id = None;
                                                tg_in_cancel.update(cx, |s, cx| {
                                                    s.set_value("", window, cx)
                                                });
                                                tg_name_in_cancel.update(cx, |s, cx| {
                                                    s.set_value("", window, cx)
                                                });
                                                cx.notify();
                                            }))
                                            .child(if zh { "取消" } else { "Cancel" }),
                                    )
                                })
                                .when(editing_id.is_none(), |el| {
                                    el.child(
                                        div()
                                            .id("dmr-add-fav")
                                            .px(px(10.0))
                                            .h(px(34.0))
                                            .flex_shrink_0()
                                            .rounded(px(8.0))
                                            .bg(p.dmr_soft)
                                            .border_1()
                                            .border_color(p.dmr)
                                            .text_color(p.dmr)
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                let raw = tg_in_add.read(cx).value().to_string();
                                                let digits: String = raw
                                                    .chars()
                                                    .filter(|c| c.is_ascii_digit())
                                                    .collect();
                                                let nm = tg_name_in_add
                                                    .read(cx)
                                                    .value()
                                                    .to_string();
                                                if let Ok(id) = digits.parse::<u32>() {
                                                    this.dmr_save_favorite(None, id, nm, cx);
                                                    tg_in_add.update(cx, |s, cx| {
                                                        s.set_value("", window, cx)
                                                    });
                                                    tg_name_in_add.update(cx, |s, cx| {
                                                        s.set_value("", window, cx)
                                                    });
                                                } else {
                                                    this.set_toast(
                                                        this.tr(
                                                            "请输入有效的 TG 号码",
                                                            "Enter a valid TG ID",
                                                        )
                                                        .to_string(),
                                                        true,
                                                        cx,
                                                    );
                                                }
                                            }))
                                            .child(if zh { "+ 添加" } else { "+ Add" }),
                                    )
                                    .child(
                                        div()
                                            .id("dmr-apply-tg")
                                            .px(px(12.0))
                                            .h(px(34.0))
                                            .flex_shrink_0()
                                            .rounded(px(8.0))
                                            .bg(p.dmr)
                                            .text_color(gpui_kit::rgb(0x061019))
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                let raw = tg_in_set.read(cx).value().to_string();
                                                let digits: String = raw
                                                    .chars()
                                                    .filter(|c| c.is_ascii_digit())
                                                    .collect();
                                                let nm =
                                                    tg_name_in_set.read(cx).value().to_string();
                                                if let Ok(id) = digits.parse::<u32>() {
                                                    let slot =
                                                        if this.dmr_snapshot.config.slot == 1 {
                                                            1
                                                        } else {
                                                            2
                                                        };
                                                    this.dmr_set_tg(slot, id, nm.trim().to_string(), false, cx);
                                                    tg_in_set.update(cx, |s, cx| {
                                                        s.set_value("", window, cx)
                                                    });
                                                    tg_name_in_set.update(cx, |s, cx| {
                                                        s.set_value("", window, cx)
                                                    });
                                                }
                                            }))
                                            .child(format!(
                                                "{} TS{}",
                                                if zh { "切入" } else { "Set" },
                                                active_slot
                                            )),
                                    )
                                })
                        }),
                ),
        )
        // RIGHT COLUMN (~40%): Recent calls / Logs
        .child(
            div()
                .w(px(430.0))
                .flex_shrink_0()
                .h_full()
                .p(px(12.0))
                .rounded(px(16.0))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(dmr_tab_btn(
                                    "dmr-tab-calls",
                                    if zh { "通话记录" } else { "Call Log" },
                                    state.dmr_tab == DmrTab::Calls,
                                    DmrTab::Calls,
                                    cx,
                                ))
                                .child(dmr_tab_btn(
                                    "dmr-tab-logs",
                                    if zh { "协议日志" } else { "Logs" },
                                    state.dmr_tab == DmrTab::Logs,
                                    DmrTab::Logs,
                                    cx,
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.text_muted)
                                .child(format!("RadioID: {}", snap.radio_id_count)),
                        ),
                )
                .child(match state.dmr_tab {
                    DmrTab::Calls => {
                        let dmr_recs = recordings_for_mode(state, AppMode::Dmr);
                        let playing_path = state.playing_recording_path.clone();
                        let hovered_rec = state.hovered_recording_id.clone();
                        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
                        let mut used_recs = std::collections::HashSet::<usize>::new();
                        let mut unified: Vec<UnifiedDmrCall> = Vec::new();

                        // 1. Live in-memory DMR calls (matched 1-to-1 with their WAV recording)
                        for c in &snap.recent_calls {
                            let is_tx = c.direction == "tx";
                            let matched = match_recording_for_call(
                                &dmr_recs,
                                &mut used_recs,
                                is_tx,
                                &c.speaker,
                                &c.time,
                            )
                            .map(|(_, r)| r.clone());
                            let tg_nm = resolve_tg_name(cfg, c.talkgroup_id, &c.talkgroup_name);
                            let tg_lbl = format_tg_label(c.talkgroup_id, &tg_nm);
                            let codec = if c.codec.trim().is_empty() {
                                "AMBE+".to_string()
                            } else {
                                c.codec.trim().to_string()
                            };
                            let date_str = matched
                                .as_ref()
                                .map(|r| r.date.clone())
                                .filter(|d| !d.is_empty())
                                .unwrap_or_else(|| today.clone());
                            let time_label = if date_str == today {
                                c.time.clone()
                            } else {
                                format!("{date_str} {}", c.time)
                            };
                            unified.push(UnifiedDmrCall {
                                hover_key: format!("dmr-call:{}", c.id),
                                dmr_call_id: Some(c.id.clone()),
                                is_tx,
                                slot: Some(c.slot),
                                speaker: c.speaker.clone(),
                                source_id: c.source_id,
                                name: c.name.clone(),
                                location: c.location.clone(),
                                tg_label: tg_lbl,
                                codec,
                                duration_sec: c.duration_ms as f64 / 1000.0,
                                time_label,
                                jitter_ms: c.jitter_ms,
                                packet_loss: c.packet_loss,
                                audio: matched,
                                sort_key: (date_str, c.time.clone()),
                            });
                        }

                        // 2. Remaining persisted DMR call recordings (enriched with RadioID & TG name)
                        for (i, item) in dmr_recs.iter().enumerate() {
                            if used_recs.contains(&i) {
                                continue;
                            }
                            let (mut speaker, slot_opt, tg_opt) =
                                parse_dmr_recording_meta(&item.callsign);
                            let mut source_id = 0u32;
                            let mut name = String::new();
                            let mut location = String::new();
                            if let Some(dmr) = state.dmr_state_ref.as_deref() {
                                let rec_opt = if let Some(id_str) = speaker.strip_prefix("DMR ") {
                                    id_str
                                        .trim()
                                        .parse::<u32>()
                                        .ok()
                                        .and_then(|id| dmr.lookup_id(id))
                                } else {
                                    dmr.lookup_callsign(&speaker)
                                };
                                if let Some(rec) = rec_opt {
                                    source_id = rec.dmr_id;
                                    if !rec.callsign.trim().is_empty() {
                                        speaker = rec.callsign;
                                    }
                                    name = rec.name;
                                    location = rec.location;
                                }
                            }
                            let tg_label = if let Some(tg_id) = tg_opt {
                                let tg_nm = resolve_tg_name(cfg, tg_id, "");
                                format_tg_label(tg_id, &tg_nm)
                            } else {
                                String::new()
                            };
                            let time_label = if item.date == today || item.date.is_empty() {
                                item.time.clone()
                            } else {
                                format!("{} {}", item.date, item.time)
                            };
                            unified.push(UnifiedDmrCall {
                                hover_key: item.id.clone(),
                                dmr_call_id: None,
                                is_tx: item.side == "self",
                                slot: slot_opt,
                                speaker,
                                source_id,
                                name,
                                location,
                                tg_label,
                                codec: "AMBE+".to_string(),
                                duration_sec: item.duration_sec,
                                time_label,
                                jitter_ms: item.jitter_ms,
                                packet_loss: item.packet_loss,
                                audio: Some(item.clone()),
                                sort_key: (item.date.clone(), item.time.clone()),
                            });
                        }

                        unified.sort_by(|a, b| b.sort_key.cmp(&a.sort_key));
                        let total_count = unified.len();
                        let is_empty = unified.is_empty();

                        let cards: Vec<_> = unified
                            .into_iter()
                            .enumerate()
                            .map(|(idx, u)| {
                                let dir_label = if u.is_tx {
                                    if zh { "发射" } else { "TX" }
                                } else if zh {
                                    "接收"
                                } else {
                                    "RX"
                                };
                                let (dir_fg, dir_bg) = if u.is_tx {
                                    (p.tx, p.tx_soft)
                                } else {
                                    (p.ok, p.ok_soft)
                                };
                                let (slot_fg, slot_bg) = if u.slot == Some(1) {
                                    (p.fmo, p.fmo_soft)
                                } else {
                                    (p.dmr, p.dmr_soft)
                                };
                                let (bar_fg, bar_soft) = if u.is_tx {
                                    (p.tx, p.tx_soft)
                                } else {
                                    (p.rx_dmr, p.rx_dmr_soft)
                                };
                                let is_hovered =
                                    hovered_rec.as_deref() == Some(u.hover_key.as_str());
                                let hover_key_cb = u.hover_key.clone();
                                let audio_fp = u
                                    .audio
                                    .as_ref()
                                    .map(|a| a.file_path.clone())
                                    .filter(|s| !s.trim().is_empty());
                                let has_audio = audio_fp.is_some();
                                let is_playing = audio_fp
                                    .as_deref()
                                    .map(|fp| playing_path.as_deref() == Some(fp))
                                    .unwrap_or(false);
                                let kb = u
                                    .audio
                                    .as_ref()
                                    .map(|a| (a.size_bytes as f64 / 1024.0).max(0.1))
                                    .unwrap_or(0.0);
                                let wf_el = u.audio.as_ref().and_then(|a| {
                                    if has_audio {
                                        render_waveform_strip(&a.waveform, 12.0, bar_fg, is_playing)
                                    } else {
                                        None
                                    }
                                });
                                let fp_play = audio_fp.clone();
                                let del_call_id = u.dmr_call_id.clone();
                                let del_fp = audio_fp.clone();
                                let del_rec_id = u.audio.as_ref().map(|a| a.id.clone());

                                div()
                                    .id(SharedString::from(format!("dmr-call-card-{idx}")))
                                    .w_full()
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .rounded(px(9.0))
                                    .bg(if is_playing {
                                        bar_soft
                                    } else if u.is_tx {
                                        p.tx_soft
                                    } else {
                                        p.elevated
                                    })
                                    .border_1()
                                    .border_color(if is_playing || is_hovered {
                                        bar_fg
                                    } else if u.is_tx {
                                        p.tx
                                    } else {
                                        p.border_soft
                                    })
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .on_hover(cx.listener(move |this, &is_hov, _, cx| {
                                        if is_hov {
                                            if this.hovered_recording_id.as_deref()
                                                != Some(hover_key_cb.as_str())
                                            {
                                                this.hovered_recording_id =
                                                    Some(hover_key_cb.clone());
                                                cx.notify();
                                            }
                                        } else if this.hovered_recording_id.as_deref()
                                            == Some(hover_key_cb.as_str())
                                        {
                                            this.hovered_recording_id = None;
                                            cx.notify();
                                        }
                                    }))
                                    // Row 1: Direction + Slot + BIG Callsign + DMR ID + Name + Time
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
                                                            .child(dir_label),
                                                    )
                                                    .when_some(u.slot, |el, s| {
                                                        el.child(
                                                            div()
                                                                .px(px(5.0))
                                                                .py(px(1.0))
                                                                .rounded(px(4.0))
                                                                .bg(slot_bg)
                                                                .text_size(px(10.0))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(slot_fg)
                                                                .flex_shrink_0()
                                                                .whitespace_nowrap()
                                                                .child(format!("TS{s}")),
                                                        )
                                                    })
                                                    .child(
                                                        div()
                                                            .text_size(px(15.0))
                                                            .font_weight(FontWeight::EXTRA_BOLD)
                                                            .text_color(if u.is_tx { p.tx } else { p.rx_dmr })
                                                            .whitespace_nowrap()
                                                            .child(u.speaker),
                                                    )
                                                    .when(u.source_id > 0, |el| {
                                                        el.child(
                                                            div()
                                                                .px(px(5.0))
                                                                .py(px(1.0))
                                                                .rounded(px(4.0))
                                                                .bg(p.card)
                                                                .border_1()
                                                                .border_color(p.border_soft)
                                                                .text_size(px(11.0))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(slot_fg)
                                                                .flex_shrink_0()
                                                                .whitespace_nowrap()
                                                                .child(format!("ID {}", u.source_id)),
                                                        )
                                                    })
                                                    .when(!u.name.trim().is_empty(), |el| {
                                                        el.child(
                                                            div()
                                                                .px(px(5.0))
                                                                .py(px(1.0))
                                                                .rounded(px(4.0))
                                                                .bg(p.card)
                                                                .text_size(px(10.0))
                                                                .text_color(p.text_dim)
                                                                .overflow_hidden()
                                                                .whitespace_nowrap()
                                                                .child(u.name.trim().to_string()),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_size(px(10.0))
                                                    .text_color(p.text_muted)
                                                    .whitespace_nowrap()
                                                    .child(u.time_label),
                                            ),
                                    )
                                    // Row 2: Talkgroup + AMBE+ + duration (+ WAV tag) | hover Play/Stop + Delete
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
                                                    .when(!u.tg_label.is_empty(), |el| {
                                                        el.child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .text_color(p.text_dim)
                                                                .whitespace_nowrap()
                                                                .truncate()
                                                                .child(u.tg_label),
                                                        )
                                                    })
                                                    .child({
                                                        let (c_fg, c_bg, c_bd) = codec_colors(&u.codec);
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
                                                            .child(u.codec)
                                                    })
                                                    .child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .text_color(if is_playing { bar_fg } else { p.text_muted })
                                                            .font_weight(if is_playing {
                                                                FontWeight::BOLD
                                                            } else {
                                                                FontWeight::NORMAL
                                                            })
                                                            .flex_shrink_0()
                                                            .whitespace_nowrap()
                                                            .child(if is_playing {
                                                                if zh {
                                                                    format!("播放中 · {:.1}s", u.duration_sec)
                                                                } else {
                                                                    format!("Playing · {:.1}s", u.duration_sec)
                                                                }
                                                            } else if has_audio {
                                                                format!("{:.1}s · {:.0} KB", u.duration_sec, kb)
                                                            } else {
                                                                format!("{:.1}s", u.duration_sec)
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
                                                    .when_some(fp_play.filter(|_| is_hovered || is_playing), |el, fp| {
                                                        el.child(
                                                            div()
                                                                .id(SharedString::from(format!("dmr-call-play-{idx}")))
                                                                .px(px(7.0))
                                                                .py(px(2.0))
                                                                .rounded(px(5.0))
                                                                .cursor_pointer()
                                                                .bg(if is_playing { bar_fg } else { p.card })
                                                                .border_1()
                                                                .border_color(if is_playing { bar_fg } else { p.border_soft })
                                                                .text_size(px(9.5))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(if is_playing {
                                                                    gpui_kit::rgb(if p.is_light { 0xffffff } else { 0x061019 }).into()
                                                                } else {
                                                                    p.text
                                                                })
                                                                .whitespace_nowrap()
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    this.play_or_stop_recording(fp.clone(), cx);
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
                                                                .id(SharedString::from(format!("dmr-call-del-{idx}")))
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
                                                                    if let Some(ref cid) = del_call_id {
                                                                        this.dmr_delete_call(
                                                                            cid.clone(),
                                                                            del_fp.clone(),
                                                                            cx,
                                                                        );
                                                                    } else if let Some(ref rid) = del_rec_id {
                                                                        this.delete_recording(rid.clone(), cx);
                                                                    }
                                                                }))
                                                                .child(if zh { "删除" } else { "Del" }),
                                                        )
                                                    }),
                                            ),
                                    )
                                    // Row 3: Jitter & Loss pills (RX) + QTH Location
                                    .when(!u.is_tx || !u.location.trim().is_empty(), |el| {
                                        let j_col = if u.jitter_ms >= 40 {
                                            p.tx
                                        } else if u.jitter_ms >= 20 {
                                            p.warn
                                        } else {
                                            p.text_dim
                                        };
                                        let l_col = if u.packet_loss >= 5.0 {
                                            p.tx
                                        } else if u.packet_loss >= 1.0 {
                                            p.warn
                                        } else {
                                            p.ok
                                        };
                                        el.child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .min_w_0()
                                                .when(!u.is_tx, |row| {
                                                    row.child(
                                                        div()
                                                            .px(px(5.0))
                                                            .py(px(0.5))
                                                            .rounded(px(4.0))
                                                            .bg(p.card)
                                                            .border_1()
                                                            .border_color(p.border_soft)
                                                            .text_size(px(9.5))
                                                            .text_color(j_col)
                                                            .flex_shrink_0()
                                                            .whitespace_nowrap()
                                                            .child(if zh {
                                                                format!("抖动 {}ms", u.jitter_ms)
                                                            } else {
                                                                format!("Jit {}ms", u.jitter_ms)
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .px(px(5.0))
                                                            .py(px(0.5))
                                                            .rounded(px(4.0))
                                                            .bg(p.card)
                                                            .border_1()
                                                            .border_color(p.border_soft)
                                                            .text_size(px(9.5))
                                                            .text_color(l_col)
                                                            .flex_shrink_0()
                                                            .whitespace_nowrap()
                                                            .child(if zh {
                                                                format!("丢包 {:.1}%", u.packet_loss)
                                                            } else {
                                                                format!("Loss {:.1}%", u.packet_loss)
                                                            }),
                                                    )
                                                })
                                                .when(!u.location.trim().is_empty(), |row| {
                                                    row.child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .text_size(px(10.5))
                                                            .text_color(p.text_muted)
                                                            .whitespace_nowrap()
                                                            .truncate()
                                                            .child(format!("QTH: {}", u.location.trim())),
                                                    )
                                                }),
                                        )
                                    })
                                    // Row 4: Normalized waveform strip (only when clip has real signal)
                                    .when_some(wf_el, |el, wf| el.child(wf))
                            })
                            .collect();

                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(render_recording_toolbar(state, Some(AppMode::Dmr), total_count, cx))
                            .child(
                                div()
                                    .id("dmr-calls-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.0))
                                    .when(is_empty, |el| {
                                        el.child(
                                            div()
                                                .flex_shrink_0()
                                                .p(px(12.0))
                                                .rounded(px(9.0))
                                                .bg(p.elevated)
                                                .border_1()
                                                .border_color(p.border_soft)
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .child(if zh {
                                                    "暂无 DMR 通话记录"
                                                } else {
                                                    "No DMR call records yet"
                                                }),
                                        )
                                    })
                                    .children(cards),
                            )
                            .into_any_element()
                    }
                    DmrTab::Logs => div()
                        .id("dmr-logs-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .children(snap.logs.iter().map(|l| {
                            div()
                                .text_size(px(11.0))
                                .text_color(if l.level == "error" {
                                    p.tx
                                } else if l.level == "warn" {
                                    p.warn
                                } else {
                                    p.text_dim
                                })
                                .child(format!("{} [{}] {}", l.time, l.level, l.message))
                        }))
                        .into_any_element(),
                }),
        )
}

#[allow(clippy::too_many_arguments)]
fn slot_card(
    slot: u8,
    cfg: &nrl_core::dmr::DmrConfig,
    tx_tg_id: u32,
    tx_tg_name: &str,
    active: bool,
    connected: bool,
    is_tx: bool,
    active_call: Option<&DmrActiveCall>,
    level: f32,
    accent: gpui_kit::Hsla,
    soft: gpui_kit::Hsla,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    let tx_tg_label = format_tg_label(tx_tg_id, tx_tg_name);
    let has_rx = !is_tx && active_call.is_some();
    let (c_fg, c_bg, c_bd) = codec_colors("AMBE+");

    let (card_bg, card_border) = if is_tx {
        (p.tx_soft, p.tx)
    } else if has_rx {
        (p.rx_dmr_soft, p.rx_dmr)
    } else if active {
        (soft, accent)
    } else {
        (p.elevated, p.border_soft)
    };

    let (callsign_text, id_text, callsign_color) = if is_tx {
        let cs = if cfg.callsign.trim().is_empty() {
            "-".to_string()
        } else {
            cfg.callsign.clone()
        };
        let id_s = if cfg.dmr_id > 0 {
            format!("ID {}", cfg.dmr_id)
        } else {
            String::new()
        };
        (cs, id_s, p.tx)
    } else if let Some(call) = active_call {
        (
            call.speaker.clone(),
            if call.source_id > 0 {
                format!("ID {}", call.source_id)
            } else {
                String::new()
            },
            p.rx_dmr,
        )
    } else {
        (
            if connected {
                "---------".to_string()
            } else {
                "-".to_string()
            },
            String::new(),
            p.text_muted,
        )
    };

    let meter_color = if is_tx {
        p.tx
    } else if has_rx {
        p.rx_dmr
    } else {
        accent
    };

    div()
        .id(if slot == 1 { "dmr-slot-1" } else { "dmr-slot-2" })
        .flex_1()
        .min_w_0()
        .h(px(164.0))
        .p(px(13.0))
        .rounded(px(13.0))
        .cursor_pointer()
        .bg(card_bg)
        .border_1()
        .border_color(card_border)
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(4.0))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.dmr_select_slot(slot, cx);
        }))
        // Row 1: TS badge + AMBE+ codec pill + CC | Live TX/RX status
        .child(
            div()
                .h(px(22.0))
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(accent)
                                .text_size(px(11.0))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(gpui_kit::rgb(0x061019))
                                .child(format!("TS{slot}")),
                        )
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(c_bg)
                                .border_1()
                                .border_color(c_bd)
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c_fg)
                                .whitespace_nowrap()
                                .child("AMBE+"),
                        )
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(p.text_muted)
                                .whitespace_nowrap()
                                .child(format!("CC{}", cfg.color_code)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .flex_shrink_0()
                        .when(is_tx, |el| {
                            el.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .bg(p.tx)
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(gpui_kit::rgb(0xffffff))
                                    .whitespace_nowrap()
                                    .child(if zh { "发射中 · TX" } else { "TX" }),
                            )
                        })
                        .when(has_rx, |el| {
                            el.child(
                                div()
                                    .px(px(6.0))
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .bg(p.rx_dmr)
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(gpui_kit::rgb(0x061019))
                                    .whitespace_nowrap()
                                    .child(if zh { "来话中 · RX" } else { "LIVE" }),
                            )
                        })
                        .when(active && !is_tx, |el| {
                            el.child(
                                div()
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(accent)
                                    .whitespace_nowrap()
                                    .child(if zh { "发射时隙" } else { "TX SLOT" }),
                            )
                        }),
                ),
        )
        // Row 2: Big Callsign + side-by-side DMR ID (placeholder when standby)
        .child(
            div()
                .h(px(32.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(25.0))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(callsign_color)
                        .whitespace_nowrap()
                        .truncate()
                        .child(callsign_text),
                )
                .when(!id_text.is_empty(), |el| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(p.card)
                            .border_1()
                            .border_color(card_border)
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(callsign_color)
                            .whitespace_nowrap()
                            .flex_shrink_0()
                            .child(id_text),
                    )
                }),
        )
        // Row 3: Operator name & QTH slot (fixed height so card never jumps)
        .child({
            let row = div()
                .h(px(18.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .min_w_0()
                .overflow_hidden();
            if has_rx {
                let call = active_call.unwrap();
                let has_name = !call.name.trim().is_empty();
                let has_loc = !call.location.trim().is_empty();
                if has_name || has_loc {
                    row.when(has_name, |r| {
                        r.child(
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(p.card)
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .flex_shrink_0()
                                .whitespace_nowrap()
                                .child(call.name.trim().to_string()),
                        )
                    })
                    .when(has_loc, |r| {
                        r.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(10.5))
                                .text_color(p.text_dim)
                                .whitespace_nowrap()
                                .truncate()
                                .child(format!("QTH: {}", call.location.trim())),
                        )
                    })
                    .into_any_element()
                } else {
                    row.into_any_element()
                }
            } else if is_tx {
                row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(10.5))
                        .text_color(p.text_dim)
                        .whitespace_nowrap()
                        .truncate()
                        .child(if zh {
                            "本机发射 · 占用当前时隙"
                        } else {
                            "Local TX · Slot Active"
                        }),
                )
                .into_any_element()
            } else {
                row.into_any_element()
            }
        })
        // Row 4: TG info slot (fixed height 38px for 1 or 2 lines)
        .child({
            let tg_box = div()
                .h(px(38.0))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(2.0))
                .min_w_0();
            if has_rx {
                let call = active_call.unwrap();
                let rx_tg_id = if call.talkgroup_id > 0 {
                    call.talkgroup_id
                } else {
                    tx_tg_id
                };
                let rx_tg_name = resolve_tg_name(cfg, rx_tg_id, &call.talkgroup_name);
                let rx_tg_label = format_tg_label(rx_tg_id, &rx_tg_name);
                let tg_differs = call.talkgroup_id > 0 && call.talkgroup_id != tx_tg_id;
                let (tag_fg, tag_bg) = if tg_differs {
                    (p.warn, p.warn_soft)
                } else {
                    (p.rx_dmr, p.rx_dmr_soft)
                };
                tg_box
                    .child(
                        div()
                            .h(px(20.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .min_w_0()
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(tag_bg)
                                    .border_1()
                                    .border_color(tag_fg)
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(tag_fg)
                                    .whitespace_nowrap()
                                    .flex_shrink_0()
                                    .child(if zh { "来话组" } else { "RX TG" }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if tg_differs { p.warn } else { p.text })
                                    .whitespace_nowrap()
                                    .truncate()
                                    .child(rx_tg_label),
                            ),
                    )
                    .child(
                        div()
                            .h(px(14.0))
                            .min_w_0()
                            .flex()
                            .items_center()
                            .when(tg_differs, |el| {
                                el.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(10.5))
                                        .text_color(p.text_muted)
                                        .whitespace_nowrap()
                                        .truncate()
                                        .child(if zh {
                                            format!("当前发射组: {tx_tg_label}")
                                        } else {
                                            format!("TX TG: {tx_tg_label}")
                                        }),
                                )
                            }),
                    )
                    .into_any_element()
            } else if is_tx {
                tg_box
                    .child(
                        div()
                            .h(px(20.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .min_w_0()
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(p.tx_soft)
                                    .border_1()
                                    .border_color(p.tx)
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.tx)
                                    .whitespace_nowrap()
                                    .flex_shrink_0()
                                    .child(if zh { "发射组" } else { "TX TG" }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.text)
                                    .whitespace_nowrap()
                                    .truncate()
                                    .child(tx_tg_label),
                            ),
                    )
                    .child(div().h(px(14.0)))
                    .into_any_element()
            } else {
                tg_box
                    .child(
                        div()
                            .h(px(20.0))
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .min_w_0()
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(p.card)
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.text_muted)
                                    .whitespace_nowrap()
                                    .flex_shrink_0()
                                    .child(if zh { "守候组" } else { "TG" }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.text)
                                    .whitespace_nowrap()
                                    .truncate()
                                    .child(tx_tg_label),
                            ),
                    )
                    .child(div().h(px(14.0)))
                    .into_any_element()
            }
        })
        // Row 5: Live VU meter
        .child(vu_meter(level, level, meter_color, 7.0))
}

fn dmr_tab_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    tab: DmrTab,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    div()
        .id(id)
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .text_xs()
        .font_weight(if active {
            gpui_kit::FontWeight::BOLD
        } else {
            gpui_kit::FontWeight::NORMAL
        })
        .bg(if active { p.dmr_soft } else { p.elevated })
        .border_1()
        .border_color(if active { p.dmr } else { p.border_soft })
        .text_color(if active { p.dmr } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.dmr_tab = tab;
            cx.notify();
        }))
        .child(label)
}
