use std::collections::HashMap;
use std::sync::atomic::Ordering;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px, rgb, rgba,
};

use crate::monitor::MonitorRoom;
use crate::state::{AppMode, AppState, MonitorTab};
use crate::theme::{codec_colors, palette};
use crate::widgets::recordings::render_recordings_panel;
use crate::widgets::vu_meter::vu_meter;

fn wall_dmr_tg_label(cfg: &nrl_core::dmr::DmrConfig, tg_id: u32, fallback_name: &str) -> String {
    let from_cfg = cfg.talkgroup_name(tg_id);
    let name = if !from_cfg.trim().is_empty() {
        from_cfg.trim()
    } else {
        fallback_name.trim()
    };
    if name.is_empty() {
        format!("TG {tg_id}")
    } else {
        format!("{name} (TG {tg_id})")
    }
}

fn room_type_meta(room_type: i32, zh: bool) -> (&'static str, Hsla, Hsla) {
    match room_type {
        0 => (
            if zh { "公共" } else { "Public" },
            rgb(0x22c55e).into(),
            rgba(0x22c55e24).into(),
        ),
        1 => (
            if zh { "中继互联" } else { "Repeater" },
            rgb(0x38bdf8).into(),
            rgba(0x38bdf824).into(),
        ),
        2 => (
            if zh { "设备互联" } else { "Device" },
            rgb(0xa78bfa).into(),
            rgba(0xa78bfa24).into(),
        ),
        4 => (
            if zh { "数模互联" } else { "D-A Link" },
            rgb(0xf59e0b).into(),
            rgba(0xf59e0b24).into(),
        ),
        5 => (
            if zh { "俱乐部" } else { "Club" },
            rgb(0xec4899).into(),
            rgba(0xec489924).into(),
        ),
        6 => (
            if zh { "车友会" } else { "Auto" },
            rgb(0xf97316).into(),
            rgba(0xf9731624).into(),
        ),
        7 => (
            if zh { "会议组" } else { "Conf" },
            rgb(0x14b8a6).into(),
            rgba(0x14b8a624).into(),
        ),
        8 => (
            if zh { "私密房间" } else { "Private" },
            rgb(0xef4444).into(),
            rgba(0xef444424).into(),
        ),
        _ => (
            if zh { "其他" } else { "Other" },
            rgb(0x94a3b8).into(),
            rgba(0x94a3b824).into(),
        ),
    }
}

