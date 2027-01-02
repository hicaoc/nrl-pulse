use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px, rgb, rgba,
};

use crate::state::{AppMode, AppState, NrlTab, short_id};
use crate::theme::{codec_colors, palette};
use crate::widgets::hybrid_ptt::render_ptt_dock;
use crate::widgets::recordings::{
    recordings_for_mode, render_recording_card, render_recording_toolbar,
};

fn nrl_room_type_meta(group_type: i32, zh: bool) -> (&'static str, Hsla, Hsla) {
    match group_type {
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

fn group_matches_type_filter(group_type: i32, filter: Option<i32>) -> bool {
    match filter {
        None => true,
        Some(100) => !matches!(group_type, 0 | 1 | 2 | 4 | 5 | 6 | 7 | 8),
        Some(t) => group_type == t,
    }
}

pub fn render_nrl_view(
    state: &AppState,
    msg_input: &Entity<InputState>,
    server_search: &Entity<InputState>,
    group_search: &Entity<InputState>,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    let zh = state.zh();
    let snap = &state.nrl_snapshot;
    let connected = snap.connection == "connected";
    let is_tx = state.is_mode_tx(AppMode::Nrl);
    let is_rx = !is_tx && connected && !snap.active_speaker.trim().is_empty();

    let talker = if is_tx {
        format!("{}-{}", state.config.callsign, state.config.ssid)
    } else if !connected {
        "-".into()
    } else if snap.active_speaker.is_empty() {
        "---------".into()
    } else {
        format!("{}-{}", snap.active_speaker, snap.active_speaker_ssid)
    };
    let speaker_dev = if is_tx {
        state.lookup_nrl_device(&state.config.callsign, state.config.ssid)
    } else if is_rx {
        state.lookup_nrl_device(&snap.active_speaker, snap.active_speaker_ssid)
    } else if connected {
        state.lookup_nrl_device(&state.config.callsign, state.config.ssid)
    } else {
        None
    };
    let spk_model: Option<String> = speaker_dev
        .and_then(|d| d.clean_model())
        .map(str::to_string)
        .or_else(|| {
            if is_tx {
                Some("NRL Pulse".to_string())
            } else {
                None
            }
        });
    let spk_name: Option<String> = speaker_dev.and_then(|d| d.clean_name()).and_then(|n| {
        if spk_model
            .as_deref()
            .map(|m| m.eq_ignore_ascii_case(n))
            .unwrap_or(false)
        {
            None
        } else {
            Some(n.to_string())
        }
    });
    let spk_qth: Option<String> = speaker_dev.and_then(|d| d.clean_qth()).map(str::to_string);
    let spk_dmrid: Option<String> = speaker_dev
        .and_then(|d| d.clean_dmrid())
        .map(str::to_string);
    let is_live_talker = is_tx || is_rx;

    let server_q = server_search.read(cx).value().to_string().to_lowercase();
    let group_q = group_search.read(cx).value().to_string().to_lowercase();

    let total_room_devices = state.platform_devices.len();
    let online_room_devices = state.platform_devices.iter().filter(|d| d.is_online).count();
    let active_group_counts = state
        .platform_groups
        .iter()
        .find(|g| g.id == state.platform_current_group_id)
        .map(|g| (g.online_dev_number.max(0) as usize, g.total_dev_number.max(0) as usize));
    let (disp_online, disp_total) = if total_room_devices > 0 {
        (online_room_devices, total_room_devices)
    } else {
        active_group_counts.unwrap_or((0, 0))
    };

    let rx_speaker_cs = if is_rx {
        Some((snap.active_speaker.clone(), snap.active_speaker_ssid))
    } else {
        None
    };
    let own_cs = state.config.callsign.clone();
    let own_ssid = state.config.ssid;

    let mut sorted_online_devices: Vec<_> = state
        .platform_devices
        .iter()
        .filter(|d| d.is_online)
        .cloned()
        .collect();
    sorted_online_devices.sort_by(|a, b| {
        let a_spk = rx_speaker_cs
            .as_ref()
            .map(|(cs, s)| a.callsign.eq_ignore_ascii_case(cs) && a.ssid == *s)
            .unwrap_or(false);
        let b_spk = rx_speaker_cs
            .as_ref()
            .map(|(cs, s)| b.callsign.eq_ignore_ascii_case(cs) && b.ssid == *s)
            .unwrap_or(false);
        let a_own = a.callsign.eq_ignore_ascii_case(&own_cs) && a.ssid == own_ssid;
        let b_own = b.callsign.eq_ignore_ascii_case(&own_cs) && b.ssid == own_ssid;
        b_spk
            .cmp(&a_spk)
            .then_with(|| b_own.cmp(&a_own))
            .then_with(|| a.callsign.to_ascii_uppercase().cmp(&b.callsign.to_ascii_uppercase()))
            .then_with(|| a.ssid.cmp(&b.ssid))
    });

    div()
        .size_full()
        .flex()
        .flex_row()
        .gap(px(12.0))
        .p(px(12.0))
        // LEFT COLUMN (~60%): Main NRL stage + Rooms & Favorites
        .child(
            div()
                .flex_1()
                .min_w(px(340.0))
                .h_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                // Stage card
                .child(
                    div()
                        .w_full()
                        .p(px(16.0))
                        .rounded(px(16.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(if is_tx { p.tx } else if is_rx { p.rx_nrl } else { p.border })
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        // Header pills
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .id("nrl-conn-btn")
                                                .px(px(12.0))
                                                .py(px(5.0))
                                                .rounded_full()
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .bg(if connected { p.ok_soft } else { p.elevated })
                                                .border_1()
                                                .border_color(if connected { p.ok } else { p.border })
                                                .text_color(if connected { p.ok } else { p.text_dim })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if this.nrl_snapshot.connection == "connected"
                                                        || this.nrl_snapshot.connection == "connecting"
                                                    {
                                                        this.disconnect_nrl(cx);
                                                    } else {
                                                        this.connect_nrl(cx);
                                                    }
                                                }))
                                                .child(if connected {
                                                    if zh { "● NRL 已连接" } else { "● NRL Online" }
                                                } else if zh {
                                                    "○ 点击连接 NRL"
                                                } else {
                                                    "○ Connect NRL"
                                                }),
                                        )
                                        .child({
                                            let codec_lbl = if state.config.voice_codec == "opus" {
                                                "OPUS"
                                            } else {
                                                "G.711"
                                            };
                                            let (c_fg, c_bg, c_bd) = codec_colors(codec_lbl);
                                            div()
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .rounded(px(6.0))
                                                .bg(c_bg)
                                                .border_1()
                                                .border_color(c_bd)
                                                .text_size(px(11.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(c_fg)
                                                .child(codec_lbl)
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .child(chrono::Local::now().format("%H:%M:%S").to_string()),
                                        )
                                        .child(
                                            div()
                                                .id("nrl-mute-btn")
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded(px(8.0))
                                                .cursor_pointer()
                                                .text_xs()
                                                .bg(if !snap.is_monitoring { p.warn_soft } else { p.elevated })
                                                .border_1()
                                                .border_color(if !snap.is_monitoring { p.warn } else { p.border_soft })
                                                .text_color(if !snap.is_monitoring { p.warn } else { p.text_dim })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.toggle_nrl_monitor(cx);
                                                }))
                                                .child(if snap.is_monitoring {
                                                    if zh { "静音" } else { "Mute" }
                                                } else if zh {
                                                    "已静音"
                                                } else {
                                                    "Muted"
                                                }),
                                        ),
                                ),
                        )
                        // Huge talker callsign
                        .child(
                            div()
                                .py(px(10.0))
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(46.0))
                                        .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                        .text_color(if is_tx { p.tx } else if is_rx { p.rx_nrl } else { p.text_muted })
                                        .child(talker),
                                )
                                .child(
                                    div()
                                        .h(px(22.0))
                                        .w_full()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .overflow_hidden()
                                        .when_some(spk_model, |el, model| {
                                            let badge_fg = if is_tx {
                                                p.tx
                                            } else if is_rx {
                                                p.rx_nrl
                                            } else {
                                                p.text_dim
                                            };
                                            let badge_bg = if is_tx {
                                                p.tx_soft
                                            } else if is_rx {
                                                p.nrl_soft
                                            } else {
                                                p.elevated
                                            };
                                            let badge_bd = if is_tx {
                                                p.tx
                                            } else if is_rx {
                                                p.nrl
                                            } else {
                                                p.border_soft
                                            };
                                            el.child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.5))
                                                    .rounded(px(5.0))
                                                    .bg(badge_bg)
                                                    .border_1()
                                                    .border_color(badge_bd)
                                                    .text_size(px(10.5))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(badge_fg)
                                                    .flex_shrink_0()
                                                    .whitespace_nowrap()
                                                    .child(model),
                                            )
                                        })
                                        .when_some(spk_name, |el, name| {
                                            el.child(
                                                div()
                                                    .px(px(6.0))
                                                    .py(px(1.5))
                                                    .rounded(px(5.0))
                                                    .bg(p.elevated)
                                                    .border_1()
                                                    .border_color(p.border_soft)
                                                    .text_size(px(10.5))
                                                    .text_color(if is_live_talker {
                                                        p.text_dim
                                                    } else {
                                                        p.text_muted
                                                    })
                                                    .flex_shrink_0()
                                                    .whitespace_nowrap()
                                                    .child(name),
                                            )
                                        })
                                        .when_some(spk_qth, |el, qth| {
                                            el.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(if is_live_talker {
                                                        p.text_dim
                                                    } else {
                                                        p.text_muted
                                                    })
                                                    .whitespace_nowrap()
                                                    .truncate()
                                                    .child(format!("QTH: {qth}")),
                                            )
                                        })
                                        .when_some(spk_dmrid, |el, dmrid| {
                                            el.child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(p.text_muted)
                                                    .flex_shrink_0()
                                                    .whitespace_nowrap()
                                                    .child(format!("DMR {dmrid}")),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap_x(px(12.0))
                                        .gap_y(px(3.0))
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .child(
                                            div()
                                                .whitespace_nowrap()
                                                .child(format!("{}:{}", state.config.server, state.config.port)),
                                        )
                                        .child(
                                            div()
                                                .whitespace_nowrap()
                                                .child(state.config.server_name.clone()),
                                        )
                                        .child(
                                            div()
                                                .whitespace_nowrap()
                                                .child(state.current_group_name()),
                                        ),
                                ),
                        )
                        // Compact desktop PTT dock (never stretched full-width)
                        .child(render_ptt_dock(
                            "nrl-ptt-main",
                            "nrl",
                            is_tx,
                            connected,
                            p.nrl,
                            if is_tx {
                                if zh { "正在发射 (TX)".into() } else { "Transmitting (TX)".into() }
                            } else if connected {
                                if zh { "待机守候 · NRL 就绪".into() } else { "Standby · NRL Ready".into() }
                            } else if zh {
                                "NRL 未连接".into()
                            } else {
                                "NRL Offline".into()
                            },
                            format!(
                                "{} · {} {}",
                                state.current_group_name(),
                                if zh { "快捷键" } else { "Hotkey" },
                                state.config.ptt_key
                            ),
                            snap.tx_level,
                            if zh { "按住发射 / 轻按锁定".into() } else { "Hold to TX / Tap Lock".into() },
                            if zh { "发射中 · 轻按结束".into() } else { "TX ON AIR · Stop".into() },
                            cx,
                        ))
                        // Compact horizontally scrollable current-room online devices strip
                        .child(
                            div()
                                .w_full()
                                .pt(px(8.0))
                                .border_t_1()
                                .border_color(p.border_soft)
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .id("nrl-online-strip-badge")
                                        .px(px(7.0))
                                        .py(px(2.5))
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .flex_shrink_0()
                                        .bg(if disp_online > 0 { p.ok_soft } else { p.elevated })
                                        .border_1()
                                        .border_color(if disp_online > 0 { p.ok } else { p.border_soft })
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if disp_online > 0 { p.ok } else { p.text_muted })
                                        .whitespace_nowrap()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.nrl_tab = NrlTab::Devices;
                                            let gid = this.platform_current_group_id;
                                            this.refresh_nrl_group_devices(gid, cx);
                                            cx.notify();
                                        }))
                                        .child(if zh {
                                            format!("● 在线 {disp_online}/{disp_total}")
                                        } else {
                                            format!("● Online {disp_online}/{disp_total}")
                                        }),
                                )
                                .child(
                                    div()
                                        .id("nrl-online-chips-scroll")
                                        .flex_1()
                                        .min_w_0()
                                        .h(px(24.0))
                                        .overflow_x_scroll()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(5.0))
                                        .when(sorted_online_devices.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(p.text_muted)
                                                    .whitespace_nowrap()
                                                    .child(if zh {
                                                        "暂无在线设备详情，点击刷新"
                                                    } else {
                                                        "No online devices loaded"
                                                    }),
                                            )
                                        })
                                        .children(sorted_online_devices.iter().enumerate().map(|(i, dev)| {
                                            let is_spk = rx_speaker_cs
                                                .as_ref()
                                                .map(|(cs, s)| {
                                                    dev.callsign.eq_ignore_ascii_case(cs)
                                                        && dev.ssid == *s
                                                })
                                                .unwrap_or(false);
                                            let is_own = dev.callsign.eq_ignore_ascii_case(&own_cs)
                                                && dev.ssid == own_ssid;
                                            div()
                                                .id(short_id("nrl-on-chip", i))
                                                .flex_shrink_0()
                                                .px(px(7.0))
                                                .py(px(2.0))
                                                .rounded(px(6.0))
                                                .cursor_pointer()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(4.0))
                                                .bg(if is_spk { p.nrl_soft } else { p.elevated })
                                                .border_1()
                                                .border_color(if is_spk {
                                                    p.rx_nrl
                                                } else if is_own {
                                                    p.nrl
                                                } else {
                                                    p.border_soft
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.nrl_tab = NrlTab::Devices;
                                                    let gid = this.platform_current_group_id;
                                                    this.refresh_nrl_group_devices(gid, cx);
                                                    cx.notify();
                                                }))
                                                .child(
                                                    div()
                                                        .w(px(6.0))
                                                        .h(px(6.0))
                                                        .rounded_full()
                                                        .flex_shrink_0()
                                                        .bg(if is_spk { p.rx_nrl } else { p.ok }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .font_weight(if is_spk || is_own {
                                                            FontWeight::BOLD
                                                        } else {
                                                            FontWeight::NORMAL
                                                        })
                                                        .text_color(if is_spk {
                                                            p.rx_nrl
                                                        } else {
                                                            p.text
                                                        })
                                                        .whitespace_nowrap()
                                                        .child(format!("{}-{}", dev.callsign, dev.ssid)),
                                                )
                                        })),
                                )
                                .child(
                                    div()
                                        .id("nrl-online-open-full")
                                        .px(px(7.0))
                                        .py(px(2.5))
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .flex_shrink_0()
                                        .bg(if state.nrl_tab == NrlTab::Devices {
                                            p.nrl_soft
                                        } else {
                                            p.elevated
                                        })
                                        .border_1()
                                        .border_color(if state.nrl_tab == NrlTab::Devices {
                                            p.nrl
                                        } else {
                                            p.border_soft
                                        })
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if state.nrl_tab == NrlTab::Devices {
                                            p.nrl
                                        } else {
                                            p.text_dim
                                        })
                                        .whitespace_nowrap()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.nrl_tab = NrlTab::Devices;
                                            let gid = this.platform_current_group_id;
                                            this.refresh_nrl_group_devices(gid, cx);
                                            cx.notify();
                                        }))
                                        .child(if zh { "完整列表 ↗" } else { "All ↗" }),
                                ),
                        ),
                )
                // Bottom 2-col split: Favorites + Groups
                .child(
                    div()
                        .flex_1()
                        .min_h(px(180.0))
                        .flex()
                        .flex_row()
                        .gap(px(12.0))
                        // NRL Favorite Servers
                        .child(
                            div()
                                .flex_1()
                                .h_full()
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
                                        .text_color(p.nrl)
                                        .child(if zh { "NRL 收藏服务器" } else { "Favorite Servers" }),
                                )
                                .child(
                                    div()
                                        .id("nrl-favs-scroll")
                                        .flex_1()
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.0))
                                        .when(state.nrl_favorites.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .p(px(12.0))
                                                    .text_xs()
                                                    .text_color(p.text_muted)
                                                    .child(if zh {
                                                        "暂无收藏，可在右侧「服务器」列表点 ☆ 收藏"
                                                    } else {
                                                        "No favorites yet."
                                                    }),
                                            )
                                        })
                                        .children(state.nrl_favorites.iter().enumerate().map(|(i, srv)| {
                                            let selected = srv.host.eq_ignore_ascii_case(&state.config.server);
                                            let has_token = state.server_has_token(&srv.host);
                                            let has_acct = state.server_has_saved_account(&srv.host);
                                            let live_srv = state
                                                .platform_servers
                                                .iter()
                                                .find(|s| {
                                                    s.host.eq_ignore_ascii_case(&srv.host)
                                                        && s.port == srv.port
                                                });
                                            let (online, total) = live_srv
                                                .map(|s| (s.online, s.total))
                                                .unwrap_or((srv.online, srv.total));
                                            let srv_clone = srv.clone();
                                            div()
                                                .id(short_id("nrl-fav", i))
                                                .px(px(10.0))
                                                .py(px(7.0))
                                                .rounded(px(9.0))
                                                .cursor_pointer()
                                                .bg(if selected { p.nrl_soft } else { p.elevated })
                                                .border_1()
                                                .border_color(if selected { p.nrl } else { p.border_soft })
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.0))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.select_nrl_server(srv_clone.clone(), cx);
                                                }))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(2.0))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(6.0))
                                                                .min_w_0()
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_weight(FontWeight::BOLD)
                                                                        .text_color(if has_token { p.ok } else { p.text })
                                                                        .overflow_hidden()
                                                                        .child(srv.name.clone()),
                                                                )
                                                                .when(has_token, |el| {
                                                                    el.child(
                                                                        div()
                                                                            .px(px(5.0))
                                                                            .py(px(1.0))
                                                                            .rounded(px(5.0))
                                                                            .bg(p.ok_soft)
                                                                            .text_size(px(10.0))
                                                                            .font_weight(FontWeight::BOLD)
                                                                            .text_color(p.ok)
                                                                            .flex_shrink_0()
                                                                            .child(if zh { "已存Token" } else { "Token" }),
                                                                    )
                                                                })
                                                                .when(!has_token && has_acct, |el| {
                                                                    el.child(
                                                                        div()
                                                                            .px(px(5.0))
                                                                            .py(px(1.0))
                                                                            .rounded(px(5.0))
                                                                            .bg(p.card)
                                                                            .text_size(px(10.0))
                                                                            .text_color(p.text_muted)
                                                                            .flex_shrink_0()
                                                                            .child(if zh { "已存账号" } else { "Saved" }),
                                                                    )
                                                                }),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .text_color(p.text_muted)
                                                                .child(format!("{}:{}", srv.host, srv.port)),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(if online > 0 {
                                                            p.ok
                                                        } else {
                                                            p.text_muted
                                                        })
                                                        .child(format!("{online}/{total}")),
                                                )
                                        })),
                                ),
                        )
                        // Group Switch
                        .child({
                            let active_filter = state.nrl_group_type_filter;
                            let mut filter_pills = Vec::new();
                            if !state.platform_groups.is_empty() {
                                let all_active = active_filter.is_none();
                                filter_pills.push(
                                    div()
                                        .id("grp-filter-all")
                                        .px(px(6.0))
                                        .py(px(2.0))
                                        .rounded(px(5.0))
                                        .cursor_pointer()
                                        .border_1()
                                        .bg(if all_active { p.nrl_soft } else { p.elevated })
                                        .border_color(if all_active { p.nrl } else { p.border_soft })
                                        .text_size(px(10.0))
                                        .font_weight(if all_active {
                                            FontWeight::BOLD
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(if all_active { p.nrl } else { p.text_dim })
                                        .whitespace_nowrap()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_nrl_group_type_filter(None, cx);
                                        }))
                                        .child(if zh {
                                            format!("全部 {}", state.platform_groups.len())
                                        } else {
                                            format!("All {}", state.platform_groups.len())
                                        }),
                                );
                                for &t in &[0_i32, 1, 2, 4, 5, 6, 7, 8, 100] {
                                    let count = state
                                        .platform_groups
                                        .iter()
                                        .filter(|g| group_matches_type_filter(g.group_type, Some(t)))
                                        .count();
                                    let is_active = active_filter == Some(t);
                                    if count == 0 && !is_active {
                                        continue;
                                    }
                                    let (lbl, tc, tbg) = nrl_room_type_meta(t, zh);
                                    filter_pills.push(
                                        div()
                                            .id(SharedString::from(format!("grp-filter-{t}")))
                                            .px(px(6.0))
                                            .py(px(2.0))
                                            .rounded(px(5.0))
                                            .cursor_pointer()
                                            .border_1()
                                            .bg(if is_active { tbg } else { p.elevated })
                                            .border_color(if is_active { tc } else { p.border_soft })
                                            .text_size(px(10.0))
                                            .font_weight(if is_active {
                                                FontWeight::BOLD
                                            } else {
                                                FontWeight::NORMAL
                                            })
                                            .text_color(if is_active { tc } else { p.text_dim })
                                            .whitespace_nowrap()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                let next = if this.nrl_group_type_filter == Some(t) {
                                                    None
                                                } else {
                                                    Some(t)
                                                };
                                                this.set_nrl_group_type_filter(next, cx);
                                            }))
                                            .child(format!("{lbl} {count}")),
                                    );
                                }
                            }

                            let filtered_groups: Vec<_> = state
                                .platform_groups
                                .iter()
                                .enumerate()
                                .filter(|(_, g)| {
                                    group_matches_type_filter(g.group_type, active_filter)
                                        && (group_q.is_empty()
                                            || g.name.to_lowercase().contains(&group_q)
                                            || g.id.to_string().contains(&group_q))
                                })
                                .collect();
                            let no_match = state.platform_logged_in
                                && !state.platform_groups.is_empty()
                                && filtered_groups.is_empty();

                            div()
                                .flex_1()
                                .h_full()
                                .p(px(12.0))
                                .rounded(px(14.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_col()
                                .gap(px(7.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.nrl)
                                                .child(if zh { "群组 / 房间切换" } else { "Rooms" }),
                                        )
                                        .child(div().w(px(130.0)).child(Input::new(group_search))),
                                )
                                .when(!filter_pills.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .flex_row()
                                            .flex_wrap()
                                            .gap(px(4.0))
                                            .children(filter_pills),
                                    )
                                })
                                .child(
                                    div()
                                        .id("nrl-groups-scroll")
                                        .flex_1()
                                        .overflow_y_scroll()
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.0))
                                        .when(!state.platform_logged_in, |el| {
                                            el.child(
                                                div()
                                                    .id("nrl-open-login-hint")
                                                    .p(px(12.0))
                                                    .rounded(px(10.0))
                                                    .bg(p.elevated)
                                                    .text_xs()
                                                    .text_color(p.text_dim)
                                                    .cursor_pointer()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.open_login_modal(cx);
                                                    }))
                                                    .child(if zh {
                                                        "点击登录平台账号以切换房间"
                                                    } else {
                                                        "Click to sign in for room switching"
                                                    }),
                                            )
                                        })
                                        .when(no_match, |el| {
                                            el.child(
                                                div()
                                                    .p(px(12.0))
                                                    .text_xs()
                                                    .text_color(p.text_muted)
                                                    .child(if zh {
                                                        "当前筛选条件下无匹配房间"
                                                    } else {
                                                        "No matching rooms"
                                                    }),
                                            )
                                        })
                                        .children(filtered_groups.into_iter().map(|(i, g)| {
                                            let active = g.id == state.platform_current_group_id;
                                            let gid = g.id;
                                            let (t_label, t_color, t_bg) =
                                                nrl_room_type_meta(g.group_type, zh);
                                            div()
                                                .id(short_id("grp", i))
                                                .px(px(10.0))
                                                .py(px(7.0))
                                                .rounded(px(9.0))
                                                .cursor_pointer()
                                                .flex()
                                                .justify_between()
                                                .items_center()
                                                .gap(px(6.0))
                                                .bg(if active { p.nrl_soft } else { p.elevated })
                                                .border_1()
                                                .border_color(if active { p.nrl } else { p.border_soft })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.switch_nrl_group(gid, cx);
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
                                                                .font_weight(if active {
                                                                    FontWeight::BOLD
                                                                } else {
                                                                    FontWeight::NORMAL
                                                                })
                                                                .text_color(p.text)
                                                                .overflow_hidden()
                                                                .child(format!("{} · {}", g.id, g.name)),
                                                        )
                                                        .child(
                                                            div()
                                                                .px(px(5.0))
                                                                .py(px(1.0))
                                                                .rounded(px(4.0))
                                                                .bg(t_bg)
                                                                .text_size(px(9.5))
                                                                .text_color(t_color)
                                                                .flex_shrink_0()
                                                                .whitespace_nowrap()
                                                                .child(t_label),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_size(px(11.0))
                                                        .text_color(if g.online_dev_number > 0 {
                                                            p.ok
                                                        } else {
                                                            p.text_muted
                                                        })
                                                        .child(format!(
                                                            "{}/{}",
                                                            g.online_dev_number, g.total_dev_number
                                                        )),
                                                )
                                        })),
                                )
                        }),
                ),
        )
        // RIGHT COLUMN (~40%): 3 pure NRL tabs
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
                        .flex_row()
                        .gap(px(6.0))
                        .child(tab_btn("nrl-tab-msg", if zh { "通话记录" } else { "Call Log" }, state.nrl_tab == NrlTab::Messages, p.nrl, p.nrl_soft, NrlTab::Messages, cx))
                        .child(tab_btn(
                            "nrl-tab-dev",
                            if disp_online > 0 {
                                if zh {
                                    format!("在线设备 ({disp_online})")
                                } else {
                                    format!("Devices ({disp_online})")
                                }
                            } else if zh {
                                "在线设备".to_string()
                            } else {
                                "Devices".to_string()
                            },
                            state.nrl_tab == NrlTab::Devices,
                            p.nrl,
                            p.nrl_soft,
                            NrlTab::Devices,
                            cx,
                        ))
                        .child(tab_btn("nrl-tab-srv", if zh { "服务器" } else { "Servers" }, state.nrl_tab == NrlTab::Servers, p.nrl, p.nrl_soft, NrlTab::Servers, cx))
                        .child(tab_btn("nrl-tab-log", if zh { "日志" } else { "Logs" }, state.nrl_tab == NrlTab::Logs, p.nrl, p.nrl_soft, NrlTab::Logs, cx)),
                )
                .child(match state.nrl_tab {
                    NrlTab::Devices => {
                        let online_only = state.nrl_devices_online_only;
                        let mut dev_list: Vec<_> = state
                            .platform_devices
                            .iter()
                            .filter(|d| !online_only || d.is_online)
                            .cloned()
                            .collect();
                        dev_list.sort_by(|a, b| {
                            let a_spk = rx_speaker_cs
                                .as_ref()
                                .map(|(cs, s)| a.callsign.eq_ignore_ascii_case(cs) && a.ssid == *s)
                                .unwrap_or(false);
                            let b_spk = rx_speaker_cs
                                .as_ref()
                                .map(|(cs, s)| b.callsign.eq_ignore_ascii_case(cs) && b.ssid == *s)
                                .unwrap_or(false);
                            let a_own = a.callsign.eq_ignore_ascii_case(&own_cs) && a.ssid == own_ssid;
                            let b_own = b.callsign.eq_ignore_ascii_case(&own_cs) && b.ssid == own_ssid;
                            b_spk
                                .cmp(&a_spk)
                                .then_with(|| b.is_online.cmp(&a.is_online))
                                .then_with(|| b_own.cmp(&a_own))
                                .then_with(|| {
                                    a.callsign
                                        .to_ascii_uppercase()
                                        .cmp(&b.callsign.to_ascii_uppercase())
                                })
                                .then_with(|| a.ssid.cmp(&b.ssid))
                        });

                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(p.text)
                                                    .truncate()
                                                    .child(state.current_group_name()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.5))
                                                    .text_color(p.text_muted)
                                                    .child(if zh {
                                                        format!(
                                                            "在线 {online_room_devices} / 共 {total_room_devices}"
                                                        )
                                                    } else {
                                                        format!(
                                                            "Online {online_room_devices} / {total_room_devices}"
                                                        )
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(5.0))
                                            .flex_shrink_0()
                                            .child(
                                                div()
                                                    .id("nrl-dev-filter-online")
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(6.0))
                                                    .cursor_pointer()
                                                    .text_size(px(11.0))
                                                    .font_weight(FontWeight::BOLD)
                                                    .bg(if online_only { p.ok_soft } else { p.elevated })
                                                    .border_1()
                                                    .border_color(if online_only { p.ok } else { p.border_soft })
                                                    .text_color(if online_only { p.ok } else { p.text_dim })
                                                    .whitespace_nowrap()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.nrl_devices_online_only =
                                                            !this.nrl_devices_online_only;
                                                        cx.notify();
                                                    }))
                                                    .child(if online_only {
                                                        if zh { "仅在线" } else { "Online" }
                                                    } else if zh {
                                                        "全部"
                                                    } else {
                                                        "All"
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .id("nrl-dev-refresh")
                                                    .px(px(8.0))
                                                    .py(px(4.0))
                                                    .rounded(px(6.0))
                                                    .cursor_pointer()
                                                    .text_size(px(11.0))
                                                    .bg(p.elevated)
                                                    .border_1()
                                                    .border_color(p.border_soft)
                                                    .text_color(p.text_dim)
                                                    .whitespace_nowrap()
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        let gid = this.platform_current_group_id;
                                                        this.refresh_nrl_group_devices(gid, cx);
                                                    }))
                                                    .child(if zh { "刷新" } else { "Refresh" }),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .id("nrl-devices-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.0))
                                    .when(dev_list.is_empty(), |el| {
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
                                                    "当前房间暂无在线设备，可点击「刷新」或切换「全部」查看"
                                                } else {
                                                    "No online devices in this room. Click Refresh or toggle All."
                                                }),
                                        )
                                    })
                                    .children(dev_list.into_iter().enumerate().map(|(i, dev)| {
                                        let is_spk = rx_speaker_cs
                                            .as_ref()
                                            .map(|(cs, s)| {
                                                dev.callsign.eq_ignore_ascii_case(cs)
                                                    && dev.ssid == *s
                                            })
                                            .unwrap_or(false);
                                        let is_own = dev.callsign.eq_ignore_ascii_case(&own_cs)
                                            && dev.ssid == own_ssid;
                                        let model_opt = dev.clean_model().map(str::to_string);
                                        let mut meta_parts: Vec<String> = Vec::new();
                                        if let Some(name) = dev.clean_name() {
                                            if model_opt
                                                .as_deref()
                                                .map(|m| !m.eq_ignore_ascii_case(name))
                                                .unwrap_or(true)
                                            {
                                                meta_parts.push(name.to_string());
                                            }
                                        }
                                        if let Some(qth) = dev.clean_qth() {
                                            meta_parts.push(format!("QTH: {qth}"));
                                        }
                                        if let Some(dmrid) = dev.clean_dmrid() {
                                            meta_parts.push(format!("DMR {dmrid}"));
                                        }
                                        let meta_line = meta_parts.join(" · ");

                                        div()
                                            .id(short_id("nrl-dev-row", i))
                                            .flex_shrink_0()
                                            .px(px(10.0))
                                            .py(px(7.0))
                                            .rounded(px(9.0))
                                            .bg(if is_spk { p.nrl_soft } else { p.elevated })
                                            .border_1()
                                            .border_color(if is_spk {
                                                p.rx_nrl
                                            } else if is_own {
                                                p.nrl
                                            } else {
                                                p.border_soft
                                            })
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.0))
                                            .child(
                                                div()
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
                                                            .child(
                                                                div()
                                                                    .w(px(7.0))
                                                                    .h(px(7.0))
                                                                    .rounded_full()
                                                                    .flex_shrink_0()
                                                                    .bg(if is_spk {
                                                                        p.rx_nrl
                                                                    } else if dev.is_online {
                                                                        p.ok
                                                                    } else {
                                                                        p.offline
                                                                    }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(if is_spk {
                                                                        p.rx_nrl
                                                                    } else {
                                                                        p.text
                                                                    })
                                                                    .whitespace_nowrap()
                                                                    .child(format!(
                                                                        "{}-{}",
                                                                        dev.callsign, dev.ssid
                                                                    )),
                                                            )
                                                            .when(is_spk, |el| {
                                                                el.child(
                                                                    div()
                                                                        .px(px(4.5))
                                                                        .py(px(0.5))
                                                                        .rounded(px(4.0))
                                                                        .bg(p.nrl_soft)
                                                                        .text_size(px(9.5))
                                                                        .font_weight(FontWeight::BOLD)
                                                                        .text_color(p.rx_nrl)
                                                                        .flex_shrink_0()
                                                                        .whitespace_nowrap()
                                                                        .child(if zh {
                                                                            "讲话中"
                                                                        } else {
                                                                            "RX"
                                                                        }),
                                                                )
                                                            })
                                                            .when(is_own, |el| {
                                                                el.child(
                                                                    div()
                                                                        .px(px(4.5))
                                                                        .py(px(0.5))
                                                                        .rounded(px(4.0))
                                                                        .bg(p.card)
                                                                        .border_1()
                                                                        .border_color(p.nrl)
                                                                        .text_size(px(9.5))
                                                                        .text_color(p.nrl)
                                                                        .flex_shrink_0()
                                                                        .whitespace_nowrap()
                                                                        .child(if zh {
                                                                            "本机"
                                                                        } else {
                                                                            "Me"
                                                                        }),
                                                                )
                                                            })
                                                            .when_some(model_opt, |el, model| {
                                                                el.child(
                                                                    div()
                                                                        .px(px(5.0))
                                                                        .py(px(0.5))
                                                                        .rounded(px(4.0))
                                                                        .bg(p.card)
                                                                        .border_1()
                                                                        .border_color(p.border_soft)
                                                                        .text_size(px(9.5))
                                                                        .text_color(p.text_dim)
                                                                        .truncate()
                                                                        .child(model),
                                                                )
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(10.0))
                                                            .text_color(if dev.is_online {
                                                                p.ok
                                                            } else {
                                                                p.text_muted
                                                            })
                                                            .flex_shrink_0()
                                                            .whitespace_nowrap()
                                                            .child(if dev.is_online {
                                                                if zh { "在线" } else { "Online" }
                                                            } else if zh {
                                                                "离线"
                                                            } else {
                                                                "Off"
                                                            }),
                                                    ),
                                            )
                                            .when(!meta_line.is_empty(), |el| {
                                                el.child(
                                                    div()
                                                        .text_size(px(10.5))
                                                        .text_color(p.text_muted)
                                                        .truncate()
                                                        .child(meta_line),
                                                )
                                            })
                                    })),
                            )
                            .into_any_element()
                    }
                    NrlTab::Messages => {
                        let nrl_recs = recordings_for_mode(state, AppMode::Nrl);
                        let text_msgs: Vec<_> = state
                            .chat_messages
                            .iter()
                            .rev()
                            .filter(|m| {
                                m.type_.as_deref() != Some("voice")
                                    && !m.text.trim().is_empty()
                                    && !m.meta.to_ascii_uppercase().starts_with("FMO-")
                                    && !m.meta.to_ascii_uppercase().starts_with("DMR-")
                                    && !m.meta.to_ascii_uppercase().starts_with("WALL-")
                            })
                            .cloned()
                            .collect();
                        let playing_path = state.playing_recording_path.clone();
                        let hovered_id = state.hovered_recording_id.clone();
                        let both_empty = nrl_recs.is_empty() && text_msgs.is_empty();

                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(render_recording_toolbar(state, Some(AppMode::Nrl), text_msgs.len() + nrl_recs.len(), cx))
                            .child(
                                div()
                                    .id("nrl-chat-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .when(both_empty, |el| {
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
                                                    "暂无通话记录"
                                                } else {
                                                    "No call records yet"
                                                }),
                                        )
                                    })
                                    .children(text_msgs.into_iter().map(|m| {
                                        div()
                                            .w_full()
                                            .flex_shrink_0()
                                            .px(px(10.0))
                                            .py(px(8.0))
                                            .rounded(px(9.0))
                                            .bg(p.elevated)
                                            .border_1()
                                            .border_color(p.border_soft)
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .flex_shrink_0()
                                                    .h(px(18.0))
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
                                                            .child(
                                                                div()
                                                                    .px(px(4.5))
                                                                    .py(px(1.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(p.nrl_soft)
                                                                    .text_size(px(9.5))
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(p.nrl)
                                                                    .flex_shrink_0()
                                                                    .child(if zh { "消息" } else { "MSG" }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_size(px(10.0))
                                                                    .text_color(p.text_muted)
                                                                    .whitespace_nowrap()
                                                                    .child(m.meta),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(10.0))
                                                            .text_color(p.text_muted)
                                                            .flex_shrink_0()
                                                            .whitespace_nowrap()
                                                            .child(m.time),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .min_h(px(18.0))
                                                    .text_xs()
                                                    .line_height(px(18.0))
                                                    .text_color(p.text)
                                                    .child(m.text),
                                            )
                                    }))
                                    .children(nrl_recs.into_iter().enumerate().map(|(i, item)| {
                                        render_recording_card(
                                            item,
                                            i,
                                            "nrl-rec",
                                            playing_path.as_deref(),
                                            hovered_id.as_deref(),
                                            zh,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(8.0))
                                    .child(div().flex_1().child(Input::new(msg_input)))
                                    .child(
                                        div()
                                            .id("nrl-send-msg")
                                            .px(px(14.0))
                                            .h(px(34.0))
                                            .rounded(px(8.0))
                                            .bg(p.nrl)
                                            .text_color(gpui_kit::rgb(0x061019))
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .on_click(cx.listener({
                                                let msg_input = msg_input.clone();
                                                move |this, _, window, cx| {
                                                    let text = msg_input.read(cx).value().to_string();
                                                    this.send_nrl_text(text, cx);
                                                    msg_input.update(cx, |s, cx| s.set_value("", window, cx));
                                                }
                                            }))
                                            .child(if zh { "发送" } else { "Send" }),
                                    ),
                            )
                            .into_any_element()
                    }
                    NrlTab::Servers => div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(Input::new(server_search))
                        .child(
                            div()
                                .id("nrl-srv-scroll")
                                .flex_1()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .children(
                                    state
                                        .platform_servers
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, s)| {
                                            server_q.is_empty()
                                                || s.name.to_lowercase().contains(&server_q)
                                                || s.host.to_lowercase().contains(&server_q)
                                        })
                                        .map(|(i, srv)| {
                                            let selected = srv.host.eq_ignore_ascii_case(&state.config.server);
                                            let has_token = state.server_has_token(&srv.host);
                                            let has_acct = state.server_has_saved_account(&srv.host);
                                            let is_fav = state
                                                .nrl_favorites
                                                .iter()
                                                .any(|f| f.host.eq_ignore_ascii_case(&srv.host) && f.port == srv.port);
                                            let srv_sel = srv.clone();
                                            let srv_fav = srv.clone();
                                            let srv_auth = srv.clone();
                                            let host_logout = srv.host.clone();
                                            let hover_key = crate::state::norm_server_host(&srv.host);
                                            let is_hovered = state.hovered_nrl_server.as_deref()
                                                == Some(hover_key.as_str());
                                            div()
                                                .id(short_id("nrl-srv", i))
                                                .px(px(10.0))
                                                .py(px(7.0))
                                                .rounded(px(9.0))
                                                .cursor_pointer()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(8.0))
                                                .bg(if selected { p.nrl_soft } else { p.elevated })
                                                .border_1()
                                                .border_color(if selected { p.nrl } else { p.border_soft })
                                                .on_hover(cx.listener(move |this, &is_hov, _, cx| {
                                                    if is_hov {
                                                        if this.hovered_nrl_server.as_deref()
                                                            != Some(hover_key.as_str())
                                                        {
                                                            this.hovered_nrl_server =
                                                                Some(hover_key.clone());
                                                            cx.notify();
                                                        }
                                                    } else if this.hovered_nrl_server.as_deref()
                                                        == Some(hover_key.as_str())
                                                    {
                                                        this.hovered_nrl_server = None;
                                                        cx.notify();
                                                    }
                                                }))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.select_nrl_server(srv_sel.clone(), cx);
                                                }))
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        .flex()
                                                        .flex_col()
                                                        .gap(px(2.0))
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_row()
                                                                .items_center()
                                                                .gap(px(6.0))
                                                                .min_w_0()
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                                                        .text_color(if has_token { p.ok } else { p.text })
                                                                        .overflow_hidden()
                                                                        .child(srv.name.clone()),
                                                                )
                                                                .when(has_token, |el| {
                                                                    el.child(
                                                                        div()
                                                                            .px(px(5.0))
                                                                            .py(px(1.0))
                                                                            .rounded(px(5.0))
                                                                            .bg(p.ok_soft)
                                                                            .text_size(px(10.0))
                                                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                                                            .text_color(p.ok)
                                                                            .flex_shrink_0()
                                                                            .child(if zh { "已登录·Token" } else { "Token" }),
                                                                    )
                                                                })
                                                                .when(!has_token && has_acct, |el| {
                                                                    el.child(
                                                                        div()
                                                                            .px(px(5.0))
                                                                            .py(px(1.0))
                                                                            .rounded(px(5.0))
                                                                            .bg(p.card)
                                                                            .text_size(px(10.0))
                                                                            .text_color(p.text_muted)
                                                                            .flex_shrink_0()
                                                                            .child(if zh { "已存账号" } else { "Saved" }),
                                                                    )
                                                                }),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(10.0))
                                                                .text_color(p.text_muted)
                                                                .child(format!("{}:{} · {}/{}", srv.host, srv.port, srv.online, srv.total)),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(4.0))
                                                        .flex_shrink_0()
                                                        .when(is_hovered, |el| {
                                                            el.child(
                                                                div()
                                                                    .id(short_id("nrl-auth", i))
                                                                    .px(px(8.0))
                                                                    .py(px(3.0))
                                                                    .rounded(px(6.0))
                                                                    .bg(if has_token { p.tx_soft } else { p.fmo_soft })
                                                                    .text_size(px(11.0))
                                                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                                                    .text_color(if has_token { p.tx } else { p.fmo })
                                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                                        cx.stop_propagation();
                                                                        if has_token {
                                                                            this.logout_server(host_logout.clone(), cx);
                                                                        } else {
                                                                            this.open_login_for_server(srv_auth.clone(), cx);
                                                                        }
                                                                    }))
                                                                    .child(if has_token {
                                                                        if zh { "退出" } else { "Out" }
                                                                    } else if zh {
                                                                        "登录"
                                                                    } else {
                                                                        "In"
                                                                    }),
                                                            )
                                                        })
                                                        .child(
                                                            div()
                                                                .id(short_id("nrl-star", i))
                                                                .px(px(5.0))
                                                                .py(px(2.0))
                                                                .text_sm()
                                                                .text_color(if is_fav { p.warn } else { p.text_muted })
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.toggle_nrl_favorite(srv_fav.clone(), cx);
                                                                }))
                                                                .child(if is_fav { "★" } else { "☆" }),
                                                        ),
                                                )
                                        }),
                                ),
                        )
                        .into_any_element(),
                    NrlTab::Logs => div()
                        .id("nrl-logs-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .when(state.nrl_logs.is_empty(), |el| {
                            el.child(div().text_xs().text_color(p.text_muted).p(px(10.0)).child(
                                if zh { "暂无 NRL 运行日志" } else { "No NRL logs yet" },
                            ))
                        })
                        .children(state.nrl_logs.iter().take(120).map(|ev| {
                            div()
                                .text_size(px(11.0))
                                .text_color(if ev.tone == "warn" {
                                    p.warn
                                } else {
                                    p.text_dim
                                })
                                .child(format!("{} [{}] {}", ev.time, ev.title, ev.detail))
                        }))
                        .into_any_element(),
                }),
        )
}

fn tab_btn(
    id: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    accent: gpui_kit::Hsla,
    soft: gpui_kit::Hsla,
    tab: NrlTab,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    div()
        .id(id)
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .text_xs()
        .whitespace_nowrap()
        .font_weight(if active {
            gpui_kit::FontWeight::BOLD
        } else {
            gpui_kit::FontWeight::NORMAL
        })
        .bg(if active { soft } else { p.elevated })
        .border_1()
        .border_color(if active { accent } else { p.border_soft })
        .text_color(if active { accent } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.nrl_tab = tab;
            if tab == NrlTab::Devices {
                let gid = this.platform_current_group_id;
                this.refresh_nrl_group_devices(gid, cx);
            }
            cx.notify();
        }))
        .child(label.into())
}
