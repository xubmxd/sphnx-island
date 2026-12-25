use super::*;

impl Island {
    /// Top Bar compact volume + brightness popover: speaker/mute button, volume percentage and
    /// horizontal slider, followed by a sun icon and the brightness slider.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_bar_volume(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        _ih: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let pad = 16.0;
        let v = cx.vol.clamp(0.0, 1.0);
        let muted = cx.muted;
        let icon_x = ix + pad + 11.0;
        let label_x = ix + pad + 32.0;
        let sx = ix + pad + 2.0;
        let sw = (iw - 2.0 * (pad + 2.0)).max(20.0);

        // ---- volume row ----
        let cy1 = iy + 26.0;
        if cx.hover == Some(Act::BarMute) {
            fill_circle(pm, icon_x, cy1, 15.0, rgba([255, 255, 255], 0.09 * a));
        }
        let ic = if muted { th.c[1] } else { th.c[15] };
        draw_speaker(pm, icon_x, cy1, v, muted, rgba(ic, a));
        hits.push(Hit {
            x: ix + pad - 4.0,
            y: iy + 8.0,
            w: 32.0,
            h: 36.0,
            act: Act::BarMute,
        });
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            label_x,
            cy1,
            th.c[15],
            a,
            "Volume",
        );
        let txt = if muted {
            "Muted".to_string()
        } else {
            format!("{}%", (v * 100.0).round() as i32)
        };
        let tw = ui::width(cx.fonts, &ui::ARTIST, &txt);
        ui::draw(
            pm,
            cx.fonts,
            &ui::ARTIST,
            ix + iw - pad - tw,
            cy1,
            if muted { th.c[1] } else { th.c[8] },
            a,
            &txt,
        );
        let sy1 = iy + 50.0;
        fill_rrect(pm, sx, sy1 - 4.0, sw, 8.0, 4.0, rgba(th.c[8], 0.35 * a));
        let fw = sw * v;
        if fw > 0.0 {
            fill_rrect(
                pm,
                sx,
                sy1 - 4.0,
                fw.max(8.0),
                8.0,
                4.0,
                rgba(if muted { th.c[1] } else { th.c[5] }, a),
            );
        }
        fill_circle(pm, sx + fw, sy1, 6.5, rgba([255, 255, 255], a));
        hits.push(Hit {
            x: sx - 4.0,
            y: sy1 - 14.0,
            w: sw + 8.0,
            h: 28.0,
            act: Act::Slider(1),
        });

        // ---- brightness row ----
        let cy2 = iy + 88.0;
        let bright = cx.bright;
        let enabled = bright >= 0.0;
        let bv = if enabled { bright.clamp(0.0, 1.0) } else { 0.0 };
        let sun_col = if enabled { th.c[3] } else { th.c[8] };
        draw_sun(pm, icon_x, cy2, bv, rgba(sun_col, a));
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            label_x,
            cy2,
            if enabled { th.c[15] } else { th.c[8] },
            a,
            "Brightness",
        );
        let btxt = if enabled {
            format!("{}%", (bv * 100.0).round() as i32)
        } else {
            "N/A".to_string()
        };
        let btw = ui::width(cx.fonts, &ui::ARTIST, &btxt);
        ui::draw(
            pm,
            cx.fonts,
            &ui::ARTIST,
            ix + iw - pad - btw,
            cy2,
            th.c[8],
            a,
            &btxt,
        );
        let sy2 = iy + 112.0;
        fill_rrect(pm, sx, sy2 - 4.0, sw, 8.0, 4.0, rgba(th.c[8], 0.35 * a));
        if enabled {
            let bfw = sw * bv;
            if bfw > 0.0 {
                fill_rrect(pm, sx, sy2 - 4.0, bfw.max(8.0), 8.0, 4.0, rgba(th.c[3], a));
            }
            fill_circle(pm, sx + bfw, sy2, 6.5, rgba([255, 255, 255], a));
            hits.push(Hit {
                x: sx - 4.0,
                y: sy2 - 14.0,
                w: sw + 8.0,
                h: 28.0,
                act: Act::Slider(0),
            });
        }
    }

    /// Top Bar compact battery popover: level, charge state/time and pack health.
    pub(super) fn draw_bar_battery(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        ih: f32,
        a: f32,
    ) {
        let th = cx.theme;
        let pad = 16.0;
        let Some(b) = cx.batt else {
            ui::centered(
                pm,
                cx.fonts,
                &ui::TRACK_TITLE,
                ix + iw / 2.0,
                iy + ih / 2.0 - 6.0,
                th.c[15],
                a,
                "No battery",
            );
            return;
        };
        let cy = iy + 26.0;
        crate::bar_ui::battery_icon(pm, ix + pad + 10.0, cy, b.pct, b.charging, th);
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            ix + pad + 30.0,
            cy,
            th.c[15],
            a,
            "Battery",
        );
        let pct = format!("{}%", b.pct);
        let tw = ui::width(cx.fonts, &ui::ARTIST, &pct);
        let pcol = if b.charging { th.c[2] } else { th.c[15] };
        ui::draw(
            pm,
            cx.fonts,
            &ui::ARTIST,
            ix + iw - pad - tw,
            cy,
            pcol,
            a,
            &pct,
        );
        // level track
        let sx = ix + pad + 2.0;
        let sw = (iw - 2.0 * (pad + 2.0)).max(20.0);
        let sy = iy + 52.0;
        fill_rrect(pm, sx, sy - 3.0, sw, 6.0, 3.0, rgba(th.c[8], 0.35 * a));
        let fw = sw * (b.pct.min(100) as f32 / 100.0);
        if fw > 0.0 {
            fill_rrect(
                pm,
                sx,
                sy - 3.0,
                fw.max(6.0),
                6.0,
                3.0,
                rgba(if b.charging { th.c[2] } else { th.c[5] }, a),
            );
        }
        let line1 = if b.charging {
            "Charging".to_string()
        } else if b.pct >= 100 {
            "Full".to_string()
        } else if let Some(mins) = b.mins_left {
            let h = mins / 60;
            let m = mins % 60;
            if h > 0 {
                format!("~{h}h {m:02}m remaining")
            } else {
                format!("~{m}m remaining")
            }
        } else {
            "On battery".to_string()
        };
        ui::draw(
            pm,
            cx.fonts,
            &ui::BAR_SUMMARY,
            ix + pad,
            iy + 72.0,
            th.c[15],
            a,
            &line1,
        );
        let mut line2 = String::new();
        if b.design_wh > 0.0 && b.full_wh > 0.0 {
            let health = ((b.full_wh / b.design_wh) * 100.0).round() as i32;
            line2 = format!("Health {health}%");
        } else if b.health_pct > 0 {
            line2 = format!("Health {}%", b.health_pct);
        }
        if let Some(cycles) = b.cycles {
            if !line2.is_empty() {
                line2.push_str("  ·  ");
            }
            line2.push_str(&format!("{cycles} cycles"));
        }
        if line2.is_empty() {
            line2 = "Battery details".to_string();
        }
        ui::draw(
            pm,
            cx.fonts,
            &ui::BAR_BODY,
            ix + pad,
            iy + 90.0,
            th.c[8],
            a,
            &line2,
        );
    }

    /// Top Bar compact notifications list: newest first, up to four visible rows with wheel
    /// scrolling, per-row dismiss and Clear all in the header.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_bar_notifs(
        &mut self,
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
        let n = cx.notifs.len();
        let view_top = iy + BAR_NOTIF_HEADER;
        let view_h = (ih - BAR_NOTIF_HEADER - 8.0).max(0.0);
        let content_h = n as f32 * BAR_NOTIF_ROW;
        let max_scroll = (content_h - view_h).max(0.0);
        self.notif_scroll = self.notif_scroll.clamp(0.0, max_scroll);
        self.notif_scroll_a.set(self.notif_scroll);
        let scroll = self.notif_scroll_a.value().clamp(0.0, max_scroll);

        if n == 0 {
            bell(
                pm,
                ix + iw / 2.0,
                iy + BAR_NOTIF_HEADER + 26.0,
                1.8,
                rgba(th.c[8], 0.8 * a),
            );
            ui::centered(
                pm,
                cx.fonts,
                &ui::TRACK_TITLE,
                ix + iw / 2.0,
                iy + BAR_NOTIF_HEADER + 58.0,
                th.c[15],
                a,
                "No notifications",
            );
            ui::centered(
                pm,
                cx.fonts,
                &ui::ARTIST,
                ix + iw / 2.0,
                iy + BAR_NOTIF_HEADER + 78.0,
                th.c[8],
                a,
                "You're all caught up",
            );
        } else {
            let card_x = ix + 14.0;
            let card_w = iw - 28.0;
            for (idx, note) in cx.notifs.iter().rev().enumerate() {
                let y = view_top - scroll + idx as f32 * BAR_NOTIF_ROW;
                if y < view_top - 0.5 || y + 50.0 > iy + ih - 6.0 {
                    continue;
                }
                fill_rrect(
                    pm,
                    card_x,
                    y,
                    card_w,
                    50.0,
                    12.0,
                    rgba([255, 255, 255], 0.05 * a),
                );
                let app = if note.app.is_empty() {
                    "Notification"
                } else {
                    note.app.as_str()
                };
                let app = ui::elide_to(cx.fonts, &ui::BAR_APP, app, card_w - 48.0);
                ui::draw(
                    pm,
                    cx.fonts,
                    &ui::BAR_APP,
                    card_x + 12.0,
                    y + 12.0,
                    th.c[8],
                    a,
                    &app,
                );
                let prim = primary_text(note);
                let title = ui::elide_to(cx.fonts, &ui::BAR_SUMMARY, prim, card_w - 48.0);
                ui::draw(
                    pm,
                    cx.fonts,
                    &ui::BAR_SUMMARY,
                    card_x + 12.0,
                    y + 27.0,
                    th.c[15],
                    a,
                    &title,
                );
                if !note.body.is_empty() && note.body != prim {
                    let body = ui::elide_to(cx.fonts, &ui::BAR_BODY, &note.body, card_w - 24.0);
                    ui::draw(
                        pm,
                        cx.fonts,
                        &ui::BAR_BODY,
                        card_x + 12.0,
                        y + 41.0,
                        th.c[8],
                        a,
                        &body,
                    );
                }
                // dismiss button
                let dx = card_x + card_w - 14.0;
                let dy = y + 14.0;
                draw_x(pm, dx, dy, 4.0, rgba(th.c[8], 0.9 * a));
                hits.push(Hit {
                    x: dx - 13.0,
                    y: dy - 13.0,
                    w: 26.0,
                    h: 26.0,
                    act: Act::Dismiss(note.id),
                });
            }
        }

        // header cover (alpha follows content)
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, ix, iy, iw, BAR_NOTIF_HEADER, rgba(cover, a));
        let title = if n > 0 {
            format!("Notifications ({n})")
        } else {
            "Notifications".to_string()
        };
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            ix + 14.0,
            iy + 22.0,
            th.c[15],
            a,
            &title,
        );
        if n > 0 {
            let label = "Clear";
            let cw = ui::width(cx.fonts, &ui::ARTIST, label);
            let x = ix + iw - 14.0 - cw;
            ui::draw(pm, cx.fonts, &ui::ARTIST, x, iy + 22.0, th.c[8], a, label);
            hits.push(Hit {
                x: x - 6.0,
                y: iy + 8.0,
                w: cw + 12.0,
                h: 28.0,
                act: Act::ClearAll,
            });
        }
    }
}
