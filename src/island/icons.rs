use super::*;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Play,
    Pause,
    Next,
    Prev,
}

pub(super) fn poly(pm: &mut Pixmap, pts: &[(f32, f32)], color: Color) {
    let mut pb = PathBuilder::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        if i == 0 {
            pb.move_to(*x, *y);
        } else {
            pb.line_to(*x, *y);
        }
    }
    pb.close();
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pm.fill_path(&p, &paint, FillRule::Winding, tf(), None);
    }
}

pub(super) fn icon(pm: &mut Pixmap, kind: Icon, cx: f32, cy: f32, s: f32, c: Color) {
    let h = s * 0.5;
    match kind {
        Icon::Play => poly(
            pm,
            &[
                (cx - h * 0.55 + 1.0, cy - h * 0.8),
                (cx - h * 0.55 + 1.0, cy + h * 0.8),
                (cx + h * 0.75 + 1.0, cy),
            ],
            c,
        ),
        Icon::Pause => {
            fill_rrect(pm, cx - h * 0.6, cy - h * 0.7, h * 0.4, h * 1.4, h * 0.1, c);
            fill_rrect(pm, cx + h * 0.2, cy - h * 0.7, h * 0.4, h * 1.4, h * 0.1, c);
        }
        Icon::Next => {
            poly(
                pm,
                &[
                    (cx - h * 0.6, cy - h * 0.6),
                    (cx - h * 0.6, cy + h * 0.6),
                    (cx + h * 0.35, cy),
                ],
                c,
            );
            fill_rrect(
                pm,
                cx + h * 0.45,
                cy - h * 0.6,
                h * 0.2,
                h * 1.2,
                h * 0.05,
                c,
            );
        }
        Icon::Prev => {
            poly(
                pm,
                &[
                    (cx + h * 0.6, cy - h * 0.6),
                    (cx + h * 0.6, cy + h * 0.6),
                    (cx - h * 0.35, cy),
                ],
                c,
            );
            fill_rrect(
                pm,
                cx - h * 0.65,
                cy - h * 0.6,
                h * 0.2,
                h * 1.2,
                h * 0.05,
                c,
            );
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Ctl {
    Prev,
    Play,
    Pause,
    Next,
}

pub(super) fn poly_round(pm: &mut Pixmap, pts: &[(f32, f32)], c: Color) {
    poly(pm, pts, c);
    let mut pb = PathBuilder::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        if i == 0 {
            pb.move_to(*x, *y);
        } else {
            pb.line_to(*x, *y);
        }
    }
    pb.close();
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(c);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: 2.0,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&p, &paint, &stroke, tf(), None);
    }
}

/// Heart icon for the favorite/like toggle: filled when the current track is liked, outlined
/// otherwise. `size` is the full icon box (scaled by the transport press feedback).
pub(super) fn heart(pm: &mut Pixmap, cx: f32, cy: f32, size: f32, filled: bool, color: Color) {
    let k = size * 0.46;
    let px = |x: f32| cx + x * k;
    let py = |y: f32| cy + (y + 0.125) * k;
    let mut pb = PathBuilder::new();
    pb.move_to(px(0.0), py(0.75));
    pb.cubic_to(
        px(-0.55),
        py(0.35),
        px(-1.0),
        py(-0.05),
        px(-1.0),
        py(-0.45),
    );
    pb.cubic_to(
        px(-1.0),
        py(-0.85),
        px(-0.55),
        py(-1.0),
        px(-0.25),
        py(-1.0),
    );
    pb.cubic_to(px(-0.1), py(-1.0), px(0.0), py(-0.9), px(0.0), py(-0.7));
    pb.cubic_to(px(0.0), py(-0.9), px(0.1), py(-1.0), px(0.25), py(-1.0));
    pb.cubic_to(px(0.55), py(-1.0), px(1.0), py(-0.85), px(1.0), py(-0.45));
    pb.cubic_to(px(1.0), py(-0.05), px(0.55), py(0.35), px(0.0), py(0.75));
    pb.close();
    let Some(path) = pb.finish() else { return };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    if filled {
        pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
    } else {
        let stroke = Stroke {
            width: 1.8,
            line_join: LineJoin::Round,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, tf(), None);
    }
}

