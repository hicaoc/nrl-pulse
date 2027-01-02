use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::state::{AppMode, AppState, FmoTab, short_id};
use crate::theme::{codec_colors, palette};
use crate::widgets::hybrid_ptt::render_ptt_dock;
use crate::widgets::recordings::{
    InlineDeleteAction, match_recording_for_call, recordings_for_mode,
    render_inline_recording_bar, render_recording_card, render_recording_toolbar,
};

pub fn render_fmo_view(
    state: &AppState,
    server_filter: &Entity<InputState>,
    user_filter: &Entity<InputState>,
    cx: &mut Context<AppState>,
) -> impl IntoElement {
    let p = palette();
    let zh = state.zh();
    let f = &state.fmo;
    let mqtt_ok = f.mqtt_state == "connected";
    let aprs_ok = matches!(f.aprs_state.as_str(), "verified" | "logged-in" | "listen-only");
    let is_tx = state.is_mode_tx(AppMode::Fmo);
    let is_rx = !is_tx && !f.active_speaker.trim().is_empty();
    let srv_name = f.resolved_server_name();
    let srv_addr = f.server_addr_text();
    let srv_display = if !srv_name.is_empty() {
        srv_name.clone()
    } else if !srv_addr.is_empty() {
        srv_addr.clone()
    } else if zh {
        "未选服务器".to_string()
    } else {
        "No Server".to_string()
    };

    let talker = if is_tx {
        if f.callsign.is_empty() { "-".into() } else { f.callsign.clone() }
    } else if is_rx {
        f.active_speaker.clone()
    } else if mqtt_ok {
        "---------".into()
    } else {
        "-".into()
    };

    let target_call = if is_tx {
        f.callsign.trim()
    } else if is_rx {
        f.active_speaker.trim()
    } else {
        f.callsign.trim()
    };
    let target_base = target_call
        .split('-')
        .next()
        .unwrap_or(target_call)
        .to_uppercase();
    let aprs_devices: Vec<_> = f
        .speaker_aprs_devices
        .iter()
        .filter(|d| !target_base.is_empty() && d.base_call == target_base)
        .take(4)
        .cloned()
        .collect();

    let srv_q = server_filter.read(cx).value().to_string().to_lowercase();
    let usr_q = user_filter.read(cx).value().to_string().to_lowercase();

    div()
        .size_full()
        .flex()
        .flex_row()
        .gap(px(12.0))
        .p(px(12.0))
        // LEFT COLUMN (~60%): FMO stage + Favorites
        .child(
            div()
                .flex_1()
                .min_w(px(420.0))
                .h_full()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .w_full()
                        .p(px(16.0))
                        .rounded(px(16.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(if is_tx { p.tx } else if is_rx { p.rx_fmo } else { p.border })
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        // Connection & action toolbar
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
                                                .id("fmo-mqtt-btn")
                                                .px(px(12.0))
                                                .py(px(5.0))
                                                .rounded_full()
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .bg(if mqtt_ok { p.ok_soft } else { p.elevated })
                                                .border_1()
                                                .border_color(if mqtt_ok { p.ok } else { p.border })
                                                .text_color(if mqtt_ok { p.ok } else { p.text_dim })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if this.fmo.mqtt_state == "connected" {
                                                        this.disconnect_fmo_mqtt(cx);
                                                    } else {
                                                        this.connect_fmo_mqtt(cx);
                                                    }
                                                }))
                                                .child(if mqtt_ok { "● FMO MQTT" } else { "○ FMO MQTT" }),
                                        )
                                        .child(
                                            div()
                                                .id("fmo-aprs-btn")
                                                .px(px(10.0))
                                                .py(px(5.0))
                                                .rounded_full()
                                                .cursor_pointer()
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .bg(if aprs_ok { p.fmo_soft } else { p.elevated })
                                                .border_1()
                                                .border_color(if aprs_ok { p.fmo } else { p.border })
                                                .text_color(if aprs_ok { p.fmo } else { p.text_dim })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    if this.fmo.aprs_state != "disconnected" && !this.fmo.aprs_state.is_empty() {
                                                        this.disconnect_fmo_aprs(cx);
                                                    } else {
                                                        this.connect_fmo_aprs(cx);
                                                    }
                                                }))
                                                .child(if aprs_ok { "● APRS" } else { "○ APRS" }),
                                        )
                                        .child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .rounded(px(6.0))
                                                .bg(p.elevated)
                                                .text_size(px(10.0))
                                                .text_color(if f.aprs_tx_state == "verified" {
                                                    p.ok
                                                } else {
                                                    p.text_muted
                                                })
                                                .child(format!(
                                                    "APRS↑ {}",
                                                    if f.aprs_tx_state == "verified" {
                                                        "OK"
                                                    } else {
                                                        "OFF"
                                                    }
                                                )),
                                        )
                                        .child({
                                            let codec_lbl = if !f.rx_codec.is_empty() {
                                                f.rx_codec.as_str()
                                            } else {
                                                "OPUS"
                                            };
                                            let (c_fg, c_bg, c_bd) = codec_colors(codec_lbl);
                                            div()
                                                .px(px(8.0))
                                                .py(px(4.0))
                                                .rounded(px(6.0))
                                                .bg(c_bg)
                                                .border_1()
                                                .border_color(c_bd)
                                                .text_size(px(10.0))
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .text_color(c_fg)
                                                .child(codec_lbl.to_string())
                                        }),
                                )
                                .child(
                                    div()
                                        .id("fmo-mute-btn")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(8.0))
                                        .cursor_pointer()
                                        .text_xs()
                                        .bg(if f.rx_muted { p.warn_soft } else { p.elevated })
                                        .border_1()
                                        .border_color(if f.rx_muted { p.warn } else { p.border_soft })
                                        .text_color(if f.rx_muted { p.warn } else { p.text_dim })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_fmo_mute(cx);
                                        }))
                                        .child(if f.rx_muted {
                                            if zh { "已静音" } else { "Muted" }
                                        } else if zh {
                                            "静音"
                                        } else {
                                            "Mute"
                                        }),
                                ),
                        )
                        // Huge FMO callsign + Server Name + APRS Geo & Devices strip
                        .child(
                            div()
                                .py(px(8.0))
                                .flex()
                                .flex_col()
                                .gap(px(7.0))
                                .child(
                                    div()
                                        .text_size(px(44.0))
                                        .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                        .text_color(if is_tx { p.tx } else if is_rx { p.rx_fmo } else { p.text_muted })
                                        .child(talker),
                                )
                                // Current FMO Server Name + Address + UID
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .px(px(8.0))
                                                .py(px(3.0))
                                                .rounded(px(6.0))
                                                .bg(if !srv_name.is_empty() { p.fmo_soft } else { p.elevated })
                                                .border_1()
                                                .border_color(if !srv_name.is_empty() { p.fmo } else { p.border_soft })
                                                .text_xs()
                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                .text_color(if !srv_name.is_empty() { p.fmo } else { p.text_muted })
                                                .child(srv_display.clone()),
                                        )
                                        .when(!srv_addr.is_empty() && !srv_addr.eq_ignore_ascii_case(&srv_name), |el| {
                                            el.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(p.text_muted)
                                                    .child(srv_addr.clone()),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .child(format!("UID {}", f.uid)),
                                        ),
                                )
                                .when(!f.speaker_geo_line.is_empty(), |el| {
                                    el.child(
                                        div()
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(7.0))
                                            .bg(p.warn_soft)
                                            .text_xs()
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .text_color(p.warn)
                                            .child(f.speaker_geo_line.clone()),
                                    )
                                })
                                // Auto-resolved APRS devices for this base callsign
                                .when(!target_base.is_empty(), |el| {
                                    let dev_count = aprs_devices.len();
                                    el.child(
                                        div()
                                            .w_full()
                                            .px(px(10.0))
                                            .py(px(7.0))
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
                                                    .flex_row()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(px(10.0))
                                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                                            .text_color(p.fmo)
                                                            .child(if zh {
                                                                format!("APRS 关联设备 · {target_base} ({dev_count})")
                                                            } else {
                                                                format!("APRS Devices · {target_base} ({dev_count})")
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(10.0))
                                                            .text_color(if aprs_ok { p.ok } else { p.text_muted })
                                                            .child(if aprs_ok {
                                                                if zh { "APRS 实时解析" } else { "APRS Live" }
                                                            } else if zh {
                                                                "APRS 未连接"
                                                            } else {
                                                                "APRS Offline"
                                                            }),
                                                    ),
                                            )
                                            .when(aprs_devices.is_empty(), |box_el| {
                                                box_el.child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(p.text_muted)
                                                        .child(if aprs_ok {
                                                            if zh {
                                                                "APRS-IS 自动解析中，收到同呼号其他 SSID 信标后自动显示"
                                                            } else {
                                                                "Auto-resolving other APRS SSIDs for this callsign…"
                                                            }
                                                        } else if zh {
                                                            "连接 APRS 后自动解析同呼号其他设备信标"
                                                        } else {
                                                            "Connect APRS to auto-resolve other SSIDs"
                                                        }),
                                                )
                                            })
                                            .children(aprs_devices.into_iter().map(|dev| {
                                                let mut meta_parts: Vec<String> = Vec::new();
                                                if dev.freq > 0.0 {
                                                    meta_parts.push(format!("{:.4}MHz", dev.freq));
                                                }
                                                if !dev.rig.trim().is_empty() {
                                                    meta_parts.push(dev.rig.trim().to_string());
                                                }
                                                if !dev.ant.trim().is_empty() {
                                                    let ant = dev.ant.trim();
                                                    if ant.chars().all(|c| c.is_ascii_digit()) {
                                                        meta_parts.push(if zh {
                                                            format!("天线:{ant}")
                                                        } else {
                                                            format!("ANT:{ant}")
                                                        });
                                                    } else {
                                                        meta_parts.push(ant.to_string());
                                                    }
                                                }
                                                if !dev.comment.trim().is_empty() {
                                                    meta_parts.push(dev.comment.trim().to_string());
                                                }
                                                let meta = meta_parts.join(" · ");
                                                div()
                                                    .w_full()
                                                    .flex()
                                                    .flex_row()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .px(px(6.0))
                                                            .py(px(1.5))
                                                            .rounded(px(5.0))
                                                            .bg(p.fmo_soft)
                                                            .text_size(px(10.0))
                                                            .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                                                            .text_color(p.fmo)
                                                            .flex_shrink_0()
                                                            .whitespace_nowrap()
                                                            .child(dev.callsign),
                                                    )
                                                    .when(!dev.device_model.trim().is_empty(), |r| {
                                                        r.child(
                                                            div()
                                                                .px(px(5.0))
                                                                .py(px(1.0))
                                                                .rounded(px(4.0))
                                                                .bg(p.card)
                                                                .border_1()
                                                                .border_color(p.border_soft)
                                                                .text_size(px(10.0))
                                                                .text_color(p.text_dim)
                                                                .flex_shrink_0()
                                                                .whitespace_nowrap()
                                                                .child(dev.device_model),
                                                        )
                                                    })
                                                    .when(!dev.symbol_label.trim().is_empty(), |r| {
                                                        r.child(
                                                            div()
                                                                .px(px(5.0))
                                                                .py(px(1.0))
                                                                .rounded(px(4.0))
                                                                .bg(p.warn_soft)
                                                                .text_size(px(10.0))
                                                                .text_color(p.warn)
                                                                .flex_shrink_0()
                                                                .whitespace_nowrap()
                                                                .child(dev.symbol_label),
                                                        )
                                                    })
                                                    .when(!dev.grid.trim().is_empty(), |r| {
                                                        r.child(
                                                            div()
                                                                .text_size(px(10.0))
                                                                .text_color(p.text_dim)
                                                                .flex_shrink_0()
                                                                .whitespace_nowrap()
                                                                .child(dev.grid),
                                                        )
                                                    })
                                                    .when(!meta.is_empty(), |r| {
                                                        r.child(
                                                            div()
                                                                .flex_1()
                                                                .min_w_0()
                                                                .truncate()
                                                                .text_size(px(10.0))
                                                                .text_color(p.text_muted)
                                                                .child(meta),
                                                        )
                                                    })
                                            })),
                                    )
                                }),
                        )
                        // Compact desktop PTT dock
                        .child(render_ptt_dock(
                            "fmo-ptt-main",
                            "fmo",
                            is_tx,
                            mqtt_ok,
                            p.fmo,
                            if is_tx {
                                if zh { "正在发射 (TX)".into() } else { "Transmitting (TX)".into() }
                            } else if is_rx {
                                if zh {
                                    format!("正在接收 · {}", f.active_speaker)
                                } else {
                                    format!("Receiving · {}", f.active_speaker)
                                }
                            } else if mqtt_ok {
                                if zh { "待机守候 · FMO 就绪".into() } else { "Standby · FMO Ready".into() }
                            } else if zh {
                                "FMO MQTT 未连接".into()
                            } else {
                                "FMO MQTT Offline".into()
                            },
                            format!(
                                "{} · {} {}",
                                srv_display,
                                if zh { "快捷键" } else { "Hotkey" },
                                state.config.ptt_key
                            ),
                            f.tx_level,
                            if zh { "按住发射 / 轻按锁定".into() } else { "Hold to TX / Tap Lock".into() },
                            if zh { "发射中 · 轻按结束".into() } else { "TX ON AIR · Stop".into() },
                            cx,
                        )),
                )
                // Bottom: Favorite FMO servers
                .child(
                    div()
                        .flex_1()
                        .min_h(px(180.0))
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
                                .text_color(p.fmo)
                                .child(if zh { "FMO 收藏服务器" } else { "Favorite FMO Servers" }),
                        )
                        .child(
                            div()
                                .id("fmo-favs-scroll")
                                .flex_1()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .when(f.favorites.is_empty(), |el| {
                                    el.child(div().text_xs().text_color(p.text_muted).p(px(10.0)).child(
                                        if zh {
                                            "暂无收藏服务器，连接 APRS 后可在右侧「服务器」列表点选连接"
                                        } else {
                                            "No favorite FMO servers yet."
                                        },
                                    ))
                                })
                                .children(f.favorites.iter().enumerate().map(|(i, fav)| {
                                    let selected = fav.key == f.selected_key;
                                    let fc = fav.clone();
                                    div()
                                        .id(short_id("fmo-fav", i))
                                        .px(px(10.0))
                                        .py(px(8.0))
                                        .rounded(px(9.0))
                                        .cursor_pointer()
                                        .bg(if selected { p.fmo_soft } else { p.elevated })
                                        .border_1()
                                        .border_color(if selected { p.fmo } else { p.border_soft })
                                        .flex()
                                        .justify_between()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.select_fmo_server(fc.clone(), cx);
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                                        .text_color(p.text)
                                                        .child(if fav.name.is_empty() {
                                                            fav.host.clone()
                                                        } else {
                                                            fav.name.clone()
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(10.0))
                                                        .text_color(p.text_muted)
                                                        .child(format!("{}:{}", fav.host, fav.port)),
                                                ),
                                        )
                                        .child(div().text_xs().text_color(p.warn).child("★"))
                                })),
                        ),
                ),
        )
        // RIGHT COLUMN (~40%): 4 pure FMO tabs
        .child(
            div()
                .w(px(440.0))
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
                        .child(fmo_tab_btn("fmo-tab-srv", if zh { "服务器" } else { "Servers" }, state.fmo_tab == FmoTab::Servers, FmoTab::Servers, cx))
                        .child(fmo_tab_btn("fmo-tab-usr", if zh { "用户" } else { "Users" }, state.fmo_tab == FmoTab::Users, FmoTab::Users, cx))
                        .child(fmo_tab_btn("fmo-tab-qso", if zh { "通话记录" } else { "Call Log" }, state.fmo_tab == FmoTab::Qso, FmoTab::Qso, cx))
                        .child(fmo_tab_btn("fmo-tab-log", if zh { "日志" } else { "Logs" }, state.fmo_tab == FmoTab::Logs, FmoTab::Logs, cx)),
                )
                .child(match state.fmo_tab {
                    FmoTab::Servers => {
                        let mut filtered: Vec<crate::state::FmoServerItem> = f
                            .servers
                            .iter()
                            .filter(|s| {
                                srv_q.is_empty()
                                    || s.name.to_lowercase().contains(&srv_q)
                                    || s.host.to_lowercase().contains(&srv_q)
                                    || s.callsign.to_lowercase().contains(&srv_q)
                            })
                            .cloned()
                            .collect();
                        filtered.sort_by(|a, b| b.online.cmp(&a.online));

                        let mut verified: Vec<crate::state::FmoServerItem> = Vec::new();
                        let mut unverified: Vec<crate::state::FmoServerItem> = Vec::new();
                        let mut failed_count: usize = 0;

                        for s in filtered {
                            let status = f.probe_of(&s).map(|x| x.status.as_str()).unwrap_or("");
                            if status == "ok" {
                                verified.push(s);
                            } else {
                                if status == "fail" {
                                    failed_count += 1;
                                }
                                unverified.push(s);
                            }
                        }
                        let selected_key = f.selected_key.clone();
                        let hovered_fmo = state.hovered_fmo_server.clone();
                        let is_empty = f.servers.is_empty();
                        let no_match = !is_empty && verified.is_empty() && unverified.is_empty();
                        let verified_rows: Vec<(usize, crate::state::FmoServerItem, bool, bool, String, String)> = verified
                            .into_iter()
                            .enumerate()
                            .map(|(i, s)| {
                                let fav = f.is_favorited(&s);
                                let sel = s.key == selected_key || s.probe_key() == selected_key;
                                (i, s, sel, fav, "ok".into(), String::new())
                            })
                            .collect();
                        let unverified_rows: Vec<(usize, crate::state::FmoServerItem, bool, bool, String, String)> = unverified
                            .into_iter()
                            .enumerate()
                            .map(|(i, s)| {
                                let fav = f.is_favorited(&s);
                                let sel = s.key == selected_key || s.probe_key() == selected_key;
                                let pr = f.probe_of(&s);
                                let st = pr.map(|x| x.status.clone()).unwrap_or_default();
                                let er = pr.map(|x| x.error.clone()).unwrap_or_default();
                                (i, s, sel, fav, st, er)
                            })
                            .collect();

                        let unix_cmd = "curl -fsSL https://www.hamptt.com/scripts/add-root.sh | bash -s -- --preset hamptt";
                        let win_cmd = r#"powershell -ExecutionPolicy Bypass -Command "$env:SAS_ROOT_PRESET='hamptt'; irm https://www.hamptt.com/scripts/add-root.ps1 | iex""#;
                        let show_help = f.show_join_help;
                        let copied_cmd = f.copied_join_cmd.clone();

                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .w_full()
                                    .flex_shrink_0()
                                    .px(px(10.0))
                                    .py(px(8.0))
                                    .rounded(px(10.0))
                                    .bg(if show_help { p.elevated } else { p.warn_soft })
                                    .border_1()
                                    .border_color(p.warn)
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id("fmo-join-help-toggle")
                                            .w_full()
                                            .cursor_pointer()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(6.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.fmo.show_join_help = !this.fmo.show_join_help;
                                                cx.notify();
                                            }))
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(p.warn)
                                                    .child(if zh {
                                                        "验证失败？服务器管理员一键接入"
                                                    } else {
                                                        "Verification failed? One-click server trust setup"
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(p.warn)
                                                    .flex_shrink_0()
                                                    .child(if show_help { "▴" } else { "▾" }),
                                            ),
                                    )
                                    .when(show_help, |el| {
                                        let copied_u = copied_cmd.as_deref() == Some("Linux / macOS");
                                        let copied_w = copied_cmd.as_deref() == Some("Windows");
                                        el.child(
                                            div()
                                                .text_size(px(11.0))
                                                .line_height(px(16.0))
                                                .text_color(p.text_dim)
                                                .child(if zh {
                                                    "对于验证不通过的服务器，管理员可执行以下脚本接入 hamptt 信任体系，完成后等待服务器重新广播证书。"
                                                } else {
                                                    "For servers that fail verification, a server administrator can run one of these scripts to join the hamptt trust system. After completion, wait for the server to broadcast its certificate again."
                                                }),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(3.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(p.text)
                                                                .child("Linux / macOS"),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("fmo-copy-unix")
                                                                .px(px(7.0))
                                                                .py(px(1.5))
                                                                .rounded(px(5.0))
                                                                .cursor_pointer()
                                                                .bg(if copied_u { p.ok_soft } else { p.card })
                                                                .border_1()
                                                                .border_color(if copied_u { p.ok } else { p.border_soft })
                                                                .text_size(px(10.0))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(if copied_u { p.ok } else { p.fmo })
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(unix_cmd.to_string()));
                                                                    this.fmo.copied_join_cmd = Some("Linux / macOS".to_string());
                                                                    let msg = if this.zh() {
                                                                        "已复制 Linux / macOS 接入脚本"
                                                                    } else {
                                                                        "Copied Linux / macOS script"
                                                                    };
                                                                    this.set_toast(msg.to_string(), false, cx);
                                                                }))
                                                                .child(if copied_u {
                                                                    if zh { "已复制" } else { "Copied" }
                                                                } else if zh {
                                                                    "复制"
                                                                } else {
                                                                    "Copy"
                                                                }),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .p(px(7.0))
                                                        .rounded(px(6.0))
                                                        .bg(p.card)
                                                        .border_1()
                                                        .border_color(p.border_soft)
                                                        .text_size(px(10.0))
                                                        .line_height(px(14.0))
                                                        .text_color(p.text_muted)
                                                        .child(unix_cmd),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(3.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .justify_between()
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(p.text)
                                                                .child("Windows"),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("fmo-copy-win")
                                                                .px(px(7.0))
                                                                .py(px(1.5))
                                                                .rounded(px(5.0))
                                                                .cursor_pointer()
                                                                .bg(if copied_w { p.ok_soft } else { p.card })
                                                                .border_1()
                                                                .border_color(if copied_w { p.ok } else { p.border_soft })
                                                                .text_size(px(10.0))
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(if copied_w { p.ok } else { p.fmo })
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(win_cmd.to_string()));
                                                                    this.fmo.copied_join_cmd = Some("Windows".to_string());
                                                                    let msg = if this.zh() {
                                                                        "已复制 Windows 接入脚本"
                                                                    } else {
                                                                        "Copied Windows script"
                                                                    };
                                                                    this.set_toast(msg.to_string(), false, cx);
                                                                }))
                                                                .child(if copied_w {
                                                                    if zh { "已复制" } else { "Copied" }
                                                                } else if zh {
                                                                    "复制"
                                                                } else {
                                                                    "Copy"
                                                                }),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .p(px(7.0))
                                                        .rounded(px(6.0))
                                                        .bg(p.card)
                                                        .border_1()
                                                        .border_color(p.border_soft)
                                                        .text_size(px(10.0))
                                                        .line_height(px(14.0))
                                                        .text_color(p.text_muted)
                                                        .child(win_cmd),
                                                ),
                                        )
                                    }),
                            )
                            .child(Input::new(server_filter))
                            .child(
                                div()
                                    .id("fmo-srv-scroll")
                                    .flex_1()
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .when(is_empty, |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .p(px(12.0))
                                                .child(if zh {
                                                    "暂无服务器，请连接 APRS 自动发现"
                                                } else {
                                                    "No servers yet. Connect APRS to discover."
                                                }),
                                        )
                                    })
                                    .when(no_match, |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .p(px(12.0))
                                                .child(if zh {
                                                    "无匹配服务器"
                                                } else {
                                                    "No matching servers"
                                                }),
                                        )
                                    })
                                    // Section 1: Verified loginable servers
                                    .when(!verified_rows.is_empty(), |el| {
                                        let cnt = verified_rows.len();
                                        el.child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .px(px(4.0))
                                                .pt(px(2.0))
                                                .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(p.ok))
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                                        .text_color(p.ok)
                                                        .child(if zh {
                                                            format!("已验证可登录（{cnt}）")
                                                        } else {
                                                            format!("Verified Login ({cnt})")
                                                        }),
                                                ),
                                        )
                                        .children(verified_rows.into_iter().map(
                                            |(i, s, sel, fav, st, er)| {
                                                let is_hov = hovered_fmo.as_deref()
                                                    == Some(s.probe_key().as_str());
                                                render_fmo_server_row(
                                                    "fmo-srv-ok",
                                                    i,
                                                    s,
                                                    sel,
                                                    fav,
                                                    is_hov,
                                                    st,
                                                    er,
                                                    zh,
                                                    cx,
                                                )
                                            },
                                        ))
                                    })
                                    // Section 2: Unverified / failed servers
                                    .when(!unverified_rows.is_empty(), |el| {
                                        let cnt = unverified_rows.len();
                                        el.child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .px(px(4.0))
                                                .pt(px(8.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.0))
                                                        .child(
                                                            div()
                                                                .w(px(6.0))
                                                                .h(px(6.0))
                                                                .rounded_full()
                                                                .bg(if failed_count > 0 {
                                                                    p.warn
                                                                } else {
                                                                    p.offline
                                                                }),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(11.0))
                                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                                .text_color(p.text_dim)
                                                                .child(if zh {
                                                                    format!("未验证 / 不可登录（{cnt}）")
                                                                } else {
                                                                    format!("Unverified / Failed ({cnt})")
                                                                }),
                                                        ),
                                                )
                                                .when(failed_count > 0, |hdr| {
                                                    hdr.child(
                                                        div()
                                                            .id("fmo-probe-retry-all")
                                                            .px(px(8.0))
                                                            .py(px(2.0))
                                                            .rounded(px(6.0))
                                                            .cursor_pointer()
                                                            .bg(p.elevated)
                                                            .border_1()
                                                            .border_color(p.border_soft)
                                                            .text_size(px(10.0))
                                                            .text_color(p.fmo)
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.probe_fmo_retry_failed(cx);
                                                            }))
                                                            .child(if zh { "全部复验" } else { "Retry All" }),
                                                    )
                                                }),
                                        )
                                        .children(unverified_rows.into_iter().map(
                                            |(i, s, sel, fav, st, er)| {
                                                let is_hov = hovered_fmo.as_deref()
                                                    == Some(s.probe_key().as_str());
                                                render_fmo_server_row(
                                                    "fmo-srv-unv",
                                                    i,
                                                    s,
                                                    sel,
                                                    fav,
                                                    is_hov,
                                                    st,
                                                    er,
                                                    zh,
                                                    cx,
                                                )
                                            },
                                        ))
                                    }),
                            )
                            .into_any_element()
                    }
                    FmoTab::Users => div()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(Input::new(user_filter))
                        .child(
                            div()
                                .id("fmo-usr-scroll")
                                .flex_1()
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap(px(5.0))
                                .children(
                                    f.clients
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, c)| {
                                            usr_q.is_empty()
                                                || c.callsign.to_lowercase().contains(&usr_q)
                                                || c.status_text.to_lowercase().contains(&usr_q)
                                        })
                                        .map(|(i, c)| {
                                            div()
                                                .id(short_id("fmo-usr", i))
                                                .px(px(10.0))
                                                .py(px(7.0))
                                                .rounded(px(9.0))
                                                .bg(p.elevated)
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .justify_between()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_weight(gpui_kit::FontWeight::BOLD)
                                                                .text_color(p.text)
                                                                .child(c.callsign.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(10.0))
                                                                .text_color(p.text_muted)
                                                                .child(format!("UID {}", c.uid)),
                                                        ),
                                                )
                                                .when(!c.status_text.is_empty() || !c.comment.is_empty(), |el| {
                                                    el.child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .text_color(p.text_dim)
                                                            .child(if !c.status_text.is_empty() {
                                                                c.status_text.clone()
                                                            } else {
                                                                c.comment.clone()
                                                            }),
                                                    )
                                                })
                                        }),
                                ),
                        )
                        .into_any_element(),
                    FmoTab::Qso => {
                        let fmo_recs = recordings_for_mode(state, AppMode::Fmo);
                        let playing_path = state.playing_recording_path.clone();
                        let hovered_rec = state.hovered_recording_id.clone();
                        let mut used_recs = std::collections::HashSet::<usize>::new();
                        let qso_cards: Vec<_> = f
                            .qso_log
                            .iter()
                            .enumerate()
                            .map(|(i, (time, peer, res, note))| {
                                let matched = match_recording_for_call(
                                    &fmo_recs,
                                    &mut used_recs,
                                    false,
                                    peer,
                                    time,
                                )
                                .map(|(_, r)| r.clone())
                                .or_else(|| {
                                    match_recording_for_call(
                                        &fmo_recs,
                                        &mut used_recs,
                                        true,
                                        peer,
                                        time,
                                    )
                                    .map(|(_, r)| r.clone())
                                });
                                let is_playing = matched
                                    .as_ref()
                                    .map(|r| playing_path.as_deref() == Some(r.file_path.as_str()))
                                    .unwrap_or(false);
                                let hover_key = format!("fmo-qso:{i}");
                                let hover_key_cb = hover_key.clone();
                                let is_hovered = hovered_rec.as_deref() == Some(hover_key.as_str());
                                let has_matched = matched.is_some();
                                div()
                                    .id(SharedString::from(format!("fmo-qso-card-{i}")))
                                    .w_full()
                                    .flex_shrink_0()
                                    .p(px(8.0))
                                    .rounded(px(8.0))
                                    .bg(if is_playing { p.rx_fmo_soft } else { p.elevated })
                                    .border_1()
                                    .border_color(if is_playing || is_hovered {
                                        p.rx_fmo
                                    } else {
                                        p.border_soft
                                    })
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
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
                                                    .text_xs()
                                                    .text_color(p.text_dim)
                                                    .child(format!("{time} · {peer} · {res} {note}")),
                                            )
                                            .when(!has_matched && is_hovered, |el| {
                                                el.child(
                                                    div()
                                                        .id(SharedString::from(format!("fmo-qso-del-{i}")))
                                                        .px(px(6.0))
                                                        .py(px(1.5))
                                                        .rounded(px(5.0))
                                                        .cursor_pointer()
                                                        .bg(p.tx_soft)
                                                        .border_1()
                                                        .border_color(p.tx)
                                                        .text_size(px(9.5))
                                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                                        .text_color(p.tx)
                                                        .flex_shrink_0()
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.fmo_delete_qso(i, None, cx);
                                                        }))
                                                        .child(if zh { "删除" } else { "Del" }),
                                                )
                                            }),
                                    )
                                    .when_some(matched, |el, rec| {
                                        let del_fp = rec.file_path.clone();
                                        el.child(render_inline_recording_bar(
                                            &rec,
                                            i,
                                            "fmo-qso-rec",
                                            playing_path.as_deref(),
                                            is_hovered,
                                            p.rx_fmo,
                                            p.rx_fmo_soft,
                                            zh,
                                            InlineDeleteAction::FmoQso {
                                                index: i,
                                                file_path: del_fp,
                                            },
                                            cx,
                                        ))
                                    })
                            })
                            .collect();
                        let unmatched_recs: Vec<_> = fmo_recs
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| !used_recs.contains(i))
                            .map(|(_, r)| r.clone())
                            .collect();
                        let total_count = qso_cards.len() + unmatched_recs.len();
                        let both_empty = qso_cards.is_empty() && unmatched_recs.is_empty();

                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(render_recording_toolbar(state, Some(AppMode::Fmo), total_count, cx))
                            .child(
                                div()
                                    .id("fmo-qso-scroll")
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
                                                    "暂无 FMO 通话记录"
                                                } else {
                                                    "No FMO call records yet"
                                                }),
                                        )
                                    })
                                    .children(qso_cards)
                                    .children(unmatched_recs.into_iter().enumerate().map(|(i, item)| {
                                        render_recording_card(
                                            item,
                                            i,
                                            "fmo-rec",
                                            playing_path.as_deref(),
                                            hovered_rec.as_deref(),
                                            zh,
                                            cx,
                                        )
                                    })),
                            )
                            .into_any_element()
                    }
                    FmoTab::Logs => div()
                        .id("fmo-logs-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .when(state.fmo_logs.is_empty(), |el| {
                            el.child(div().text_xs().text_color(p.text_muted).p(px(10.0)).child(
                                if zh { "暂无 FMO / APRS 日志" } else { "No FMO / APRS logs yet" },
                            ))
                        })
                        .children(state.fmo_logs.iter().take(120).map(|ev| {
                            div()
                                .text_size(px(11.0))
                                .text_color(if ev.tone == "warn" {
                                    p.warn
                                } else if ev.tone == "accent" {
                                    p.fmo
                                } else {
                                    p.text_dim
                                })
                                .child(format!("{} [{}] {}", ev.time, ev.title, ev.detail))
                        }))
                        .into_any_element(),
                }),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_fmo_server_row(
    prefix: &'static str,
    idx: usize,
    s: crate::state::FmoServerItem,
    selected: bool,
    favorited: bool,
    hovered: bool,
    probe_status: String,
    probe_error: String,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let probe_key = s.probe_key();
    let hover_key = probe_key.clone();
    let sc = s.clone();
    let s_fav = s.clone();
    let s_del = s.clone();
    let is_ok = probe_status == "ok";
    let is_fail = probe_status == "fail";
    let is_probing = probe_status == "probing";

    let badge_text = if is_ok {
        if zh { "已验证" } else { "Verified" }
    } else if is_probing {
        if zh { "验证中…" } else { "Probing…" }
    } else if is_fail {
        if zh { "不可登录" } else { "Failed" }
    } else if zh {
        "未验证"
    } else {
        "Unverified"
    };

    let (badge_bg, badge_fg) = if is_ok {
        (p.ok_soft, p.ok)
    } else if is_probing {
        (p.warn_soft, p.warn)
    } else if is_fail {
        (p.tx_soft, p.tx)
    } else {
        (p.card, p.text_muted)
    };

    let meta = if s.cover_km > 0 {
        format!("{}:{} · {}km", s.host, s.port, s.cover_km)
    } else {
        format!("{}:{}", s.host, s.port)
    };

    div()
        .id(short_id(prefix, idx))
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(9.0))
        .cursor_pointer()
        .bg(if selected { p.fmo_soft } else { p.elevated })
        .border_1()
        .border_color(if selected { p.fmo } else { p.border_soft })
        .flex()
        .flex_col()
        .gap(px(3.0))
        .on_hover(cx.listener(move |this, &is_hov, _, cx| {
            if is_hov {
                if this.hovered_fmo_server.as_deref() != Some(hover_key.as_str()) {
                    this.hovered_fmo_server = Some(hover_key.clone());
                    cx.notify();
                }
            } else if this.hovered_fmo_server.as_deref() == Some(hover_key.as_str()) {
                this.hovered_fmo_server = None;
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.select_fmo_server(sc.clone(), cx);
        }))
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(if is_fail { p.text_dim } else { p.text })
                                .child(if s.name.is_empty() {
                                    s.callsign.clone()
                                } else {
                                    s.name.clone()
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(10.0))
                                .child(div().text_color(p.text_muted).child(meta))
                                .child(
                                    div()
                                        .text_color(if s.online > 0 { p.ok } else { p.text_muted })
                                        .child(format!(
                                            "{} {}/{}",
                                            if zh { "在线" } else { "Online" },
                                            s.online,
                                            s.total
                                        )),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .flex_shrink_0()
                        .child(
                            div()
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .bg(badge_bg)
                                .text_size(px(10.0))
                                .font_weight(gpui_kit::FontWeight::BOLD)
                                .text_color(badge_fg)
                                .child(badge_text),
                        )
                        .when(!is_ok && !is_probing, |el| {
                            let retry_key = probe_key.clone();
                            el.child(
                                div()
                                    .id(short_id(
                                        if prefix == "fmo-srv-ok" {
                                            "fmo-retry-ok"
                                        } else {
                                            "fmo-retry-unv"
                                        },
                                        idx,
                                    ))
                                    .px(px(5.0))
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(p.border_soft)
                                    .text_size(px(10.0))
                                    .text_color(p.fmo)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.probe_fmo_server(retry_key.clone(), cx);
                                    }))
                                    .child(if zh { "复验" } else { "Retry" }),
                            )
                        })
                        .when(hovered, |el| {
                            el.child(
                                div()
                                    .id(short_id(
                                        if prefix == "fmo-srv-ok" {
                                            "fmo-del-ok"
                                        } else {
                                            "fmo-del-unv"
                                        },
                                        idx,
                                    ))
                                    .px(px(6.0))
                                    .py(px(1.5))
                                    .rounded(px(5.0))
                                    .bg(p.tx_soft)
                                    .border_1()
                                    .border_color(p.tx)
                                    .text_size(px(10.0))
                                    .font_weight(gpui_kit::FontWeight::BOLD)
                                    .text_color(p.tx)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.delete_fmo_server(s_del.clone(), cx);
                                    }))
                                    .child(if zh { "删除" } else { "Del" }),
                            )
                        })
                        .child(
                            div()
                                .id(short_id(
                                    if prefix == "fmo-srv-ok" {
                                        "fmo-star-ok"
                                    } else {
                                        "fmo-star-unv"
                                    },
                                    idx,
                                ))
                                .px(px(4.0))
                                .text_sm()
                                .text_color(if favorited { p.warn } else { p.text_muted })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.toggle_fmo_favorite(s_fav.clone(), cx);
                                }))
                                .child(if favorited { "★" } else { "☆" }),
                        ),
                ),
        )
        .when(is_fail && !probe_error.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(10.0))
                    .text_color(p.tx)
                    .child(format!(
                        "{}{}",
                        if zh { "失败原因：" } else { "Reason: " },
                        probe_error
                    )),
            )
        })
}

fn fmo_tab_btn(
    id: &'static str,
    label: &'static str,
    active: bool,
    tab: FmoTab,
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
        .font_weight(if active {
            gpui_kit::FontWeight::BOLD
        } else {
            gpui_kit::FontWeight::NORMAL
        })
        .bg(if active { p.fmo_soft } else { p.elevated })
        .border_1()
        .border_color(if active { p.fmo } else { p.border_soft })
        .text_color(if active { p.fmo } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.fmo_tab = tab;
            cx.notify();
        }))
        .child(label)
}