pub fn render_monitor_view(
    state: &AppState,
    monitor_search: &Entity<InputState>,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let mon = &state.monitor;
    let connected = mon.connected;
    let connecting = mon.connecting;
    let audio_enabled = mon.audio_enabled.load(Ordering::Relaxed);
    let audio_live = audio_enabled && mon.audio_pulse_s > 0.0;
    let tab = mon.tab;
    let logged_in = state.platform_logged_in;
    let current_group_id = state.platform_current_group_id;

    let server_label = if !state.config.server_name.trim().is_empty() {
        state.config.server_name.clone()
    } else if !mon.server_host.trim().is_empty() {
        mon.server_host.clone()
    } else if !state.config.server.trim().is_empty() {
        state.config.server.clone()
    } else {
        "nrlptt.com".to_string()
    };

    let total_rooms = mon.rooms.len();
    let occupied_slot_count = mon.slots.iter().filter(|s| s.is_some()).count();

    let query = monitor_search
        .read(cx)
        .value()
        .to_string()
        .trim()
        .to_lowercase();

    let rooms_by_key: HashMap<&str, &MonitorRoom> = mon
        .rooms
        .iter()
        .map(|r| (r.room_key.as_str(), r))
        .collect();

    let matches_query = |r: &MonitorRoom| -> bool {
        if query.is_empty() {
            return true;
        }
        let id_str = r.room_id.to_string();
        r.room_name.to_lowercase().contains(&query)
            || id_str.contains(&query)
            || r.server_name.to_lowercase().contains(&query)
            || r.speaker_text().to_lowercase().contains(&query)
    };

    let mut cards: Vec<gpui_kit::AnyElement> = Vec::new();
    let mut visible_room_keys: Vec<String> = Vec::new();
    let shown_count: usize;
    let mut extra_live_cards: usize = 0;
    let hovered_room = state.hovered_monitor_room.clone();
    let fmo_connected = state.fmo.mqtt_state == "connected";
    let dmr_connected = state.dmr_snapshot.connection == "connected";

    if matches!(tab, MonitorTab::Active | MonitorTab::All) {
        if fmo_connected {
            let f = &state.fmo;
            let fmo_name = f.resolved_server_name();
            let fmo_match = query.is_empty()
                || "fmo".contains(&query)
                || fmo_name.to_lowercase().contains(&query)
                || f.server_host.to_lowercase().contains(&query)
                || f.active_speaker.to_lowercase().contains(&query)
                || f.speaker_geo_line.to_lowercase().contains(&query);
            if fmo_match {
                let is_hov = hovered_room.as_deref() == Some("__wall_fmo__");
                cards.push(render_fmo_wall_card(state, is_hov, zh, cx).into_any_element());
                extra_live_cards += 1;
            }
        }
        if dmr_connected {
            let dcfg = &state.dmr_snapshot.config;
            for slot in [1_u8, 2_u8] {
                let active_call = if slot == 1 {
                    state.dmr_snapshot.active_slot1.as_ref()
                } else {
                    state.dmr_snapshot.active_slot2.as_ref()
                };
                let tx_tg_id = if slot == 1 {
                    dcfg.slot1_talkgroup
                } else {
                    dcfg.slot2_talkgroup
                };
                let rx_tg_id = active_call
                    .filter(|c| c.talkgroup_id > 0)
                    .map(|c| c.talkgroup_id)
                    .unwrap_or(tx_tg_id);
                let tg_lbl = wall_dmr_tg_label(
                    dcfg,
                    rx_tg_id,
                    active_call.map(|c| c.talkgroup_name.as_str()).unwrap_or(""),
                );
                let slot_tag = format!("ts{slot}");
                let dmr_match = query.is_empty()
                    || "dmr".contains(&query)
                    || slot_tag.contains(&query)
                    || tg_lbl.to_lowercase().contains(&query)
                    || dcfg.server.to_lowercase().contains(&query)
                    || active_call
                        .map(|c| {
                            c.speaker.to_lowercase().contains(&query)
                                || c.name.to_lowercase().contains(&query)
                                || c.location.to_lowercase().contains(&query)
                        })
                        .unwrap_or(false);
                if dmr_match {
                    let hkey = if slot == 1 {
                        "__wall_dmr_ts1__"
                    } else {
                        "__wall_dmr_ts2__"
                    };
                    let is_hov = hovered_room.as_deref() == Some(hkey);
                    cards.push(
                        render_dmr_slot_wall_card(state, slot, is_hov, zh, cx).into_any_element(),
                    );
                    extra_live_cards += 1;
                }
            }
        }
    }

    match tab {
        MonitorTab::Active => {
            let mut matched = 0usize;
            for (slot_idx, slot) in mon.slots.iter().enumerate() {
                match slot.as_deref().and_then(|k| rooms_by_key.get(k).copied()) {
                    Some(room) => {
                        if !query.is_empty() && !matches_query(room) {
                            cards.push(render_empty_slot(slot_idx + 1, zh, true).into_any_element());
                        } else {
                            let is_sub = mon.subscribed_keys.contains(&room.room_key);
                            let is_hov = hovered_room.as_deref() == Some(room.room_key.as_str());
                            matched += 1;
                            visible_room_keys.push(room.room_key.clone());
                            cards.push(
                                render_room_card(
                                    room.clone(),
                                    is_sub,
                                    is_hov,
                                    Some(slot_idx + 1),
                                    logged_in,
                                    current_group_id,
                                    zh,
                                    cx,
                                )
                                .into_any_element(),
                            );
                        }
                    }
                    None => {
                        cards.push(render_empty_slot(slot_idx + 1, zh, false).into_any_element());
                    }
                }
            }
            shown_count = matched;
        }
        MonitorTab::All => {
            let mut all_rooms: Vec<(MonitorRoom, bool)> = mon
                .rooms
                .iter()
                .filter(|r| matches_query(r))
                .map(|r| {
                    let is_sub = mon.subscribed_keys.contains(&r.room_key);
                    (r.clone(), is_sub)
                })
                .collect();
            // Stable ordering by room_id (matching MonitorWindow.vue — cards never jump)
            all_rooms.sort_by(|(a, _), (b, _)| {
                a.room_id
                    .cmp(&b.room_id)
                    .then_with(|| a.room_key.cmp(&b.room_key))
            });
            shown_count = all_rooms.len();
            for (room, is_sub) in all_rooms {
                let is_hov = hovered_room.as_deref() == Some(room.room_key.as_str());
                visible_room_keys.push(room.room_key.clone());
                cards.push(
                    render_room_card(
                        room,
                        is_sub,
                        is_hov,
                        None,
                        logged_in,
                        current_group_id,
                        zh,
                        cx,
                    )
                    .into_any_element(),
                );
            }
        }
        MonitorTab::Calls => {
            shown_count = state
                .recordings
                .iter()
                .filter(|r| r.protocol.eq_ignore_ascii_case("WALL"))
                .count();
        }
    }

    let wall_rec_on = state.is_mode_recording(AppMode::Monitor);
    let wall_rec_count = state
        .recordings
        .iter()
        .filter(|r| r.protocol.eq_ignore_ascii_case("WALL"))
        .count();

    let subscribed_count = mon.subscribed_keys.len();
    let unsubscribed_visible_count = visible_room_keys
        .iter()
        .filter(|k| !mon.subscribed_keys.contains(*k))
        .count();
    let can_select_all = unsubscribed_visible_count > 0;
    let can_clear_all = subscribed_count > 0;
    let select_all_keys = visible_room_keys;

    let error_msg = mon.error.clone();
    let wall_accent: Hsla = p.wall;
    let wall_soft: Hsla = p.wall_soft;

    let status_dot_color = if connected {
        p.ok
    } else if connecting {
        p.warn
    } else {
        p.offline
    };
    let status_text = if connected {
        if zh { "已连接" } else { "Connected" }
    } else if connecting {
        if zh { "连接中…" } else { "Connecting…" }
    } else if zh {
        "未连接"
    } else {
        "Disconnected"
    };

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(p.canvas)
        // Top Header Bar
        .child(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(7.0))
                .bg(p.card)
                .border_b_1()
                .border_color(p.border)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                // Left: Title + Server Badge
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .min_w_0()
                        .child(
                            div()
                                .w(px(10.0))
                                .h(px(10.0))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(status_dot_color),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::EXTRA_BOLD)
                                                .text_color(p.text)
                                                .child(if zh {
                                                    "NRL 房间监听大屏"
                                                } else {
                                                    "NRL Monitor Wall"
                                                }),
                                        )
                                        .child(
                                            div()
                                                .px(px(7.0))
                                                .py(px(1.0))
                                                .rounded(px(6.0))
                                                .bg(wall_soft)
                                                .border_1()
                                                .border_color(wall_accent)
                                                .text_size(px(10.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(wall_accent)
                                                .child(server_label),
                                        )
                                        .when(fmo_connected, |el| {
                                            el.child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded(px(6.0))
                                                    .bg(p.fmo_soft)
                                                    .border_1()
                                                    .border_color(p.fmo)
                                                    .text_size(px(10.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(p.fmo)
                                                    .whitespace_nowrap()
                                                    .child("FMO"),
                                            )
                                        })
                                        .when(dmr_connected, |el| {
                                            el.child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.0))
                                                    .rounded(px(6.0))
                                                    .bg(p.dmr_soft)
                                                    .border_1()
                                                    .border_color(p.dmr)
                                                    .text_size(px(10.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(p.dmr)
                                                    .whitespace_nowrap()
                                                    .child("DMR TS1/2"),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(p.text_muted)
                                        .child(format!(
                                            "{status_text} · /ws/calls{}",
                                            if audio_live {
                                                if zh { " · 音频播放中" } else { " · Audio Live" }
                                            } else {
                                                ""
                                            }
                                        )),
                                ),
                        ),
                )
                // Right: Audio + Reconnect/Stop
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .flex_shrink_0()
                        .child(
                            div()
                                .id("mon-audio-toggle")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .border_1()
                                .bg(if audio_enabled { p.ok_soft } else { p.elevated })
                                .border_color(if audio_enabled { p.ok } else { p.border_soft })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if audio_enabled { p.ok } else { p.text_muted })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_monitor_audio(cx);
                                }))
                                .child(if audio_enabled {
                                    if zh { "音频开" } else { "Audio ON" }
                                } else if zh {
                                    "已静音"
                                } else {
                                    "Muted"
                                }),
                        )
                        .child(
                            div()
                                .id("mon-rec-toggle")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .border_1()
                                .bg(if wall_rec_on { p.rx_wall_soft } else { p.elevated })
                                .border_color(if wall_rec_on { p.rx_wall } else { p.border_soft })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if wall_rec_on { p.rx_wall } else { p.text_muted })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_mode_recording(AppMode::Monitor, cx);
                                }))
                                .child(if wall_rec_on {
                                    if zh { "● 录音开" } else { "● REC ON" }
                                } else if zh {
                                    "○ 录音关"
                                } else {
                                    "○ REC OFF"
                                }),
                        )
                        .child(
                            div()
                                .id("mon-reconnect")
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .bg(wall_soft)
                                .border_1()
                                .border_color(wall_accent)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(wall_accent)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.connect_monitor(cx);
                                }))
                                .child(if zh { "重连" } else { "Reconnect" }),
                        )
                        .when(connected || connecting, |el| {
                            el.child(
                                div()
                                    .id("mon-disconnect")
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .cursor_pointer()
                                    .bg(p.elevated)
                                    .border_1()
                                    .border_color(p.border_soft)
                                    .text_xs()
                                    .text_color(p.text_dim)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.disconnect_monitor(cx);
                                    }))
                                    .child(if zh { "断开" } else { "Stop" }),
                            )
                        }),
                ),
        )
        // Tabs + Search Bar Row
        .child(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(8.0))
                .bg(p.rail)
                .border_b_1()
                .border_color(p.border_soft)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("mon-tab-active")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .border_1()
                                .bg(if tab == MonitorTab::Active { wall_soft } else { p.card })
                                .border_color(if tab == MonitorTab::Active {
                                    wall_accent
                                } else {
                                    p.border_soft
                                })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if tab == MonitorTab::Active {
                                    wall_accent
                                } else {
                                    p.text_dim
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.monitor.tab = MonitorTab::Active;
                                    this.reconcile_monitor_slots();
                                    cx.notify();
                                }))
                                .child(if zh {
                                    format!("活跃大屏 ({occupied_slot_count})")
                                } else {
                                    format!("Active Wall ({occupied_slot_count})")
                                }),
                        )
                        .child(
                            div()
                                .id("mon-tab-all")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .border_1()
                                .bg(if tab == MonitorTab::All { wall_soft } else { p.card })
                                .border_color(if tab == MonitorTab::All {
                                    wall_accent
                                } else {
                                    p.border_soft
                                })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if tab == MonitorTab::All {
                                    wall_accent
                                } else {
                                    p.text_dim
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.monitor.tab = MonitorTab::All;
                                    cx.notify();
                                }))
                                .child(if zh {
                                    format!("全部房间 ({total_rooms})")
                                } else {
                                    format!("All Rooms ({total_rooms})")
                                }),
                        )
                        .child(
                            div()
                                .id("mon-tab-calls")
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .border_1()
                                .bg(if tab == MonitorTab::Calls { wall_soft } else { p.card })
                                .border_color(if tab == MonitorTab::Calls {
                                    wall_accent
                                } else {
                                    p.border_soft
                                })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if tab == MonitorTab::Calls {
                                    wall_accent
                                } else {
                                    p.text_dim
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.monitor.tab = MonitorTab::Calls;
                                    cx.notify();
                                }))
                                .child(if zh {
                                    format!("通话记录 ({wall_rec_count})")
                                } else {
                                    format!("Call Log ({wall_rec_count})")
                                }),
                        )
                        .child(div().w(px(210.0)).child(Input::new(monitor_search)))
                        .child(
                            div()
                                .id("mon-select-all")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .whitespace_nowrap()
                                .flex_shrink_0()
                                .border_1()
                                .bg(if can_select_all { p.ok_soft } else { p.card })
                                .border_color(if can_select_all { p.ok } else { p.border_soft })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if can_select_all { p.ok } else { p.text_muted })
                                .when(can_select_all, |el| el.cursor_pointer())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.monitor_subscribe_many(select_all_keys.clone(), cx);
                                }))
                                .child(if can_select_all {
                                    if zh {
                                        format!("全选 ({unsubscribed_visible_count})")
                                    } else {
                                        format!("Select All ({unsubscribed_visible_count})")
                                    }
                                } else if zh {
                                    "全选".to_string()
                                } else {
                                    "Select All".to_string()
                                }),
                        )
                        .child(
                            div()
                                .id("mon-clear-all")
                                .px(px(10.0))
                                .py(px(5.0))
                                .rounded(px(8.0))
                                .whitespace_nowrap()
                                .flex_shrink_0()
                                .border_1()
                                .bg(if can_clear_all { p.tx_soft } else { p.card })
                                .border_color(if can_clear_all { p.tx } else { p.border_soft })
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(if can_clear_all { p.tx } else { p.text_muted })
                                .when(can_clear_all, |el| el.cursor_pointer())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.monitor_unsubscribe_all(cx);
                                }))
                                .child(if can_clear_all {
                                    if zh {
                                        format!("全部取消 ({subscribed_count})")
                                    } else {
                                        format!("Clear All ({subscribed_count})")
                                    }
                                } else if zh {
                                    "全部取消".to_string()
                                } else {
                                    "Clear All".to_string()
                                }),
                        ),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(if tab == MonitorTab::Active {
                            if extra_live_cards > 0 {
                                if zh {
                                    format!(
                                        "已收听 {subscribed_count} · 置顶 {extra_live_cards} · 房间 {shown_count} / {}",
                                        mon.slots.len()
                                    )
                                } else {
                                    format!(
                                        "Listening {subscribed_count} · Pinned {extra_live_cards} · {shown_count} / {}",
                                        mon.slots.len()
                                    )
                                }
                            } else if zh {
                                format!("已收听 {subscribed_count} · 占用 {shown_count} / {}", mon.slots.len())
                            } else {
                                format!("Listening {subscribed_count} · {shown_count} / {}", mon.slots.len())
                            }
                        } else if tab == MonitorTab::All && extra_live_cards > 0 {
                            if zh {
                                format!("已收听 {subscribed_count} · 置顶 {extra_live_cards} · 房间 {shown_count} / {total_rooms}")
                            } else {
                                format!("Listening {subscribed_count} · Pinned {extra_live_cards} · {shown_count} / {total_rooms}")
                            }
                        } else if zh {
                            format!("已收听 {subscribed_count} · 显示 {shown_count} / {total_rooms}")
                        } else {
                            format!("Listening {subscribed_count} · {shown_count} / {total_rooms}")
                        }),
                ),
        )
        // Anonymous tip banner
        .when(!logged_in, |el| {
            el.child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(7.0))
                    .bg(p.fmo_soft)
                    .border_b_1()
                    .border_color(rgba(0x5bc0ff44))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.fmo)
                            .child(if zh {
                                "匿名模式可直接监听公开房间并收听实时语音；登录后可解锁私密房间与一键加入群组。"
                            } else {
                                "Anonymous mode can monitor and listen to public rooms. Sign in for private rooms and one-click group switching."
                            }),
                    )
                    .child(
                        div()
                            .id("mon-login-btn")
                            .px(px(10.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .bg(p.card)
                            .border_1()
                            .border_color(p.fmo)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fmo)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_login_modal(cx);
                            }))
                            .child(if zh { "去登录" } else { "Sign In" }),
                    ),
            )
        })
        // Error banner
        .when(!error_msg.is_empty(), |el| {
            el.child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(7.0))
                    .bg(p.tx_soft)
                    .border_b_1()
                    .border_color(p.tx)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(div().text_xs().text_color(p.tx).child(error_msg))
                    .child(
                        div()
                            .id("mon-retry-btn")
                            .px(px(10.0))
                            .py(px(3.0))
                            .rounded(px(6.0))
                            .cursor_pointer()
                            .bg(p.card)
                            .border_1()
                            .border_color(p.tx)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.tx)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.connect_monitor(cx);
                            }))
                            .child(if zh { "重试" } else { "Retry" }),
                    ),
            )
        })
        // Slot-Locked Active Wall / Stable All-Rooms Grid
        .child(
            div()
                .id("mon-grid-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .p(px(16.0))
                .child(if tab == MonitorTab::Calls {
                    div()
                        .w_full()
                        .h_full()
                        .flex()
                        .flex_col()
                        .child(render_recordings_panel(state, Some(AppMode::Monitor), cx))
                        .into_any_element()
                } else if tab == MonitorTab::All && cards.is_empty() {
                    div()
                        .w_full()
                        .py(px(72.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text_dim)
                                .child(if connecting {
                                    if zh { "正在连接 NRL 监听服务…" } else { "Connecting to NRL monitor…" }
                                } else if !connected {
                                    if zh { "监听服务未连接，点击右上角「重连」开始监听" } else { "Monitor disconnected. Click Reconnect to start." }
                                } else if total_rooms == 0 {
                                    if zh { "服务器暂未返回房间列表" } else { "No rooms reported by server yet" }
                                } else if zh {
                                    "没有匹配搜索条件的房间"
                                } else {
                                    "No matching rooms"
                                }),
                        )
                        .into_any_element()
                } else {
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(12.0))
                        .children(cards)
                        .into_any_element()
                }),
        )
}