/// Tide transport icons (filled, rounded): double-triangle rewind / forward, play, pause.
/// `sc` is the press-feedback scale about the icon center.
pub(super) fn ctl_icon(pm: &mut Pixmap, kind: Ctl, cx: f32, cy: f32, sc: f32, c: Color) {
    let p = |dx: f32, dy: f32| (cx + dx * sc, cy + dy * sc);
    match kind {
        Ctl::Play => poly_round(pm, &[p(-6.5, -9.0), p(-6.5, 9.0), p(8.0, 0.0)], c),
        Ctl::Pause => {
            let (bw, bh) = (5.0 * sc, 18.0 * sc);
            fill_rrect(pm, cx - 3.0 * sc - bw, cy - bh / 2.0, bw, bh, 2.0 * sc, c);
            fill_rrect(pm, cx + 3.0 * sc, cy - bh / 2.0, bw, bh, 2.0 * sc, c);
        }
        Ctl::Prev => {
            poly_round(pm, &[p(-12.0, 0.0), p(-1.0, -8.0), p(-1.0, 8.0)], c);
            poly_round(pm, &[p(-1.0, 0.0), p(10.0, -8.0), p(10.0, 8.0)], c);
        }
        Ctl::Next => {
            poly_round(pm, &[p(12.0, 0.0), p(1.0, -8.0), p(1.0, 8.0)], c);
            poly_round(pm, &[p(1.0, 0.0), p(-10.0, -8.0), p(-10.0, 8.0)], c);
        }
    }
}

/// Opaque pattern fill for the album art: the fade lives in the pixmap's alpha
/// (see `draw_art`), never in `Pattern`'s opacity.
pub(super) fn art_paint<'a>(src: PixmapRef<'a>, x: f32, y: f32, s: f32) -> Paint<'a> {
    let mut paint = Paint::default();
    paint.shader = Pattern::new(
        src,
        SpreadMode::Pad,
        FilterQuality::Bilinear,
        1.0,
        Transform::from_translate(x, y).pre_scale(s, s),
    );
    paint.anti_alias = true;
    paint
}

/// tiny-skia applies a `Pattern`'s opacity to fully covered pixels only: the
/// anti-aliased edge of the shape is painted as if it were opaque, so fading the
/// album art with pattern opacity left a bright 1 px outline of the thumbnail
/// (most visible while the expanded player collapses). Fading the pixmap's own
/// premultiplied pixels and drawing the pattern at full opacity has no such edge.
pub(crate) fn draw_art(
    pm: &mut Pixmap,
    art: Option<&Pixmap>,
    x: f32,
    y: f32,
    size: f32,
    radius: f32,
    a: f32,
    subtle: [u8; 3],
) {
    if let (Some(art), Some(path)) = (art, rrect_path(x, y, size, size, radius)) {
        let s = size / art.width() as f32;
        if a >= 0.999 {
            let paint = art_paint(art.as_ref(), x, y, s);
            pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
        } else {
            FADED_ART.with(|cell| {
                let mut slot = cell.borrow_mut();
                let fits = slot
                    .as_ref()
                    .is_some_and(|p| p.width() == art.width() && p.height() == art.height());
                if !fits {
                    *slot = Pixmap::new(art.width(), art.height());
                }
                let Some(faded) = slot.as_mut() else { return };
                let k = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                if k == 0 {
                    return; // fully transparent: drawing it would only hurt (the AA edge bug)
                }
                for (dst, src) in faded
                    .data_mut()
                    .chunks_exact_mut(4)
                    .zip(art.data().chunks_exact(4))
                {
                    for c in 0..4 {
                        dst[c] = ((src[c] as u32 * k + 127) / 255) as u8;
                    }
                }
                let paint = art_paint(faded.as_ref(), x, y, s);
                pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
            });
        }
        return;
    }
    fill_rrect(
        pm,
        x,
        y,
        size,
        size,
        radius.max(size * 0.2),
        rgba([255, 255, 255], 0.06 * a),
    );
    // music note
    let (cx, cy) = (x + size / 2.0, y + size / 2.0);
    let u = size / 26.0;
    let col = rgba(subtle, a);
    fill_circle(pm, cx - 2.0 * u, cy + 4.0 * u, 2.6 * u, col);
    line(
        pm,
        cx + 0.2 * u,
        cy + 3.5 * u,
        cx + 0.2 * u,
        cy - 6.0 * u,
        1.4 * u,
        col,
    );
    line(
        pm,
        cx + 0.2 * u,
        cy - 6.0 * u,
        cx + 4.0 * u,
        cy - 3.5 * u,
        1.4 * u,
        col,
    );
}

