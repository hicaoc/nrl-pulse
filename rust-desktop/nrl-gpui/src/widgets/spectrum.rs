use gpui_kit::{
    Bounds, Context, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder,
    Pixels, SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, fill, point, px,
    rgb, rgba, size,
};

use crate::state::{
    AppMode, AppState, SPECTRUM_COLS, SpectrumSmoother, SpectrumStyle, WATERFALL_ROWS,
};
use crate::theme::palette;

/// Compact topbar multi-style waveform displayed to the right of RX/TX dB meters.
/// Clicking the canvas or the pop-out button opens the standalone ARTA 3D spectrum window.
pub fn spectrum_topbar(
    id: &'static str,
    mode: AppMode,
    smoother: &SpectrumSmoother,
    style: SpectrumStyle,
    color: Hsla,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    spectrum_inner(id, mode, smoother, style, color, 40.0, zh, true, cx)
}

/// Multi-style GPU-painted live audio spectrum with built-in style switcher:
/// Bars / Mirror / LED / Curve / Waterfall / Waterfall3D.
#[allow(dead_code)]
pub fn spectrum_widget(
    id: &'static str,
    mode: AppMode,
    smoother: &SpectrumSmoother,
    style: SpectrumStyle,
    color: Hsla,
    height_px: f32,
    zh: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    spectrum_inner(id, mode, smoother, style, color, height_px, zh, false, cx)
}

#[allow(clippy::too_many_arguments)]
fn spectrum_inner(
    id: &'static str,
    mode: AppMode,
    smoother: &SpectrumSmoother,
    style: SpectrumStyle,
    color: Hsla,
    height_px: f32,
    zh: bool,
    compact: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = palette();
    let display = smoother.display;
    let peaks = smoother.peaks;
    let wf_phase = smoother.waterfall_phase();
    let history: Vec<[f32; SPECTRUM_COLS]> =
        if matches!(style, SpectrumStyle::Waterfall | SpectrumStyle::Waterfall3D) {
            smoother.history.iter().copied().collect()
        } else {
            Vec::new()
        };
    let canvas_h = if compact {
        height_px
    } else if style == SpectrumStyle::Waterfall3D {
        (height_px + 34.0).max(114.0)
    } else {
        height_px
    };
    let compact_3d_slices = if compact { 12 } else { 24 };

    let mut style_pills = Vec::with_capacity(SpectrumStyle::ALL.len());
    for (idx, &st) in SpectrumStyle::ALL.iter().enumerate() {
        let active = st == style;
        let pill_id = SharedString::from(format!("{id}-st-{idx}"));
        let mut active_bg = color;
        active_bg.a = 0.22;
        style_pills.push(
            div()
                .id(pill_id)
                .px(px(if compact { 4.5 } else { 6.0 }))
                .py(px(if compact { 0.5 } else { 1.5 }))
                .rounded(px(4.0))
                .cursor_pointer()
                .border_1()
                .bg(if active { active_bg } else { rgba(0xffffff06).into() })
                .border_color(if active { color } else { rgba(0x00000000).into() })
                .text_size(px(if compact { 9.0 } else { 10.0 }))
                .font_weight(if active {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active { color } else { p.text_muted })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.set_spectrum_style(st, cx);
                }))
                .child(st.label(zh)),
        );
    }

    let popout_btn = div()
        .id(SharedString::from(format!("{id}-popout")))
        .px(px(if compact { 5.0 } else { 6.0 }))
        .py(px(if compact { 0.5 } else { 1.5 }))
        .rounded(px(4.0))
        .cursor_pointer()
        .border_1()
        .bg(rgba(0x00b83818))
        .border_color(rgba(0x00b83866))
        .text_size(px(if compact { 9.0 } else { 10.0 }))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x4ade80))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.open_spectrum_popup(mode, cx);
        }))
        .child(if zh { "↗弹出" } else { "↗Pop" });

    let canvas_bg: Hsla = if style == SpectrumStyle::Waterfall3D {
        rgb(0x000000).into()
    } else {
        rgba(0x050b1499).into()
    };

    div()
        .w_full()
        .rounded(px(if compact { 9.0 } else { 10.0 }))
        .bg(canvas_bg)
        .border_1()
        .border_color(rgba(0xffffff14))
        .px(px(if compact { 6.0 } else { 8.0 }))
        .pt(px(if compact { 3.0 } else { 5.0 }))
        .pb(px(if compact { 4.0 } else { 6.0 }))
        .flex()
        .flex_col()
        .gap(px(if compact { 2.0 } else { 4.0 }))
        // Compact style switcher header + pop-out button
        .child(
            div()
                .w_full()
                .h(px(if compact { 16.0 } else { 20.0 }))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(if compact { 9.0 } else { 10.0 }))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text_muted)
                        .flex_shrink_0()
                        .child(if compact {
                            if zh { "波形" } else { "WAVE" }
                        } else if zh {
                            "音频波形"
                        } else {
                            "SPECTRUM"
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(if compact { 2.0 } else { 4.0 }))
                        .children(style_pills)
                        .child(popout_btn),
                ),
        )
        // GPU canvas area (clicking canvas opens/focuses standalone popup window)
        .child(
            div()
                .id(SharedString::from(format!("{id}-canvas")))
                .w_full()
                .h(px(canvas_h))
                .rounded(px(6.0))
                .overflow_hidden()
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_spectrum_popup(mode, cx);
                }))
                .child(
                    canvas(
                        move |_, _, _| {},
                        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| match style {
                            SpectrumStyle::Bars => paint_bars(window, bounds, &display, &peaks, color),
                            SpectrumStyle::Mirror => {
                                paint_mirror(window, bounds, &display, &peaks, color)
                            }
                            SpectrumStyle::Led => paint_led(window, bounds, &display, &peaks, color),
                            SpectrumStyle::Curve => {
                                paint_curve(window, bounds, &display, &peaks, color)
                            }
                            SpectrumStyle::Waterfall => {
                                paint_waterfall(window, bounds, &display, &history, wf_phase, color)
                            }
                            SpectrumStyle::Waterfall3D => paint_arta_waterfall_3d(
                                window, bounds, &display, &history, compact_3d_slices, wf_phase, false,
                            ),
                        },
                    )
                    .size_full(),
                ),
        )
}

