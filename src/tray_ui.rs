//! Tray drawing: bubbles on the island's left edge, tooltip, themed menu.

use crate::gfx::*;
use crate::island::{Act, Ctx, Hit};
use crate::tray::Status;
use crate::ui::{self, TextStyle};
use tiny_skia::*;

pub const BUBBLE: f32 = 32.0;
pub const SPACING: f32 = 8.0;
pub const MENU_W: f32 = 220.0;

pub struct TrayParams<'a> {
    /// right edge of the bar (island left edge - 10)
    pub right: f32,
    pub cy: f32,
    pub appear: &'a [f32],
    pub tip_a: f32,
    pub tip_idx: usize,
    pub menu_a: f32,
    pub menu_idx: Option<usize>,
    /// logical width of the layer surface (menu clamp)
    pub surf_w: f32,
    /// Top Bar: popups attach flush under the bar as notch-style tabs (square top, rounded bottom)
    pub bar_attached: bool,
}

#[derive(Default)]
pub struct TrayOut {
    pub bar: Option<(f32, f32, f32, f32)>,
    /// lowest y touched by tooltip / menu (row clearing)
    pub bottom: f32,
    /// menu card rect in the same coordinates as the params passed to `draw_popups`
    pub menu: Option<(f32, f32, f32, f32)>,
}

const TIP_TITLE: TextStyle = TextStyle {
    size: 11.0,
    weight: Weight::Bold,
    tracking: 0.0,
};
const TIP_DESC: TextStyle = TextStyle {
    size: 10.0,
    weight: Weight::Regular,
    tracking: 0.0,
};
const MENU_TEXT: TextStyle = TextStyle {
    size: 12.0,
    weight: Weight::Regular,
    tracking: 0.0,
};

pub fn bubble_x(p: &TrayParams, i: usize) -> f32 {
    p.right - BUBBLE - i as f32 * (BUBBLE + SPACING)
}

pub fn draw_bubbles(pm: &mut Pixmap, cx: &Ctx, p: &TrayParams, hits: &mut Vec<Hit>) -> TrayOut {
    let th = cx.theme;
    let items = &cx.tray.items;
    let n = items.len();
    let mut out = TrayOut::default();
    if n == 0 {
        return out;
    }
    let by = p.cy - BUBBLE / 2.0;
    let bar_w = n as f32 * BUBBLE + (n as f32 - 1.0) * SPACING;
    out.bar = Some((p.right - bar_w, by, bar_w, BUBBLE));
    out.bottom = by + BUBBLE;

    for (i, e) in items.iter().enumerate() {
        let t = p.appear.get(i).copied().unwrap_or(1.0);
        let a = t.clamp(0.0, 1.0);
        let bx = bubble_x(p, i);
        let (mx, my) = (bx + BUBBLE / 2.0, p.cy);
        // entrance: fade + grow from 0.5
        let bg = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        set_local_transform(0.5 + 0.5 * t.clamp(0.0, 1.0), mx, my, 0.0);
        fill_circle(pm, mx, my, 16.0, rgba(bg, a));
        let attention = e.status == Status::Attention;
        let (ring, rw) = if attention {
            (rgba(th.c[1], a), 3.0)
        } else {
            (
                rgba(
                    [e.accent[0], e.accent[1], e.accent[2]],
                    a * e.accent[3] as f32 / 255.0,
                ),
                2.5,
            )
        };
        stroke_rrect(
            pm,
            bx + rw / 2.0,
            by + rw / 2.0,
            BUBBLE - rw,
            BUBBLE - rw,
            16.0 - rw / 2.0,
            rw,
            ring,
        );
        match &e.pix {
            Some(px) => {
                if let Some(path) = rrect_path(mx - 9.0, my - 9.0, 18.0, 18.0, 0.0) {
                    let s = 18.0 / px.width() as f32;
                    let mut paint = Paint::default();
                    paint.shader = Pattern::new(
                        px.as_ref(),
                        SpreadMode::Pad,
                        FilterQuality::Bilinear,
                        a,
                        Transform::from_translate(mx - 9.0, my - 9.0).pre_scale(s, s),
                    );
                    paint.anti_alias = true;
                    pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
                }
            }
            None => {
                // fallback glyph while the icon is missing
                let name = if !e.title.is_empty() { &e.title } else { &e.id };
                let letter: String = name
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or("?".into());
                ui::centered(
                    pm,
                    cx.fonts,
                    &TextStyle {
                        size: 13.0,
                        weight: Weight::Bold,
                        tracking: 0.0,
                    },
                    mx,
                    my,
                    th.c[15],
                    a,
                    &letter,
                );
            }
        }
        if attention {
            fill_circle(pm, bx + BUBBLE - 5.0, by + 5.0, 4.5, rgba(th.c[0], a));
            fill_circle(pm, bx + BUBBLE - 5.0, by + 5.0, 3.5, rgba(th.c[1], a));
        }
        reset_local_transform();
        if t > 0.2 {
            hits.push(Hit {
                x: bx,
                y: by,
                w: BUBBLE,
                h: BUBBLE,
                act: Act::TrayItem(i as u8),
            });
        }
    }
    out
}