pub(crate) fn arc_stroke(
    pm: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    a0: f32,
    a1: f32,
    w: f32,
    color: Color,
) {
    let steps = (((a1 - a0).abs() / 8.0).ceil() as i32).max(2);
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let t = a0 + (a1 - a0) * i as f32 / steps as f32;
        let (sn, cs) = t.to_radians().sin_cos();
        let (x, y) = (cx + r * cs, cy + r * sn);
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&p, &paint, &stroke, tf(), None);
    }
}

pub(crate) fn draw_speaker(pm: &mut Pixmap, cx: f32, cy: f32, level: f32, muted: bool, c: Color) {
    fill_rrect(pm, cx - 9.0, cy - 3.0, 5.0, 6.0, 1.0, c);
    poly(
        pm,
        &[
            (cx - 4.5, cy - 3.0),
            (cx + 1.0, cy - 8.0),
            (cx + 1.0, cy + 8.0),
            (cx - 4.5, cy + 3.0),
        ],
        c,
    );
    if muted || level <= 0.0 {
        line(pm, cx + 4.0, cy - 4.0, cx + 10.0, cy + 4.0, 1.8, c);
        line(pm, cx + 4.0, cy + 4.0, cx + 10.0, cy - 4.0, 1.8, c);
    } else {
        arc_stroke(pm, cx + 1.0, cy, 5.0, -50.0, 50.0, 1.8, c);
        if level >= 0.5 {
            arc_stroke(pm, cx + 1.0, cy, 9.0, -50.0, 50.0, 1.8, c);
        }
    }
}

pub(crate) fn draw_sun(pm: &mut Pixmap, cx: f32, cy: f32, level: f32, c: Color) {
    fill_circle(pm, cx, cy, 3.8, c);
    let (r0, r1) = if level < 0.5 { (6.0, 8.0) } else { (6.0, 9.5) };
    for i in 0..8 {
        let (sn, cs) = (i as f32 * 45.0_f32).to_radians().sin_cos();
        line(
            pm,
            cx + r0 * cs,
            cy + r0 * sn,
            cx + r1 * cs,
            cy + r1 * sn,
            1.6,
            c,
        );
    }
}

pub(super) fn star(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, c: Color) {
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let rad = if i % 2 == 0 { r } else { r * 0.45 };
        let (sn, cs) = (-90.0_f32 + 36.0 * i as f32).to_radians().sin_cos();
        pts.push((cx + rad * cs, cy + rad * sn));
    }
    poly(pm, &pts, c);
}