/// Full-size ARTA Cumulative Spectral Decay (CSD) panel with left vertical dB color bar,
/// green 3D axes box, oblique time ticks, and bottom frequency axis.
pub fn render_arta_full_panel(
    display: [f32; SPECTRUM_COLS],
    history: Vec<[f32; SPECTRUM_COLS]>,
    wf_phase: f32,
    title: String,
    footer_left: String,
    mode_tag: &'static str,
    zh: bool,
) -> impl IntoElement + use<> {
    let time_labels = if zh {
        ["2.5 秒", "2.0", "1.5", "1.0", "0.5", "0.0 (最新)"]
    } else {
        ["2.5 s", "2.0", "1.5", "1.0", "0.5", "0.0 (Live)"]
    };
    let freq_labels = ["100", "300", "500", "1k", "2k", "3.4k"];
    let db_labels = ["0.0", "-6.0", "-12.0", "-18.0", "-24.0", "-30.0"];
    let freq_axis_label = if zh { "频率 (Hz)" } else { "Frequency (Hz)" };

    div()
        .size_full()
        .bg(rgb(0x000000))
        .px(px(14.0))
        .pt(px(10.0))
        .pb(px(10.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        // Centered white ARTA-style title
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0xf5f7fa))
                .whitespace_nowrap()
                .child(title),
        )
        // Middle row: [Left dB Colorbar] [Main ARTA 3D Canvas] [Right Time Axis Labels]
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .flex_row()
                .items_stretch()
                .gap(px(4.0))
                // Left dB Colorbar column (aligned near the front wall)
                .child(
                    div()
                        .w(px(58.0))
                        .h_full()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .pb(px(6.0))
                        .child(
                            div()
                                .w_full()
                                .h(gpui_kit::relative(0.56))
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(
                                    div()
                                        .w_full()
                                        .pr(px(12.0))
                                        .flex()
                                        .justify_end()
                                        .text_size(px(11.0))
                                        .text_color(rgb(0xd4d4d8))
                                        .child("dB"),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .w_full()
                                        .flex()
                                        .flex_row()
                                        .items_stretch()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .flex_1()
                                                .h_full()
                                                .flex()
                                                .flex_col()
                                                .justify_between()
                                                .items_end()
                                                .children(db_labels.iter().map(|lbl| {
                                                    div()
                                                        .whitespace_nowrap()
                                                        .text_size(px(10.0))
                                                        .text_color(rgb(0xd4d4d8))
                                                        .child(*lbl)
                                                })),
                                        )
                                        .child(
                                            div()
                                                .w(px(10.0))
                                                .h_full()
                                                .border_1()
                                                .border_color(rgba(0xffffff33))
                                                .overflow_hidden()
                                                .child(
                                                    canvas(
                                                        |_, _, _| {},
                                                        |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                                                            let steps = 64usize;
                                                            let sh = f32::from(bounds.size.height)
                                                                / steps as f32;
                                                            for i in 0..steps {
                                                                let v = 1.0
                                                                    - (i as f32 + 0.5)
                                                                        / steps as f32;
                                                                let c = arta_db_color(v);
                                                                window.paint_quad(fill(
                                                                    Bounds::new(
                                                                        point(
                                                                            bounds.origin.x,
                                                                            bounds.origin.y
                                                                                + px(i as f32 * sh),
                                                                        ),
                                                                        size(
                                                                            bounds.size.width,
                                                                            px(sh + 0.6),
                                                                        ),
                                                                    ),
                                                                    c,
                                                                ));
                                                            }
                                                        },
                                                    )
                                                    .size_full(),
                                                ),
                                        ),
                                ),
                        ),
                )
                // Main oblique 3D ARTA waterfall canvas
                .child(
                    div().flex_1().min_w_0().h_full().child(
                        canvas(
                            move |_, _, _| {},
                            move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                                paint_arta_waterfall_3d(
                                    window, bounds, &display, &history, 40, wf_phase, true,
                                );
                            },
                        )
                        .size_full(),
                    ),
                )
                // Right vertical mode tag + oblique time-axis labels
                .child(
                    div()
                        .w(px(66.0))
                        .h_full()
                        .flex()
                        .flex_col()
                        .pb(px(4.0))
                        .child(
                            div()
                                .h(gpui_kit::relative(0.44))
                                .w_full()
                                .pt(px(8.0))
                                .pl(px(4.0))
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .children(mode_tag.chars().map(|ch| {
                                    div()
                                        .text_size(px(12.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0xe4e4e7))
                                        .child(ch.to_string())
                                })),
                        )
                        .child(
                            div()
                                .h(gpui_kit::relative(0.56))
                                .w_full()
                                .flex()
                                .flex_col()
                                .justify_between()
                                .items_start()
                                .children(time_labels.iter().map(|lbl| {
                                    div()
                                        .whitespace_nowrap()
                                        .text_size(px(10.0))
                                        .text_color(rgb(0xd4d4d8))
                                        .child(*lbl)
                                })),
                        ),
                ),
        )
        // Bottom frequency scale strip aligned to front horizontal axis
        .child(
            div()
                .w_full()
                .pl(px(62.0))
                .pr(px(70.0))
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .w_full()
                        .pr(gpui_kit::relative(0.14))
                        .flex()
                        .flex_row()
                        .justify_between()
                        .children(freq_labels.iter().map(|lbl| {
                            div()
                                .whitespace_nowrap()
                                .text_size(px(11.0))
                                .text_color(rgb(0xe4e4e7))
                                .child(*lbl)
                        })),
                )
                .child(
                    div()
                        .w_full()
                        .pr(gpui_kit::relative(0.14))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .whitespace_nowrap()
                                .flex_shrink_0()
                                .text_size(px(11.0))
                                .text_color(rgb(0xe4e4e7))
                                .child(freq_axis_label),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_start()
                        .child(
                            div()
                                .whitespace_nowrap()
                                .text_size(px(11.0))
                                .text_color(rgb(0xa1a1aa))
                                .child(footer_left),
                        ),
                ),
        )
}

