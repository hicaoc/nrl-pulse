use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, px, rgb, rgba,
};

use crate::state::{AppMode, AppState, SerialDisplayFmt, SerialFrameEntry};
use crate::theme::palette;

const BAUD_RATES: &[u32] = &[1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200];
const DATA_BITS: &[u8] = &[5, 6, 7, 8];

fn fmt_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            s.push(' ');
        }
        s.push_str(&format!("{b:02X}"));
    }
    s
}

fn fmt_ascii(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            }
        })
        .collect()
}

pub fn render_serial_view(
    state: &AppState,
    port_input: &Entity<InputState>,
    send_input: &Entity<InputState>,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let zh = state.zh();
    let accent: Hsla = rgb(0xa78bfa).into();
    let accent_soft: Hsla = rgba(0xa78bfa24).into();

    let snap = &state.serial_tunnel;
    let ser = &state.serial;
    let draft = &ser.draft;
    let running = snap.running;
    let nrl_connected = state.nrl_snapshot.connection == "connected";

    let status_dot = if running && snap.status == "connected" {
        p.ok
    } else if running {
        p.warn
    } else if snap.status == "error" || !snap.last_error.is_empty() {
        p.tx
    } else {
        p.offline
    };

    let status_text = if running {
        match snap.status.as_str() {
            "connected" => if zh { "已连接" } else { "Connected" },
            "starting" => if zh { "启动中…" } else { "Starting…" },
            _ => if zh { "运行中" } else { "Running" },
        }
    } else if snap.status == "error" || !snap.last_error.is_empty() {
        if zh { "错误" } else { "Error" }
    } else if zh {
        "已停止"
    } else {
        "Stopped"
    };

    let parity_ch = match draft.parity.as_str() {
        "odd" => "O",
        "even" => "E",
        _ => "N",
    };
    let stop_ch = if draft.stop_bits == "two" { "2" } else { "1" };
    let port_summary = if draft.mode == "tcp" {
        format!(
            "{}:{} · {}",
            draft.tcp_bind,
            draft.tcp_port,
            if draft.rfc2217 { "RFC2217" } else { "TCP" }
        )
    } else if draft.mode == "virtual" && cfg!(unix) {
        if draft.virtual_symlink.trim().is_empty() {
            "/tmp/nrl-com0".to_string()
        } else {
            draft.virtual_symlink.clone()
        }
    } else if draft.port_name.trim().is_empty() {
        if zh { "未选串口".to_string() } else { "No port".to_string() }
    } else {
        format!(
            "{} · {} {}{}{}",
            draft.port_name, draft.baud_rate, draft.data_bits, parity_ch, stop_ch
        )
    };

    let port_input_for_start = port_input.clone();
    let port_input_for_save = port_input.clone();
    let send_input_for_btn = send_input.clone();

    let mut port_chips = Vec::with_capacity(ser.available_ports.len());
    for (idx, port_name) in ser.available_ports.iter().enumerate() {
        let selected = draft.port_name.eq_ignore_ascii_case(port_name);
        let pn = port_name.clone();
        port_chips.push(
            div()
                .id(SharedString::from(format!("ser-port-{idx}")))
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(7.0))
                .cursor_pointer()
                .border_1()
                .bg(if selected { accent_soft } else { p.elevated })
                .border_color(if selected { accent } else { p.border_soft })
                .text_xs()
                .font_weight(if selected {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if selected { accent } else { p.text_dim })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_serial_port(pn.clone(), cx);
                }))
                .child(port_name.clone()),
        );
    }

    let mut baud_chips = Vec::with_capacity(BAUD_RATES.len());
    for &rate in BAUD_RATES {
        let selected = draft.baud_rate == rate;
        baud_chips.push(
            div()
                .id(SharedString::from(format!("ser-baud-{rate}")))
                .px(px(9.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .border_1()
                .bg(if selected { accent_soft } else { p.elevated })
                .border_color(if selected { accent } else { p.border_soft })
                .text_xs()
                .font_weight(if selected {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if selected { accent } else { p.text_dim })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.serial.draft.baud_rate = rate;
                    cx.notify();
                }))
                .child(rate.to_string()),
        );
    }

    let mut data_chips = Vec::with_capacity(DATA_BITS.len());
    for &bits in DATA_BITS {
        let selected = draft.data_bits == bits;
        data_chips.push(
            div()
                .id(SharedString::from(format!("ser-db-{bits}")))
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .border_1()
                .bg(if selected { accent_soft } else { p.elevated })
                .border_color(if selected { accent } else { p.border_soft })
                .text_xs()
                .font_weight(if selected {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if selected { accent } else { p.text_dim })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.serial.draft.data_bits = bits;
                    cx.notify();
                }))
                .child(bits.to_string()),
        );
    }

    let mut frame_rows = Vec::with_capacity(ser.frames.len());
    for frame in &ser.frames {
        frame_rows.push(render_frame_row(frame, ser.display_fmt, zh));
    }

    let last_error = snap.last_error.clone();
    let frame_count = ser.frames.len();
    let rx_live = ser.rx_pulse_ticks > 0;
    let tx_live = ser.tx_pulse_ticks > 0;

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(p.canvas)
        // Top Status Header
        .child(
            div()
                .w_full()
                .px(px(16.0))
                .py(px(10.0))
                .bg(p.card)
                .border_b_1()
                .border_color(p.border)
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(12.0))
                // Left: Title + NRL link badge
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
                                .bg(status_dot),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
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
                                                    "NRL 串口透传工作台"
                                                } else {
                                                    "NRL Serial Tunnel"
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id("ser-nrl-link-badge")
                                                .px(px(7.0))
                                                .py(px(1.0))
                                                .rounded(px(6.0))
                                                .cursor_pointer()
                                                .bg(if nrl_connected {
                                                    p.ok_soft
                                                } else {
                                                    p.warn_soft
                                                })
                                                .border_1()
                                                .border_color(if nrl_connected {
                                                    p.ok
                                                } else {
                                                    p.warn
                                                })
                                                .text_size(px(10.0))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(if nrl_connected {
                                                    p.ok
                                                } else {
                                                    p.warn
                                                })
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.set_mode(AppMode::Nrl, cx);
                                                }))
                                                .child(if nrl_connected {
                                                    if zh { "NRL 已连接" } else { "NRL Online" }
                                                } else if zh {
                                                    "NRL 未连接"
                                                } else {
                                                    "NRL Offline"
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .text_color(p.text_muted)
                                        .child(if zh {
                                            "物理串口 / 虚拟串口 (PTY·com0com) / TCP·RFC2217 ⇄ NRL Type 12 ⇄ 远端电台"
                                        } else {
                                            "Physical / Virtual (PTY·com0com) / TCP·RFC2217 ⇄ NRL Type 12 ⇄ Rig"
                                        }),
                                ),
                        ),
                )
                // Center: Telemetry chips
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(stat_chip(
                            if zh { "状态" } else { "State" },
                            status_text.to_string(),
                            status_dot,
                            false,
                        ))
                        .child(stat_chip(
                            if zh { "当前配置" } else { "Config" },
                            port_summary,
                            p.text,
                            false,
                        ))
                        .child(stat_chip(
                            if zh { "本地→网络" } else { "COM→NRL" },
                            format!("{} B · {} B/s", snap.rx_bytes, ser.rx_bps),
                            if rx_live { p.nrl } else { p.text_dim },
                            rx_live,
                        ))
                        .child(stat_chip(
                            if zh { "网络→本地" } else { "NRL→COM" },
                            format!("{} B · {} B/s", snap.tx_bytes, ser.tx_bps),
                            if tx_live { p.ok } else { p.text_dim },
                            tx_live,
                        )),
                )
                // Right: Start / Stop button
                .child(
                    div()
                        .id("ser-main-toggle")
                        .px(px(16.0))
                        .py(px(8.0))
                        .rounded(px(9.0))
                        .cursor_pointer()
                        .flex_shrink_0()
                        .border_1()
                        .bg(if running { p.tx_soft } else { accent_soft })
                        .border_color(if running { p.tx } else { accent })
                        .text_xs()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(if running { p.tx } else { accent })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.serial.busy {
                                return;
                            }
                            if this.serial_tunnel.running {
                                this.stop_serial_tunnel(cx);
                            } else {
                                let port_val = port_input_for_start.read(cx).value().to_string();
                                this.start_serial_tunnel(port_val, cx);
                            }
                        }))
                        .child(if ser.busy {
                            if zh { "处理中…" } else { "Working…" }
                        } else if running {
                            if zh { "停止透传" } else { "Stop Tunnel" }
                        } else if zh {
                            "启动透传"
                        } else {
                            "Start Tunnel"
                        }),
                ),
        )
        // Endpoint hint banner when running
        .when(!snap.endpoint_hint.is_empty(), |el| {
            let hint = snap.endpoint_hint.clone();
            let clients = snap.client_count;
            el.child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(6.0))
                    .bg(accent_soft)
                    .border_b_1()
                    .border_color(accent)
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(accent)
                    .child(format!("⇄  {hint}"))
                    .when(draft.mode == "tcp", |r| {
                        r.child(if zh {
                            format!("已连接客户端: {clients}")
                        } else {
                            format!("Clients: {clients}")
                        })
                    }),
            )
        })
        // Error banner
        .when(!last_error.is_empty(), |el| {
            el.child(
                div()
                    .w_full()
                    .px(px(16.0))
                    .py(px(7.0))
                    .bg(p.tx_soft)
                    .border_b_1()
                    .border_color(p.tx)
                    .text_xs()
                    .text_color(p.tx)
                    .child(last_error),
            )
        })
        // 2-Column Body
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_row()
                .gap(px(12.0))
                .p(px(14.0))
                // Left Column: Device + Params + Quick Link
                .child(
                    div()
                        .id("ser-left-scroll")
                        .w(px(560.0))
                        .flex_shrink_0()
                        .h_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        // Card 1: 3-Mode Gateway Selection
                        .child(render_gateway_mode_card(
                            state,
                            port_input,
                            port_chips,
                            accent,
                            accent_soft,
                            zh,
                            cx,
                        ))
                        // Card 2: Built-in Hamlib rigctld for WSJT-X / JTDX / FLDigi
                        .child(render_rigctld_card(state, accent, accent_soft, zh, cx))
                        // Card 2b: Type 12 Control Lines (packet[33]) LED bar
                        .child(render_ctrl_lines_card(state, zh, cx))
                        // Card 2c: Remote ESP32 TCP Targets (packet[32] ch=1..8)
                        .child(render_remote_targets_card(state, zh, cx))
                        // Card 2d: GS-232B Rotator & Hamlib rotctld (:4533)
                        .child(render_rotator_card(state, zh, cx))
                        // Card 2e: Antenna Switch & Local TCP Sub-Channel Proxy
                        .child(render_switch_and_proxy_card(state, zh, cx))
                        // Card 3: Digital Mode / FT8 Audio Bypass
                        .child(render_digital_audio_card(state, zh, cx))
                        // Card 4: Communication Parameters (for physical / virtual serial)
                        .when(draft.mode != "tcp", |el| {
                            el.child(
                            div()
                                .w_full()
                                .p(px(14.0))
                                .rounded(px(14.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(accent)
                                        .child(if zh { "通信参数" } else { "Serial Parameters" }),
                                )
                                // Baud rate
                                .child(param_block(
                                    if zh { "波特率 (bps)" } else { "Baud Rate" },
                                    div()
                                        .flex()
                                        .flex_row()
                                        .flex_wrap()
                                        .gap(px(6.0))
                                        .children(baud_chips),
                                ))
                                // Data bits
                                .child(param_block(
                                    if zh { "数据位" } else { "Data Bits" },
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(6.0))
                                        .children(data_chips),
                                ))
                                // Stop bits
                                .child(param_block(
                                    if zh { "停止位" } else { "Stop Bits" },
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(6.0))
                                        .child(stop_bit_chip("ser-sb-1", "1", draft.stop_bits != "two", "one", accent, accent_soft, cx))
                                        .child(stop_bit_chip("ser-sb-2", "2", draft.stop_bits == "two", "two", accent, accent_soft, cx)),
                                ))
                                // Parity
                                .child(param_block(
                                    if zh { "校验位" } else { "Parity" },
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(6.0))
                                        .child(parity_chip("ser-par-n", if zh { "无 (N)" } else { "None" }, draft.parity != "odd" && draft.parity != "even", "none", accent, accent_soft, cx))
                                        .child(parity_chip("ser-par-o", if zh { "奇 (O)" } else { "Odd" }, draft.parity == "odd", "odd", accent, accent_soft, cx))
                                        .child(parity_chip("ser-par-e", if zh { "偶 (E)" } else { "Even" }, draft.parity == "even", "even", accent, accent_soft, cx)),
                                ))
                                // Flow control
                                .child(param_block(
                                    if zh { "流控" } else { "Flow Control" },
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(6.0))
                                        .child(flow_chip("ser-fc-n", if zh { "无" } else { "None" }, draft.flow_control != "software" && draft.flow_control != "hardware", "none", accent, accent_soft, cx))
                                        .child(flow_chip("ser-fc-s", if zh { "软件 (XON/XOFF)" } else { "Software" }, draft.flow_control == "software", "software", accent, accent_soft, cx))
                                        .child(flow_chip("ser-fc-h", if zh { "硬件 (RTS/CTS)" } else { "Hardware" }, draft.flow_control == "hardware", "hardware", accent, accent_soft, cx)),
                                ))
                                // Save row
                                .child(
                                    div()
                                        .pt(px(4.0))
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(p.text_muted)
                                                .child(if running {
                                                    if zh { "修改参数后需重启透传生效" } else { "Restart tunnel to apply changes" }
                                                } else if zh {
                                                    "配置将持久化保存至本机"
                                                } else {
                                                    "Saved persistently to disk"
                                                }),
                                        )
                                        .child(
                                            div()
                                                .id("ser-save-cfg")
                                                .px(px(12.0))
                                                .py(px(6.0))
                                                .rounded(px(7.0))
                                                .cursor_pointer()
                                                .bg(p.elevated)
                                                .border_1()
                                                .border_color(accent)
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(accent)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let pv = port_input_for_save.read(cx).value().to_string();
                                                    this.save_serial_config(Some(pv), cx);
                                                }))
                                                .child(if zh { "保存配置" } else { "Save" }),
                                        ),
                                ),
                        )
                        })
                        // Card 5: Quick link to RIG
                        .child(
                            div()
                                .w_full()
                                .p(px(12.0))
                                .rounded(px(14.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.text)
                                                .child(if zh { "远程电台面板" } else { "Remote Rig Panel" }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(10.0))
                                                .text_color(p.text_muted)
                                                .child(if zh {
                                                    "配合电台控制界面发送 CI-V / CAT 指令"
                                                } else {
                                                    "Use Rig Control to send CI-V / CAT commands"
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("ser-goto-rig")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(7.0))
                                        .cursor_pointer()
                                        .bg(p.rig_soft)
                                        .border_1()
                                        .border_color(p.rig)
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.rig)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.set_mode(AppMode::Rig, cx);
                                        }))
                                        .child(if zh { "打开电台" } else { "Open Rig" }),
                                ),
                        ),
                )
                // Right Column: Live Traffic Monitor + Manual Sender
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        // Monitor Card
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .p(px(14.0))
                                .rounded(px(14.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .flex_col()
                                .gap(px(10.0))
                                // Monitor toolbar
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
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(accent)
                                                        .child(if zh {
                                                            "实时透传数据监视"
                                                        } else {
                                                            "Live Traffic Monitor"
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(p.text_muted)
                                                        .child(format!("({frame_count})")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(fmt_chip("ser-fmt-hex", "HEX", ser.display_fmt == SerialDisplayFmt::Hex, SerialDisplayFmt::Hex, accent, accent_soft, cx))
                                                .child(fmt_chip("ser-fmt-asc", "ASCII", ser.display_fmt == SerialDisplayFmt::Ascii, SerialDisplayFmt::Ascii, accent, accent_soft, cx))
                                                .child(fmt_chip("ser-fmt-both", if zh { "对照" } else { "Both" }, ser.display_fmt == SerialDisplayFmt::Both, SerialDisplayFmt::Both, accent, accent_soft, cx))
                                                .child(
                                                    div()
                                                        .id("ser-pause")
                                                        .px(px(9.0))
                                                        .py(px(3.0))
                                                        .rounded(px(6.0))
                                                        .cursor_pointer()
                                                        .border_1()
                                                        .bg(if ser.paused { p.warn_soft } else { p.elevated })
                                                        .border_color(if ser.paused { p.warn } else { p.border_soft })
                                                        .text_size(px(11.0))
                                                        .text_color(if ser.paused { p.warn } else { p.text_dim })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.serial.paused = !this.serial.paused;
                                                            cx.notify();
                                                        }))
                                                        .child(if ser.paused {
                                                            if zh { "继续" } else { "Resume" }
                                                        } else if zh {
                                                            "暂停"
                                                        } else {
                                                            "Pause"
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .id("ser-clear")
                                                        .px(px(9.0))
                                                        .py(px(3.0))
                                                        .rounded(px(6.0))
                                                        .cursor_pointer()
                                                        .bg(p.elevated)
                                                        .border_1()
                                                        .border_color(p.border_soft)
                                                        .text_size(px(11.0))
                                                        .text_color(p.text_dim)
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.serial.frames.clear();
                                                            cx.notify();
                                                        }))
                                                        .child(if zh { "清空" } else { "Clear" }),
                                                ),
                                        ),
                                )
                                // Scrollable frame list
                                .child(
                                    div()
                                        .id("ser-frames-scroll")
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .rounded(px(10.0))
                                        .bg(p.rail)
                                        .border_1()
                                        .border_color(p.border_soft)
                                        .p(px(10.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(5.0))
                                        .child(if frame_rows.is_empty() {
                                            div()
                                                .py(px(48.0))
                                                .flex()
                                                .flex_col()
                                                .items_center()
                                                .justify_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(p.text_dim)
                                                        .child(if zh {
                                                            "等待透传数据帧…"
                                                        } else {
                                                            "Waiting for serial frames…"
                                                        }),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(11.0))
                                                        .text_color(p.text_muted)
                                                        .child(if zh {
                                                            "本地串口读入并上行的帧、NRL 下行的 Type 12 帧、以及电台面板发送的 CI-V 指令都会在此实时显示。"
                                                        } else {
                                                            "Frames read from COM, received via NRL Type 12, or sent from Rig Control appear here."
                                                        }),
                                                )
                                                .into_any_element()
                                        } else {
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(5.0))
                                                .children(frame_rows)
                                                .into_any_element()
                                        }),
                                ),
                        )
                        // Manual Sender Card
                        .child(
                            div()
                                .w_full()
                                .p(px(14.0))
                                .rounded(px(14.0))
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border)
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
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(accent)
                                                .child(if zh { "手动调试发送" } else { "Manual Send" }),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .id("ser-send-hex")
                                                        .px(px(8.0))
                                                        .py(px(3.0))
                                                        .rounded(px(6.0))
                                                        .cursor_pointer()
                                                        .border_1()
                                                        .bg(if ser.send_hex { accent_soft } else { p.elevated })
                                                        .border_color(if ser.send_hex { accent } else { p.border_soft })
                                                        .text_size(px(11.0))
                                                        .text_color(if ser.send_hex { accent } else { p.text_dim })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.serial.send_hex = !this.serial.send_hex;
                                                            cx.notify();
                                                        }))
                                                        .child(if ser.send_hex { "HEX" } else { "ASCII" }),
                                                )
                                                .when(!ser.send_hex, |el| {
                                                    el.child(
                                                        div()
                                                            .id("ser-send-crlf")
                                                            .px(px(8.0))
                                                            .py(px(3.0))
                                                            .rounded(px(6.0))
                                                            .cursor_pointer()
                                                            .border_1()
                                                            .bg(if ser.append_crlf { p.fmo_soft } else { p.elevated })
                                                            .border_color(if ser.append_crlf { p.fmo } else { p.border_soft })
                                                            .text_size(px(11.0))
                                                            .text_color(if ser.append_crlf { p.fmo } else { p.text_dim })
                                                            .on_click(cx.listener(|this, _, _, cx| {
                                                                this.serial.append_crlf = !this.serial.append_crlf;
                                                                cx.notify();
                                                            }))
                                                            .child("+CRLF"),
                                                    )
                                                })
                                                .child(
                                                    div()
                                                        .id("ser-send-target")
                                                        .px(px(8.0))
                                                        .py(px(3.0))
                                                        .rounded(px(6.0))
                                                        .cursor_pointer()
                                                        .border_1()
                                                        .bg(if ser.send_to_local { p.ok_soft } else { p.nrl_soft })
                                                        .border_color(if ser.send_to_local { p.ok } else { p.nrl })
                                                        .text_size(px(11.0))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(if ser.send_to_local { p.ok } else { p.nrl })
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.serial.send_to_local = !this.serial.send_to_local;
                                                            cx.notify();
                                                        }))
                                                        .child(if ser.send_to_local {
                                                            if zh { "目标: 本地串口" } else { "Target: Local COM" }
                                                        } else if zh {
                                                            "目标: NRL 远端"
                                                        } else {
                                                            "Target: NRL Remote"
                                                        }),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap(px(8.0))
                                        .child(div().flex_1().child(Input::new(send_input)))
                                        .child(
                                            div()
                                                .id("ser-send-btn")
                                                .px(px(18.0))
                                                .h(px(34.0))
                                                .rounded(px(8.0))
                                                .cursor_pointer()
                                                .bg(accent)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::EXTRA_BOLD)
                                                .text_color(rgb(0x0b0818))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    let raw = send_input_for_btn.read(cx).value().to_string();
                                                    this.send_serial_manual(raw, cx);
                                                }))
                                                .child(if zh { "发送" } else { "Send" }),
                                        ),
                                ),
                        ),
                ),
        )
}

