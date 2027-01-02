use gpui_kit::{
    Bounds, Context, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement,
    PathBuilder, Pixels, ScrollDelta, Styled, Window, canvas, div, fill, point, px, rgb, rgba,
    size,
};

use crate::state::{AppState, RigDragMode, RigPotKind};

/// 5x7 dot-matrix glyphs for digits 0-9 (each byte is a 5-bit row mask).
const DIGITS_5X7: [[u8; 7]; 10] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110], // 0
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // 1
    [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111], // 2
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110], // 3
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010], // 4
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110], // 5
    [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110], // 6
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000], // 7
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110], // 8
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100], // 9
];

/// GPU-painted 5x7 LED dot-matrix frequency readout matching RealisticRigFaceplate.
pub fn dot_matrix_frequency(
    freq_hz: u64,
    main_color: Hsla,
    active_seg: u8,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let mhz = freq_hz / 1_000_000;
    let khz = (freq_hz % 1_000_000) / 1_000;
    let hz = freq_hz % 1_000;
    let mhz_str = format!("{mhz:>3}");
    let khz_str = format!("{khz:03}");
    let hz_str = format!("{hz:03}");

    div()
        .id("rig-freq-dot-matrix")
        .w_full()
        .h(px(62.0))
        .rounded(px(6.0))
        .bg(rgb(0x05090d))
        .px(px(10.0))
        .py(px(6.0))
        .flex()
        .items_center()
        .justify_between()
        .on_scroll(cx.listener(|this, ev: &gpui_kit::ScrollEvent, _, cx| {
            let dy = match ev.delta {
                ScrollDelta::Lines(p) => p.y,
                ScrollDelta::Pixels(p) => f32::from(p.y) / 16.0,
            };
            if dy.abs() > 0.01 {
                let dir = if dy > 0.0 { 1 } else { -1 };
                let step_mult = if ev.modifiers.shift { 10 } else { 1 };
                this.rig_step_freq(dir * step_mult, cx);
            }
        }))
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                    let ghost: Hsla = rgb(0x131c24).into();
                    let active_white: Hsla = rgb(0xffffff).into();

                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    let n_mhz = mhz_str.chars().count() as f32;
                    let main_units = (n_mhz + 3.0) * 5.8 + 4.4;
                    let hz_units = (3.0 * 5.8 - 0.8) * 0.78;
                    let total_units = main_units + hz_units;
                    let max_step_w = ((w - 12.0) / total_units).max(2.0);
                    let dot_step = (h / 7.2).min(max_step_w).clamp(2.5, 7.5);
                    let dot_r = dot_step * 0.72;
                    let start_y = f32::from(bounds.origin.y) + (h - dot_step * 7.0) * 0.5;
                    let total_w = total_units * dot_step;
                    let mut x = (f32::from(bounds.origin.x) + w - total_w - 6.0)
                        .max(f32::from(bounds.origin.x) + 4.0);

                    let paint_digit = |window: &mut Window, x0: f32, y0: f32, ch: char, col: Hsla| {
                        let d = ch.to_digit(10);
                        for row in 0..7usize {
                            for c in 0..5usize {
                                let lit = d
                                    .map(|num| (DIGITS_5X7[num as usize][row] >> (4 - c)) & 1 == 1)
                                    .unwrap_or(false);
                                let rect = Bounds::new(
                                    point(px(x0 + c as f32 * dot_step), px(y0 + row as f32 * dot_step)),
                                    size(px(dot_r), px(dot_r)),
                                );
                                window.paint_quad(
                                    fill(rect, if lit { col } else { ghost }).corner_radii(px(dot_r * 0.5)),
                                );
                            }
                        }
                    };

                    let mhz_col = if active_seg == 0 { active_white } else { main_color };
                    for ch in mhz_str.chars() {
                        paint_digit(window, x, start_y, ch, mhz_col);
                        x += dot_step * 5.8;
                    }

                    // Decimal dot 1
                    let d1 = Bounds::new(
                        point(px(x + dot_step * 0.3), px(start_y + dot_step * 5.4)),
                        size(px(dot_step * 1.1), px(dot_step * 1.1)),
                    );
                    window.paint_quad(fill(d1, main_color).corner_radii(px(dot_step * 0.55)));
                    x += dot_step * 2.2;

                    let khz_col = if active_seg == 1 { active_white } else { main_color };
                    for ch in khz_str.chars() {
                        paint_digit(window, x, start_y, ch, khz_col);
                        x += dot_step * 5.8;
                    }

                    // Decimal dot 2
                    let d2 = Bounds::new(
                        point(px(x + dot_step * 0.3), px(start_y + dot_step * 5.4)),
                        size(px(dot_step * 1.1), px(dot_step * 1.1)),
                    );
                    window.paint_quad(fill(d2, main_color).corner_radii(px(dot_step * 0.55)));
                    x += dot_step * 2.2;

                    // Slightly smaller Hz group
                    let hz_step = dot_step * 0.78;
                    let hz_r = hz_step * 0.72;
                    let hz_y = start_y + (dot_step * 7.0 - hz_step * 7.0);
                    let hz_col = if active_seg == 2 { active_white } else { main_color };
                    for ch in hz_str.chars() {
                        let d = ch.to_digit(10);
                        for row in 0..7usize {
                            for c in 0..5usize {
                                let lit = d
                                    .map(|num| (DIGITS_5X7[num as usize][row] >> (4 - c)) & 1 == 1)
                                    .unwrap_or(false);
                                let rect = Bounds::new(
                                    point(px(x + c as f32 * hz_step), px(hz_y + row as f32 * hz_step)),
                                    size(px(hz_r), px(hz_r)),
                                );
                                window.paint_quad(
                                    fill(rect, if lit { hz_col } else { ghost }).corner_radii(px(hz_r * 0.5)),
                                );
                            }
                        }
                        x += hz_step * 5.8;
                    }
                },
            )
            .flex_1()
            .h_full(),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap(px(2.0))
                .pl(px(6.0))
                .child(
                    div()
                        .text_size(px(11.0))
                        .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                        .text_color(rgb(0x6b7688))
                        .child("MHz"),
                )
                .child(
                    div()
                        .text_size(px(9.0))
                        .text_color(rgb(0x4a5568))
                        .child(match active_seg {
                            0 => "STEP MHz",
                            1 => "STEP kHz",
                            _ => "STEP Hz",
                        }),
                ),
        )
}

