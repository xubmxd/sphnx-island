//! Calendar island content: three detached cards (QML `omni-calendar`):
//!   [Today / Upcoming 300] [calendar 324] [note editor 300], 12 px gaps, transparent island.

use crate::appearance;
use crate::editor::{self, LINE_H};
use crate::gfx::*;
use crate::island::{Act, Ctx, Hit};
use crate::notes::{date_key, open_count, parse_todos};
use crate::timeinfo::*;
use tiny_skia::*;

pub const CARD_W: f32 = 300.0;
pub const CAL_W: f32 = 324.0;
pub const GAP: f32 = 12.0;
pub const CARD_H: f32 = 288.0;
pub const EDITOR_W: f32 = 276.0;
pub const SIDE_STEP: f32 = CARD_W + GAP;

/// Height of the todo block under the editor (0 when the note has no todos).
pub fn todo_block_h(n: usize) -> f32 {
    if n == 0 {
        return 0.0;
    }
    let shown = n.min(2) as f32;
    let mut h = shown * 14.0 + (shown - 1.0) * 2.0;
    if n > 2 {
        h += 2.0 + 12.0;
    }
    h + 6.0
}

/// Editor viewport height for a note with `n` todo lines.
pub fn editor_h(n: usize) -> f32 {
    (CARD_H - 12.0) - 71.0 - todo_block_h(n)
}

pub struct CalParams {
    pub ix: f32,
    pub iy: f32,
    pub iw: f32,
    pub ih: f32,
    pub a: f32,
    pub year: i32,
    pub mon: u32,
    /// calendar x offset inside the row (0 or 312), animated
    pub cal_x: f32,
    /// note card reveal 0..~1.05 (OutBack)
    pub reveal: f32,
    pub note_mounted: bool,
    pub note_scroll: f32,
    pub left_scroll: f32,
}

#[derive(Default)]
pub struct CalOut {
    pub left_max: f32,
    pub left_rect: Option<(f32, f32, f32, f32)>,
    pub note_view: Option<(f32, f32, f32, f32)>,
}

fn lighter(c: [u8; 3]) -> [u8; 3] {
    let f = |v: u8| ((v as f32 * 1.25).round().min(255.0)) as u8;
    [f(c[0]), f(c[1]), f(c[2])]
}

fn bold(pm: &mut Pixmap, cx: &Ctx, px: f32, x: f32, cy: f32, col: [u8; 3], a: f32, s: &str) -> f32 {
    let w = draw_text(pm, &cx.fonts.bold, px, x, cy, col, a, s);
    if cx.fonts.fake_bold {
        draw_text(pm, &cx.fonts.bold, px, x + 0.4, cy, col, a, s);
    }
    w
}

fn cross(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, c: Color) {
    line(pm, cx - r, cy - r, cx + r, cy + r, 1.5, c);
    line(pm, cx - r, cy + r, cx + r, cy - r, 1.5, c);
}

fn split_key(key: &str) -> Option<(i32, u32, u32)> {
    let mut it = key.split('-');
    let y = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d = it.next()?.parse().ok()?;
    Some((y, m.checked_sub(1)?, d))
}

pub fn draw(pm: &mut Pixmap, cx: &Ctx, p: &CalParams, hits: &mut Vec<Hit>) -> CalOut {
    let cal = cx.cal;
    let card_y = p.iy + 12.0;
    let card_h = p.ih - 24.0;
    let left_x = p.ix + 12.0;
    let cal_x = p.ix + 12.0 + p.cal_x;
    let note_x = cal_x + CAL_W + GAP;
    let mut out = CalOut::default();

    if cal.has_left {
        draw_left(pm, cx, p, left_x, card_y, card_h, hits, &mut out);
        hits.push(Hit {
            x: left_x,
            y: card_y,
            w: CARD_W,
            h: card_h,
            act: Act::Noop,
        });
    }
    draw_calendar(pm, cx, p, cal_x, card_y, card_h, hits);
    if p.note_mounted {
        draw_note(pm, cx, p, note_x, card_y, card_h, hits, &mut out);
        hits.push(Hit {
            x: note_x,
            y: card_y,
            w: CARD_W,
            h: card_h,
            act: Act::Noop,
        });
    }
    // empty gaps and the calendar card itself collapse the calendar (as in QML)
    hits.push(Hit {
        x: p.ix,
        y: p.iy,
        w: p.iw,
        h: p.ih,
        act: Act::ToggleCalendar,
    });
    out
}