fn stat_chip(label: &str, value: String, value_color: Hsla, live: bool) -> impl IntoElement {
    let p = palette();
    div()
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(8.0))
        .bg(p.elevated)
        .border_1()
        .border_color(if live { value_color } else { p.border_soft })
        .flex()
        .flex_col()
        .gap(px(1.0))
        .flex_shrink_0()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .when(live, |el| {
                    el.child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(value_color))
                })
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(p.text_muted)
                        .child(label.to_string()),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(value_color)
                .child(value),
        )
}

fn param_block(label: &str, content: impl IntoElement) -> impl IntoElement {
    let p = palette();
    div()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .text_size(px(11.0))
                .text_color(p.text_muted)
                .child(label.to_string()),
        )
        .child(content)
}

fn stop_bit_chip(
    id: &'static str,
    label: &'static str,
    selected: bool,
    val: &'static str,
    accent: Hsla,
    accent_soft: Hsla,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    div()
        .id(id)
        .px(px(12.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .border_1()
        .bg(if selected { accent_soft } else { p.elevated })
        .border_color(if selected { accent } else { p.border_soft })
        .text_xs()
        .font_weight(if selected { FontWeight::BOLD } else { FontWeight::NORMAL })
        .text_color(if selected { accent } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.serial.draft.stop_bits = val.into();
            cx.notify();
        }))
        .child(label)
}

