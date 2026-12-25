use super::*;

impl Island {
    pub(super) fn draw_expanded(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let Some(n) = cx.latest else { return };
        let th = cx.theme;
        let lay = exp_layout(cx, n);
        let x0 = ix + 22.0;
        let inner_w = CENTER_W - 44.0;
        let cy = iy + 22.0 + 15.0;
        fill_circle(pm, x0 + 15.0, cy, 15.0, rgba(th.c[4], 0.18 * a));
        bell(pm, x0 + 15.0, cy - 1.0, 1.0, rgba(th.c[4], a));
        let app = if n.app.is_empty() {
            "Notification"
        } else {
            n.app.as_str()
        };
        let app = elide(&cx.fonts.bold, 12.0, app, inner_w - 80.0);
        Self::bold(pm, cx, 12.0, x0 + 40.0, cy, th.c[8], a, &app);
        // close button
        let bx = x0 + inner_w - 13.0;
        draw_x(pm, bx, cy, 4.0, rgba(th.c[8], a));
        hits.push(Hit {
            x: bx - 15.0,
            y: cy - 15.0,
            w: 30.0,
            h: 30.0,
            act: Act::Dismiss(n.id),
        });

        let mut y = iy + 22.0 + 30.0 + 10.0 + 10.0;
        for l in &lay.title {
            Self::bold(pm, cx, 16.0, x0, y, th.c[15], a, l);
            y += 20.0;
        }
        if !lay.body.is_empty() {
            y += 10.0 - 4.0;
            for l in &lay.body {
                draw_text(pm, &cx.fonts.regular, 13.0, x0, y, th.c[15], a * 0.78, l);
                y += 17.0;
            }
        }
        hits.push(Hit {
            x: ix,
            y: iy,
            w: CENTER_W,
            h: lay.h,
            act: Act::NotifPill,
        });
    }