/// Shape of a tray popup: rounded card in Classic/Notch, or a top-attached notch tab (square top,
/// rounded bottom corners) in the Top Bar.
fn popup_path(x: f32, y: f32, w: f32, h: f32, r: f32, attached: bool) -> Option<Path> {
    if attached {
        crate::appearance::bar_popup_path(x, y, w, h, r)
    } else {
        rrect_path(x, y, w, h, r)
    }
}

fn popup_stroke(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    attached: bool,
    color: Color,
) {
    if !attached {
        stroke_rrect(pm, x, y, w, h, r, 1.0, color);
        return;
    }
    // attached notch popups have no outline; only floating Classic/Notch cards get a hairline
    let _ = (color, r);
}

/// Tooltip and menu only, in the coordinate space of `TrayParams` (the Top Bar passes a
/// vertically translated `cy` so popups render on the separate panel surface).
pub fn draw_popups(pm: &mut Pixmap, cx: &Ctx, p: &TrayParams, hits: &mut Vec<Hit>) -> TrayOut {
    let th = cx.theme;
    let items = &cx.tray.items;
    let n = items.len();
    let mut out = TrayOut::default();
    if n == 0 {
        return out;
    }
    let floating = cx.cfg.appearance.is_floating();
    let by = p.cy - BUBBLE / 2.0;
    let gap = if p.bar_attached { 2.0 } else { 6.0 };

    // ---- tooltip (below the hovered bubble, 200 ms fade) ----
    if p.tip_a > 0.01 && p.tip_idx < n && p.menu_idx.is_none() {
        let e = &items[p.tip_idx];
        let title = if !e.tip_title.is_empty() {
            e.tip_title.clone()
        } else if !e.title.is_empty() {
            e.title.clone()
        } else {
            e.id.clone()
        };
        let desc = e.tip_desc.clone();
        if !title.is_empty() || !desc.is_empty() {
            let tw = ui::width(cx.fonts, &TIP_TITLE, &title);
            let dw = ui::width(cx.fonts, &TIP_DESC, &desc);
            let w = (tw.max(dw) + 20.0).min(220.0);
            let mut h = 12.0;
            if !title.is_empty() {
                h += 14.0;
            }
            if !desc.is_empty() {
                h += 12.0;
            }
            if !title.is_empty() && !desc.is_empty() {
                h += 2.0;
            }
            let mut bx = bubble_x(p, p.tip_idx) + BUBBLE / 2.0 - w / 2.0;
            if p.bar_attached {
                let fx = crate::appearance::bar_shoulder(w, h).0;
                let room = ((p.surf_w - w) / 2.0).max(0.0);
                let margin = (8.0 + fx).min(room).max(0.0);
                bx = bx.clamp(margin, (p.surf_w - w - margin).max(margin));
            } else if floating {
                let margin = crate::appearance::floating_margin(cx.cfg.bar_height);
                bx = bx.clamp(margin, (p.surf_w - w - margin).max(margin));
            }
            let ty = by + BUBBLE + gap;
            let a = p.tip_a.clamp(0.0, 1.0);
            let bg = if floating {
                crate::bar_ui::floating_bg(th)
            } else {
                crate::appearance::surface_bg(cx.cfg.appearance, th.c[0])
            };
            let tr = if p.bar_attached { 10.0 } else { 8.0 };
            if let Some(path) = popup_path(bx, ty, w, h, tr, p.bar_attached) {
                let mut paint = Paint::default();
                paint.set_color(rgba(bg, a));
                paint.anti_alias = true;
                pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
                if floating {
                    let border = crate::bar_ui::mix_col(
                        crate::bar_ui::floating_accent(th),
                        crate::bar_ui::floating_white(th),
                        0.42,
                    );
                    paint.set_color(rgba(border, 0.72 * a));
                    let line = Stroke {
                        width: 1.4,
                        ..Stroke::default()
                    };
                    pm.stroke_path(&path, &paint, &line, tf(), None);
                }
            }
            if !floating {
                popup_stroke(
                    pm,
                    bx + 0.5,
                    ty + if p.bar_attached { 0.0 } else { 0.5 },
                    w - 1.0,
                    h - 1.0,
                    tr,
                    p.bar_attached,
                    rgba([255, 255, 255], 0.12 * a),
                );
            }
            let mut y = ty + 6.0;
            if !title.is_empty() {
                let t = ui::elide_to(cx.fonts, &TIP_TITLE, &title, w - 20.0);
                ui::centered(
                    pm,
                    cx.fonts,
                    &TIP_TITLE,
                    bx + w / 2.0,
                    y + 7.0,
                    th.c[15],
                    a,
                    &t,
                );
                y += 16.0;
            }
            if !desc.is_empty() {
                let d = ui::elide_to(cx.fonts, &TIP_DESC, &desc, w - 20.0);
                ui::centered(
                    pm,
                    cx.fonts,
                    &TIP_DESC,
                    bx + w / 2.0,
                    y + 6.0,
                    th.c[8],
                    a,
                    &d,
                );
            }
            out.bottom = out.bottom.max(ty + h);
        }
    }

    // ---- menu ----
    if let (Some(mi), true) = (p.menu_idx, p.menu_a > 0.01) {
        if mi < n {
            draw_menu(pm, cx, p, mi, by, hits, &mut out);
        }
    }
    out
}