pub fn paint_bars(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    data: &[f32; SPECTRUM_COLS],
    peaks: &[f32; SPECTRUM_COLS],
    color: Hsla,
) {
    let count = 48usize;
    let gap = px(2.0);
    let total_gap = gap * (count.saturating_sub(1) as f32);
    let bar_w = ((bounds.size.width - total_gap) / count as f32).max(px(1.5));
    let max_h = (bounds.size.height - px(4.0)).max(px(4.0));
    let floor_y = bounds.origin.y + bounds.size.height - px(1.0);

    // Subtle reference gridlines
    for frac in [0.33_f32, 0.66_f32] {
        let gy = floor_y - max_h * frac;
        window.paint_quad(fill(
            Bounds::new(point(bounds.origin.x, gy), size(bounds.size.width, px(1.0))),
            rgba(0xffffff09),
        ));
    }
    // Baseline
    window.paint_quad(fill(
        Bounds::new(point(bounds.origin.x, floor_y), size(bounds.size.width, px(1.0))),
        rgba(0xffffff1a),
    ));

    for i in 0..count {
        let s0 = i * SPECTRUM_COLS / count;
        let s1 = ((i + 1) * SPECTRUM_COLS / count).max(s0 + 1).min(SPECTRUM_COLS);
        let mut v_acc = 0.0_f32;
        let mut pk_max = 0.0_f32;
        for si in s0..s1 {
            v_acc += data[si];
            pk_max = pk_max.max(peaks[si]);
        }
        let val = (v_acc / (s1 - s0) as f32).clamp(0.0, 1.0);
        let pk = pk_max.clamp(0.0, 1.0);
        let x = bounds.origin.x + (bar_w + gap) * i as f32;

        let bh = (max_h * val).max(px(2.0));
        let y = floor_y - bh;
        let mut c = color;
        c.a = 0.28 + val * 0.70;
        window.paint_quad(fill(Bounds::new(point(x, y), size(bar_w, bh)), c).corner_radii(px(1.5)));

        if val > 0.06 {
            let mut crest = color;
            crest.l = (crest.l + 0.20).min(0.95);
            crest.a = 0.90;
            window.paint_quad(fill(
                Bounds::new(point(x, y), size(bar_w, px(2.0))),
                crest,
            ));
        }

        if pk > 0.04 {
            let py = (floor_y - max_h * pk - px(2.0)).max(bounds.origin.y);
            let mut pc = color;
            pc.l = (pc.l + 0.28).min(0.97);
            pc.a = 0.85;
            window.paint_quad(fill(
                Bounds::new(point(x, py), size(bar_w, px(2.0))),
                pc,
            ));
        }
    }
}

