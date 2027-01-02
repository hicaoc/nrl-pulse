#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod monitor;
mod state;
mod theme;
mod views;
mod widgets;

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::component::input::InputState;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, KeyUpEvent, ParentElement, Render, StatefulInteractiveElement,
    Styled, TaskExt, Window, WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
    div, px, rgb, rgba, size,
};
use nrl_core::CoreHandle;

use crate::state::{AppMode, AppState};
use crate::theme::{codec_colors, mode_rx_colors, palette, set_active_preset};
use crate::views::dmr_view::render_dmr_view;
use crate::views::fmo_view::render_fmo_view;
use crate::views::modals::{
    ModalInputs, render_about_modal, render_login_modal, render_settings_modal, render_theme_modal,
};
use crate::views::monitor_view::render_monitor_view;
use crate::views::nav_rail::render_nav_rail;
use crate::views::nrl_view::render_nrl_view;
use crate::views::ptt_float::FloatingPttWindow;
use crate::views::rig_view::render_rig_view;
use crate::views::serial_view::render_serial_view;
use crate::views::spectrum_window::{SpectrumPopupWindow, spectrum_window_title};
use crate::views::topbar::render_topbar;

fn main_window_title(zh: bool) -> String {
    let ver = env!("CARGO_PKG_VERSION");
    if zh {
        format!("NRL互联 v{ver} · © BH4RPN")
    } else {
        format!("NRL Pulse v{ver} · © BH4RPN")
    }
}

struct NrlPulseApp {
    state: Entity<AppState>,
    spectrum_windows: HashMap<AppMode, AnyWindowHandle>,
    floating_ptt_window: Option<AnyWindowHandle>,
    floating_ptt_opening: bool,
    last_zh: Option<bool>,
    last_is_light: Option<bool>,
    msg_input: Entity<InputState>,
    nrl_srv_search: Entity<InputState>,
    nrl_grp_search: Entity<InputState>,
    monitor_search: Entity<InputState>,
    fmo_srv_filter: Entity<InputState>,
    fmo_usr_filter: Entity<InputState>,
    dmr_tg_input: Entity<InputState>,
    dmr_tg_name_input: Entity<InputState>,
    serial_port_input: Entity<InputState>,
    serial_send_input: Entity<InputState>,
    modals: ModalInputs,
}

impl NrlPulseApp {
    fn new(
        state: Entity<AppState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let s = state.read(cx);
        let cs = s.config.callsign.clone();
        let pk = s.config.ptt_key.clone();
        let dmr_cs = s.dmr_snapshot.config.callsign.clone();
        let dmr_id = s.dmr_snapshot.config.dmr_id.to_string();
        let dmr_es = s.dmr_snapshot.config.essid.to_string();
        let dmr_sv = s.dmr_snapshot.config.server.clone();
        let dmr_pt = s.dmr_snapshot.config.port.to_string();
        let dmr_pw = s.dmr_snapshot.config.password.clone();
        let dmr_cc = s.dmr_snapshot.config.color_code.to_string();
        let ser_port = s.serial.draft.port_name.clone();

        let mk_input = |placeholder: &'static str, initial: String, window: &mut Window, cx: &mut Context<Self>| {
            let e = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            if !initial.is_empty() {
                e.update(cx, |st, cx| st.set_value(initial, window, cx));
            }
            e
        };

        let msg_input = mk_input("输入调度消息…", String::new(), window, cx);
        let nrl_srv_search = mk_input("搜索 NRL 服务器…", String::new(), window, cx);
        let nrl_grp_search = mk_input("搜索房间…", String::new(), window, cx);
        let monitor_search = mk_input("搜索房间名 / 编号 / 呼号…", String::new(), window, cx);
        let fmo_srv_filter = mk_input("搜索 FMO 服务器…", String::new(), window, cx);
        let fmo_usr_filter = mk_input("搜索用户/呼号…", String::new(), window, cx);
        let dmr_tg_input = mk_input("TG 号码…", String::new(), window, cx);
        let dmr_tg_name_input = mk_input("组名称 (可选)…", String::new(), window, cx);
        let serial_port_input = mk_input("例如 COM3 或 /dev/ttyUSB0", ser_port, window, cx);
        let serial_send_input = mk_input("例如: FE FE 5E E0 03 FD 或文本…", String::new(), window, cx);