fn parity_chip(
    id: &'static str,
    label: &'static str,
    selected: bool,
    val: &'static str,
    accent: Hsla,
    accent_soft: Hsla,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    div()
        .id(id)
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .border_1()
        .bg(if selected { accent_soft } else { p.elevated })
        .border_color(if selected { accent } else { p.border_soft })
        .text_xs()
        .font_weight(if selected { FontWeight::BOLD } else { FontWeight::NORMAL })
        .text_color(if selected { accent } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.serial.draft.parity = val.into();
            cx.notify();
        }))
        .child(label)
}

fn flow_chip(
    id: &'static str,
    label: &'static str,
    selected: bool,
    val: &'static str,
    accent: Hsla,
    accent_soft: Hsla,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    div()
        .id(id)
        .px(px(9.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .border_1()
        .bg(if selected { accent_soft } else { p.elevated })
        .border_color(if selected { accent } else { p.border_soft })
        .text_xs()
        .font_weight(if selected { FontWeight::BOLD } else { FontWeight::NORMAL })
        .text_color(if selected { accent } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.serial.draft.flow_control = val.into();
            cx.notify();
        }))
        .child(label)
}

fn fmt_chip(
    id: &'static str,
    label: &'static str,
    selected: bool,
    fmt: SerialDisplayFmt,
    accent: Hsla,
    accent_soft: Hsla,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    div()
        .id(id)
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .border_1()
        .bg(if selected { accent_soft } else { p.elevated })
        .border_color(if selected { accent } else { p.border_soft })
        .text_size(px(11.0))
        .font_weight(if selected { FontWeight::BOLD } else { FontWeight::NORMAL })
        .text_color(if selected { accent } else { p.text_dim })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.serial.display_fmt = fmt;
            cx.notify();
        }))
        .child(label)
}