pub(super) fn power_icon(pm: &mut Pixmap, which: usize, x: f32, cy: f32, s: f32, c: Color, cut: Color) {
    match which {
        0 => {
            fill_rrect(pm, x - 6.0 * s, cy - 1.0 * s, 12.0 * s, 9.0 * s, 2.0 * s, c);
            arc_stroke(pm, x, cy - 3.5 * s, 3.5 * s, 180.0, 360.0, 1.8 * s, c);
            line(
                pm,
                x - 3.5 * s,
                cy - 3.5 * s,
                x - 3.5 * s,
                cy - 0.5 * s,
                1.8 * s,
                c,
            );
            line(
                pm,
                x + 3.5 * s,
                cy - 3.5 * s,
                x + 3.5 * s,
                cy - 0.5 * s,
                1.8 * s,
                c,
            );
        }
        1 => {
            fill_circle(pm, x, cy, 7.5 * s, c);
            fill_circle(pm, x + 4.0 * s, cy - 3.0 * s, 6.5 * s, cut);
        }
        2 => {
            arc_stroke(pm, x, cy, 7.0 * s, -50.0, 230.0, 2.0 * s, c);
            // arrow head at the start of the arc (top right)
            let (sn, cs) = (-50.0_f32).to_radians().sin_cos();
            let (ax, ay) = (x + 7.0 * s * cs, cy + 7.0 * s * sn);
            poly(
                pm,
                &[
                    (ax - 1.0 * s, ay - 5.0 * s),
                    (ax + 5.0 * s, ay - 1.5 * s),
                    (ax - 2.0 * s, ay + 2.0 * s),
                ],
                c,
            );
        }
        _ => {
            arc_stroke(pm, x, cy + 1.0 * s, 7.0 * s, -60.0, 240.0, 2.0 * s, c);
            line(pm, x, cy - 8.5 * s, x, cy - 1.0 * s, 2.0 * s, c);
        }
    }
}

pub(super) fn clock_icon(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, c: Color) {
    stroke_rrect(pm, cx - r, cy - r, r * 2.0, r * 2.0, r, 1.4, c);
    line(pm, cx, cy, cx, cy - r * 0.6, 1.4, c);
    line(pm, cx, cy, cx + r * 0.45, cy, 1.4, c);
}

pub(super) fn chevron(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, left: bool, c: Color) {
    if left {
        line(pm, cx + r * 0.5, cy - r, cx - r * 0.5, cy, 1.8, c);
        line(pm, cx - r * 0.5, cy, cx + r * 0.5, cy + r, 1.8, c);
    } else {
        line(pm, cx - r * 0.5, cy - r, cx + r * 0.5, cy, 1.8, c);
        line(pm, cx + r * 0.5, cy, cx - r * 0.5, cy + r, 1.8, c);
    }
}

pub(super) fn wifi_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, c: Color) {
    let oy = cy + s * 0.32;
    fill_circle(pm, cx, oy, (s * 0.07).max(1.2), c);
    for k in 1..=3 {
        arc_stroke(
            pm,
            cx,
            oy,
            s * 0.22 * k as f32,
            -135.0,
            -45.0,
            (s * 0.1).max(1.4),
            c,
        );
    }
}

pub(super) fn bt_icon(pm: &mut Pixmap, cx: f32, cy: f32, h: f32, c: Color) {
    let (w, hh) = (h * 0.3, h * 0.5);
    let pts = [
        (cx - w, cy - hh * 0.5),
        (cx + w, cy + hh * 0.5),
        (cx, cy + hh),
        (cx, cy - hh),
        (cx + w, cy - hh * 0.5),
        (cx - w, cy + hh * 0.5),
    ];
    for i in 0..pts.len() - 1 {
        line(
            pm,
            pts[i].0,
            pts[i].1,
            pts[i + 1].0,
            pts[i + 1].1,
            (h * 0.1).max(1.4),
            c,
        );
    }
}

pub(super) fn lock_icon(pm: &mut Pixmap, cx: f32, cy: f32, c: Color) {
    fill_rrect(pm, cx - 4.0, cy - 1.0, 8.0, 6.0, 1.5, c);
    arc_stroke(pm, cx, cy - 1.5, 2.6, 180.0, 360.0, 1.4, c);
}