    pub(super) fn draw_center(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        ih: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let n = cx.notifs.len();
        let list_top = iy + HEADER_H;
        let view_h = (ih - HEADER_H - 16.0).max(0.0);
        let content_h = list_height(cx);
        let max_scroll = (content_h - view_h).max(0.0);
        self.notif_scroll = self.notif_scroll.clamp(0.0, max_scroll);
        self.notif_scroll_a.set(self.notif_scroll);
        let scroll = self.notif_scroll_a.value().clamp(0.0, max_scroll);

        if n == 0 {
            let mx = ix + CENTER_W / 2.0;
            let my = iy + HEADER_H + (ih - HEADER_H) / 2.0;
            bell(pm, mx, my - 30.0, 2.4, rgba(th.c[8], 0.75 * a));
            text_centered(
                pm,
                &cx.fonts.bold,
                16.0,
                mx,
                my + 18.0,
                th.c[15],
                a,
                "No notifications",
            );
            text_centered(
                pm,
                &cx.fonts.regular,
                12.0,
                mx,
                my + 40.0,
                th.c[8],
                a,
                "You're all caught up!",
            );
        } else {
            let card_x = ix + 16.0;
            let card_w = CENTER_W - 32.0;
            let mut y = list_top - scroll;
            // newest first would differ from original (oldest first); keep original order
            for note in cx.notifs {
                let ch = card_height(cx, note);
                if y + ch > iy && y < iy + ih {
                    draw_card(pm, cx, note, card_x, y, card_w, a);
                    if y > iy + HEADER_H - 20.0 && y + ch < iy + ih {
                        let bx = card_x + card_w - 14.0 - 13.0;
                        let by = y + 14.0 + 16.0;
                        hits.push(Hit {
                            x: bx - 13.0,
                            y: by - 13.0,
                            w: 26.0,
                            h: 26.0,
                            act: Act::Dismiss(note.id),
                        });
                    }
                }
                y += ch + 10.0;
            }
        }

        // header drawn last so scrolled cards slide under it
        // cover for scrolled cards: must fade with the content (alpha `a`), else it stays opaque
        // over the incoming state and pops off when the outgoing content ends
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, ix, iy, CENTER_W, HEADER_H, rgba(cover, a));
        let title = if n > 0 {
            format!("Notifications ({n})")
        } else {
            "Notifications".to_string()
        };
        Self::bold(
            pm,
            cx,
            18.0,
            ix + 16.0,
            iy + 16.0 + 12.0,
            th.c[15],
            a,
            &title,
        );
        if n > 0 {
            let lbl = "Clear All";
            let lw = text_width(&cx.fonts.regular, 12.0, lbl);
            let lx = ix + CENTER_W - 16.0 - lw;
            draw_text(
                pm,
                &cx.fonts.regular,
                12.0,
                lx,
                iy + 16.0 + 12.0,
                th.c[15],
                a,
                lbl,
            );
            hits.push(Hit {
                x: lx - 8.0,
                y: iy + 10.0,
                w: lw + 16.0,
                h: 36.0,
                act: Act::ClearAll,
            });
        }
        fill_rect(
            pm,
            ix + 16.0,
            iy + 16.0 + 24.0 + 14.0,
            CENTER_W - 32.0,
            1.0,
            rgba([255, 255, 255], 0.12 * a),
        );
    }

    /// Volume / brightness OSD: the icon, the value and one fill bar, vertically centred in the
    /// pill. Only the bar carries the level (the icon is a plain glyph: scalloped speaker waves
    /// read as noise at 20 px), and the fill is the tweened `osd` value, 150 ms OutQuad, so the
    /// bar follows a key repeat instead of jumping.
    pub(super) fn draw_osd(&self, pm: &mut Pixmap, cx: &Ctx, ix: f32, iy: f32, iw: f32, ih: f32, a: f32) {
        let th = cx.theme;
        let v = self.osd.value().clamp(0.0, 1.0);
        let cy = iy + ih / 2.0;
        // One 16 px inset on each side (the Notch already has outer padding; Classic has the
        // pill's own 20 px), so the bar gets the width the value no longer needs.
        let pad = crate::appearance::OSD_PAD;
        let icon_x = ix + pad + 10.0;
        let muted = cx.osd_kind == OsdKind::Volume && cx.muted;
        match cx.osd_kind {
            OsdKind::Volume => draw_speaker(pm, icon_x, cy, v, muted, rgba(th.c[15], a)),
            OsdKind::Brightness => draw_sun(pm, icon_x, cy, v, rgba(th.c[15], a)),
        }
        let txt = format!("{}%", (v * 100.0).round() as i32);
        // the label keeps the width of its widest reading, so the bar never shifts as digits change
        let tw = ui::width(cx.fonts, &ui::OSD_VALUE, "100%");
        let vw = ui::width(cx.fonts, &ui::OSD_VALUE, &txt);
        let bx = ix + pad + 20.0 + 12.0;
        // the label is reserved in its widest reading and drawn right-aligned inside that box
        let bw = (ix + iw - pad - tw - bx).max(10.0);
        fill_rrect(pm, bx, cy - 4.0, bw, 8.0, 4.0, rgba(th.c[8], a));
        // a muted sink still shows the level it would play at, in the muted accent
        let fill_col = if muted { th.c[1] } else { th.c[5] };
        if v > 0.0 {
            fill_rrect(
                pm,
                bx,
                cy - 4.0,
                (bw * v).max(8.0),
                8.0,
                4.0,
                rgba(fill_col, a),
            );
        }
        ui::draw(
            pm,
            cx.fonts,
            &ui::OSD_VALUE,
            ix + iw - pad - tw + (tw - vw) / 2.0,
            cy,
            th.c[15],
            a,
            &txt,
        );
    }

    pub(super) fn draw_power(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        text_centered(
            pm,
            &cx.fonts.bold,
            14.0,
            ix + iw / 2.0,
            iy + 23.0,
            th.c[15],
            a,
            "Power",
        );
        let labels = ["Lock", "Sleep", "Restart", "Shut Down"];
        let danger = [false, false, true, true];
        let cy = iy + 84.0;
        for i in 0..4usize {
            let x = ix + iw / 2.0 + (i as f32 - 1.5) * 88.0;
            let p = self.power[i].value().clamp(0.0, 1.0);
            let armed = cx.power_armed == Some(i);
            let scale = 0.8 + 0.35 * p;
            let al = a * (0.6 + 0.4 * p);
            let r = 26.0 * scale;
            let fill = if armed {
                rgba(th.c[1], 0.22 * al)
            } else {
                rgba([255, 255, 255], 0.05 * al)
            };
            fill_circle(pm, x, cy, r, fill);
            if p > 0.002 {
                let bc = if armed {
                    rgba(th.c[1], al)
                } else {
                    rgba([255, 255, 255], 0.1 * p * a)
                };
                stroke_rrect(
                    pm,
                    x - r + 1.0,
                    cy - r + 1.0,
                    2.0 * r - 2.0,
                    2.0 * r - 2.0,
                    r - 1.0,
                    2.0,
                    bc,
                );
            }
            let bg = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
            power_icon(pm, i, x, cy, scale, rgba(th.c[15], al), rgba(bg, al));
            let (lbl, col) = if armed {
                ("Confirm?", th.c[1])
            } else {
                (labels[i], mix_rgb(th.c[8], th.c[15], p))
            };
            text_centered(pm, &cx.fonts.regular, 12.0, x, cy + r + 12.0, col, al, lbl);
            let _ = danger[i];
            hits.push(Hit {
                x: x - 30.0,
                y: cy - 30.0,
                w: 60.0,
                h: 60.0,
                act: Act::PowerItem(i as u8),
            });
        }
    }

    pub(super) fn draw_launcher(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let l = cx.launcher;
        // search pill
        let sx = ix + (iw - 360.0) / 2.0;
        let sy = iy + 20.0;
        let cy = sy + 20.0;
        fill_rrect(
            pm,
            sx,
            sy,
            360.0,
            40.0,
            20.0,
            rgba([255, 255, 255], 0.08 * a),
        );
        stroke_rrect(
            pm,
            sx + 0.5,
            sy + 0.5,
            359.0,
            39.0,
            20.0,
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
        let max_w = 360.0 - 16.0 - 14.0 - 10.0 - 16.0;
        if l.query.is_empty() {
            draw_text(
                pm,
                &cx.fonts.regular,
                14.0,
                tx,
                cy,
                th.c[8],
                a,
                "Search apps...",
            );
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
            let chars: Vec<char> = l.query.chars().collect();
            let cursor = l.edit.cursor.min(chars.len());
            let (start, end) =
                crate::input::visible_range(&chars, cursor, &cx.fonts.regular, 14.0, max_w);
            if let Some((sa, sb)) = l.edit.selection(&l.query) {
                let va = sa.max(start);
                let vb = sb.min(end);
                if vb > va {
                    let sx =
                        tx + crate::input::width_range(&chars, start, va, &cx.fonts.regular, 14.0);
                    let sw = crate::input::width_range(&chars, va, vb, &cx.fonts.regular, 14.0);
                    fill_rect(pm, sx, cy - 8.0, sw, 16.0, rgba(th.c[4], 0.32 * a));
                }
            }
            let shown: String = chars[start..end].iter().collect();
            draw_text(pm, &cx.fonts.regular, 14.0, tx, cy, th.c[15], a, &shown);
            let cx_caret =
                tx + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 14.0);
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

        // carousel
        let n = l.results.len();
        let top = iy + 84.0;
        if n == 0 {
            let msg = if l.query.is_empty() {
                "Type to search • Ctrl+F stars an app"
            } else {
                "No apps found"
            };
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                ix + iw / 2.0,
                top + 40.0,
                th.c[8],
                a,
                msg,
            );
            return;
        }
        let vis = n.min(MAX_VISIBLE);
        let first = l.first_visible();
        let row_w = vis as f32 * 110.0 + (vis as f32 - 1.0) * 12.0;
        let start_x = if l.query.trim().is_empty() {
            ix + 20.0
        } else {
            ix + (iw - row_w) / 2.0
        };
        for k in 0..vis {
            let idx = first + k;
            let app = &l.results[idx];
            let x = start_x + k as f32 * 122.0;
            let cur = idx == l.cur;
            let tile_x = x + 23.0;
            let tile_y = top + 8.0;
            fill_rrect(
                pm,
                tile_x,
                tile_y,
                64.0,
                64.0,
                16.0,
                rgba([255, 255, 255], 0.05 * a),
            );
            match l.icon_for(&app.icon) {
                Some(ic) => draw_art(
                    pm,
                    Some(ic),
                    tile_x + 8.0,
                    tile_y + 8.0,
                    48.0,
                    10.0,
                    a,
                    th.c[8],
                ),
                None => {
                    let letter: String = app
                        .name
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_default();
                    text_centered(
                        pm,
                        &cx.fonts.bold,
                        26.0,
                        tile_x + 32.0,
                        tile_y + 32.0,
                        th.c[8],
                        a,
                        &letter,
                    );
                }
            }
            if cur {
                stroke_rrect(
                    pm,
                    tile_x + 1.0,
                    tile_y + 1.0,
                    62.0,
                    62.0,
                    15.0,
                    2.0,
                    rgba(th.c[4], a),
                );
            }
            if l.is_fav(&app.name) {
                star(pm, tile_x + 54.0, tile_y + 10.0, 5.0, rgba(th.c[3], a));
            }
            let name = elide(&cx.fonts.regular, 12.0, &app.name, 104.0);
            text_centered(
                pm,
                &cx.fonts.regular,
                12.0,
                x + 55.0,
                tile_y + 64.0 + 16.0,
                if cur { th.c[15] } else { th.c[8] },
                a,
                &name,
            );
            hits.push(Hit {
                x,
                y: top,
                w: 110.0,
                h: 116.0,
                act: Act::AppPick(idx as u16),
            });
        }
    }
}