pub fn paint_mirror(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    data: &[f32; SPECTRUM_COLS],
    peaks: &[f32; SPECTRUM_COLS],
    color: Hsla,
) {
    let count = 48usize;
    let gap = px(2.0);
    let total_gap = gap * (count.saturating_sub(1) as f32);
    let bar_w = ((bounds.size.width - total_gap) / count as f32).max(px(1.5));
    let mid_y = bounds.origin.y + bounds.size.height * 0.5;
    let half_max = (bounds.size.height * 0.5 - px(3.0)).max(px(3.0));

    window.paint_quad(fill(
        Bounds::new(
            point(bounds.origin.x, mid_y - px(0.5)),
            size(bounds.size.width, px(1.0)),
        ),
        rgba(0xffffff22),
    ));

    for i in 0..count {
        let s0 = i * SPECTRUM_COLS / count;
        let s1 = ((i + 1) * SPECTRUM_COLS / count).max(s0 + 1).min(SPECTRUM_COLS);
        let mut v_acc = 0.0_f32;
        let mut pk_max = 0.0_f32;
        for si in s0..s1 {
            v_acc += data[si];
            pk_max = pk_max.max(peaks[si]);
        }
        let val = (v_acc / (s1 - s0) as f32).clamp(0.0, 1.0);
        let pk = pk_max.clamp(0.0, 1.0);
        let x = bounds.origin.x + (bar_w + gap) * i as f32;

        if pk > 0.05 {
            let ph = (half_max * pk).max(px(2.0));
            let mut halo = color;
            halo.a = 0.16;
            window.paint_quad(
                fill(Bounds::new(point(x, mid_y - ph), size(bar_w, ph * 2.0)), halo)
                    .corner_radii(px(2.0)),
            );
        }

        let hh = (half_max * val).max(px(1.5));
        let mut c = color;
        c.a = 0.35 + val * 0.65;
        window.paint_quad(
            fill(Bounds::new(point(x, mid_y - hh), size(bar_w, hh * 2.0)), c)
                .corner_radii(px(1.8)),
        );
    }
}