        let modals = ModalInputs {
            login_user: mk_input("用户名", String::new(), window, cx),
            login_pass: mk_input("密码", String::new(), window, cx),
            login_token: mk_input("hamid_pat_...", String::new(), window, cx),
            callsign: mk_input("呼号", cs, window, cx),
            ptt_key: mk_input("Space", pk, window, cx),
            dmr_callsign: mk_input("DMR 呼号", dmr_cs, window, cx),
            dmr_id: mk_input("7位 DMR ID", dmr_id, window, cx),
            dmr_server: mk_input("服务器地址", dmr_sv, window, cx),
            dmr_port: mk_input("62031", dmr_pt, window, cx),
            dmr_pass: mk_input("热点密码", dmr_pw, window, cx),
            dmr_cc: mk_input("1", dmr_cc, window, cx),
            dmr_essid: mk_input("0", dmr_es, window, cx),
            fmo_hamptt_user: mk_input("呼号 / 手机号", String::new(), window, cx),
            fmo_hamptt_pass: mk_input("hamptt 密码", String::new(), window, cx),
        };

        // Re-render root whenever AppState notifies & handle detached popup windows
        cx.observe(&state, |this, state, cx| {
            let (req_spec, want_float) = {
                let s = state.read(cx);
                (s.spectrum_popup_request, s.floating_ptt_open)
            };

            if let Some(req_mode) = req_spec {
                state.update(cx, |s, _| s.spectrum_popup_request = None);
                let existing = this.spectrum_windows.get(&req_mode).copied();
                let st_clone = state.clone();
                let zh = state.read(cx).zh();
                let win_title = spectrum_window_title(req_mode, zh);
                cx.spawn(async move |this, cx| {
                    let opened = cx.update(|cx| {
                        if let Some(handle) = existing
                            && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
                        {
                            return None;
                        }
                        let bounds = Bounds::centered(None, size(px(860.0), px(560.0)), cx);
                        let options = WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(bounds)),
                            window_min_size: Some(size(px(600.0), px(400.0))),
                            ..Default::default()
                        };
                        Some(gpui_kit::open_window(options, cx, move |window, cx| {
                            window.set_window_title(win_title);
                            cx.new(|cx| SpectrumPopupWindow::new(st_clone, req_mode, cx))
                        }))
                    });
                    if let Some(task) = opened
                        && let Ok((handle, _)) = task.await
                    {
                        let _ = this.update(cx, |app, _| {
                            app.spectrum_windows.insert(req_mode, handle);
                        });
                    }
                })
                .detach();
            }

            if want_float {
                if this.floating_ptt_window.is_none() && !this.floating_ptt_opening {
                    this.floating_ptt_opening = true;
                    let ptt_title = if state.read(cx).zh() {
                        "NRL互联 · PTT"
                    } else {
                        "NRL Pulse · PTT"
                    };
                    let st_clone = state.clone();
                    cx.spawn(async move |this, cx| {
                        let opened = cx.update(|cx| {
                            let bounds = Bounds::centered(None, size(px(216.0), px(226.0)), cx);
                            let options = WindowOptions {
                                window_bounds: Some(WindowBounds::Windowed(bounds)),
                                titlebar: None,
                                kind: WindowKind::PopUp,
                                is_movable: true,
                                is_resizable: false,
                                is_minimizable: false,
                                window_background: WindowBackgroundAppearance::Transparent,
                                ..Default::default()
                            };
                            gpui_kit::open_window(options, cx, move |window, cx| {
                                window.set_window_title(ptt_title);
                                cx.new(|cx| FloatingPttWindow::new(st_clone, cx))
                            })
                        });
                        let res = opened.await;
                        let _ = this.update(cx, |app, _| {
                            app.floating_ptt_opening = false;
                            if let Ok((handle, _)) = res {
                                app.floating_ptt_window = Some(handle);
                            }
                        });
                    })
                    .detach();
                }
            } else if let Some(handle) = this.floating_ptt_window.take() {
                cx.spawn(async move |_, cx| {
                    cx.update(|cx| {
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    });
                })
                .detach();
            }