fn render_frame_row(frame: &SerialFrameEntry, fmt: SerialDisplayFmt, zh: bool) -> impl IntoElement {
    let p = palette();
    let is_tx = frame.dir == "tx_net";
    let (dir_label, dir_fg, dir_bg) = if is_tx {
        (if zh { "TX→NRL" } else { "TX→NRL" }, p.nrl, p.nrl_soft)
    } else {
        (if zh { "RX←NRL" } else { "RX←NRL" }, p.ok, p.ok_soft)
    };

    div()
        .w_full()
        .px(px(8.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .bg(p.card)
        .border_1()
        .border_color(p.border_soft)
        .flex()
        .flex_row()
        .items_start()
        .gap(px(8.0))
        .child(
            div()
                .text_size(px(10.0))
                .text_color(p.text_muted)
                .flex_shrink_0()
                .child(frame.time.clone()),
        )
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
                .child(dir_label),
        )
        .child(
            div()
                .text_size(px(10.0))
                .text_color(p.text_muted)
                .flex_shrink_0()
                .child(format!("{}B", frame.bytes.len())),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .when(
                    matches!(fmt, SerialDisplayFmt::Hex | SerialDisplayFmt::Both),
                    |el| {
                        el.child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.text)
                                .child(fmt_hex(&frame.bytes)),
                        )
                    },
                )
                .when(
                    matches!(fmt, SerialDisplayFmt::Ascii | SerialDisplayFmt::Both),
                    |el| {
                        el.child(
                            div()
                                .text_size(px(10.0))
                                .text_color(p.text_dim)
                                .child(fmt_ascii(&frame.bytes)),
                        )
                    },
                ),
        )
}