/// Square segmented LED meter (24 bars for S-Meter, 12 bars for PWR/SWR/ALC).
pub fn led_bar_meter(segments: usize, progress: f32, kind: &'static str, h_px: f32) -> impl IntoElement + use<> {
    let p = progress.clamp(0.0, 1.0);
    let lit_count = (p * segments as f32).round() as usize;

    div()
        .w_full()
        .h(px(h_px))
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                    let gap = px(2.0);
                    let total_gap = gap * (segments.saturating_sub(1) as f32);
                    let cw = ((bounds.size.width - total_gap) / segments as f32).max(px(2.0));
                    let ch = bounds.size.height;
                    let off_col: Hsla = rgb(0x171f26).into();

                    for i in 0..segments {
                        let f = (i + 1) as f32 / segments as f32;
                        let col: Hsla = if i < lit_count {
                            match kind {
                                "S" => {
                                    if f > 0.78 { rgb(0xff453a).into() }
                                    else if f > 0.55 { rgb(0xffbc1a).into() }
                                    else { rgb(0x32e67a).into() }
                                }
                                "PWR" => {
                                    if f > 0.80 { rgb(0xff453a).into() }
                                    else if f > 0.50 { rgb(0xffbc1a).into() }
                                    else { rgb(0x32e67a).into() }
                                }
                                "SWR" => {
                                    if f > 0.50 { rgb(0xff453a).into() }
                                    else if f > 0.33 { rgb(0xffbc1a).into() }
                                    else { rgb(0x38bdf8).into() }
                                }
                                _ => {
                                    if f > 0.80 { rgb(0xff453a).into() }
                                    else if f > 0.60 { rgb(0xffbc1a).into() }
                                    else { rgb(0xc084fc).into() }
                                }
                            }
                        } else {
                            off_col
                        };
                        let x = bounds.origin.x + (cw + gap) * i as f32;
                        window.paint_quad(
                            fill(Bounds::new(point(x, bounds.origin.y), size(cw, ch)), col)
                                .corner_radii(px(1.5)),
                        );
                    }
                },
            )
            .size_full(),
        )
}

