use gpui_kit::{
    Bounds, Hsla, IntoElement, ParentElement, Pixels, Styled, Window, canvas, div, point, px, rgb,
    size,
};

/// 18-segment GPU-painted LED VU meter matching the HAM workstation aesthetic.
pub fn vu_meter(level: f32, peak: f32, base_color: Hsla, height_px: f32) -> impl IntoElement {
    let clamped = level.clamp(0.0, 1.0);
    let clamped_peak = peak.clamp(clamped, 1.0);
    let warn_color: Hsla = rgb(0xffd36a).into();
    let red_color: Hsla = rgb(0xff453a).into();

    div()
        .w_full()
        .h(px(height_px))
        .rounded(px(3.0))
        .bg(gpui_kit::rgba(0x00000040))
        .overflow_hidden()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
                    let count: usize = 18;
                    let gap = px(2.0);
                    let total_gap = gap * (count.saturating_sub(1) as f32);
                    let seg_w = ((bounds.size.width - total_gap) / count as f32).max(px(2.0));
                    let seg_h = bounds.size.height;

                    for i in 0..count {
                        let threshold = (i + 1) as f32 / count as f32;
                        let active = clamped >= threshold;
                        let seg_color = if i < 11 {
                            base_color
                        } else if i < 15 {
                            warn_color
                        } else {
                            red_color
                        };
                        let fill = if active {
                            seg_color
                        } else {
                            let mut faded = seg_color;
                            faded.a = 0.14;
                            faded
                        };
                        let x = bounds.origin.x + (seg_w + gap) * i as f32;
                        let seg_bounds = Bounds::new(point(x, bounds.origin.y), size(seg_w, seg_h));
                        window.paint_quad(gpui_kit::fill(seg_bounds, fill).corner_radii(px(1.5)));
                    }

                    if clamped_peak > 0.02 {
                        let peak_x = bounds.origin.x
                            + (bounds.size.width - px(2.0)) * clamped_peak.min(1.0);
                        let peak_bounds =
                            Bounds::new(point(peak_x, bounds.origin.y), size(px(2.0), seg_h));
                        window.paint_quad(gpui_kit::fill(peak_bounds, rgb(0xffffff)));
                    }
                },
            )
            .size_full(),
        )
}