pub fn paint_led(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    data: &[f32; SPECTRUM_COLS],
    peaks: &[f32; SPECTRUM_COLS],
    color: Hsla,
) {
    let cols = 32usize;
    let rows = 9usize;
    let col_gap = px(3.0);
    let row_gap = px(2.0);
    let total_col_gap = col_gap * (cols.saturating_sub(1) as f32);
    let total_row_gap = row_gap * (rows.saturating_sub(1) as f32);
    let cell_w = ((bounds.size.width - total_col_gap) / cols as f32).max(px(2.0));
    let cell_h = ((bounds.size.height - total_row_gap) / rows as f32).max(px(2.0));

    let ghost: Hsla = rgba(0xffffff0b).into();
    let warm: Hsla = rgb(0xffc947).into();
    let hot: Hsla = rgb(0xff4d4f).into();

    for c_idx in 0..cols {
        let src_start = c_idx * SPECTRUM_COLS / cols;
        let src_end = ((c_idx + 1) * SPECTRUM_COLS / cols).max(src_start + 1).min(SPECTRUM_COLS);
        let mut v_sum = 0.0_f32;
        let mut pk_max = 0.0_f32;
        for s_i in src_start..src_end {
            v_sum += data[s_i];
            pk_max = pk_max.max(peaks[s_i]);
        }
        let val = (v_sum / (src_end - src_start) as f32).clamp(0.0, 1.0);
        let lit_rows = (val * rows as f32 + 0.15).floor() as usize;
        let peak_row = if pk_max > 0.06 {
            Some(((pk_max * rows as f32).ceil() as usize).saturating_sub(1).min(rows - 1))
        } else {
            None
        };
        let x = bounds.origin.x + (cell_w + col_gap) * c_idx as f32;

        for r_idx in 0..rows {
            let y = bounds.origin.y + bounds.size.height - (cell_h + row_gap) * (r_idx + 1) as f32
                + row_gap;
            let lit = r_idx < lit_rows;
            let is_peak = peak_row == Some(r_idx) && !lit;
            let base_col = if r_idx >= rows - 2 {
                hot
            } else if r_idx >= rows - 4 {
                warm
            } else {
                color
            };
            let cell_col = if lit {
                base_col
            } else if is_peak {
                let mut pc = base_col;
                pc.a = 0.85;
                pc
            } else {
                ghost
            };
            window.paint_quad(
                fill(Bounds::new(point(x, y), size(cell_w, cell_h)), cell_col)
                    .corner_radii(px(1.2)),
            );
        }
    }
}

pub fn paint_curve(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    data: &[f32; SPECTRUM_COLS],
    peaks: &[f32; SPECTRUM_COLS],
    color: Hsla,
) {
    let x0 = f32::from(bounds.origin.x);
    let y0 = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let pad_b = 2.0_f32;
    let usable_h = (h - 5.0).max(4.0);
    let base_y = y0 + h - pad_b;

    for frac in [0.25_f32, 0.5_f32, 0.75_f32] {
        window.paint_quad(fill(
            Bounds::new(point(px(x0), px(base_y - usable_h * frac)), size(px(w), px(1.0))),
            rgba(0xffffff0a),
        ));
    }
    window.paint_quad(fill(
        Bounds::new(point(px(x0), px(base_y)), size(px(w), px(1.0))),
        rgba(0xffffff1a),
    ));

    let step_x = w / (SPECTRUM_COLS - 1) as f32;

    let mut area = PathBuilder::fill();
    area.move_to(point(px(x0), px(base_y)));
    for i in 0..SPECTRUM_COLS {
        let px_i = x0 + i as f32 * step_x;
        let py_i = base_y - data[i].clamp(0.0, 1.0) * usable_h;
        area.line_to(point(px(px_i), px(py_i)));
    }
    area.line_to(point(px(x0 + w), px(base_y)));
    area.close();
    if let Ok(path) = area.build() {
        let mut fill_col = color;
        fill_col.a = 0.24;
        window.paint_path(path, fill_col);
    }

    let mut peak_line = PathBuilder::stroke(px(1.0));
    peak_line.move_to(point(px(x0), px(base_y - peaks[0].clamp(0.0, 1.0) * usable_h)));
    for i in 1..SPECTRUM_COLS {
        let px_i = x0 + i as f32 * step_x;
        let py_i = base_y - peaks[i].clamp(0.0, 1.0) * usable_h;
        peak_line.line_to(point(px(px_i), px(py_i)));
    }
    if let Ok(path) = peak_line.build() {
        let mut pc = color;
        pc.l = (pc.l + 0.26).min(0.96);
        pc.a = 0.38;
        window.paint_path(path, pc);
    }

    let mut ridge = PathBuilder::stroke(px(2.0));
    ridge.move_to(point(px(x0), px(base_y - data[0].clamp(0.0, 1.0) * usable_h)));
    for i in 1..SPECTRUM_COLS {
        let px_i = x0 + i as f32 * step_x;
        let py_i = base_y - data[i].clamp(0.0, 1.0) * usable_h;
        ridge.line_to(point(px(px_i), px(py_i)));
    }
    if let Ok(path) = ridge.build() {
        let mut lc = color;
        lc.l = (lc.l + 0.14).min(0.94);
        lc.a = 0.96;
        window.paint_path(path, lc);
    }
}