/// Interactive 176x176 GPU-painted brushed-metal VFO flywheel dial.
/// Supports circular mouse drag and scroll wheel tuning.
pub fn vfo_flywheel_dial(
    angle_deg: f32,
    locked: bool,
    is_tx: bool,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let dial_size = 176.0_f32;
    let center_label = if locked { "LOCK" } else { "VFO" };
    let accent: Hsla = if locked {
        rgb(0xffbc1a).into()
    } else if is_tx {
        rgb(0xff453a).into()
    } else {
        rgb(0x38bdf8).into()
    };

    div()
        .id("rig-vfo-dial")
        .relative()
        .w(px(dial_size))
        .h(px(dial_size))
        .cursor(if locked {
            gpui_kit::CursorStyle::OperationNotAllowed
        } else {
            gpui_kit::CursorStyle::PointingHand
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, _| {
                if this.rig.dial_locked {
                    return;
                }
                // Approximate dial center from pointer position when clicked inside dial
                let p = ev.position;
                this.rig.drag = RigDragMode::VfoDial {
                    center: p,
                    prev_angle: 0.0,
                    accum_deg: 0.0,
                    prev_x: f32::from(p.x),
                };
            }),
        )
        .on_scroll(cx.listener(|this, ev: &gpui_kit::ScrollEvent, _, cx| {
            if this.rig.dial_locked {
                return;
            }
            let dy = match ev.delta {
                ScrollDelta::Lines(p) => p.y,
                ScrollDelta::Pixels(p) => f32::from(p.y) / 16.0,
            };
            if dy.abs() > 0.01 {
                let dir = if dy > 0.0 { 1 } else { -1 };
                this.rig_step_freq(dir, cx);
            }
        }))
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                    let cx0 = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                    let cy0 = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                    let outer_r = f32::from(bounds.size.width).min(f32::from(bounds.size.height)) * 0.5;

                    // 1. 60 outer graduation ticks
                    for i in 0..60 {
                        let a = ((i as f32 * 6.0 - 90.0)).to_radians();
                        let major = i % 5 == 0;
                        let r_in = outer_r - if major { 9.0 } else { 5.0 };
                        let r_out = outer_r - 1.0;
                        let mut pb = PathBuilder::stroke(px(if major { 1.6 } else { 0.9 }));
                        pb.move_to(point(px(cx0 + a.cos() * r_in), px(cy0 + a.sin() * r_in)));
                        pb.line_to(point(px(cx0 + a.cos() * r_out), px(cy0 + a.sin() * r_out)));
                        if let Ok(path) = pb.build() {
                            let col: Hsla = if major {
                                rgb(0xaab4c4).into()
                            } else {
                                rgba(0x6b768899).into()
                            };
                            window.paint_path(path, col);
                        }
                    }

                    // 2. Top index pointer triangle
                    let mut tri = PathBuilder::fill();
                    tri.move_to(point(px(cx0), px(cy0 - outer_r + 1.5)));
                    tri.line_to(point(px(cx0 - 4.8), px(cy0 - outer_r + 9.5)));
                    tri.line_to(point(px(cx0 + 4.8), px(cy0 - outer_r + 9.5)));
                    tri.close();
                    if let Ok(path) = tri.build() {
                        window.paint_path(path, accent);
                    }

                    let dial_r = outer_r - 12.0;

                    // 3. Drop shadow circle
                    let sh = Bounds::new(
                        point(px(cx0 - dial_r - 2.0), px(cy0 - dial_r + 2.0)),
                        size(px((dial_r + 2.0) * 2.0), px((dial_r + 2.0) * 2.0)),
                    );
                    window.paint_quad(fill(sh, rgba(0x00000088)).corner_radii(px(dial_r + 2.0)));

                    // 4. Outer knurled metal bezel ring
                    let outer_ring = Bounds::new(
                        point(px(cx0 - dial_r), px(cy0 - dial_r)),
                        size(px(dial_r * 2.0), px(dial_r * 2.0)),
                    );
                    window.paint_quad(
                        fill(outer_ring, rgb(0x3a4250)).corner_radii(px(dial_r)),
                    );

                    // 5. 48 rotating knurling notches around rim
                    for i in 0..48 {
                        let a = (i as f32 * 7.5 + angle_deg).to_radians();
                        let r_in = dial_r - 6.0;
                        let r_out = dial_r - 0.5;
                        let mut pb = PathBuilder::stroke(px(2.0));
                        pb.move_to(point(px(cx0 + a.cos() * r_in), px(cy0 + a.sin() * r_in)));
                        pb.line_to(point(px(cx0 + a.cos() * r_out), px(cy0 + a.sin() * r_out)));
                        if let Ok(path) = pb.build() {
                            let c: Hsla = if i % 2 == 0 {
                                rgb(0x6d788b).into()
                            } else {
                                rgb(0x1b2029).into()
                            };
                            window.paint_path(path, c);
                        }
                    }

                    // 6. Brushed aluminum beveled band
                    let metal_r = dial_r - 6.0;
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(cx0 - metal_r), px(cy0 - metal_r)),
                                size(px(metal_r * 2.0), px(metal_r * 2.0)),
                            ),
                            rgb(0x4c5666),
                        )
                        .corner_radii(px(metal_r)),
                    );

                    // Highlight arc on top-left of metal ring
                    let mut hi = PathBuilder::stroke(px(2.5));
                    let hi_r = metal_r - 2.0;
                    for s in 0..=16 {
                        let a = (-160.0 + s as f32 * 6.5).to_radians();
                        let pt = point(px(cx0 + a.cos() * hi_r), px(cy0 + a.sin() * hi_r));
                        if s == 0 { hi.move_to(pt); } else { hi.line_to(pt); }
                    }
                    if let Ok(path) = hi.build() {
                        window.paint_path(path, rgba(0xffffff38));
                    }

                    // 7. Recessed dark inner cap
                    let cap_r = dial_r * 0.72;
                    window.paint_quad(
                        fill(
                            Bounds::new(
                                point(px(cx0 - cap_r), px(cy0 - cap_r)),
                                size(px(cap_r * 2.0), px(cap_r * 2.0)),
                            ),
                            rgb(0x181c24),
                        )
                        .corner_radii(px(cap_r)),
                    );

                    // Concentric inner groove ring
                    let groove_r = cap_r * 0.66;
                    let mut gr = PathBuilder::stroke(px(1.0));
                    for s in 0..=36 {
                        let a = (s as f32 * 10.0).to_radians();
                        let pt = point(px(cx0 + a.cos() * groove_r), px(cy0 + a.sin() * groove_r));
                        if s == 0 { gr.move_to(pt); } else { gr.line_to(pt); }
                    }
                    if let Ok(path) = gr.build() {
                        window.paint_path(path, rgba(0xffffff18));
                    }

                    // 8. Rotating finger dimple with glowing accent rim
                    let dim_a = (angle_deg - 90.0).to_radians();
                    let dim_dist = cap_r * 0.62;
                    let dx = cx0 + dim_a.cos() * dim_dist;
                    let dy = cy0 + dim_a.sin() * dim_dist;
                    let dim_r = 12.0;

                    window.paint_quad(
                        fill(
                            Bounds::new(point(px(dx - dim_r - 1.5), px(dy - dim_r - 1.5)), size(px((dim_r + 1.5) * 2.0), px((dim_r + 1.5) * 2.0))),
                            accent,
                        )
                        .corner_radii(px(dim_r + 1.5)),
                    );
                    window.paint_quad(
                        fill(
                            Bounds::new(point(px(dx - dim_r), px(dy - dim_r)), size(px(dim_r * 2.0), px(dim_r * 2.0))),
                            rgb(0x12161d),
                        )
                        .corner_radii(px(dim_r)),
                    );
                    // Inner concave sheen
                    let s_r = dim_r * 0.48;
                    window.paint_quad(
                        fill(
                            Bounds::new(point(px(dx - s_r + 2.0), px(dy - s_r + 2.0)), size(px(s_r * 2.0), px(s_r * 2.0))),
                            rgb(0x2d3544),
                        )
                        .corner_radii(px(s_r)),
                    );
                },
            )
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .font_weight(gpui_kit::FontWeight::EXTRA_BOLD)
                .text_color(if locked { rgb(0xffbc1a) } else { rgb(0x6b7688) })
                .child(center_label),
        )
}

