//! Top Bar "Start menu" app launcher: a compact Windows-style grid of installed apps with a
//! search field, favorites pinned first and pageable 4x3 tiles.
//!
//! Drawn inside the attached Top Bar dropdown panel; uses the same label-based icon loader as the
//! island launcher (lazy icons for the visible page only).

use crate::apps::{GRID_COLS, GRID_VISIBLE};
use crate::gfx::*;
use crate::island::{arc_stroke, draw_art, Act, Ctx, Hit};
use crate::ui::{self, TextStyle};
use tiny_skia::Pixmap;

pub const START_W: f32 = 560.0;
pub const START_H: f32 = 464.0;

const PAD: f32 = 20.0;
const SEARCH_H: f32 = 38.0;
const CELL_H: f32 = 104.0;
const GAP: f32 = 8.0;

const TITLE: TextStyle = TextStyle {
    size: 13.0,
    weight: Weight::Semi,
    tracking: 0.0,
};
const TILE_NAME: TextStyle = TextStyle {
    size: 12.0,
    weight: Weight::Medium,
    tracking: 0.0,
};
const HINT: TextStyle = TextStyle {
    size: 11.0,
    weight: Weight::Regular,
    tracking: 0.0,
};

pub fn draw(
    pm: &mut Pixmap,
    cx: &Ctx,
    ix: f32,
    iy: f32,
    iw: f32,
    ih: f32,
    a: f32,
    hits: &mut Vec<Hit>,
) {
    let th = cx.theme;
    let l = cx.launcher;
    let sw = iw - 2.0 * PAD;
    if sw < 120.0 || ih < 180.0 {
        return;
    }
    let sx = ix + PAD;

    // ---- search field ----
    let sy = iy + 14.0;
    fill_rrect(pm, sx, sy, sw, SEARCH_H, 12.0, rgba([255, 255, 255], 0.065 * a));
    stroke_rrect(
        pm,
        sx + 0.5,
        sy + 0.5,
        sw - 1.0,
        SEARCH_H - 1.0,
        12.0,
        1.0,
        rgba([255, 255, 255], 0.055 * a),
    );
    let cy = sy + SEARCH_H / 2.0;
    // magnifier
    arc_stroke(pm, sx + 20.0, cy - 1.0, 5.2, 0.0, 360.0, 1.5, rgba(th.c[8], a));
    line(
        pm,
        sx + 23.8,
        cy + 2.8,
        sx + 27.6,
        cy + 6.6,
        1.5,
        rgba(th.c[8], a),
    );
    let tx = sx + 38.0;
    let max_w = (sw - 38.0 - 14.0).max(20.0);
    if l.query.is_empty() {
        draw_text(pm, &cx.fonts.regular, 14.0, tx, cy, th.c[8], a * 0.9, "Search apps");
        line(
            pm,
            tx - 1.0,
            cy - 8.0,
            tx - 1.0,
            cy + 8.0,
            1.2,
            rgba(th.c[5], a * 0.75),
        );
    } else {
        let chars: Vec<char> = l.query.chars().collect();
        let cursor = l.edit.cursor.min(chars.len());
        let (start, end) =
            crate::input::visible_range(&chars, cursor, &cx.fonts.regular, 14.0, max_w);
        if let Some((sa, sb)) = l.edit.selection(&l.query) {
            let va = sa.max(start);
            let vb = sb.min(end);
            if vb > va {
                let x0 = tx + crate::input::width_range(&chars, start, va, &cx.fonts.regular, 14.0);
                let xw = crate::input::width_range(&chars, va, vb, &cx.fonts.regular, 14.0);
                fill_rrect(pm, x0, cy - 8.0, xw, 16.0, 3.0, rgba(th.c[5], 0.32 * a));
            }
        }
        let shown: String = chars[start..end].iter().collect();
        draw_text(pm, &cx.fonts.regular, 14.0, tx, cy, th.c[15], a, &shown);
        let caret =
            tx + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 14.0);
        line(
            pm,
            caret + 0.5,
            cy - 8.0,
            caret + 0.5,
            cy + 8.0,
            1.2,
            rgba(th.c[5], a * 0.95),
        );
    }

    // ---- header ----
    let hy = sy + SEARCH_H + 19.0;
    let query = l.query.trim();
    let title = if query.is_empty() {
        "All apps"
    } else {
        "Search results"
    };
    ui::draw(pm, cx.fonts, &TITLE, sx + 4.0, hy, th.c[8], a, title);
    let count = if query.is_empty() {
        format!("{} apps", l.results.len())
    } else {
        format!("{} found", l.results.len())
    };
    let cw = ui::width(cx.fonts, &HINT, &count);
    ui::draw(
        pm,
        cx.fonts,
        &HINT,
        sx + sw - 4.0 - cw,
        hy,
        th.c[8],
        a * 0.8,
        &count,
    );

    // ---- app grid (4 x 3 per page) ----
    let grid_top = hy + 15.0;
    let cell_w = (sw - GAP * (GRID_COLS as f32 - 1.0)) / GRID_COLS as f32;
    let n = l.results.len();
    if n == 0 {
        ui::centered(
            pm,
            cx.fonts,
            &ui::BAR_LABEL,
            ix + iw / 2.0,
            grid_top + 104.0,
            th.c[8],
            a * 0.85,
            "No apps found",
        );
    } else {
        let first = l.grid_start();
        let end = (first + GRID_VISIBLE).min(n);
        for idx in first..end {
            let k = idx - first;
            let row = k / GRID_COLS;
            let col = k % GRID_COLS;
            let app = &l.results[idx];
            let x = sx + col as f32 * (cell_w + GAP);
            let y = grid_top + row as f32 * (CELL_H + GAP);
            let selected = idx == l.cur;
            let hovered = cx.hover == Some(Act::AppPick(idx as u16));
            if selected {
                fill_rrect(pm, x, y, cell_w, CELL_H, 12.0, rgba(th.c[5], 0.16 * a));
                stroke_rrect(
                    pm,
                    x + 0.5,
                    y + 0.5,
                    cell_w - 1.0,
                    CELL_H - 1.0,
                    12.0,
                    1.0,
                    rgba(th.c[5], 0.55 * a),
                );
            } else if hovered {
                fill_rrect(pm, x, y, cell_w, CELL_H, 12.0, rgba([255, 255, 255], 0.065 * a));
            }
            // icon (48 px) or a subtle initial tile while the background loader fetches it
            match l.icon_for(&app.icon) {
                Some(ic) => draw_art(
                    pm,
                    Some(ic),
                    x + (cell_w - 48.0) / 2.0,
                    y + 16.0,
                    48.0,
                    8.0,
                    a,
                    th.c[8],
                ),
                None => {
                    let bx = x + (cell_w - 48.0) / 2.0;
                    fill_rrect(pm, bx, y + 16.0, 48.0, 48.0, 12.0, rgba([255, 255, 255], 0.07 * a));
                    let letter: String = app
                        .name
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_default();
                    ui::centered(
                        pm,
                        cx.fonts,
                        &ui::BAR_CLOCK,
                        bx + 24.0,
                        y + 40.0,
                        th.c[8],
                        a,
                        &letter,
                    );
                }
            }
            if l.is_fav(&app.name) {
                fill_circle(pm, x + cell_w - 15.0, y + 15.0, 2.8, rgba(th.c[5], a));
            }
            let name = ui::elide_to(cx.fonts, &TILE_NAME, &app.name, (cell_w - 10.0).max(20.0));
            ui::centered(
                pm,
                cx.fonts,
                &TILE_NAME,
                x + cell_w / 2.0,
                y + CELL_H - 20.0,
                if selected || hovered { th.c[15] } else { th.c[8] },
                a,
                &name,
            );
            hits.push(Hit {
                x,
                y,
                w: cell_w,
                h: CELL_H,
                act: Act::AppPick(idx as u16),
            });
        }
    }

    // ---- footer ----
    let fy = iy + ih - 23.0;
    ui::draw(
        pm,
        cx.fonts,
        &HINT,
        sx + 4.0,
        fy,
        th.c[8],
        a * 0.72,
        "Arrows navigate   ·   Enter opens   ·   Ctrl+F pins",
    );
    let pages = l.grid_pages();
    let right = if pages > 1 {
        format!("{} / {}", l.grid_page_index() + 1, pages)
    } else {
        "Right-click to pin".to_string()
    };
    let rw = ui::width(cx.fonts, &HINT, &right);
    ui::draw(
        pm,
        cx.fonts,
        &HINT,
        sx + sw - 4.0 - rw,
        fy,
        th.c[8],
        a * 0.72,
        &right,
    );
}