#[allow(clippy::too_many_arguments)]
fn render_gateway_mode_card(
    state: &AppState,
    port_input: &Entity<InputState>,
    port_chips: Vec<gpui_kit::Stateful<gpui_kit::Div>>,
    accent: Hsla,
    accent_soft: Hsla,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let draft = &state.serial.draft;
    let mode = draft.mode.as_str();
    let pairs = &state.serial.com0com_pairs;
    let tcp_ports: &[u16] = &[6012, 6013, 5000];

    let mode_tab = |id: &'static str, key: &'static str, label: &'static str, active: bool, cx: &mut Context<AppState>| {
        div()
            .id(id)
            .flex_1()
            .py(px(5.0))
            .rounded(px(7.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .bg(if active { accent_soft } else { p.elevated })
            .border_color(if active { accent } else { p.border_soft })
            .text_size(px(11.0))
            .font_weight(if active { FontWeight::BOLD } else { FontWeight::NORMAL })
            .text_color(if active { accent } else { p.text_dim })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_serial_mode(key, cx);
            }))
            .child(label)
    };

    div()
        .w_full()
        .p(px(14.0))
        .rounded(px(14.0))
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
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(accent)
                        .child(if zh { "接入模式与端口" } else { "Gateway Mode & Port" }),
                )
                .child(
                    div()
                        .id("ser-refresh-ports")
                        .px(px(9.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .bg(p.elevated)
                        .border_1()
                        .border_color(p.border_soft)
                        .text_size(px(11.0))
                        .text_color(p.text_dim)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_serial_ports(cx);
                        }))
                        .child(if zh { "刷新" } else { "Refresh" }),
                ),
        )
        // 3-Mode selector
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(mode_tab("ser-mode-phy", "physical", if zh { "物理串口" } else { "Physical" }, mode == "physical", cx))
                .child(mode_tab("ser-mode-virt", "virtual", if zh { "虚拟串口" } else { "Virtual" }, mode == "virtual", cx))
                .child(mode_tab("ser-mode-tcp", "tcp", "TCP/2217", mode == "tcp", cx)),
        )
        // Mode-specific body
        .child(if mode == "tcp" {
            let bind_local = draft.tcp_bind != "0.0.0.0";
            let rfc = draft.rfc2217;
            let ptt_link = draft.rts_dtr_ptt;
            let mut tcp_port_chips = Vec::new();
            for &tp in tcp_ports {
                let active = draft.tcp_port == tp;
                tcp_port_chips.push(
                    div()
                        .id(SharedString::from(format!("ser-tcp-p-{tp}")))
                        .px(px(9.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .border_1()
                        .bg(if active { accent_soft } else { p.elevated })
                        .border_color(if active { accent } else { p.border_soft })
                        .text_xs()
                        .text_color(if active { accent } else { p.text_dim })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.serial.draft.tcp_port = tp;
                            cx.notify();
                        }))
                        .child(tp.to_string()),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(p.text_muted)
                        .child(if zh {
                            "全平台免驱：上位机 / Python / socat / com2tcp 直连本地 TCP 端口透传至 NRL Type 12。"
                        } else {
                            "Zero-driver TCP bridge for custom apps, socat, or com2tcp."
                        }),
                )
                .child(param_block(
                    if zh { "监听地址" } else { "Bind Address" },
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("ser-bind-lo")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .border_1()
                                .bg(if bind_local { accent_soft } else { p.elevated })
                                .border_color(if bind_local { accent } else { p.border_soft })
                                .text_xs()
                                .text_color(if bind_local { accent } else { p.text_dim })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.serial.draft.tcp_bind = "127.0.0.1".into();
                                    cx.notify();
                                }))
                                .child(if zh { "仅本机 127.0.0.1" } else { "Local 127.0.0.1" }),
                        )
                        .child(
                            div()
                                .id("ser-bind-all")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .border_1()
                                .bg(if !bind_local { accent_soft } else { p.elevated })
                                .border_color(if !bind_local { accent } else { p.border_soft })
                                .text_xs()
                                .text_color(if !bind_local { accent } else { p.text_dim })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.serial.draft.tcp_bind = "0.0.0.0".into();
                                    cx.notify();
                                }))
                                .child(if zh { "局域网 0.0.0.0" } else { "LAN 0.0.0.0" }),
                        ),
                ))
                .child(param_block(
                    if zh { "TCP 端口" } else { "TCP Port" },
                    div().flex().flex_row().gap(px(6.0)).children(tcp_port_chips),
                ))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("ser-rfc2217-toggle")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .border_1()
                                .bg(if rfc { accent_soft } else { p.elevated })
                                .border_color(if rfc { accent } else { p.border_soft })
                                .text_xs()
                                .text_color(if rfc { accent } else { p.text_dim })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.serial.draft.rfc2217 = !this.serial.draft.rfc2217;
                                    cx.notify();
                                }))
                                .child(if rfc { "✓ RFC 2217" } else { "RFC 2217" }),
                        )
                        .child(
                            div()
                                .id("ser-rtsdtr-ptt")
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .border_1()
                                .bg(if ptt_link { p.ok_soft } else { p.elevated })
                                .border_color(if ptt_link { p.ok } else { p.border_soft })
                                .text_xs()
                                .text_color(if ptt_link { p.ok } else { p.text_dim })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.serial.draft.rts_dtr_ptt = !this.serial.draft.rts_dtr_ptt;
                                    cx.notify();
                                }))
                                .child(if zh {
                                    if ptt_link { "✓ RTS/DTR 联动 PTT" } else { "RTS/DTR 联动 PTT" }
                                } else if ptt_link {
                                    "✓ RTS/DTR → PTT"
                                } else {
                                    "RTS/DTR → PTT"
                                }),
                        ),
                )
                .into_any_element()
        } else if mode == "virtual" {
            let is_win = cfg!(target_os = "windows");
            let mut pair_nodes = Vec::new();
            for (idx, pair) in pairs.iter().enumerate() {
                let selected = draft.port_name.eq_ignore_ascii_case(&pair.port_a);
                let pa = pair.port_a.clone();
                let pb = pair.port_b.clone();
                pair_nodes.push(
                    div()
                        .id(SharedString::from(format!("ser-c0c-{idx}")))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(7.0))
                        .cursor_pointer()
                        .border_1()
                        .bg(if selected { p.ok_soft } else { p.elevated })
                        .border_color(if selected { p.ok } else { p.border_soft })
                        .text_xs()
                        .text_color(if selected { p.ok } else { p.text })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_com0com_pair(pa.clone(), cx);
                        }))
                        .child(if zh {
                            format!("本程序 {}  ⇄  第三方 {}", pair.port_a, pb)
                        } else {
                            format!("App {}  ⇄  3rd-Party {}", pair.port_a, pb)
                        }),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(if is_win {
                    if pair_nodes.is_empty() {
                        div()
                            .p(px(9.0))
                            .rounded(px(8.0))
                            .bg(p.warn_soft)
                            .border_1()
                            .border_color(p.warn)
                            .text_size(px(10.5))
                            .text_color(p.warn)
                            .child(if zh {
                                "未检测到 com0com 虚拟串口对。专业电台软件 (WSJT-X / Omni-Rig / 写频) 请先安装免费开源 com0com 并创建串口对（如 COM10⇄COM11），然后点「刷新」。"
                            } else {
                                "No com0com pairs found. Install com0com (e.g. COM10⇄COM11) for full IOCTL/RTS/DTR compatibility, then click Refresh."
                            })
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .children(pair_nodes)
                            .into_any_element()
                    }
                } else {
                    div()
                        .p(px(9.0))
                        .rounded(px(8.0))
                        .bg(p.ok_soft)
                        .border_1()
                        .border_color(p.ok)
                        .text_size(px(10.5))
                        .text_color(p.ok)
                        .child(if zh {
                            "macOS / Linux 原生免驱 PTY 伪终端：启动后自动创建固定路径软链（默认 /tmp/nrl-com0），第三方直接当真串口打开。"
                        } else {
                            "Zero-driver POSIX PTY symlink (default /tmp/nrl-com0) compatible with any serial app."
                        })
                        .into_any_element()
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.text_muted)
                                .child(if is_win {
                                    if zh { "本程序占用端口 (com0com 一端)" } else { "Local Virtual Port" }
                                } else if zh {
                                    "虚拟串口软链路径"
                                } else {
                                    "PTY Symlink Path"
                                }),
                        )
                        .child(Input::new(port_input)),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(if port_chips.is_empty() {
                    div()
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .bg(p.elevated)
                        .text_xs()
                        .text_color(p.text_muted)
                        .child(if zh {
                            "暂未检测到物理串口，可插入 USB 转串口后点击「刷新」或手动输入。"
                        } else {
                            "No serial ports detected. Plug in an adapter and click Refresh, or enter manually."
                        })
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(port_chips)
                        .into_any_element()
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.text_muted)
                                .child(if zh { "串口路径 / 名称" } else { "Port Name" }),
                        )
                        .child(Input::new(port_input)),
                )
                .into_any_element()
        })
}