pub fn paint_waterfall(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    live: &[f32; SPECTRUM_COLS],
    history: &[[f32; SPECTRUM_COLS]],
    phase: f32,
    _color: Hsla,
) {
    let x0 = f32::from(bounds.origin.x);
    let y0 = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let cell_w = w / SPECTRUM_COLS as f32;
    let rows = WATERFALL_ROWS.min(history.len()).max(1);
    let live_strip_h = 2.5_f32;
    let usable_h = (h - live_strip_h).max(1.0);
    let cell_h = (usable_h / rows as f32).max(0.7);
    let bottom_y = y0 + h;

    // Pure black background
    window.paint_quad(fill(bounds, rgb(0x000000)));

    // Scrolling history rows (newest at top, smoothly gliding downward at 60fps)
    for r in 0..rows {
        let Some(row_data) = history.get(r) else {
            break;
        };
        let ry = y0 + live_strip_h + (r as f32 + phase) * cell_h;
        if ry >= bottom_y {
            break;
        }
        let rh = (cell_h + 0.35).min(bottom_y - ry);
        for i in 0..SPECTRUM_COLS {
            let v = row_data[i].clamp(0.0, 1.0);
            if v < 0.004 {
                continue;
            }
            let mut c = arta_db_color(v);
            if v < 0.04 {
                c.a = v / 0.04;
            }
            window.paint_quad(fill(
                Bounds::new(
                    point(px(x0 + i as f32 * cell_w), px(ry)),
                    size(px(cell_w + 0.4), px(rh)),
                ),
                c,
            ));
        }
    }

    // Top live colorful crest strip pinned cleanly above scrolling history
    for i in 0..SPECTRUM_COLS {
        let v = live[i].clamp(0.0, 1.0);
        if v < 0.004 {
            continue;
        }
        let mut c = arta_db_color(v);
        if v < 0.04 {
            c.a = v / 0.04;
        }
        window.paint_quad(fill(
            Bounds::new(
                point(px(x0 + i as f32 * cell_w), px(y0)),
                size(px(cell_w + 0.5), px(live_strip_h)),
            ),
            c,
        ));
    }
}