/// Interactive 64x64 GPU-painted rotary potentiometer knob with 270-degree LED value arc.
/// Drag vertically or scroll wheel to adjust.
pub fn rotary_pot_knob(
    id: &'static str,
    kind: RigPotKind,
    label: &'static str,
    value_pct: u32,
    readout: String,
    accent: Hsla,
    cx: &mut Context<AppState>,
) -> impl IntoElement + use<> {
    let p = crate::theme::palette();
    let pct = value_pct.min(100) as f32 / 100.0;
    let track_col: Hsla = if p.is_light {
        rgba(0x0f172a24).into()
    } else {
        rgba(0xffffff1c).into()
    };

    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.0))
        .py(px(4.0))
        .rounded(px(10.0))
        .cursor(gpui_kit::CursorStyle::ResizeUpDown)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, _, _| {
                this.rig.drag = RigDragMode::Pot {
                    kind,
                    start_y: f32::from(ev.position.y),
                    base_pct: this.rig_pot_value(kind),
                };
            }),
        )
        .on_scroll(cx.listener(move |this, ev: &gpui_kit::ScrollEvent, _, cx| {
            let dy = match ev.delta {
                ScrollDelta::Lines(p) => p.y,
                ScrollDelta::Pixels(p) => f32::from(p.y) / 16.0,
            };
            if dy.abs() > 0.01 {
                let delta = if dy > 0.0 { 3i32 } else { -3i32 };
                let next = (this.rig_pot_value(kind) as i32 + delta).clamp(0, 100) as u32;
                this.rig_set_pot(kind, next, cx);
            }
        }))
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .text_color(p.text_dim)
                .child(label),
        )
        .child(
            div()
                .w(px(66.0))
                .h(px(66.0))
                .child(
                    canvas(
                        move |_, _, _| {},
                        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                            let cx0 = f32::from(bounds.origin.x) + f32::from(bounds.size.width) * 0.5;
                            let cy0 = f32::from(bounds.origin.y) + f32::from(bounds.size.height) * 0.5;
                            let arc_r = 27.0_f32;
                            let start_deg = 135.0_f32;
                            let total_sweep = 270.0_f32;

                            // Background 270° track
                            let mut bg_pb = PathBuilder::stroke(px(4.0));
                            for s in 0..=28 {
                                let a = (start_deg + total_sweep * (s as f32 / 28.0)).to_radians();
                                let pt = point(px(cx0 + a.cos() * arc_r), px(cy0 + a.sin() * arc_r));
                                if s == 0 { bg_pb.move_to(pt); } else { bg_pb.line_to(pt); }
                            }
                            if let Ok(path) = bg_pb.build() {
                                window.paint_path(path, track_col);
                            }

                            // Active value arc
                            if pct > 0.01 {
                                let steps = ((28.0 * pct).ceil() as usize).max(2);
                                let mut fg_pb = PathBuilder::stroke(px(4.0));
                                for s in 0..=steps {
                                    let f = s as f32 / steps as f32;
                                    let a = (start_deg + total_sweep * pct * f).to_radians();
                                    let pt = point(px(cx0 + a.cos() * arc_r), px(cy0 + a.sin() * arc_r));
                                    if s == 0 { fg_pb.move_to(pt); } else { fg_pb.line_to(pt); }
                                }
                                if let Ok(path) = fg_pb.build() {
                                    window.paint_path(path, accent);
                                }
                            }

                            // Metallic knob rim
                            let rim_r = 21.0;
                            window.paint_quad(
                                fill(
                                    Bounds::new(point(px(cx0 - rim_r), px(cy0 - rim_r)), size(px(rim_r * 2.0), px(rim_r * 2.0))),
                                    rgb(0x454e5e),
                                )
                                .corner_radii(px(rim_r)),
                            );

                            // Dark knob body
                            let body_r = 19.0;
                            window.paint_quad(
                                fill(
                                    Bounds::new(point(px(cx0 - body_r), px(cy0 - body_r)), size(px(body_r * 2.0), px(body_r * 2.0))),
                                    rgb(0x1b2029),
                                )
                                .corner_radii(px(body_r)),
                            );

                            // Subtle top highlight cap
                            let hi_r = 13.0;
                            window.paint_quad(
                                fill(
                                    Bounds::new(point(px(cx0 - hi_r - 1.5), px(cy0 - hi_r - 1.5)), size(px(hi_r * 2.0), px(hi_r * 2.0))),
                                    rgba(0xffffff0b),
                                )
                                .corner_radii(px(hi_r)),
                            );

                            // Indicator pointer line
                            let ptr_a = (start_deg + total_sweep * pct).to_radians();
                            let mut ptr = PathBuilder::stroke(px(3.0));
                            ptr.move_to(point(px(cx0 + ptr_a.cos() * 4.0), px(cy0 + ptr_a.sin() * 4.0)));
                            ptr.line_to(point(px(cx0 + ptr_a.cos() * 16.5), px(cy0 + ptr_a.sin() * 16.5)));
                            if let Ok(path) = ptr.build() {
                                window.paint_path(path, accent);
                            }
                        },
                    )
                    .size_full(),
                ),
        )
        .child(
            div()
                .text_size(px(10.0))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .text_color(accent)
                .child(readout),
        )
}