fn render_fmo_wall_card(
    state: &AppState,
    hovered: bool,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let f = &state.fmo;
    let is_tx = state.is_mode_tx(AppMode::Fmo);
    let is_rx = !is_tx && (!f.active_speaker.trim().is_empty() || f.rx_level > 0.015);
    let level = if is_tx { f.tx_level } else { f.rx_level };
    let muted = f.rx_muted;

    let (card_bg, card_border) = if is_tx {
        (p.tx_soft, p.tx)
    } else if is_rx {
        (p.rx_fmo_soft, p.rx_fmo)
    } else {
        (p.fmo_soft, if hovered { p.fmo } else { p.border })
    };
    let meter_color = if is_tx {
        p.tx
    } else if is_rx {
        p.rx_fmo
    } else {
        p.fmo
    };

    let srv_name = {
        let resolved = f.resolved_server_name();
        if !resolved.is_empty() {
            resolved
        } else if !f.server_host.trim().is_empty() {
            f.server_host.trim().to_string()
        } else {
            "FMO".to_string()
        }
    };

    let speaker_text = if is_tx {
        if f.callsign.trim().is_empty() {
            state.config.callsign.clone()
        } else {
            f.callsign.clone()
        }
    } else if !f.active_speaker.trim().is_empty() {
        f.active_speaker.trim().to_string()
    } else if is_rx {
        if zh { "语音接收中".into() } else { "RX Audio".into() }
    } else if zh {
        "守候中".into()
    } else {
        "Standby".into()
    };

    let sub_info = if is_rx && !f.speaker_geo_line.trim().is_empty() {
        f.speaker_geo_line.trim().to_string()
    } else if !f.server_host.trim().is_empty() {
        if f.server_port > 0 {
            format!("{}:{}", f.server_host.trim(), f.server_port)
        } else {
            f.server_host.trim().to_string()
        }
    } else {
        String::new()
    };

    let codec_raw = f.rx_codec.trim().to_ascii_uppercase();
    let codec_lbl = if codec_raw.is_empty() {
        None
    } else if codec_raw.contains("OPUS") {
        Some("OPUS")
    } else if codec_raw.contains("ADPCM") {
        Some("ADPCM")
    } else {
        Some("PCM")
    };

    let status_lbl = if is_tx {
        if zh { "发射中" } else { "TX" }
    } else if is_rx {
        if zh { "来话中" } else { "LIVE" }
    } else if muted {
        if zh { "已静音" } else { "Muted" }
    } else if zh {
        "在线"
    } else {
        "Online"
    };
    let (st_bg, st_fg): (Hsla, Hsla) = if is_tx {
        (p.tx, rgb(0xffffff).into())
    } else if is_rx {
        (p.rx_fmo, rgb(0x061019).into())
    } else if muted {
        (p.warn_soft, p.warn)
    } else {
        (p.ok_soft, p.ok)
    };

    div()
        .id("mon-card-fmo")
        .w(px(238.0))
        .h(px(148.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .bg(card_bg)
        .border_1()
        .border_color(card_border)
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(6.0))
        .on_hover(cx.listener(|this, &is_hov, _, cx| {
            if is_hov {
                if this.hovered_monitor_room.as_deref() != Some("__wall_fmo__") {
                    this.hovered_monitor_room = Some("__wall_fmo__".to_string());
                    cx.notify();
                }
            } else if this.hovered_monitor_room.as_deref() == Some("__wall_fmo__") {
                this.hovered_monitor_room = None;
                cx.notify();
            }
        }))
        // Top section: mode/codec badges + status + server name
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(5.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .px(px(6.0))
                                        .py(px(1.5))
                                        .rounded(px(5.0))
                                        .bg(p.fmo)
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(rgb(0x061019))
                                        .whitespace_nowrap()
                                        .child("FMO"),
                                )
                                .when_some(codec_lbl, |el, cl| {
                                    let (cf, cb, cbd) = codec_colors(cl);
                                    el.child(
                                        div()
                                            .px(px(4.5))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(cb)
                                            .border_1()
                                            .border_color(cbd)
                                            .text_size(px(9.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(cf)
                                            .whitespace_nowrap()
                                            .child(cl),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(5.0))
                                .bg(st_bg)
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(st_fg)
                                .whitespace_nowrap()
                                .flex_shrink_0()
                                .child(status_lbl),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .whitespace_nowrap()
                        .truncate()
                        .child(srv_name),
                ),
        )
        // Middle section: speaker + geo/host + VU meter
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .min_w_0()
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(if is_tx {
                                    p.tx
                                } else if is_rx {
                                    p.rx_fmo
                                } else {
                                    p.fmo
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(if is_tx || is_rx { px(16.0) } else { px(12.0) })
                                .font_weight(if is_tx || is_rx {
                                    FontWeight::EXTRA_BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_tx {
                                    p.tx
                                } else if is_rx {
                                    p.rx_fmo
                                } else {
                                    p.text_muted
                                })
                                .whitespace_nowrap()
                                .truncate()
                                .child(speaker_text),
                        ),
                )
                .child(
                    div()
                        .h(px(14.0))
                        .text_size(px(10.0))
                        .text_color(if is_rx && !f.speaker_geo_line.trim().is_empty() {
                            p.warn
                        } else {
                            p.text_muted
                        })
                        .whitespace_nowrap()
                        .truncate()
                        .child(sub_info),
                )
                .child(vu_meter(level, level, meter_color, 5.0)),
        )
        // Bottom fixed 28px row
        .child(if hovered {
            div()
                .h(px(28.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id("mon-fmo-mute")
                        .flex_1()
                        .h(px(28.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .bg(if muted { p.warn_soft } else { p.elevated })
                        .border_color(if muted { p.warn } else { p.border_soft })
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if muted { p.warn } else { p.text_dim })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_fmo_mute(cx);
                        }))
                        .child(if muted {
                            if zh { "取消静音" } else { "Unmute" }
                        } else if zh {
                            "静音"
                        } else {
                            "Mute"
                        }),
                )
                .child(
                    div()
                        .id("mon-fmo-open")
                        .flex_1()
                        .h(px(28.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .bg(p.fmo_soft)
                        .border_1()
                        .border_color(p.fmo)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.fmo)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.set_mode(AppMode::Fmo, cx);
                        }))
                        .child(if zh { "进入 FMO" } else { "Open FMO" }),
                )
                .into_any_element()
        } else {
            div()
                .h(px(28.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when(muted, |el| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(p.warn_soft)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.warn)
                            .child(if zh { "已静音" } else { "Muted" }),
                    )
                })
                .when(!muted, |el| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(p.card)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fmo)
                            .child(if zh { "MQTT 在线" } else { "MQTT Live" }),
                    )
                })
                .into_any_element()
        })
}