/// Authentic ARTA Cumulative Spectral Decay (CSD) oblique isometric 3D waterfall:
/// - Pure pitch-black `#000000` background
/// - Constant horizontal width across slices, back slices shifted up-and-right
/// - Green `#00b838` 3D axes frame with frequency & oblique time ticks
/// - Dense stacked hairline ridges with opaque black occlusion skirts
/// - Pure amplitude-mapped smoothstep RGB gradient (blue -> cyan -> green -> yellow -> orange -> red)
/// - Decoupled slice capture (`stride = 1`) + fractional `phase` glide for flicker-free 60fps scroll
pub fn paint_arta_waterfall_3d(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    live: &[f32; SPECTRUM_COLS],
    history: &[[f32; SPECTRUM_COLS]],
    slices: usize,
    phase: f32,
    show_axes: bool,
) {
    // Pure black canvas backdrop
    window.paint_quad(fill(bounds, rgb(0x000000)));

    let x0 = f32::from(bounds.origin.x);
    let y0 = f32::from(bounds.origin.y);
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);

    let (pad_l, pad_r, pad_t, pad_b, skew_ratio, depth_ratio, wall_ratio) = if show_axes {
        (2.0_f32, 4.0_f32, 4.0_f32, 6.0_f32, 0.14_f32, 0.56_f32, 0.44_f32)
    } else {
        (2.0_f32, 2.0_f32, 2.0_f32, 2.0_f32, 0.11_f32, 0.50_f32, 0.46_f32)
    };

    let avail_w = (w - pad_l - pad_r).max(40.0);
    let avail_h = (h - pad_t - pad_b).max(24.0);
    let skew_x = avail_w * skew_ratio;
    let plot_w = (avail_w - skew_x).max(32.0);
    let depth_y = avail_h * depth_ratio;
    let wall_h = avail_h * wall_ratio;

    let x_front = x0 + pad_l;
    let y_top = y0 + pad_t;
    let bx0 = x_front + skew_x;
    let bx1 = bx0 + plot_w;
    let y_back_base = y_top + wall_h;
    let y_front_base = y_back_base + depth_y;
    let fx1 = x_front + plot_w;

    let rail_col: Hsla = if show_axes {
        rgb(0x00b838).into()
    } else {
        rgba(0x00b83866).into()
    };
    let rail_w = px(if show_axes { 1.0 } else { 0.8 });

    // Back green 3D bounding rails (drawn behind ridges)
    let draw_line = |win: &mut Window, ax: f32, ay: f32, bx: f32, by: f32, c: Hsla, lw: Pixels| {
        let mut pb = PathBuilder::stroke(lw);
        pb.move_to(point(px(ax), px(ay)));
        pb.line_to(point(px(bx), px(by)));
        if let Ok(path) = pb.build() {
            win.paint_path(path, c);
        }
    };

    draw_line(window, bx0, y_top, bx1, y_top, rail_col, rail_w); // top-back horizontal
    draw_line(window, bx0, y_top, x_front, y_top + depth_y, rail_col, rail_w); // left oblique
    draw_line(window, bx1, y_top, bx1, y_back_base, rail_col, rail_w); // right-back vertical

    let zero_row = [0.0_f32; SPECTRUM_COLS];
    let mut pts_x = [0.0_f32; SPECTRUM_COLS];
    let mut pts_y = [0.0_f32; SPECTRUM_COLS];
    let slice_count = slices.max(2);
    let denom = slice_count as f32;
    let step_x = plot_w / (SPECTRUM_COLS - 1) as f32;
    let stroke_w = px(if show_axes { 0.95 } else { 0.80 });
    let black: Hsla = rgb(0x000000).into();
    let frac_phase = phase.clamp(0.0, 0.999);

    let mut draw_slice = |win: &mut Window, row: &[f32; SPECTRUM_COLS], t: f32| {
        let row_x_left = bx0 - t * skew_x;
        let row_y_base = y_back_base + t * depth_y;

        for i in 0..SPECTRUM_COLS {
            let v = row[i].clamp(0.0, 1.0);
            pts_x[i] = row_x_left + i as f32 * step_x;
            pts_y[i] = (row_y_base - v * wall_h).max(y_top + 0.5);
        }

        // Opaque pitch-black occlusion skirt polygon cleanly hides ridges behind it
        let mut poly = PathBuilder::fill();
        poly.move_to(point(px(row_x_left), px(row_y_base + 1.0)));
        for i in 0..SPECTRUM_COLS {
            poly.line_to(point(px(pts_x[i]), px(pts_y[i])));
        }
        poly.line_to(point(px(row_x_left + plot_w), px(row_y_base + 1.0)));
        poly.close();
        if let Ok(path) = poly.build() {
            win.paint_path(path, black);
        }

        // Crisp side wall vertical drop lines matching ARTA
        let v_left = row[0].clamp(0.0, 1.0);
        if v_left > 0.01 {
            draw_line(
                win,
                pts_x[0],
                pts_y[0],
                row_x_left,
                row_y_base,
                arta_db_color(v_left),
                stroke_w,
            );
        }
        let v_right = row[SPECTRUM_COLS - 1].clamp(0.0, 1.0);
        if v_right > 0.01 {
            draw_line(
                win,
                pts_x[SPECTRUM_COLS - 1],
                pts_y[SPECTRUM_COLS - 1],
                row_x_left + plot_w,
                row_y_base,
                arta_db_color(v_right),
                stroke_w,
            );
        }

        // Continuous edge-by-edge amplitude-colored hairline ridge with run-length coalescing
        let mut i = 0usize;
        while i < SPECTRUM_COLS - 1 {
            let start_v = (row[i].clamp(0.0, 1.0) + row[i + 1].clamp(0.0, 1.0)) * 0.5;
            let mut end = i + 1;
            while end < SPECTRUM_COLS - 1 {
                let nv = (row[end].clamp(0.0, 1.0) + row[end + 1].clamp(0.0, 1.0)) * 0.5;
                if (nv - start_v).abs() >= 0.010 {
                    break;
                }
                end += 1;
            }
            let rc = arta_db_color(start_v);
            let mut seg = PathBuilder::stroke(stroke_w);
            seg.move_to(point(px(pts_x[i]), px(pts_y[i])));
            for k in (i + 1)..=end {
                seg.line_to(point(px(pts_x[k]), px(pts_y[k])));
            }
            if let Ok(path) = seg.build() {
                win.paint_path(path, rc);
            }
            i = end;
        }
    };

    // Paint back-to-front (t = 0.0 oldest at back -> t = 1.0 newest at front)
    // so foreground slices cleanly occlude rear slices while waves glide front -> back
    for slice in (0..slice_count).rev() {
        let row: &[f32; SPECTRUM_COLS] = history.get(slice).unwrap_or(&zero_row);
        let t = (1.0 - (slice as f32 + frac_phase) / denom).clamp(0.0, 1.0);
        draw_slice(window, row, t);
    }

    // Pin live crest right at the front edge (t = 1.0, newest)
    draw_slice(window, live, 1.0);

    // Foreground green axes & tick marks (drawn on top of slices so they remain crisp)
    if show_axes {
        draw_line(window, x_front, y_top + depth_y, x_front, y_front_base, rail_col, rail_w);
        draw_line(window, x_front, y_front_base, fx1, y_front_base, rail_col, rail_w);
        draw_line(window, bx1, y_back_base, fx1, y_front_base, rail_col, rail_w);

        // 12 downward frequency ticks along bottom front axis
        for ti in 0..=10usize {
            let tx = x_front + (plot_w * ti as f32 / 10.0);
            draw_line(window, tx, y_front_base, tx, y_front_base + 5.0, rail_col, rail_w);
        }
        // 6 rightward time ticks along right oblique axis
        for ti in 0..=5usize {
            let tt = ti as f32 / 5.0;
            let tx = bx1 - tt * skew_x;
            let ty = y_back_base + tt * depth_y;
            draw_line(window, tx, ty, tx + 6.0, ty, rail_col, rail_w);
        }
    }
}