// ---------------------------------------------------------------- calendar card

fn draw_calendar(
    pm: &mut Pixmap,
    cx: &Ctx,
    p: &CalParams,
    x: f32,
    card_y: f32,
    card_h: f32,
    hits: &mut Vec<Hit>,
) {
    let th = cx.theme;
    let a = p.a;
    let cal = cx.cal;
    let hover = cx.hover;
    let ch = 287.0;
    let cy0 = card_y + (card_h - ch) / 2.0;
    let notch = cx.cfg.appearance.is_notch();
    let floating = cx.cfg.appearance.is_floating();
    let surface = if notch {
        appearance::card_bg(cx.cfg.appearance, th.c[0])
    } else {
        th.c[0]
    };
    if !floating {
        fill_rrect(pm, x, cy0, CAL_W, ch, 24.0, rgba(surface, a));
    }
    if notch {
        // cards sit on the black notch panel: a hairline keeps their edges readable
        stroke_rrect(
            pm,
            x + 0.5,
            cy0 + 0.5,
            CAL_W - 1.0,
            ch - 1.0,
            24.0,
            1.0,
            rgba([255, 255, 255], 0.10 * a),
        );
    }

    let x0 = x + 12.0;
    let y0 = cy0 + 12.0;
    let subtle = th.c[8];
    let text = th.c[15];

    // ---- month row ----
    let my = y0 + 13.0;
    // calendar glyph
    let (gx, gy) = (x0, my - 7.5);
    stroke_rrect(pm, gx + 3.0, gy + 2.5, 9.0, 11.0, 1.5, 1.4, rgba(subtle, a));
    line(
        pm,
        gx + 3.0,
        gy + 6.5,
        gx + 12.0,
        gy + 6.5,
        1.4,
        rgba(subtle, a),
    );
    line(
        pm,
        gx + 5.0,
        gy + 1.5,
        gx + 5.0,
        gy + 3.5,
        1.4,
        rgba(subtle, a),
    );
    line(
        pm,
        gx + 10.0,
        gy + 1.5,
        gx + 10.0,
        gy + 3.5,
        1.4,
        rgba(subtle, a),
    );

    let right = x0 + 300.0;
    let close_x = right - 26.0;
    let next_x = close_x - 8.0 - 28.0;
    let prev_x = x0 + 15.0 + 8.0;
    let tlw = text_width(&cx.fonts.bold, 11.0, "Today");
    let pill_w = tlw + 18.0;
    let pill_x = next_x - 8.0 - pill_w;

    // prev / next chevrons
    for (bx, act, left) in [(prev_x, Act::CalPrev, true), (next_x, Act::CalNext, false)] {
        let col = if hover == Some(act) { text } else { subtle };
        let (ccx, ccy) = (bx + 14.0, my);
        if left {
            line(pm, ccx + 2.5, ccy - 4.5, ccx - 2.5, ccy, 1.5, rgba(col, a));
            line(pm, ccx - 2.5, ccy, ccx + 2.5, ccy + 4.5, 1.5, rgba(col, a));
        } else {
            line(pm, ccx - 2.5, ccy - 4.5, ccx + 2.5, ccy, 1.5, rgba(col, a));
            line(pm, ccx + 2.5, ccy, ccx - 2.5, ccy + 4.5, 1.5, rgba(col, a));
        }
        hits.push(Hit {
            x: bx,
            y: my - 13.0,
            w: 28.0,
            h: 26.0,
            act,
        });
    }
    // month label
    let label = format!("{} {}", MONTHS_FULL[p.mon as usize], p.year);
    let lx0 = prev_x + 28.0 + 8.0;
    let lw = pill_x - 8.0 - lx0;
    let label = elide(&cx.fonts.bold, 15.0, &label, lw);
    let tw = text_width(&cx.fonts.bold, 15.0, &label);
    bold(pm, cx, 15.0, lx0 + (lw - tw) / 2.0, my, text, a, &label);
    // Today pill
    let ph = hover == Some(Act::CalToday);
    fill_rrect(
        pm,
        pill_x,
        my - 12.0,
        pill_w,
        24.0,
        12.0,
        rgba([255, 255, 255], if ph { 0.13 } else { 0.06 } * a),
    );
    bold(
        pm,
        cx,
        11.0,
        pill_x + 9.0,
        my,
        if ph { text } else { subtle },
        a,
        "Today",
    );
    hits.push(Hit {
        x: pill_x,
        y: my - 12.0,
        w: pill_w,
        h: 24.0,
        act: Act::CalToday,
    });
    // collapse ×
    let xh = hover == Some(Act::CalClose);
    fill_circle(
        pm,
        close_x + 13.0,
        my,
        13.0,
        rgba([255, 255, 255], if xh { 0.13 } else { 0.06 } * a),
    );
    cross(pm, close_x + 13.0, my, 4.0, rgba(subtle, a));
    hits.push(Hit {
        x: close_x,
        y: my - 13.0,
        w: 26.0,
        h: 26.0,
        act: Act::CalClose,
    });

    // ---- weekday header ----
    let cw = (300.0 - 6.0 * 4.0) / 7.0;
    let wy = y0 + 32.0 + 8.0;
    for (i, d) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        .iter()
        .enumerate()
    {
        let col = if i >= 5 { [255, 255, 255] } else { subtle };
        let al = if i >= 5 { 0.34 * a } else { a };
        let cxp = x0 + i as f32 * (cw + 4.0) + cw / 2.0;
        let tw = text_width(&cx.fonts.bold, 11.0, d);
        bold(pm, cx, 11.0, cxp - tw / 2.0, wy, col, al, d);
    }

    // ---- day grid (6 fixed rows) ----
    let gy0 = y0 + 54.0;
    let lead = first_weekday_monday_first(p.year, p.mon) as i32;
    let dim = days_in_month(p.year, p.mon) as i32;
    let prev_m = if p.mon == 0 { 11 } else { p.mon - 1 };
    let prev_y = if p.mon == 0 { p.year - 1 } else { p.year };
    let dprev = days_in_month(prev_y, prev_m) as i32;
    let is_cur_month = p.year == cx.now.year && p.mon == cx.now.mon;
    for idx in 0..42i32 {
        let (col, row) = (idx % 7, idx / 7);
        let cx_ = x0 + col as f32 * (cw + 4.0);
        let cy_ = gy0 + row as f32 * 30.0;
        let n = idx - lead + 1;
        let in_month = n >= 1 && n <= dim;
        let day = if n < 1 {
            dprev + n
        } else if n > dim {
            n - dim
        } else {
            n
        };
        let today = in_month && is_cur_month && day as u32 == cx.now.mday;
        let selected = in_month && cal.sel_day == Some(day as u32);
        let key = date_key(p.year, p.mon, day as u32);
        let has_note = in_month && cal.notes.has_note(&key);
        let act = Act::CalDay(day as u8);
        if in_month && hover == Some(act) {
            fill_rrect(pm, cx_, cy_, cw, 26.0, 7.0, rgba([255, 255, 255], 0.06 * a));
        }
        let (mx, my2) = (cx_ + cw / 2.0, cy_ + 13.0);
        if today {
            fill_circle(pm, mx, my2, 13.0, rgba([0xf1, 0xf1, 0xf3], a));
        } else if selected {
            fill_circle(pm, mx, my2, 13.0, rgba([255, 255, 255], 0.14 * a));
            stroke_rrect(
                pm,
                mx - 12.5,
                my2 - 12.5,
                25.0,
                25.0,
                12.5,
                1.0,
                rgba([255, 255, 255], 0.20 * a),
            );
        }
        let (tc, al) = if today {
            ([0x11, 0x12, 0x16], a)
        } else if !in_month {
            (subtle, 0.35 * a)
        } else {
            (text, a)
        };
        let s = day.to_string();
        let tw = text_width(&cx.fonts.regular, 12.0, &s);
        if today || selected {
            bold(
                pm,
                cx,
                12.0,
                mx - text_width(&cx.fonts.bold, 12.0, &s) / 2.0,
                my2,
                tc,
                al,
                &s,
            );
        } else {
            draw_text(pm, &cx.fonts.regular, 12.0, mx - tw / 2.0, my2, tc, al, &s);
        }
        if has_note {
            fill_circle(
                pm,
                mx + 13.0 - 1.0 + 2.5 - 0.0,
                my2 - 13.0 - 2.0 + 2.5,
                2.5,
                rgba([0xf5, 0xf5, 0xf5], a),
            );
        }
        if in_month {
            hits.push(Hit {
                x: cx_,
                y: cy_,
                w: cw,
                h: 26.0,
                act,
            });
        }
    }

    // ---- footer ----
    let fy = y0 + 236.0;
    fill_rect(pm, x0, fy, 300.0, 1.0, rgba([255, 255, 255], 0.09 * a));
    let (yy, mm, dd) = match cal.sel_day {
        Some(d) => (p.year, p.mon, d),
        None => (cx.now.year, cx.now.mon, cx.now.mday),
    };
    let full = format!(
        "{}, {} {} {}",
        WEEKDAYS_FULL[weekday_sun0(yy, mm, dd) as usize],
        dd,
        MONTHS_SHORT[mm as usize],
        yy
    );
    let diff =
        days_from_civil(yy, mm + 1, dd) - days_from_civil(cx.now.year, cx.now.mon + 1, cx.now.mday);
    let rel = match diff {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        -1 => "Yesterday".to_string(),
        d if d > 1 => format!("In {d} days"),
        d => format!("{} days ago", -d),
    };
    let right_txt = format!("{}  ·  W{}", rel, iso_week(yy, mm, dd));
    let rw = text_width(&cx.fonts.regular, 10.0, &right_txt);
    let fcy = fy + 1.0 + 6.0 + 10.0;
    draw_text(
        pm,
        &cx.fonts.regular,
        10.0,
        x0 + 300.0 - rw,
        fcy,
        subtle,
        a,
        &right_txt,
    );
    let full = elide(&cx.fonts.bold, 11.0, &full, 300.0 - rw - 8.0);
    draw_text(pm, &cx.fonts.regular, 11.0, x0, fcy, subtle, a, &full);
}