            cx.notify();
        })
        .detach();

        // Start core event subscription & peak decay loop inside GPUI async executor
        let sub = state.read(cx).handle.subscribe();
        let state_ev = state.clone();
        cx.spawn(async move |_, cx| {
            let mut rx = sub;
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        let _ = state_ev.update(cx, |s, cx| {
                            s.apply_core_event(&ev.name, ev.payload, cx);
                            cx.notify();
                        });
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        })
        .detach();

        let state_upd = state.clone();
        cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(4))
                .await;
            let _ = state_upd.update(cx, |s, cx| {
                s.check_for_updates(true, cx);
            });
        })
        .detach();

        let state_tick = state.clone();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let _ = state_tick.update(cx, |s, cx| {
                    s.housekeeping_tick();
                    cx.notify();
                });
            }
        })
        .detach();

        // Bootstrap platform server list, saved login session & FMO/DMR state
        state.update(cx, |s, cx| s.bootstrap_async(cx));

        Self {
            state,
            spectrum_windows: HashMap::new(),
            floating_ptt_window: None,
            floating_ptt_opening: false,
            last_zh: None,
            last_is_light: None,
            msg_input,
            nrl_srv_search,
            nrl_grp_search,
            monitor_search,
            fmo_srv_filter,
            fmo_usr_filter,
            dmr_tg_input,
            dmr_tg_name_input,
            serial_port_input,
            serial_send_input,
            modals,
        }
    }

    fn key_matches_ptt(&self, key: &str, cx: &AppState) -> bool {
        let target = cx.config.ptt_key.trim().to_lowercase();
        let k = key.trim().to_lowercase();
        if target.is_empty() || target == "space" {
            k == "space" || k == " "
        } else {
            k == target
        }
    }
}