fn render_rigctld_card(
    state: &AppState,
    _accent: Hsla,
    _accent_soft: Hsla,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let r = &state.rigctld;
    let running = r.running;
    let link_ptt = state.config.rigctld_link_nrl_ptt;
    let addr = format!("{}:{}", r.bind_addr, r.port);

    div()
        .w_full()
        .p(px(14.0))
        .rounded(px(14.0))
        .bg(p.card)
        .border_1()
        .border_color(if running { p.fmo } else { p.border })
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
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
                                .bg(if running { p.ok } else { p.offline }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.fmo)
                                .child(if zh {
                                    "Hamlib rigctld · WSJT-X 直连"
                                } else {
                                    "Hamlib rigctld · WSJT-X"
                                }),
                        ),
                )
                .child(
                    div()
                        .id("rigctld-toggle")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .border_1()
                        .bg(if running { p.tx_soft } else { p.fmo_soft })
                        .border_color(if running { p.tx } else { p.fmo })
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if running { p.tx } else { p.fmo })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_rigctld(cx);
                        }))
                        .child(if running {
                            if zh { "停止" } else { "Stop" }
                        } else if zh {
                            "启动"
                        } else {
                            "Start"
                        }),
                ),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(p.text_muted)
                .child(if zh {
                    format!("WSJT-X / JTDX 选 Hamlib NET rigctl · 地址 {addr} · PTT: CAT")
                } else {
                    format!("WSJT-X/JTDX: Hamlib NET rigctl · {addr} · PTT: CAT")
                }),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .id("rigctld-link-ptt")
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .border_1()
                        .bg(if link_ptt { p.ok_soft } else { p.elevated })
                        .border_color(if link_ptt { p.ok } else { p.border_soft })
                        .text_size(px(10.5))
                        .text_color(if link_ptt { p.ok } else { p.text_dim })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_rigctld_link_ptt(!link_ptt, cx);
                        }))
                        .child(if zh {
                            if link_ptt { "✓ 联动 NRL 语音 PTT" } else { "联动 NRL 语音 PTT" }
                        } else if link_ptt {
                            "✓ Link NRL Voice PTT"
                        } else {
                            "Link NRL Voice PTT"
                        }),
                )
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(p.text_muted)
                        .child(if running {
                            if zh {
                                format!("连接 {} · {}", r.client_count, if r.last_command.is_empty() { "待命" } else { &r.last_command })
                            } else {
                                format!("Clients {} · {}", r.client_count, if r.last_command.is_empty() { "idle" } else { &r.last_command })
                            }
                        } else {
                            format!("CI-V 0x{:02X}", r.civ_addr)
                        }),
                ),
        )
}

fn render_digital_audio_card(
    state: &AppState,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let cfg = &state.config;
    let on = cfg.digital_mode;
    let tx_pct = (cfg.digital_tx_gain * 100.0).round() as i32;
    let rx_pct = (cfg.digital_rx_gain * 100.0).round() as i32;

    let virt_in_hint: Vec<_> = state
        .audio_input_devices
        .iter()
        .filter(|d| d.is_virtual)
        .take(3)
        .cloned()
        .collect();
    let virt_out_hint: Vec<_> = state
        .audio_output_devices
        .iter()
        .filter(|d| d.is_virtual)
        .take(3)
        .cloned()
        .collect();

    div()
        .w_full()
        .p(px(14.0))
        .rounded(px(14.0))
        .bg(p.card)
        .border_1()
        .border_color(if on { p.ok } else { p.border })
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(if on { p.ok } else { p.warn })
                        .child(if zh {
                            "数字模式直通 · FT8/WSJT-X 音频"
                        } else {
                            "Digital Bypass · FT8/WSJT-X Audio"
                        }),
                )
                .child(
                    div()
                        .id("digital-mode-toggle")
                        .px(px(10.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .border_1()
                        .bg(if on { p.ok_soft } else { p.elevated })
                        .border_color(if on { p.ok } else { p.border_soft })
                        .text_size(px(11.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if on { p.ok } else { p.text_dim })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let next = !this.config.digital_mode;
                            let in_d = this.config.digital_input_device.clone();
                            let out_d = this.config.digital_output_device.clone();
                            let tg = this.config.digital_tx_gain;
                            let rg = this.config.digital_rx_gain;
                            this.apply_digital_mode_state(next, in_d, out_d, tg, rg, cx);
                        }))
                        .child(if on {
                            if zh { "已开启" } else { "ON" }
                        } else if zh {
                            "开启直通"
                        } else {
                            "Enable"
                        }),
                ),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(p.text_muted)
                .child(if zh {
                    "自动关闭 AEC/降噪/AGC 并切换 Opus Audio 40kbps。Win 用 VB-Cable，Mac 用 BlackHole，Linux 可一键创建。"
                } else {
                    "Disables AEC/NR/AGC & uses Opus Audio 40kbps. Use VB-Cable (Win) / BlackHole (Mac) / PipeWire (Linux)."
                }),
        )
        // Quick virtual audio picker chips
        .when(!virt_in_hint.is_empty(), |el| {
            let mut chips = Vec::new();
            for (i, d) in virt_in_hint.into_iter().enumerate() {
                let sel = cfg.digital_input_device.eq_ignore_ascii_case(&d.name);
                let nm = d.name.clone();
                chips.push(
                    div()
                        .id(SharedString::from(format!("dig-in-{i}")))
                        .px(px(7.0))
                        .py(px(2.5))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .border_1()
                        .bg(if sel { p.ok_soft } else { p.elevated })
                        .border_color(if sel { p.ok } else { p.border_soft })
                        .text_size(px(10.0))
                        .text_color(if sel { p.ok } else { p.text_dim })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let en = this.config.digital_mode;
                            let out_d = this.config.digital_output_device.clone();
                            let tg = this.config.digital_tx_gain;
                            let rg = this.config.digital_rx_gain;
                            this.apply_digital_mode_state(en, nm.clone(), out_d, tg, rg, cx);
                        }))
                        .child(format!("IN: {}", d.name)),
                );
            }
            el.child(div().flex().flex_row().flex_wrap().gap(px(4.0)).children(chips))
        })
        .when(!virt_out_hint.is_empty(), |el| {
            let mut chips = Vec::new();
            for (i, d) in virt_out_hint.into_iter().enumerate() {
                let sel = cfg.digital_output_device.eq_ignore_ascii_case(&d.name);
                let nm = d.name.clone();
                chips.push(
                    div()
                        .id(SharedString::from(format!("dig-out-{i}")))
                        .px(px(7.0))
                        .py(px(2.5))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .border_1()
                        .bg(if sel { p.ok_soft } else { p.elevated })
                        .border_color(if sel { p.ok } else { p.border_soft })
                        .text_size(px(10.0))
                        .text_color(if sel { p.ok } else { p.text_dim })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let en = this.config.digital_mode;
                            let in_d = this.config.digital_input_device.clone();
                            let tg = this.config.digital_tx_gain;
                            let rg = this.config.digital_rx_gain;
                            this.apply_digital_mode_state(en, in_d, nm.clone(), tg, rg, cx);
                        }))
                        .child(format!("OUT: {}", d.name)),
                );
            }
            el.child(div().flex().flex_row().flex_wrap().gap(px(4.0)).children(chips))
        })
        // TX / RX gain steppers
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
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .text_size(px(10.5))
                        .text_color(p.text_dim)
                        .child("TX")
                        .child(
                            div()
                                .id("dig-tx-dec")
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(p.elevated)
                                .border_1()
                                .border_color(p.border_soft)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.config.digital_tx_gain = (this.config.digital_tx_gain - 0.1).clamp(0.1, 3.0);
                                    let _ = nrl_core::config::save(&this.handle, &this.config);
                                    cx.notify();
                                }))
                                .child("-"),
                        )
                        .child(format!("{tx_pct}%"))
                        .child(
                            div()
                                .id("dig-tx-inc")
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(p.elevated)
                                .border_1()
                                .border_color(p.border_soft)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.config.digital_tx_gain = (this.config.digital_tx_gain + 0.1).clamp(0.1, 3.0);
                                    let _ = nrl_core::config::save(&this.handle, &this.config);
                                    cx.notify();
                                }))
                                .child("+"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .text_size(px(10.5))
                        .text_color(p.text_dim)
                        .child("RX")
                        .child(
                            div()
                                .id("dig-rx-dec")
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(p.elevated)
                                .border_1()
                                .border_color(p.border_soft)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let g = (this.config.digital_rx_gain - 0.1).clamp(0.1, 3.0);
                                    this.apply_digital_mode_state(this.config.digital_mode, this.config.digital_input_device.clone(), this.config.digital_output_device.clone(), this.config.digital_tx_gain, g, cx);
                                }))
                                .child("-"),
                        )
                        .child(format!("{rx_pct}%"))
                        .child(
                            div()
                                .id("dig-rx-inc")
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(p.elevated)
                                .border_1()
                                .border_color(p.border_soft)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let g = (this.config.digital_rx_gain + 0.1).clamp(0.1, 3.0);
                                    this.apply_digital_mode_state(this.config.digital_mode, this.config.digital_input_device.clone(), this.config.digital_output_device.clone(), this.config.digital_tx_gain, g, cx);
                                }))
                                .child("+"),
                        ),
                ),
        )
        .when(cfg!(target_os = "linux"), |el| {
            el.child(
                div()
                    .id("dig-linux-create")
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .bg(p.elevated)
                    .border_1()
                    .border_color(p.fmo)
                    .text_size(px(10.5))
                    .text_color(p.fmo)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.create_linux_virtual_audio(cx);
                    }))
                    .child(if zh { "一键创建 Linux 虚拟声卡 (PipeWire)" } else { "Create Linux Virtual Sinks" }),
            )
        })
}

