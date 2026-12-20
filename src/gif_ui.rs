//! GIF picker drawing: cover-flow of 220x135 cards (live frame on the current one), file names,
//! search button + field, delete overlay.

use crate::gfx::*;
use crate::gifpicker::PICKER_H;
use crate::island::{Act, Ctx, Hit};
use crate::ui::{self, TextStyle};
use tiny_skia::*;

pub const H: f32 = PICKER_H;

/// PathView path: slot offset d in [-2, 2] -> (x as fraction of width, scale, opacity)
fn slot(d: f32) -> (f32, f32, f32) {
    const PTS: [(f32, f32, f32, f32); 5] = [
        (-2.0, -0.1, 0.5, 0.1),
        (-1.0, 0.2, 0.75, 0.6),
        (0.0, 0.5, 1.15, 1.0),
        (1.0, 0.8, 0.75, 0.6),
        (2.0, 1.1, 0.5, 0.1),
    ];
    let d = d.clamp(-2.0, 2.0);
    for w in PTS.windows(2) {
        if d >= w[0].0 && d <= w[1].0 {
            let t = (d - w[0].0) / (w[1].0 - w[0].0);
            let l = |a: f32, b: f32| a + (b - a) * t;
            return (l(w[0].1, w[1].1), l(w[0].2, w[1].2), l(w[0].3, w[1].3));
        }
    }
    (0.5, 1.15, 1.0)
}

