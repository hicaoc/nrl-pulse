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
    let port_summary = if draft.port_name.trim().is_empty() {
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
                                            "物理串口 (COM) ⇄ NRL Type 12 透传报文 ⇄ 远端电台/节点"
                                        } else {
                                            "Physical Serial ⇄ NRL Type 12 UDP ⇄ Remote Rig/Node"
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
                        .w(px(395.0))
                        .flex_shrink_0()
                        .h_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        // Card 1: Serial port selection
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
                                                .child(if zh { "串口设备" } else { "Serial Port" }),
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
                                                .child(if zh { "刷新串口" } else { "Refresh" }),
                                        ),
                                )
                                .child(if port_chips.is_empty() {
                                    div()
                                        .p(px(10.0))
                                        .rounded(px(8.0))
                                        .bg(p.elevated)
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .child(if zh {
                                            "暂未检测到物理串口，可插入 USB 转串口后点击「刷新串口」或手动输入。"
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
                                ),
                        )
                        // Card 2: Communication Parameters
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
                        // Card 3: Quick link to RIG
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