pub(super) fn cat_icon(pm: &mut Pixmap, kind: crate::config::CatIcon, cx: f32, cy: f32, s: f32, c: Color) {
    use crate::config::CatIcon;
    let h = s * 0.5;
    match kind {
        CatIcon::Islands => {
            stroke_rrect(pm, cx - h, cy - h * 0.9, s, h * 0.75, h * 0.38, 1.6, c);
            stroke_rrect(pm, cx - h, cy + h * 0.15, s, h * 0.75, h * 0.38, 1.6, c);
        }
        CatIcon::Bell => {
            arc_stroke(pm, cx, cy - 1.0, h * 0.8, 180.0, 360.0, 1.6, c);
            line(pm, cx - h * 0.8, cy - 1.0, cx - h, cy + h * 0.75, 1.6, c);
            line(pm, cx + h * 0.8, cy - 1.0, cx + h, cy + h * 0.75, 1.6, c);
            line(
                pm,
                cx - h * 1.2,
                cy + h * 0.75,
                cx + h * 1.2,
                cy + h * 0.75,
                1.6,
                c,
            );
            fill_circle(pm, cx, cy + h * 1.05, h * 0.18, c);
        }
        CatIcon::Appearance => {
            stroke_rrect(pm, cx - h, cy - h, s, s, h * 0.5, 1.6, c);
            fill_circle(pm, cx, cy, h * 0.35, c);
        }
        CatIcon::Time => {
            arc_stroke(pm, cx, cy, h * 0.9, 0.0, 360.0, 1.6, c);
            line(pm, cx, cy, cx, cy - h * 0.55, 1.6, c);
            line(pm, cx, cy, cx + h * 0.45, cy + h * 0.15, 1.6, c);
        }
        CatIcon::Tray => {
            stroke_rrect(pm, cx - h, cy - h * 0.7, s, h * 1.4, h * 0.35, 1.6, c);
            fill_circle(pm, cx - h * 0.4, cy, h * 0.2, c);
            fill_circle(pm, cx + h * 0.4, cy, h * 0.2, c);
        }
        CatIcon::Folders => {
            fill_rrect(pm, cx - h, cy - h * 0.55, s, h * 1.2, h * 0.25, c);
            fill_rrect(pm, cx - h, cy - h * 0.85, h * 0.9, h * 0.45, h * 0.15, c);
        }
        CatIcon::Network => {
            wifi_icon(pm, cx, cy, s * 1.15, c);
        }
        CatIcon::Sound => {
            draw_speaker(pm, cx, cy, 0.6, false, c);
        }
        CatIcon::Desktop => {
            stroke_rrect(
                pm,
                cx - h * 1.05,
                cy - h * 0.8,
                s * 1.05,
                h * 1.1,
                h * 0.2,
                1.6,
                c,
            );
            line(pm, cx, cy + h * 0.3, cx, cy + h * 0.85, 1.6, c);
            line(
                pm,
                cx - h * 0.55,
                cy + h * 0.85,
                cx + h * 0.55,
                cy + h * 0.85,
                1.6,
                c,
            );
        }
        CatIcon::System => {
            arc_stroke(pm, cx, cy + 1.0, h * 0.8, -55.0, 235.0, 1.6, c);
            line(pm, cx, cy - h * 0.95, cx, cy - h * 0.05, 1.6, c);
        }
        CatIcon::Info => {
            arc_stroke(pm, cx, cy, h * 0.95, 0.0, 360.0, 1.5, c);
            fill_circle(pm, cx, cy - h * 0.42, h * 0.12, c);
            line(pm, cx, cy - h * 0.1, cx, cy + h * 0.5, 1.6, c);
        }
    }
}

pub(super) fn draw_toggle(pm: &mut Pixmap, x: f32, y: f32, t: f32, green: [u8; 3], a: f32) {
    let t = t.clamp(0.0, 1.0);
    fill_rrect(pm, x, y, 38.0, 22.0, 11.0, rgba([255, 255, 255], 0.2 * a));
    if t > 0.0 {
        fill_rrect(pm, x, y, 38.0, 22.0, 11.0, rgba(green, t * a));
    }
    let kx = x + 2.0 + 16.0 * t;
    fill_circle(pm, kx + 9.0, y + 11.0, 9.0, rgba([255, 255, 255], a));
}

pub(super) fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}