impl Render for NrlPulseApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state_entity = self.state.clone();
        let active_preset = {
            let s = state_entity.read(cx);
            s.theme_for_mode(s.active_mode)
        };
        set_active_preset(active_preset);
        let is_light = active_preset.is_light();
        if self.last_is_light != Some(is_light) {
            self.last_is_light = Some(is_light);
            Theme::change(
                if is_light {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                },
                Some(window),
                cx,
            );
        }

        let zh = state_entity.read(cx).zh();
        if self.last_zh != Some(zh) {
            self.last_zh = Some(zh);
            window.set_window_title(&main_window_title(zh));
        }

        // Lock live spectrum/waterfall redraws directly to this monitor's hardware VSync
        let needs_vsync = matches!(
            state_entity.read(cx).active_mode,
            AppMode::Nrl | AppMode::Monitor | AppMode::Fmo | AppMode::Dmr
        );
        if needs_vsync {
            let st_vsync = state_entity.clone();
            window.on_next_frame(move |_, cx| {
                st_vsync.update(cx, |s, cx| {
                    if s.step_spectrum_vsync() {
                        cx.notify();
                    }
                });
            });
        }

        let prefill = {
            let s = state_entity.read(cx);
            if s.show_login_modal && s.login_modal_prefill_dirty {
                let saved = s.server_auth_for(&s.config.server).cloned().unwrap_or_default();
                let pat = if saved.token.trim().starts_with("hamid_pat_") {
                    saved.token.clone()
                } else {
                    String::new()
                };
                Some((saved.username, saved.password, pat))
            } else {
                None
            }
        };
        if let Some((u, pw, pat)) = prefill {
            state_entity.update(cx, |s, _| s.login_modal_prefill_dirty = false);
            self.modals.login_user.update(cx, |st, cx| st.set_value(u, window, cx));
            self.modals.login_pass.update(cx, |st, cx| st.set_value(pw, window, cx));
            self.modals.login_token.update(cx, |st, cx| st.set_value(pat, window, cx));
        }

        let serial_port_sync = {
            let s = state_entity.read(cx);
            if s.serial.port_input_sync_dirty {
                Some(s.serial.draft.port_name.clone())
            } else {
                None
            }
        };
        if let Some(port_name) = serial_port_sync {
            state_entity.update(cx, |s, _| s.serial.port_input_sync_dirty = false);
            self.serial_port_input
                .update(cx, |st, cx| st.set_value(port_name, window, cx));
        }

        let root_content = state_entity.update(cx, |state, scx| {
            let active_mode = state.active_mode;
            set_active_preset(state.theme_for_mode(active_mode));
            let p = palette();
            let show_login = state.show_login_modal;
            let show_settings = state.show_settings_modal;
            let show_theme = state.show_theme_modal;
            let show_about = state.show_about_modal;
            let toast = state.toast.clone();

            let nav = render_nav_rail(state, scx);
            let topbar = render_topbar(state, scx);
            let has_topbar = topbar.is_some();

            let zh = state.zh();
            let pulse = (state.anim_tick / 3) % 2 == 0;
            let voice_sources = state.active_voice_sources();
            let any_tx = voice_sources.iter().any(|s| s.is_tx);
            let any_voice = !voice_sources.is_empty();
            let lead_rx_fg = voice_sources
                .first()
                .map(|s| mode_rx_colors(s.mode).0)
                .unwrap_or(p.ok);
            let has_wall_voice = voice_sources.iter().any(|s| s.mode == AppMode::Monitor);
            let wall_audio_on = state
                .monitor
                .audio_enabled
                .load(std::sync::atomic::Ordering::Relaxed);
            let wall_sub_count = state.monitor.subscribed_keys.len();

            let voice_bar = div()
                .id("global-voice-bar")
                .w_full()
                .h(px(30.0))
                .flex_shrink_0()
                .px(px(12.0))
                .bg(if any_tx {
                    if p.is_light {
                        rgb(0xfee2e2).into()
                    } else {
                        rgb(0x231015).into()
                    }
                } else if any_voice {
                    p.card
                } else {
                    p.rail
                })
                .border_t_1()
                .border_color(if any_tx {
                    p.tx
                } else if any_voice {
                    lead_rx_fg
                } else {
                    p.border_soft
                })
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .overflow_hidden()
                .child(if voice_sources.is_empty() {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(7.0))
                        .min_w_0()
                        .child(
                            div()
                                .w(px(6.0))
                                .h(px(6.0))
                                .rounded_full()
                                .flex_shrink_0()
                                .bg(p.offline),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.text_muted)
                                .whitespace_nowrap()
                                .child(if zh {
                                    "守听待机 · 当前无活跃通话"
                                } else {
                                    "Standby · No active voice"
                                }),
                        )
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .w(px(7.0))
                                        .h(px(7.0))
                                        .rounded_full()
                                        .bg(if any_tx {
                                            if pulse { p.tx } else { p.tx_soft }
                                        } else if pulse {
                                            lead_rx_fg
                                        } else {
                                            p.border
                                        }),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if any_tx { p.tx } else { lead_rx_fg })
                                        .whitespace_nowrap()
                                        .child(if zh { "当前通话" } else { "ACTIVE" }),
                                ),
                        )
                        .children(voice_sources.into_iter().enumerate().map(|(idx, src)| {
                            let (mode_lbl, mode_fg, mode_bg): (&'static str, Hsla, Hsla) =
                                match src.mode {
                                    AppMode::Nrl => ("NRL", p.nrl, p.nrl_soft),
                                    AppMode::Monitor => (
                                        if zh { "大屏" } else { "WALL" },
                                        p.wall,
                                        p.wall_soft,
                                    ),
                                    AppMode::Fmo => ("FMO", p.fmo, p.fmo_soft),
                                    AppMode::Dmr => ("DMR", p.dmr, p.dmr_soft),
                                    AppMode::Rig => ("RIG", p.rig, p.rig_soft),
                                    AppMode::Serial => ("COM", p.serial, p.serial_soft),
                                };
                            let (rx_fg, _) = mode_rx_colors(src.mode);
                            let (c_fg, c_bg, c_bd) = codec_colors(&src.codec);
                            let is_other_mode = src.mode != active_mode;
                            let target_mode = src.mode;
                            let dir_bg: Hsla = if src.is_tx { p.tx } else { rx_fg };
                            let dir_fg: Hsla = if src.is_tx || p.is_light {
                                rgb(0xffffff).into()
                            } else {
                                rgb(0x061019).into()
                            };
                            let pill_border: Hsla = if src.is_tx { p.tx } else { rx_fg };
                            div()
                                .id(("voice-src", idx))
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(5.0))
                                .px(px(7.0))
                                .py(px(2.0))
                                .rounded(px(6.0))
                                .bg(mode_bg)
                                .border_1()
                                .border_color(pill_border)
                                .cursor_pointer()
                                .flex_shrink_0()
                                .on_click(scx.listener(move |this, _, _, cx| {
                                    this.set_mode(target_mode, cx);
                                }))
                                .child(
                                    div()
                                        .px(px(4.0))
                                        .py(px(0.5))
                                        .rounded(px(4.0))
                                        .bg(dir_bg)
                                        .text_size(px(9.0))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(dir_fg)
                                        .child(if src.is_tx { "TX" } else { "RX" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .text_color(mode_fg)
                                        .whitespace_nowrap()
                                        .child(mode_lbl),
                                )
                                .child(
                                    div()
                                        .px(px(4.0))
                                        .py(px(0.5))
                                        .rounded(px(4.0))
                                        .bg(c_bg)
                                        .border_1()
                                        .border_color(c_bd)
                                        .text_size(px(9.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(c_fg)
                                        .whitespace_nowrap()
                                        .child(src.codec),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.text)
                                        .whitespace_nowrap()
                                        .child(src.channel),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.text_muted)
                                        .child("·"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(if src.is_tx { p.tx } else { rx_fg })
                                        .whitespace_nowrap()
                                        .child(src.speaker),
                                )
                                .when(is_other_mode, |el| {
                                    el.child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(mode_fg)
                                            .child("↗"),
                                    )
                                })
                        }))
                        .into_any_element()
                })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .flex_shrink_0()
                        .when(has_wall_voice && wall_audio_on, |el| {
                            el.child(
                                div()
                                    .id("voice-bar-mute-wall")
                                    .px(px(8.0))
                                    .py(px(2.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .bg(p.warn_soft)
                                    .border_1()
                                    .border_color(p.warn)
                                    .text_size(px(10.0))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.warn)
                                    .whitespace_nowrap()
                                    .on_click(scx.listener(|this, _, _, cx| {
                                        this.toggle_monitor_audio(cx);
                                    }))
                                    .child(if zh { "静音大屏" } else { "Mute Wall" }),
                            )
                        })
                        .when(!has_wall_voice && wall_sub_count > 0 && wall_audio_on, |el| {
                            el.child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(p.text_muted)
                                    .whitespace_nowrap()
                                    .child(if zh {
                                        format!("大屏收听 {wall_sub_count} 房间")
                                    } else {
                                        format!("Wall listening {wall_sub_count}")
                                    }),
                            )
                        })
                        .when_some(
                            match &state.update_status {
                                crate::state::UpdateStatus::Available(info) => {
                                    Some(info.latest_version.clone())
                                }
                                _ => None,
                            },
                            |el, next_ver| {
                                el.child(
                                    div()
                                        .id("voice-bar-update")
                                        .px(px(7.0))
                                        .py(px(1.5))
                                        .rounded(px(5.0))
                                        .cursor_pointer()
                                        .bg(p.ok_soft)
                                        .border_1()
                                        .border_color(p.ok)
                                        .text_size(px(10.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(p.ok)
                                        .whitespace_nowrap()
                                        .on_click(scx.listener(|this, _, _, cx| {
                                            this.show_about_modal = true;
                                            this.show_login_modal = false;
                                            this.show_settings_modal = false;
                                            this.show_theme_modal = false;
                                            cx.notify();
                                        }))
                                        .child(if zh {
                                            format!("⬆ 新版本 v{next_ver}")
                                        } else {
                                            format!("⬆ v{next_ver}")
                                        }),
                                )
                            },
                        )
                        .child(
                            div()
                                .id("voice-bar-about")
                                .px(px(6.0))
                                .py(px(1.5))
                                .rounded(px(5.0))
                                .cursor_pointer()
                                .text_size(px(10.5))
                                .text_color(p.text_muted)
                                .whitespace_nowrap()
                                .on_click(scx.listener(|this, _, _, cx| {
                                    this.show_about_modal = !this.show_about_modal;
                                    if this.show_about_modal {
                                        this.show_login_modal = false;
                                        this.show_settings_modal = false;
                                        this.show_theme_modal = false;
                                    }
                                    cx.notify();
                                }))
                                .child(format!("v{} · © BH4RPN", env!("CARGO_PKG_VERSION"))),
                        ),
                );

            let main_body = match active_mode {
                AppMode::Nrl => render_nrl_view(
                    state,
                    &self.msg_input,
                    &self.nrl_srv_search,
                    &self.nrl_grp_search,
                    scx,
                )
                .into_any_element(),
                AppMode::Monitor => {
                    render_monitor_view(state, &self.monitor_search, scx).into_any_element()
                }
                AppMode::Fmo => render_fmo_view(
                    state,
                    &self.fmo_srv_filter,
                    &self.fmo_usr_filter,
                    scx,
                )
                .into_any_element(),
                AppMode::Dmr => {
                    render_dmr_view(state, &self.dmr_tg_input, &self.dmr_tg_name_input, scx)
                        .into_any_element()
                }
                AppMode::Rig => render_rig_view(state, scx).into_any_element(),
                AppMode::Serial => render_serial_view(
                    state,
                    &self.serial_port_input,
                    &self.serial_send_input,
                    scx,
                )
                .into_any_element(),
            };

            div()
                .relative()
                .size_full()
                .bg(p.canvas)
                .text_color(p.text)
                .flex()
                .flex_row()
                .overflow_hidden()
                .child(nav)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .flex()
                        .flex_col()
                        .when_some(topbar, |el, bar| el.child(bar))
                        .child(div().flex_1().min_h_0().w_full().child(main_body))
                        .child(voice_bar),
                )
                .when(show_login, |el| {
                    el.child(render_login_modal(state, &self.modals, scx))
                })
                .when(show_settings, |el| {
                    el.child(render_settings_modal(state, &self.modals, scx))
                })
                .when(show_theme, |el| {
                    el.child(render_theme_modal(state, scx))
                })
                .when(show_about, |el| {
                    el.child(render_about_modal(state, scx))
                })
                .when_some(toast, |el, (msg, is_err)| {
                    el.child(
                        div()
                            .id("toast-banner")
                            .absolute()
                            .occlude()
                            .top(px(if has_topbar { 96.0 } else { 14.0 }))
                            .right(px(16.0))
                            .max_w(px(420.0))
                            .px(px(14.0))
                            .py(px(8.0))
                            .rounded(px(10.0))
                            .cursor_pointer()
                            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .bg(if is_err {
                                if p.is_light { rgb(0xfef2f2) } else { rgb(0x2b1116) }
                            } else if p.is_light {
                                rgb(0xecfdf5)
                            } else {
                                rgb(0x0c2119)
                            })
                            .border_1()
                            .border_color(if is_err { p.tx } else { p.ok })
                            .on_click(scx.listener(|this, _, _, cx| {
                                this.clear_toast(cx);
                            }))
                            .child(
                                div()
                                    .w(px(7.0))
                                    .h(px(7.0))
                                    .rounded_full()
                                    .flex_shrink_0()
                                    .bg(if is_err { p.tx } else { p.ok }),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(msg),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .flex_shrink_0()
                                    .child("×"),
                            ),
                    )
                })
                .into_any_element()
        });

        let _ = window;
        div()
            .size_full()
            .on_mouse_move(cx.listener(|this, ev: &gpui_kit::MouseMoveEvent, _, cx| {
                if !matches!(this.state.read(cx).rig.drag, crate::state::RigDragMode::None) {
                    this.state.update(cx, |s, cx| s.rig_handle_mouse_move(ev.position, cx));
                }
            }))
            .on_mouse_up(gpui_kit::MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.state.update(cx, |s, _| s.rig_end_drag());
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.is_held || this.state.read(cx).any_modal_open() {
                    return;
                }
                if ev.keystroke.key.eq_ignore_ascii_case("f1") {
                    this.state.update(cx, |s, cx| s.open_user_manual(cx));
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
            .child(root_content)
    }
}

fn main() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start tokio runtime");
    let rt_handle = rt.handle().clone();

    let core_handle = CoreHandle::new(CoreHandle::default_data_dir());
    let runtime_state = rt.block_on(nrl_core::init_core(core_handle.clone()));

    // Keep tokio runtime alive for the full app lifetime
    std::mem::forget(rt);

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);

            let app_state = cx.new(|_| {
                AppState::new(rt_handle.clone(), core_handle.clone(), runtime_state.clone())
            });

            let bounds = Bounds::centered(None, size(px(1360.0), px(840.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1040.0), px(660.0))),
                ..Default::default()
            };

            let init_title = main_window_title(app_state.read(cx).zh());
            gpui_kit::open_window(options, cx, move |window, cx| {
                window.set_window_title(&init_title);
                cx.new(|cx| NrlPulseApp::new(app_state.clone(), window, cx))
            })
            .detach_and_log_err(cx);
        });
}