fn render_dmr_slot_wall_card(
    state: &AppState,
    slot: u8,
    hovered: bool,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let snap = &state.dmr_snapshot;
    let cfg = &snap.config;
    let active_slot = cfg.slot == slot;
    let is_tx = state.is_mode_tx(AppMode::Dmr) && active_slot;
    let active_call = if slot == 1 {
        snap.active_slot1.as_ref()
    } else {
        snap.active_slot2.as_ref()
    };
    let has_rx = !is_tx && active_call.is_some();
    let level = if is_tx {
        state.dmr_tx_level
    } else if slot == 1 {
        state.dmr_rx_slot1
    } else {
        state.dmr_rx_slot2
    };
    let tx_tg_id = if slot == 1 {
        cfg.slot1_talkgroup
    } else {
        cfg.slot2_talkgroup
    };
    let rx_tg_id = active_call
        .filter(|c| c.talkgroup_id > 0)
        .map(|c| c.talkgroup_id)
        .unwrap_or(tx_tg_id);
    let tg_differs = has_rx
        && active_call
            .map(|c| c.talkgroup_id > 0 && c.talkgroup_id != tx_tg_id)
            .unwrap_or(false);
    let tg_label = wall_dmr_tg_label(
        cfg,
        rx_tg_id,
        active_call.map(|c| c.talkgroup_name.as_str()).unwrap_or(""),
    );

    let (slot_accent, slot_soft) = if slot == 1 {
        (p.fmo, p.fmo_soft)
    } else {
        (p.dmr, p.dmr_soft)
    };
    let (card_bg, card_border) = if is_tx {
        (p.tx_soft, p.tx)
    } else if has_rx {
        (p.rx_dmr_soft, p.rx_dmr)
    } else if active_slot {
        (slot_soft, slot_accent)
    } else {
        (p.card, if hovered { slot_accent } else { p.border })
    };
    let meter_color = if is_tx {
        p.tx
    } else if has_rx {
        p.rx_dmr
    } else {
        slot_accent
    };

    let (callsign_text, id_badge) = if is_tx {
        (
            cfg.callsign.clone(),
            if cfg.dmr_id > 0 {
                format!("ID {}", cfg.dmr_id)
            } else {
                String::new()
            },
        )
    } else if let Some(call) = active_call {
        (
            call.speaker.clone(),
            if call.source_id > 0 {
                format!("ID {}", call.source_id)
            } else {
                String::new()
            },
        )
    } else {
        (
            if zh { "守候中".into() } else { "Standby".into() },
            String::new(),
        )
    };

    let sub_info = if tg_differs {
        if zh {
            format!("发射组 TG {tx_tg_id}")
        } else {
            format!("TX TG {tx_tg_id}")
        }
    } else if let Some(call) = active_call.filter(|_| has_rx) {
        let mut parts = Vec::new();
        if !call.name.trim().is_empty() {
            parts.push(call.name.trim().to_string());
        }
        if !call.location.trim().is_empty() {
            parts.push(call.location.trim().to_string());
        }
        if parts.is_empty() {
            format!("CC{} · {}", cfg.color_code, cfg.server)
        } else {
            parts.join(" · ")
        }
    } else {
        format!("CC{} · {}", cfg.color_code, cfg.server)
    };

    let (c_fg, c_bg, c_bd) = codec_colors("AMBE+");
    let hover_key = if slot == 1 {
        "__wall_dmr_ts1__"
    } else {
        "__wall_dmr_ts2__"
    };

    div()
        .id(if slot == 1 {
            "mon-card-dmr-ts1"
        } else {
            "mon-card-dmr-ts2"
        })
        .w(px(238.0))
        .h(px(148.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .bg(card_bg)
        .border_1()
        .border_color(card_border)
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(6.0))
        .on_hover(cx.listener(move |this, &is_hov, _, cx| {
            if is_hov {
                if this.hovered_monitor_room.as_deref() != Some(hover_key) {
                    this.hovered_monitor_room = Some(hover_key.to_string());
                    cx.notify();
                }
            } else if this.hovered_monitor_room.as_deref() == Some(hover_key) {
                this.hovered_monitor_room = None;
                cx.notify();
            }
        }))
        // Top section: DMR + TS badge + AMBE+ + status | TG label
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .px(px(5.0))
                                        .py(px(1.5))
                                        .rounded(px(4.0))
                                        .bg(slot_accent)
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(rgb(0x061019))
                                        .whitespace_nowrap()
                                        .child(format!("TS{slot}")),
                                )
                                .child(
                                    div()
                                        .px(px(4.5))
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .bg(c_bg)
                                        .border_1()
                                        .border_color(c_bd)
                                        .text_size(px(9.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c_fg)
                                        .whitespace_nowrap()
                                        .child("AMBE+"),
                                ),
                        )
                        .child(if is_tx {
                            div()
                                .px(px(5.5))
                                .py(px(1.0))
                                .rounded(px(5.0))
                                .bg(p.tx)
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .whitespace_nowrap()
                                .child(if zh { "发射中" } else { "TX" })
                        } else if has_rx {
                            div()
                                .px(px(5.5))
                                .py(px(1.0))
                                .rounded(px(5.0))
                                .bg(p.rx_dmr)
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x061019))
                                .whitespace_nowrap()
                                .child(if zh { "来话中" } else { "LIVE" })
                        } else if active_slot {
                            div()
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(slot_accent)
                                .whitespace_nowrap()
                                .child(if zh { "发射时隙" } else { "TX SLOT" })
                        } else {
                            div()
                                .text_size(px(9.5))
                                .text_color(p.text_muted)
                                .whitespace_nowrap()
                                .child("DMR")
                        }),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if tg_differs { p.warn } else { p.text })
                        .whitespace_nowrap()
                        .truncate()
                        .child(tg_label),
                ),
        )
        // Middle section: callsign + ID + sub-info + VU meter
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .min_w_0()
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(if is_tx {
                                    p.tx
                                } else if has_rx {
                                    p.rx_dmr
                                } else if active_slot {
                                    slot_accent
                                } else {
                                    p.offline
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(if is_tx || has_rx { px(16.0) } else { px(12.0) })
                                .font_weight(if is_tx || has_rx {
                                    FontWeight::EXTRA_BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if is_tx {
                                    p.tx
                                } else if has_rx {
                                    p.rx_dmr
                                } else {
                                    p.text_muted
                                })
                                .whitespace_nowrap()
                                .truncate()
                                .child(callsign_text),
                        )
                        .when(!id_badge.is_empty(), |el| {
                            el.child(
                                div()
                                    .px(px(4.5))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(card_border)
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if is_tx { p.tx } else { p.rx_dmr })
                                    .flex_shrink_0()
                                    .whitespace_nowrap()
                                    .child(id_badge),
                            )
                        }),
                )
                .child(
                    div()
                        .h(px(14.0))
                        .text_size(px(10.0))
                        .text_color(if tg_differs { p.warn } else { p.text_muted })
                        .whitespace_nowrap()
                        .truncate()
                        .child(sub_info),
                )
                .child(vu_meter(level, level, meter_color, 5.0)),
        )
        // Bottom fixed 28px row
        .child(if hovered {
            div()
                .h(px(28.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(if active_slot {
                    div()
                        .flex_1()
                        .h(px(28.0))
                        .rounded(px(7.0))
                        .bg(slot_soft)
                        .border_1()
                        .border_color(slot_accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(slot_accent)
                        .child(if zh { "当前发射" } else { "TX Active" })
                        .into_any_element()
                } else {
                    div()
                        .id(if slot == 1 {
                            "mon-dmr-sel-ts1"
                        } else {
                            "mon-dmr-sel-ts2"
                        })
                        .flex_1()
                        .h(px(28.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .bg(p.elevated)
                        .border_1()
                        .border_color(p.border_soft)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text_dim)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.dmr_select_slot(slot, cx);
                        }))
                        .child(if zh { "设为发射" } else { "Set TX" })
                        .into_any_element()
                })
                .child(
                    div()
                        .id(if slot == 1 {
                            "mon-dmr-open-ts1"
                        } else {
                            "mon-dmr-open-ts2"
                        })
                        .flex_1()
                        .h(px(28.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .bg(slot_soft)
                        .border_1()
                        .border_color(slot_accent)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(slot_accent)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.dmr_select_slot(slot, cx);
                            this.set_mode(AppMode::Dmr, cx);
                        }))
                        .child(if zh { "进入 DMR" } else { "Open DMR" }),
                )
                .into_any_element()
        } else {
            div()
                .h(px(28.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when(active_slot, |el| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(slot_soft)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(slot_accent)
                            .child(if zh { "发射时隙" } else { "TX Slot" }),
                    )
                })
                .when(has_rx, |el| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(p.rx_dmr_soft)
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.rx_dmr)
                            .child(if zh { "来话中" } else { "Live" }),
                    )
                })
                .when(!active_slot && !has_rx, |el| {
                    el.child(
                        div()
                            .text_size(px(10.0))
                            .text_color(p.text_muted)
                            .child(if zh { "DMR 在线" } else { "DMR Live" }),
                    )
                })
                .into_any_element()
        })
}

