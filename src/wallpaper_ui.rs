//! Wallpaper picker drawing: search pill, back label, cover-flow cards, delete overlay.
//! Coordinates are logical; every helper goes through gfx (so content scale / fractional scale apply).

use crate::gfx::*;
use crate::island::{Act, Ctx, Hit};
use crate::ui::{self, TextStyle};
use crate::wallpaper::WView;
use tiny_skia::*;

pub const PICKER_H: f32 = 260.0;

fn bold(pm: &mut Pixmap, cx: &Ctx, px: f32, x: f32, cy: f32, col: [u8; 3], a: f32, s: &str) -> f32 {
    let w = draw_text(pm, &cx.fonts.bold, px, x, cy, col, a, s);
    if cx.fonts.fake_bold {
        draw_text(pm, &cx.fonts.bold, px, x + 0.4, cy, col, a, s);
    }
    w
}

/// Keep the head and the tail of a file name (`anime…01.png`), like QML's ElideMiddle.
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
    let w = cx.wall;

    // ---- carousel ----
    let count = w.count();
    // QML: carousel topMargin 64 (search pill), bottomMargin 14, path y = height/2 - 15
    let center_y = iy + 64.0 + (ih - 64.0 - 14.0) / 2.0 - 15.0;
    if count == 0 {
        let msg = match w.view {
            WView::Categories => "No categories found",
            WView::Wallpapers => "No wallpapers found",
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
        let pos = w.pos();
        let base = pos.floor() as i64;
        let mut items: Vec<(f32, i64, usize)> = Vec::new();
        for k in (base - 3)..=(base + 3) {
            let d = k as f32 - pos;
            if d.abs() > 2.0 {
                continue;
            }
            if let Some(idx) = w.item_at(k) {
                items.push((d, k, idx));
            }
        }
        // far cards first so the centre card ends up on top (PathView itemZ)
        items.sort_by(|x, y| {
            y.0.abs()
                .partial_cmp(&x.0.abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut click: Vec<(i64, Hit)> = Vec::new();
        for (d, k, idx) in &items {
            let (xf, sc, op) = slot(*d);
            let al = a * op;
            let is_cur = *k == w.target_k();
            // inner card scale: current card grows 1.03 on hover, shrinks 0.95 while pressed
            let csc = sc * if is_cur { cur_scale } else { 1.0 };
            let (cw, ch) = (200.0 * csc, 122.0 * csc);
            let ccx = ix + iw * xf;
            // wallpapers have a caption below the card, so their column sits 14 px higher
            let ccy = center_y
                - if w.view == WView::Wallpapers {
                    14.0 * sc
                } else {
                    0.0
                };
            let (x, y) = (ccx - cw / 2.0, ccy - ch / 2.0);
            let r = 14.0 * csc;
            match w.thumb(*idx) {
                Some(t) => {
                    if let Some(path) = rrect_path(x, y, cw, ch, r) {
                        let s = cw / t.width() as f32;
                        let mut paint = Paint::default();
                        paint.shader = Pattern::new(
                            t.as_ref(),
                            SpreadMode::Pad,
                            FilterQuality::Bilinear,
                            al,
                            Transform::from_translate(x, y).pre_scale(s, s),
                        );
                        paint.anti_alias = true;
                        pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
                    }
                }
                None => fill_rrect(pm, x, y, cw, ch, r, rgba([255, 255, 255], 0.08 * al)),
            }
            match w.view {
                WView::Categories => {
                    // QML: black scrim 0.55 (0.35 while hovered) under an icon + centred name
                    let scrim = if is_cur { 0.55 - 0.2 * hover_a } else { 0.55 };
                    fill_rrect(pm, x, y, cw, ch, r, rgba([0, 0, 0], scrim * al));
                    let st = TextStyle {
                        size: 16.0 * sc,
                        weight: Weight::Semi,
                        tracking: -0.15,
                    };
                    let title = ui::elide_to(cx.fonts, &st, &w.item_title(*idx), cw - 16.0 * sc);
                    ui::centered(pm, cx.fonts, &st, ccx, ccy, [255, 255, 255], al, &title);
                }
                WView::Wallpapers => {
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
                }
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
            if w.view == WView::Wallpapers {
                // QML column: card + 12 px + file name (13 px, elided in the middle)
                let st = TextStyle {
                    size: 13.0 * sc,
                    weight: if is_cur {
                        Weight::Semi
                    } else {
                        Weight::Regular
                    },
                    tracking: 0.0,
                };
                let name = elide_middle(cx, &st, &w.item_title(*idx), 174.0 * sc);
                let col = if is_cur { th.c[15] } else { th.c[8] };
                ui::centered(pm, cx.fonts, &st, ccx, center_y + 67.0 * sc, col, al, &name);
            }
            if op > 0.3 {
                click.push((
                    k - w.target_k(),
                    Hit {
                        x,
                        y,
                        w: cw,
                        h: ch,
                        act: Act::WallCard((k - w.target_k()).clamp(-2, 2) as i8),
                    },
                ));
            }
        }
        click.sort_by_key(|(o, _)| o.abs());
        for (_, h) in click {
            hits.push(h);
        }
    }

    // ---- search pill ----
    let sx = ix + (iw - 320.0) / 2.0;
    let sy = iy + 14.0;
    let cy = sy + 18.0;
    fill_rrect(
        pm,
        sx,
        sy,
        320.0,
        36.0,
        18.0,
        rgba([255, 255, 255], 0.08 * a),
    );
    stroke_rrect(
        pm,
        sx + 0.5,
        sy + 0.5,
        319.0,
        35.0,
        18.0,
        1.0,
        rgba([255, 255, 255], 0.04 * a),
    );
    stroke_rrect(
        pm,
        sx + 16.0,
        cy - 6.0,
        10.0,
        10.0,
        5.0,
        1.5,
        rgba(th.c[8], a),
    );
    line(
        pm,
        sx + 25.0,
        cy + 3.0,
        sx + 29.0,
        cy + 7.0,
        1.5,
        rgba(th.c[8], a),
    );
    let tx = sx + 16.0 + 14.0 + 10.0;
    let max_w = 320.0 - 16.0 - 14.0 - 10.0 - 16.0;
    if w.query.is_empty() {
        let ph = if w.view == WView::Categories {
            "Search categories..."
        } else {
            "Search wallpapers..."
        };
        draw_text(pm, &cx.fonts.regular, 14.0, tx, cy, th.c[8], a, ph);
        line(
            pm,
            tx - 1.0,
            cy - 8.0,
            tx - 1.0,
            cy + 8.0,
            1.2,
            rgba(th.c[15], a * 0.8),
        );
    } else {
        let chars: Vec<char> = w.query.chars().collect();
        let cursor = w.edit.cursor.min(chars.len());
        let (start, end) = crate::input::visible_range(
            &chars,
            cursor,
            &cx.fonts.regular,
            14.0,
            max_w,
        );
        if let Some((sa, sb)) = w.edit.selection(&w.query) {
            let va = sa.max(start);
            let vb = sb.min(end);
            if vb > va {
                let sx = tx + crate::input::width_range(&chars, start, va, &cx.fonts.regular, 14.0);
                let sw = crate::input::width_range(&chars, va, vb, &cx.fonts.regular, 14.0);
                fill_rect(pm, sx, cy - 8.0, sw, 16.0, rgba(th.c[4], 0.32 * a));
            }
        }
        let shown: String = chars[start..end].iter().collect();
        draw_text(pm, &cx.fonts.regular, 14.0, tx, cy, th.c[15], a, &shown);
        let cx_caret = tx
            + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 14.0);
        line(
            pm,
            cx_caret + 0.5,
            cy - 8.0,
            cx_caret + 0.5,
            cy + 8.0,
            1.2,
            rgba(th.c[15], a * 0.8),
        );
    }

    // ---- back label ----
    if w.view == WView::Wallpapers {
        let bx = ix + 22.0;
        let by = iy + 22.0 + 11.0;
        line(pm, bx + 7.0, by - 5.0, bx + 2.0, by, 1.6, rgba(th.c[8], a));
        line(pm, bx + 2.0, by, bx + 7.0, by + 5.0, 1.6, rgba(th.c[8], a));
        let name = elide(
            &cx.fonts.regular,
            14.0,
            &w.cat_name,
            (iw - 320.0) / 2.0 - 60.0,
        );
        let nw = draw_text(
            pm,
            &cx.fonts.regular,
            14.0,
            bx + 16.0,
            by,
            th.c[8],
            a,
            &name,
        );
        hits.push(Hit {
            x: bx - 4.0,
            y: iy + 18.0,
            w: nw + 16.0 + 16.0,
            h: 30.0,
            act: Act::WallBack,
        });
    }

    // ---- delete confirmation overlay ----
    if let Some(p) = &w.delete_prompt {
        fill_rrect(pm, ix, iy, iw, ih, 28.0, rgba([0, 0, 0], 0.85 * a));
        let mx = ix + iw / 2.0;
        let my = iy + ih / 2.0;
        let fname = p.rsplit('/').next().unwrap_or(p);
        let t = "Delete Wallpaper?";
        let tw = text_width(&cx.fonts.bold, 20.0, t);
        bold(pm, cx, 20.0, mx - tw / 2.0, my - 28.0, th.c[1], a, t);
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