fn render_ctrl_lines_card(
    state: &AppState,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let c = &state.remote_ctrl;
    let led = |label: &'static str, on: bool, active_col: Hsla| {
        div()
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .border_1()
            .bg(if on { active_col.opacity(0.22) } else { p.elevated })
            .border_color(if on { active_col } else { p.border_soft })
            .text_size(px(10.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if on { active_col } else { p.text_dim })
            .child(label)
    };
    div()
        .w_full()
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(p.card)
        .border_1()
        .border_color(p.border_soft)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(if zh {
                            "控制线透传 (NRL Type 12 packet[33])"
                        } else {
                            "Control Lines (NRL Type 12 packet[33])"
                        }),
                )
                .child(
                    div()
                        .id("ser-hard-ptt-btn")
                        .px(px(10.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .border_1()
                        .bg(if c.ptt_tx { p.tx.opacity(0.24) } else { p.elevated })
                        .border_color(if c.ptt_tx { p.tx } else { p.border_soft })
                        .text_size(px(10.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if c.ptt_tx { p.tx } else { p.text })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_remote_hard_ptt(cx);
                        }))
                        .child(if zh {
                            if c.ptt_tx { "释放硬 PTT" } else { "测试硬 PTT" }
                        } else if c.ptt_tx {
                            "Release Hard PTT"
                        } else {
                            "Test Hard PTT"
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .child(div().text_size(px(10.0)).text_color(p.text_dim).child("TX:"))
                .child(led("DTR", c.dtr, p.nrl))
                .child(led("RTS", c.rts, p.nrl))
                .child(led("PTT", c.ptt_tx, p.tx))
                .child(div().ml(px(8.0)).text_size(px(10.0)).text_color(p.text_dim).child("RX:"))
                .child(led("CTS", c.cts, p.ok))
                .child(led("DSR", c.dsr, p.ok))
                .child(led("DCD/SQL", c.dcd, p.fmo))
                .child(led("RI", c.ri, p.warn))
                .child(led("PTT-FB", c.ptt_rx, p.tx)),
        )
}

fn render_remote_targets_card(
    state: &AppState,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let mut rows = Vec::new();
    for (idx, t) in state.remote_tcp_targets.iter().enumerate() {
        let kind_str = match t.kind {
            1 => if zh { "旋转器" } else { "ROT" },
            2 => if zh { "切换器" } else { "SW" },
            _ => "RAW",
        };
        let ch = t.ch;
        rows.push(
            div()
                .w_full()
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(p.elevated)
                .border_1()
                .border_color(if t.connected { p.ok } else { p.border_soft })
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .text_size(px(10.5))
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(4.0))
                                .bg(p.card)
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.nrl)
                                .child(format!("ch{ch}")),
                        )
                        .child(div().text_color(p.text).font_weight(FontWeight::MEDIUM).child(t.name.clone()))
                        .child(div().text_color(p.text_dim).child(kind_str))
                        .child(div().text_color(p.text_dim).child(format!("{}:{}", t.host, t.port)))
                        .child(
                            div()
                                .text_color(if !t.enabled { p.offline } else if t.connected { p.ok } else { p.warn })
                                .child(if !t.enabled {
                                    if zh { "停用" } else { "Off" }
                                } else if t.connected {
                                    if zh { "已连" } else { "Online" }
                                } else if zh {
                                    "空闲"
                                } else {
                                    "Idle"
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(4.0))
                        .child(
                            div()
                                .id(SharedString::from(format!("rem-set-rot-{idx}")))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border_soft)
                                .text_size(px(9.5))
                                .text_color(p.text_dim)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_rotator_subchannel(ch, cx);
                                }))
                                .child(if zh { "→旋转" } else { "→ROT" }),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("rem-set-sw-{idx}")))
                                .px(px(6.0))
                                .py(px(2.0))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(p.card)
                                .border_1()
                                .border_color(p.border_soft)
                                .text_size(px(9.5))
                                .text_color(p.text_dim)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_switch_subchannel(ch, cx);
                                }))
                                .child(if zh { "→切换" } else { "→SW" }),
                        ),
                ),
        );
    }

    div()
        .w_full()
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(p.card)
        .border_1()
        .border_color(p.border_soft)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(if zh {
                            "远端 ESP32 局域网 TCP 目标 (packet[32] ch=1..8)"
                        } else {
                            "Remote ESP32 LAN TCP Targets (packet[32] ch=1..8)"
                        }),
                )
                .child(
                    div()
                        .id("rem-tcp-refresh")
                        .px(px(9.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .bg(p.elevated)
                        .border_1()
                        .border_color(p.border_soft)
                        .text_size(px(10.5))
                        .text_color(p.text)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_remote_tcp_targets(cx);
                        }))
                        .child(if zh { "刷新目标" } else { "Refresh" }),
                ),
        )
        .when(rows.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(10.5))
                    .text_color(p.text_dim)
                    .child(if zh {
                        "尚未获取目标列表（请在 ESP32 后台“串口”页配置局域网 TCP 子通道后点刷新）"
                    } else {
                        "No targets loaded yet. Configure LAN TCP sub-channels in ESP32 Web portal /serial, then click Refresh."
                    }),
            )
        })
        .children(rows)
}