/// Bubbles plus tooltip/menu on one surface (Classic / Notch).
pub fn draw(pm: &mut Pixmap, cx: &Ctx, p: &TrayParams, hits: &mut Vec<Hit>) -> TrayOut {
    let mut out = draw_bubbles(pm, cx, p, hits);
    let pop = draw_popups(pm, cx, p, hits);
    out.bottom = out.bottom.max(pop.bottom);
    out.menu = pop.menu;
    out
}

fn draw_menu(
    pm: &mut Pixmap,
    cx: &Ctx,
    p: &TrayParams,
    mi: usize,
    by: f32,
    hits: &mut Vec<Hit>,
    out: &mut TrayOut,
) {
    let th = cx.theme;
    let t = p.menu_a.clamp(0.0, 1.0);
    let rows = cx.tray.rows();
    let heights: Vec<f32> = rows
        .iter()
        .map(|r| {
            if r.item.separator {
                9.0
            } else if r.depth > 0 {
                30.0
            } else {
                32.0
            }
        })
        .collect();
    let col_h = if rows.is_empty() {
        20.0
    } else {
        heights.iter().sum::<f32>() + 2.0 * (rows.len() as f32 - 1.0)
    };
    let h = col_h + 16.0;
    let bcx = bubble_x(p, mi) + BUBBLE / 2.0;
    let margin = if p.bar_attached {
        let fx = crate::appearance::bar_shoulder(MENU_W, col_h + 16.0).0;
        let room = ((p.surf_w - MENU_W) / 2.0).max(0.0);
        (8.0 + fx).min(room).max(0.0)
    } else if cx.cfg.appearance.is_floating() {
        crate::appearance::floating_margin(cx.cfg.bar_height)
    } else {
        8.0
    };
    let mx = (bcx - MENU_W / 2.0).clamp(margin, (p.surf_w - MENU_W - margin).max(margin));
    let gap = if p.bar_attached { 2.0 } else { 6.0 };
    let my = by + BUBBLE + gap;
    out.menu = Some((mx, my, MENU_W, h));

    // entrance / exit: fade + settle from 0.95, origin top (180 ms OutQuint)
    set_local_transform(0.95 + 0.05 * t, mx + MENU_W / 2.0, my, 0.0);
    let floating = cx.cfg.appearance.is_floating();
    let bg = if floating {
        crate::bar_ui::floating_bg(th)
    } else {
        crate::appearance::surface_bg(cx.cfg.appearance, th.c[0])
    };
    let mr = 12.0;
    if let Some(path) = popup_path(mx, my, MENU_W, h, mr, p.bar_attached) {
        let mut paint = Paint::default();
        paint.set_color(rgba(bg, t));
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
        if floating {
            let border = crate::bar_ui::mix_col(
                crate::bar_ui::floating_accent(th),
                crate::bar_ui::floating_white(th),
                0.42,
            );
            paint.set_color(rgba(border, 0.72 * t));
            let line = Stroke {
                width: 1.4,
                ..Stroke::default()
            };
            pm.stroke_path(&path, &paint, &line, tf(), None);
        }
    }
    if !floating {
        popup_stroke(
            pm,
            mx + 0.5,
            my + if p.bar_attached { 0.0 } else { 0.5 },
            MENU_W - 1.0,
            h - 1.0,
            mr,
            p.bar_attached,
            rgba([255, 255, 255], 0.12 * t),
        );
    }

    if rows.is_empty() {
        let msg = if cx.tray.menu_loading {
            "Loading…"
        } else {
            "No actions"
        };
        ui::centered(
            pm,
            cx.fonts,
            &MENU_TEXT,
            mx + MENU_W / 2.0,
            my + 8.0 + 10.0,
            th.c[8],
            t,
            msg,
        );
    }
    let mut y = my + 8.0;
    for (ri, (row, rh)) in rows.iter().zip(heights.iter()).enumerate() {
        let it = row.item;
        let indent = row.depth as f32 * 12.0;
        let (rx, rw) = (mx + 8.0 + indent, MENU_W - 16.0 - indent);
        if it.separator {
            fill_rect(pm, rx, y + 4.0, rw, 1.0, rgba([255, 255, 255], 0.12 * t));
        } else {
            let hov = cx.hover == Some(Act::TrayMenuItem(ri as u8)) && it.enabled;
            if hov {
                fill_rrect(pm, rx, y, rw, *rh, 8.0, rgba(th.c[4], 0.28 * t));
            }
            let cy = y + rh / 2.0;
            let mut tx = rx + 10.0;
            let mut avail = rw - 20.0;
            if it.check > 0 {
                let col = rgba(if it.enabled { th.c[4] } else { th.c[8] }, t);
                if it.check == 1 && it.checked {
                    line(pm, tx + 1.0, cy, tx + 4.0, cy + 3.5, 1.6, col);
                    line(pm, tx + 4.0, cy + 3.5, tx + 10.0, cy - 4.0, 1.6, col);
                } else {
                    stroke_rrect(pm, tx + 1.0, cy - 5.0, 10.0, 10.0, 5.0, 1.2, col);
                    if it.check == 2 && it.checked {
                        fill_circle(pm, tx + 6.0, cy, 3.0, col);
                    }
                }
                tx += 20.0;
                avail -= 20.0;
            }
            if !it.children.is_empty() {
                avail -= 16.0;
            }
            let label = ui::elide_to(cx.fonts, &MENU_TEXT, &it.label, avail.max(10.0));
            let col = if it.enabled { th.c[15] } else { th.c[8] };
            ui::draw(pm, cx.fonts, &MENU_TEXT, tx, cy, col, t, &label);
            if !it.children.is_empty() {
                let (ccx, ccy) = (rx + rw - 15.0, cy);
                let c = rgba(th.c[8], t);
                if cx.tray.expanded.contains(&it.id) {
                    line(pm, ccx - 4.0, ccy - 2.0, ccx, ccy + 2.0, 1.5, c);
                    line(pm, ccx, ccy + 2.0, ccx + 4.0, ccy - 2.0, 1.5, c);
                } else {
                    line(pm, ccx - 2.0, ccy - 4.0, ccx + 2.0, ccy, 1.5, c);
                    line(pm, ccx + 2.0, ccy, ccx - 2.0, ccy + 4.0, 1.5, c);
                }
            }
            if it.enabled && ri < 250 {
                hits.push(Hit {
                    x: rx,
                    y,
                    w: rw,
                    h: *rh,
                    act: Act::TrayMenuItem(ri as u8),
                });
            }
        }
        y += rh + 2.0;
    }
    reset_local_transform();
    hits.push(Hit {
        x: mx,
        y: my,
        w: MENU_W,
        h,
        act: Act::TrayMenuBg,
    });
    out.bottom = out.bottom.max(my + h);
}