/// Classic ARTA Cumulative Spectral Decay continuous smoothstep RGB colormap (zero banding, zero fog):
/// -30 dB electric blue -> -24 dB cyan -> -18 dB vivid green -> -12 dB yellow -> -6 dB orange -> 0 dB crimson red.
pub fn arta_db_color(val: f32) -> Hsla {
    const STOPS: &[(f32, f32, f32, f32)] = &[
        (0.00, 0.00, 0.38, 1.00), // -30 dB electric blue
        (0.20, 0.00, 0.90, 1.00), // -24 dB bright cyan
        (0.40, 0.12, 1.00, 0.24), // -18 dB vivid green
        (0.60, 1.00, 0.94, 0.00), // -12 dB pure yellow
        (0.80, 1.00, 0.42, 0.00), //  -6 dB vivid orange
        (1.00, 1.00, 0.00, 0.00), //   0 dB crimson red
    ];

    let v = val.clamp(0.0, 1.0);
    let mut r = STOPS[0].1;
    let mut g = STOPS[0].2;
    let mut b = STOPS[0].3;
    for w in STOPS.windows(2) {
        let (p0, r0, g0, b0) = w[0];
        let (p1, r1, g1, b1) = w[1];
        if v >= p0 && v <= p1 {
            let u = ((v - p0) / (p1 - p0)).clamp(0.0, 1.0);
            let s = u * u * (3.0 - 2.0 * u); // smoothstep C1 curve
            r = r0 + (r1 - r0) * s;
            g = g0 + (g1 - g0) * s;
            b = b0 + (b1 - b0) * s;
            break;
        }
    }

    rgba(pack_rgba(r, g, b, 1.0)).into()
}

fn pack_rgba(r: f32, g: f32, b: f32, a: f32) -> u32 {
    let rb = (r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let gb = (g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let bb = (b.clamp(0.0, 1.0) * 255.0).round() as u32;
    let ab = (a.clamp(0.0, 1.0) * 255.0).round() as u32;
    (rb << 24) | (gb << 16) | (bb << 8) | ab
}