fn render_rotator_card(
    state: &AppState,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let rot = &state.rotator;
    let cur_ch = state.config.rotator.sub_channel;
    let is_tcp = state.config.rotator.transport == "tcp";
    let dirs: &[(&str, f32)] = &[
        ("N 0°", 0.0),
        ("NE 45°", 45.0),
        ("E 90°", 90.0),
        ("SE 135°", 135.0),
        ("S 180°", 180.0),
        ("SW 225°", 225.0),
        ("W 270°", 270.0),
        ("NW 315°", 315.0),
    ];

    let mut ch_chips = Vec::new();
    for ch in 1u8..=4u8 {
        let sel = cur_ch == ch && !is_tcp;
        ch_chips.push(
            div()
                .id(SharedString::from(format!("rot-ch-{ch}")))
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .border_1()
                .bg(if sel { p.nrl.opacity(0.2) } else { p.elevated })
                .border_color(if sel { p.nrl } else { p.border_soft })
                .text_size(px(10.0))
                .text_color(if sel { p.nrl } else { p.text_dim })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_rotator_transport("nrl", cx);
                    this.set_rotator_subchannel(ch, cx);
                }))
                .child(format!("ch{ch}")),
        );
    }

    let mut dir_btns = Vec::new();
    for (idx, (label, deg)) in dirs.iter().enumerate() {
        let d = *deg;
        dir_btns.push(
            div()
                .id(SharedString::from(format!("rot-dir-{idx}")))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(p.elevated)
                .border_1()
                .border_color(p.border_soft)
                .text_size(px(10.0))
                .text_color(p.text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.rotator_goto(d, None, cx);
                }))
                .child(*label),
        );
    }

    let mut spd_btns = Vec::new();
    for sp in 1u8..=4u8 {
        let sel = rot.speed == sp;
        spd_btns.push(
            div()
                .id(SharedString::from(format!("rot-spd-{sp}")))
                .px(px(7.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .cursor_pointer()
                .border_1()
                .bg(if sel { p.fmo.opacity(0.2) } else { p.elevated })
                .border_color(if sel { p.fmo } else { p.border_soft })
                .text_size(px(10.0))
                .text_color(if sel { p.fmo } else { p.text_dim })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.rotator_set_speed(sp, cx);
                }))
                .child(format!("X{sp}")),
        );
    }

    div()
        .w_full()
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(p.card)
        .border_1()
        .border_color(if rot.running { p.ok } else { p.border_soft })
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(if zh {
                                    "GS-232B 旋转器 & rotctld"
                                } else {
                                    "GS-232B Rotator & rotctld"
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(10.5))
                                .text_color(if rot.running { p.ok } else { p.text_dim })
                                .child(format!(
                                    "{}:{} · {}",
                                    rot.bind_addr,
                                    rot.port,
                                    if rot.running {
                                        if zh { "运行中" } else { "ON" }
                                    } else if zh {
                                        "未启动"
                                    } else {
                                        "OFF"
                                    }
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_shrink_0()
                        .gap(px(6.0))
                        .child(
                            div()
                                .id("rot-poll-btn")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .bg(p.elevated)
                                .border_1()
                                .border_color(p.border_soft)
                                .text_size(px(10.0))
                                .text_color(p.text)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.rotator_poll_now(cx);
                                }))
                                .child("C2"),
                        )
                        .child(
                            div()
                                .id("rot-stop-btn")
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .bg(p.tx.opacity(0.2))
                                .border_1()
                                .border_color(p.tx)
                                .text_size(px(10.0))
                                .text_color(p.tx)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.rotator_stop_now(cx);
                                }))
                                .child(if zh { "急停" } else { "STOP" }),
                        )
                        .child(
                            div()
                                .id("rotctld-toggle-btn")
                                .px(px(10.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .bg(if rot.running { p.elevated } else { p.ok.opacity(0.2) })
                                .border_1()
                                .border_color(if rot.running { p.border_soft } else { p.ok })
                                .text_size(px(10.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if rot.running { p.text } else { p.ok })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_rotctld(cx);
                                }))
                                .child(if rot.running {
                                    if zh { "停止 rotctld" } else { "Stop rotctld" }
                                } else if zh {
                                    "启动 rotctld"
                                } else {
                                    "Start rotctld"
                                }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(14.0))
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.nrl)
                        .child(format!("AZ {:05.1}°", rot.az_deg)),
                )
                .child(
                    div()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fmo)
                        .child(format!("EL {:04.1}°", rot.el_deg)),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(p.text_dim)
                        .child(format!(
                            "→ {:05.1}° / {:04.1}° · {} {}",
                            rot.target_az,
                            rot.target_el,
                            rot.client_count,
                            if zh { "客户端" } else { "clients" }
                        )),
                )
                .child(div().flex().flex_row().gap(px(4.0)).children(ch_chips))
                .child(div().flex().flex_row().gap(px(4.0)).children(spd_btns)),
        )
        .child(div().flex().flex_row().flex_wrap().gap(px(5.0)).children(dir_btns))
        .when(!rot.last_reply.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(10.0))
                    .text_color(p.text_dim)
                    .child(format!("RX: {}", rot.last_reply)),
            )
        })
}

fn render_switch_and_proxy_card(
    state: &AppState,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let sw_ch = state.config.antenna_switch.sub_channel;
    let proxy = &state.subch_proxy;

    let mut ch_chips = Vec::new();
    for ch in 1u8..=4u8 {
        let sel = sw_ch == ch;
        ch_chips.push(
            div()
                .id(SharedString::from(format!("sw-ch-{ch}")))
                .px(px(7.0))
                .py(px(2.5))
                .rounded(px(5.0))
                .cursor_pointer()
                .border_1()
                .bg(if sel { p.fmo.opacity(0.2) } else { p.elevated })
                .border_color(if sel { p.fmo } else { p.border_soft })
                .text_size(px(10.0))
                .text_color(if sel { p.fmo } else { p.text_dim })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_switch_subchannel(ch, cx);
                }))
                .child(format!("ch{ch}")),
        );
    }

    let mut ant_btns = Vec::new();
    for (idx, preset) in state.config.antenna_switch.presets.iter().enumerate() {
        let payload = preset.payload.clone();
        let hex = preset.hex;
        ant_btns.push(
            div()
                .id(SharedString::from(format!("sw-ant-{idx}")))
                .px(px(10.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(p.elevated)
                .border_1()
                .border_color(p.border_soft)
                .text_size(px(10.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.send_switch_preset(payload.clone(), hex, cx);
                }))
                .child(preset.label.clone()),
        );
    }

    div()
        .w_full()
        .p(px(12.0))
        .rounded(px(10.0))
        .bg(p.card)
        .border_1()
        .border_color(p.border_soft)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_size(px(11.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(if zh {
                                    "天线切换器 & 本地 TCP 子通道映射"
                                } else {
                                    "Antenna Switch & Local TCP Sub-Channel Proxy"
                                }),
                        )
                        .child(div().flex().flex_row().gap(px(4.0)).children(ch_chips)),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_size(px(10.0))
                                .text_color(if proxy.running { p.ok } else { p.text_dim })
                                .child(format!(
                                    "{}:{} ⇄ ch{}",
                                    proxy.bind_addr, proxy.local_port, proxy.sub_channel
                                )),
                        )
                        .child(
                            div()
                                .id("proxy-toggle-btn")
                                .px(px(9.0))
                                .py(px(3.0))
                                .rounded(px(6.0))
                                .cursor_pointer()
                                .bg(if proxy.running { p.elevated } else { p.ok.opacity(0.2) })
                                .border_1()
                                .border_color(if proxy.running { p.border_soft } else { p.ok })
                                .text_size(px(10.0))
                                .text_color(if proxy.running { p.text } else { p.ok })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_subch_proxy(cx);
                                }))
                                .child(if proxy.running {
                                    if zh { "停止映射" } else { "Stop Proxy" }
                                } else if zh {
                                    "启动映射"
                                } else {
                                    "Start Proxy"
                                }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .children(ant_btns)
                .when(!state.last_switch_reply.is_empty(), |el| {
                    el.child(
                        div()
                            .ml(px(8.0))
                            .text_size(px(10.0))
                            .text_color(p.ok)
                            .child(format!("RX: {}", state.last_switch_reply)),
                    )
                }),
        )
}