fn render_empty_slot(slot_no: usize, zh: bool, filtered_out: bool) -> impl IntoElement {
    let p = palette();
    div()
        .w(px(238.0))
        .h(px(148.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .bg(rgba(0x0b152399))
        .border_1()
        .border_color(p.border_soft)
        .flex()
        .flex_col()
        .justify_between()
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(FontWeight::BOLD)
                .text_color(p.offline)
                .child(format!("S{slot_no:02}")),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(3.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(p.offline)
                        .child(if filtered_out {
                            if zh { "已筛选隐藏" } else { "Filtered" }
                        } else if zh {
                            "空位"
                        } else {
                            "Empty Slot"
                        }),
                )
                .when(!filtered_out, |el| {
                    el.child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgba(0x4b5c73aa))
                            .child(if zh { "等待活跃房间填入" } else { "Waiting for activity" }),
                    )
                }),
        )
        .child(div().h(px(10.0)))
}

fn render_room_card(
    room: MonitorRoom,
    is_sub: bool,
    hovered: bool,
    slot_no: Option<usize>,
    logged_in: bool,
    current_group_id: i32,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let (type_label, type_fg, type_bg) = room_type_meta(room.room_type, zh);
    let active = room.active;
    let is_current = logged_in && room.room_id != 0 && room.room_id == current_group_id;
    let wall_accent: Hsla = p.wall;
    let wall_soft: Hsla = p.wall_soft;

    let card_bg = if active {
        p.ok_soft
    } else if is_sub {
        rgba(0x0d2136ff).into()
    } else {
        p.card
    };
    let card_border = if active {
        p.ok
    } else if is_sub {
        wall_accent
    } else {
        p.border
    };

    let speaker_str = room.speaker_text();
    let speakers_text = if active {
        if speaker_str.is_empty() {
            if zh { "正在通话…".to_string() } else { "Speaking…".to_string() }
        } else {
            speaker_str
        }
    } else if is_sub {
        if zh { "收听中 · 常驻守候".to_string() } else { "Listening · Pinned".to_string() }
    } else if slot_no.is_some() {
        if zh { "刚结束 · 停留中".to_string() } else { "Recently active".to_string() }
    } else if zh {
        "守候中".to_string()
    } else {
        "Idle".to_string()
    };

    let room_key_sub = room.room_key.clone();
    let hover_key = room.room_key.clone();
    let room_id_join = room.room_id;
    let scope_tag = slot_no.map(|n| format!("s{n}")).unwrap_or_else(|| "a".into());
    let card_id = SharedString::from(format!("mon-card-{scope_tag}-{}", room.room_key));
    let sub_btn_id = SharedString::from(format!("mon-sub-{scope_tag}-{}", room.room_key));
    let join_btn_id = SharedString::from(format!("mon-join-{scope_tag}-{}", room.room_key));

    let name_display = if room.room_name.trim().is_empty() {
        format!("Room {}", room.room_id)
    } else {
        room.room_name.clone()
    };

    let online_label = if room.total_dev_number > 0 {
        if zh {
            format!("{}/{} 在线", room.online_dev_number, room.total_dev_number)
        } else {
            format!("{}/{} online", room.online_dev_number, room.total_dev_number)
        }
    } else if zh {
        format!("{} 在线", room.online_dev_number)
    } else {
        format!("{} online", room.online_dev_number)
    };

    div()
        .id(card_id)
        .w(px(238.0))
        .h(px(148.0))
        .p(px(12.0))
        .rounded(px(12.0))
        .bg(card_bg)
        .border_1()
        .border_color(if hovered && !active {
            wall_accent
        } else {
            card_border
        })
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(8.0))
        .on_hover(cx.listener(move |this, &is_hov, _, cx| {
            if is_hov {
                if this.hovered_monitor_room.as_deref() != Some(hover_key.as_str()) {
                    this.hovered_monitor_room = Some(hover_key.clone());
                    cx.notify();
                }
            } else if this.hovered_monitor_room.as_deref() == Some(hover_key.as_str()) {
                this.hovered_monitor_room = None;
                cx.notify();
            }
        }))
        // Top row: [slot] #id + type badge + name
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .when_some(slot_no, |el, n| {
                                    el.child(
                                        div()
                                            .px(px(4.0))
                                            .py(px(1.0))
                                            .rounded(px(4.0))
                                            .bg(rgba(0xffffff10))
                                            .text_size(px(9.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(p.text_muted)
                                            .child(format!("S{n:02}")),
                                    )
                                })
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(if active {
                                            p.ok
                                        } else if is_sub {
                                            wall_accent
                                        } else {
                                            p.text_muted
                                        })
                                        .child(format!("#{}", room.room_id)),
                                ),
                        )
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(1.0))
                                .rounded(px(5.0))
                                .bg(type_bg)
                                .text_size(px(10.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(type_fg)
                                .child(type_label),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .overflow_hidden()
                        .child(name_display),
                ),
        )
        // Middle: speaking / pinned / idle status + counts
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(if active {
                                    p.ok
                                } else if is_sub {
                                    wall_accent
                                } else if slot_no.is_some() {
                                    p.warn
                                } else {
                                    p.offline
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .font_weight(if active || is_sub {
                                    FontWeight::EXTRA_BOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(if active {
                                    p.ok
                                } else if is_sub {
                                    wall_accent
                                } else if slot_no.is_some() {
                                    p.warn
                                } else {
                                    p.text_muted
                                })
                                .overflow_hidden()
                                .child(speakers_text),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.0))
                        .text_size(px(10.0))
                        .text_color(p.text_muted)
                        .child(online_label)
                        .when(room.subscriber_count > 0, |el| {
                            el.child(if zh {
                                format!("{} 监听", room.subscriber_count)
                            } else {
                                format!("{} subs", room.subscriber_count)
                            })
                        }),
                ),
        )
        // Fixed-height bottom row: quiet status badges by default, action buttons on hover
        .child(if hovered {
            div()
                .h(px(28.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .id(sub_btn_id)
                        .flex_1()
                        .h(px(28.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .bg(if is_sub { wall_soft } else { p.elevated })
                        .border_color(if is_sub { wall_accent } else { p.border_soft })
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if is_sub { wall_accent } else { p.text_dim })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_monitor_subscribe(room_key_sub.clone(), cx);
                        }))
                        .child(if is_sub {
                            if zh { "收听中" } else { "Listening" }
                        } else if zh {
                            "收听"
                        } else {
                            "Listen"
                        }),
                )
                .child(if is_current {
                    div()
                        .flex_1()
                        .h(px(28.0))
                        .rounded(px(7.0))
                        .bg(p.ok_soft)
                        .border_1()
                        .border_color(p.ok)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.ok)
                        .child(if zh { "当前群组" } else { "Current" })
                        .into_any_element()
                } else {
                    div()
                        .id(join_btn_id)
                        .flex_1()
                        .h(px(28.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .bg(p.elevated)
                        .border_1()
                        .border_color(p.border_soft)
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if logged_in { p.nrl } else { p.text_muted })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.platform_logged_in {
                                this.switch_nrl_group(room_id_join, cx);
                            } else {
                                this.open_login_modal(cx);
                                this.set_toast(
                                    this.tr("请先登录 NRL 账号后再加入房间", "Sign in first to join a room").to_string(),
                                    false,
                                    cx,
                                );
                            }
                        }))
                        .child(if zh { "加入" } else { "Join" })
                        .into_any_element()
                })
                .into_any_element()
        } else {
            div()
                .h(px(28.0))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .when(is_sub, |el| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(wall_soft)
                            .border_1()
                            .border_color(rgba(0x38bdf866))
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(wall_accent)
                            .child(if zh { "收听中" } else { "Listening" }),
                    )
                })
                .when(is_current, |el| {
                    el.child(
                        div()
                            .px(px(6.0))
                            .py(px(2.0))
                            .rounded(px(5.0))
                            .bg(p.ok_soft)
                            .border_1()
                            .border_color(rgba(0x32e67a66))
                            .text_size(px(10.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.ok)
                            .child(if zh { "当前群组" } else { "Current" }),
                    )
                })
                .when(!is_sub && !is_current, |el| {
                    el.child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgba(0x7489a388))
                            .child(if zh { "悬停显示操作" } else { "Hover for actions" }),
                    )
                })
                .into_any_element()
        })
}