/// Keep the head and the tail ("gif0…12.gif"): the numbered suffix matters.
fn elide_middle(cx: &Ctx, st: &TextStyle, s: &str, max_w: f32) -> String {
    if ui::width(cx.fonts, st, s) <= max_w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut keep = chars.len();
    while keep > 4 {
        keep -= 1;
        let head = (keep + 1) / 2;
        let tail = keep - head;
        let cand: String = chars[..head].iter().collect::<String>()
            + "…"
            + &chars[chars.len() - tail..].iter().collect::<String>();
        if ui::width(cx.fonts, st, &cand) <= max_w {
            return cand;
        }
    }
    "…".to_string()
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    pm: &mut Pixmap,
    cx: &Ctx,
    ix: f32,
    iy: f32,
    iw: f32,
    ih: f32,
    a: f32,
    cur_scale: f32,
    hover_a: f32,
    hits: &mut Vec<Hit>,
) {
    let th = cx.theme;
    let g = cx.gif;
    let count = g.count();
    let center_y = iy + 40.0 + (H - 40.0 - 14.0) / 2.0 - 15.0; // carousel path y

    if count == 0 {
        let msg = if g.open && g.query.is_empty() {
            "No GIFs found"
        } else {
            "No GIFs found"
        };
        text_centered(
            pm,
            &cx.fonts.regular,
            14.0,
            ix + iw / 2.0,
            center_y,
            th.c[8],
            a,
            msg,
        );
    } else {
        let pos = g.pos();
        let base = pos.floor() as i64;
        let mut items: Vec<(f32, i64, usize)> = Vec::new();
        for k in (base - 3)..=(base + 3) {
            let d = k as f32 - pos;
            if d.abs() > 2.0 {
                continue;
            }
            if let Some(idx) = g.item_at(k) {
                items.push((d, k, idx));
            }
        }
        items.sort_by(|x, y| {
            y.0.abs()
                .partial_cmp(&x.0.abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut click: Vec<(i64, Hit)> = Vec::new();
        for (d, k, idx) in &items {
            let (xf, sc, op) = slot(*d);
            let al = a * op;
            let is_cur = *k == g.target_k();
            // inner card scale (hover 1.03 / pressed 0.95) applies to the current card only
            let csc = sc * if is_cur { cur_scale } else { 1.0 };
            let (cw, ch) = (220.0 * csc, 135.0 * csc);
            let ccx = ix + iw * xf;
            // column: card (135) + 12 + name (16), centered on the path; card centre is 14 above
            let ccy = center_y - 14.0 * sc;
            let (x, y) = (ccx - cw / 2.0, ccy - ch / 2.0);
            let r = 14.0 * csc;
            fill_rrect(pm, x, y, cw, ch, r, rgba([255, 255, 255], 0.05 * al));
            if let (Some(img), Some(path)) = (g.image(*idx), rrect_path(x, y, cw, ch, r)) {
                let s = cw / img.width() as f32;
                let mut paint = Paint::default();
                paint.shader = Pattern::new(
                    img.as_ref(),
                    SpreadMode::Pad,
                    FilterQuality::Bilinear,
                    al,
                    Transform::from_translate(x, y).pre_scale(s, s),
                );
                paint.anti_alias = true;
                pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
            }
            if is_cur && hover_a > 0.001 {
                fill_rrect(
                    pm,
                    x,
                    y,
                    cw,
                    ch,
                    r,
                    rgba([255, 255, 255], 0.1 * hover_a * al),
                );
            }
            if is_cur {
                stroke_rrect(
                    pm,
                    x + 1.0,
                    y + 1.0,
                    cw - 2.0,
                    ch - 2.0,
                    r,
                    2.0,
                    rgba([255, 255, 255], 0.1 * al),
                );
            }
            // file name, scaled with the item
            let st = TextStyle {
                size: 13.0 * sc,
                weight: if is_cur {
                    Weight::Semi
                } else {
                    Weight::Regular
                },
                tracking: 0.0,
            };
            let name = elide_middle(cx, &st, &g.name(*idx), 190.0 * sc);
            let ty = center_y + 73.5 * sc;
            ui::centered(
                pm,
                cx.fonts,
                &st,
                ccx,
                ty,
                if is_cur { th.c[15] } else { th.c[8] },
                al,
                &name,
            );
            if op > 0.3 {
                let off = k - g.target_k();
                click.push((
                    off,
                    Hit {
                        x,
                        y,
                        w: cw,
                        h: ch,
                        act: Act::GifCard(off.clamp(-2, 2) as i8),
                    },
                ));
            }
        }
        click.sort_by_key(|(o, _)| o.abs());
        for (_, h) in click {
            hits.push(h);
        }
    }

    // ---- search button + field ----
    let (bx, by) = (ix + iw - 12.0 - 32.0, iy + 12.0);
    fill_circle(
        pm,
        bx + 16.0,
        by + 16.0,
        16.0,
        rgba(
            [255, 255, 255],
            if g.search_active { 0.14 } else { 0.07 } * a,
        ),
    );
    stroke_rrect(
        pm,
        bx + 16.0 - 5.5,
        by + 16.0 - 5.5,
        9.0,
        9.0,
        4.5,
        1.4,
        rgba(th.c[15], a),
    );
    line(
        pm,
        bx + 16.0 + 2.0,
        by + 16.0 + 2.0,
        bx + 16.0 + 5.5,
        by + 16.0 + 5.5,
        1.4,
        rgba(th.c[15], a),
    );
    hits.push(Hit {
        x: bx,
        y: by,
        w: 32.0,
        h: 32.0,
        act: Act::GifSearch,
    });
    if g.search_active {
        let right = bx - 10.0;
        let tx = right - 160.0;
        let chars: Vec<char> = g.query.chars().collect();
        let cursor = g.edit.cursor.min(chars.len());
        let (start, end) = crate::input::visible_range(
            &chars,
            cursor,
            &cx.fonts.regular,
            14.0,
            160.0,
        );
        if g.search_focus {
            if let Some((sa, sb)) = g.edit.selection(&g.query) {
                let va = sa.max(start);
                let vb = sb.min(end);
                if vb > va {
                    let sx = tx + crate::input::width_range(&chars, start, va, &cx.fonts.regular, 14.0);
                    let sw = crate::input::width_range(&chars, va, vb, &cx.fonts.regular, 14.0);
                    fill_rect(pm, sx, by + 8.0, sw, 16.0, rgba(th.c[4], 0.32 * a));
                }
            }
        }
        let shown: String = chars[start..end].iter().collect();
        draw_text(
            pm,
            &cx.fonts.regular,
            14.0,
            tx,
            by + 16.0,
            th.c[15],
            a,
            &shown,
        );
        if g.search_focus {
            let cxp = tx
                + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 14.0);
            line(
                pm,
                cxp + 0.5,
                by + 8.0,
                cxp + 0.5,
                by + 24.0,
                1.2,
                rgba(th.c[15], a * 0.8),
            );
        }
    }

    // ---- delete confirmation ----
    if let Some(p) = &g.delete_prompt {
        fill_rrect(pm, ix, iy, iw, ih, 28.0, rgba([0, 0, 0], 0.85 * a));
        let mx = ix + iw / 2.0;
        let my = iy + ih / 2.0;
        let fname = p.rsplit('/').next().unwrap_or(p);
        let t = "Delete GIF?";
        let tw = text_width(&cx.fonts.bold, 20.0, t);
        draw_text(
            pm,
            &cx.fonts.bold,
            20.0,
            mx - tw / 2.0,
            my - 28.0,
            th.c[1],
            a,
            t,
        );
        if cx.fonts.fake_bold {
            draw_text(
                pm,
                &cx.fonts.bold,
                20.0,
                mx - tw / 2.0 + 0.4,
                my - 28.0,
                th.c[1],
                a,
                t,
            );
        }
        text_centered(
            pm,
            &cx.fonts.regular,
            14.0,
            mx,
            my,
            th.c[15],
            a,
            &elide(&cx.fonts.regular, 14.0, fname, iw - 60.0),
        );
        text_centered(
            pm,
            &cx.fonts.regular,
            13.0,
            mx,
            my + 26.0,
            th.c[8],
            a,
            "Press [Enter] to confirm or [Esc] to cancel",
        );
    }
}