// ---------------------------------------------------------------- left card

fn todo_row(pm: &mut Pixmap, cx: &Ctx, x: f32, cy: f32, w: f32, checked: bool, text: &str, a: f32) {
    let th = cx.theme;
    let accent = th.c[5];
    let (bx, by) = (x, cy - 6.5);
    if checked {
        fill_rrect(pm, bx, by, 13.0, 13.0, 3.0, rgba(accent, a));
        line(
            pm,
            bx + 3.2,
            by + 6.8,
            bx + 5.6,
            by + 9.4,
            1.5,
            rgba([255, 255, 255], a),
        );
        line(
            pm,
            bx + 5.6,
            by + 9.4,
            bx + 10.0,
            by + 3.8,
            1.5,
            rgba([255, 255, 255], a),
        );
    } else {
        stroke_rrect(
            pm,
            bx + 0.5,
            by + 0.5,
            12.0,
            12.0,
            3.0,
            1.0,
            rgba(th.c[8], a),
        );
    }
    let tx = x + 13.0 + 6.0;
    let t = elide(&cx.fonts.regular, 11.0, text, w - 19.0);
    let col = if checked { th.c[8] } else { th.c[15] };
    let tw = draw_text(pm, &cx.fonts.regular, 11.0, tx, cy, col, a, &t);
    if checked {
        line(pm, tx, cy, tx + tw, cy, 1.0, rgba(th.c[8], a));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_left(
    pm: &mut Pixmap,
    cx: &Ctx,
    p: &CalParams,
    x: f32,
    y: f32,
    h: f32,
    hits: &mut Vec<Hit>,
    out: &mut CalOut,
) {
    let th = cx.theme;
    let cal = cx.cal;
    let a = p.a;
    let floating = cx.cfg.appearance.is_floating();
    let surface = if cx.cfg.appearance.is_notch() {
        appearance::card_bg(cx.cfg.appearance, th.c[0])
    } else {
        lighter(th.c[0])
    };
    if !floating {
        fill_rrect(pm, x, y, CARD_W, h, 24.0, rgba(surface, a));
    }
    stroke_rrect(
        pm,
        x + 0.5,
        y + 0.5,
        CARD_W - 1.0,
        h - 1.0,
        24.0,
        1.0,
        rgba([255, 255, 255], 0.10 * a),
    );

    let title = if cal.left_today { "Today" } else { "Upcoming" };
    bold(pm, cx, 13.0, x + 12.0, y + 12.0 + 8.0, th.c[8], a, title);
    fill_rect(
        pm,
        x + 12.0,
        y + 12.0 + 16.0 + 6.0,
        CARD_W - 24.0,
        1.0,
        rgba([255, 255, 255], 0.09 * a),
    );

    let list_top = y + 41.0;
    let list_h = h - 41.0 - 12.0;
    let inner_w = CARD_W - 24.0;
    let mut cy = list_top - p.left_scroll;
    let mut flat = 0usize;
    let mut content = 0.0f32;
    for (ki, key) in cal.left_keys.iter().enumerate() {
        let text = cal.notes.note_for(key);
        let todos = parse_todos(&text);
        let open = open_count(&todos) > 0;
        // header row (26): dot, date, snippet
        let hy = cy + 13.0;
        if cy >= list_top - 0.5 && cy + 26.0 <= list_top + list_h + 0.5 {
            fill_circle(
                pm,
                x + 12.0 + 2.0,
                hy,
                2.0,
                rgba(if open { th.c[5] } else { th.c[8] }, a),
            );
            let label = match split_key(key) {
                Some((_, m, d)) => format!("{} {}", MONTHS_SHORT[(m as usize).min(11)], d),
                None => key.clone(),
            };
            bold(pm, cx, 11.0, x + 12.0 + 4.0 + 8.0, hy, th.c[15], a, &label);
            let snip = crate::notes::plain_snippet(&text, 40);
            let sx = x + 12.0 + 4.0 + 8.0 + 52.0 + 8.0;
            let snip = elide(&cx.fonts.regular, 11.0, &snip, x + 12.0 + inner_w - sx);
            draw_text(pm, &cx.fonts.regular, 11.0, sx, hy, th.c[8], a, &snip);
            hits.push(Hit {
                x: x + 12.0,
                y: cy,
                w: inner_w,
                h: 26.0,
                act: Act::CalJump(ki as u8),
            });
        }
        cy += 26.0;
        content += 26.0;
        for t in &todos {
            cy += 2.0;
            content += 2.0;
            let ty = cy + 7.0;
            if cy >= list_top - 0.5 && cy + 14.0 <= list_top + list_h + 0.5 {
                todo_row(pm, cx, x + 12.0, ty, inner_w, t.checked, &t.text, a);
                hits.push(Hit {
                    x: x + 12.0 - 4.0,
                    y: cy - 2.0,
                    w: 26.0,
                    h: 18.0,
                    act: Act::CalLeftToggle(flat as u16),
                });
            }
            flat += 1;
            cy += 14.0;
            content += 14.0;
        }
        cy += 8.0;
        content += 8.0;
    }
    out.left_max = (content - 8.0 - list_h).max(0.0);
    out.left_rect = Some((x, y, CARD_W, h));
}

// ---------------------------------------------------------------- note card

#[allow(clippy::too_many_arguments)]
fn draw_note(
    pm: &mut Pixmap,
    cx: &Ctx,
    p: &CalParams,
    x: f32,
    y: f32,
    h: f32,
    hits: &mut Vec<Hit>,
    out: &mut CalOut,
) {
    let th = cx.theme;
    let cal = cx.cal;
    let hover = cx.hover;
    let reveal = p.reveal;
    let a = p.a * reveal.clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let floating = cx.cfg.appearance.is_floating();
    let surface = if cx.cfg.appearance.is_notch() {
        appearance::card_bg(cx.cfg.appearance, th.c[0])
    } else {
        lighter(th.c[0])
    };
    if !floating {
        fill_rrect(pm, x, y, CARD_W, h, 24.0, rgba(surface, a));
    }
    stroke_rrect(
        pm,
        x + 0.5,
        y + 0.5,
        CARD_W - 1.0,
        h - 1.0,
        24.0,
        1.0,
        rgba([255, 255, 255], 0.10 * a),
    );

    // the inner column grows from the card's left edge (QML Scale origin + Translate)
    set_local_transform(
        reveal.max(0.001),
        x + 12.0,
        y + h / 2.0,
        (1.0 - reveal) * -12.0,
    );

    let key = date_key(p.year, p.mon, cal.sel_day.unwrap_or(1));
    let has_note = cal.notes.has_note(&key);
    let text = cal.editor.text();
    let todos = parse_todos(&text);

    // header row
    let hy = y + 12.0 + 13.0;
    let close_x = x + CARD_W - 12.0 - 26.0;
    let xh = hover == Some(Act::CalNoteClose);
    fill_circle(
        pm,
        close_x + 13.0,
        hy,
        13.0,
        rgba([255, 255, 255], if xh { 0.13 } else { 0.06 } * a),
    );
    cross(pm, close_x + 13.0, hy, 4.0, rgba(th.c[8], a));
    hits.push(Hit {
        x: close_x,
        y: hy - 13.0,
        w: 26.0,
        h: 26.0,
        act: Act::CalNoteClose,
    });
    let mut label_right = close_x - 8.0;
    if has_note {
        let dw = text_width(&cx.fonts.regular, 11.0, "Delete");
        let dx = close_x - 8.0 - dw;
        let dh = hover == Some(Act::CalNoteDelete);
        draw_text(
            pm,
            &cx.fonts.regular,
            11.0,
            dx,
            hy,
            if dh { th.c[15] } else { th.c[8] },
            a,
            "Delete",
        );
        hits.push(Hit {
            x: dx - 6.0,
            y: hy - 13.0,
            w: dw + 12.0,
            h: 26.0,
            act: Act::CalNoteDelete,
        });
        label_right = dx - 8.0;
    }
    let full = match cal.sel_day {
        Some(d) => format!(
            "{}, {} {} {}",
            WEEKDAYS_FULL[weekday_sun0(p.year, p.mon, d) as usize],
            d,
            MONTHS_SHORT[p.mon as usize],
            p.year
        ),
        None => String::new(),
    };
    let full = elide(&cx.fonts.bold, 13.0, &full, label_right - (x + 12.0));
    bold(pm, cx, 13.0, x + 12.0, hy, th.c[15], a, &full);

    // subtitle + divider
    let sub = if todos.is_empty() {
        "Note".to_string()
    } else {
        format!("Note · {}/{} todos", open_count(&todos), todos.len())
    };
    draw_text(
        pm,
        &cx.fonts.regular,
        11.0,
        x + 12.0,
        y + 12.0 + 32.0 + 7.0,
        th.c[8],
        a,
        &sub,
    );
    fill_rect(
        pm,
        x + 12.0,
        y + 64.0,
        CARD_W - 24.0,
        1.0,
        rgba([255, 255, 255], 0.09 * a),
    );

    // editor
    let (ex, ey, ew) = (x + 12.0, y + 71.0, EDITOR_W);
    let eh = editor_h(todos.len());
    cal.editor.draw(
        pm,
        &cx.fonts.regular,
        ex,
        ey,
        ew,
        eh,
        p.note_scroll,
        th.c[15],
        th.c[8],
        a,
        cal.caret_on,
        "Write anything…",
    );
    hits.push(Hit {
        x: ex,
        y: ey,
        w: ew,
        h: eh,
        act: Act::CalEditor,
    });
    out.note_view = Some((ex, ey, ew, eh));

    // todo block (first two + "…N more")
    if !todos.is_empty() {
        let total = todo_block_h(todos.len());
        let mut ty = y + h - 12.0 - (total - 6.0);
        for (i, t) in todos.iter().take(2).enumerate() {
            todo_row(pm, cx, ex, ty + 7.0, ew, t.checked, &t.text, a);
            hits.push(Hit {
                x: ex - 4.0,
                y: ty - 2.0,
                w: 26.0,
                h: 18.0,
                act: Act::CalNoteToggle(i as u8),
            });
            ty += 16.0;
        }
        if todos.len() > 2 {
            draw_text(
                pm,
                &cx.fonts.regular,
                10.0,
                ex,
                ty + 6.0,
                th.c[8],
                a,
                &format!("…{} more in note", todos.len() - 2),
            );
        }
    }
    reset_local_transform();
}

#[allow(dead_code)]
fn _unused() -> f32 {
    LINE_H + editor::FONT_PX
}
