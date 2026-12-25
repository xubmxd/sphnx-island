use super::*;

impl Island {
    pub(super) fn draw_timer_compact(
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
        let t = cx.timer;
        let txt = if t.finished {
            "Time's up".to_string()
        } else {
            fmt_clock(cx.timer_rem)
        };
        let tw = ui::width(cx.fonts, &ui::CLOCK, &txt);
        let total = 14.0 + 8.0 + tw;
        let x0 = ix + (iw - total) / 2.0;
        let cy = iy + 20.0;
        let col = if t.finished { th.c[1] } else { th.c[4] };
        clock_icon(pm, x0 + 7.0, cy, 6.0, rgba(col, a));
        ui::draw(pm, cx.fonts, &ui::CLOCK, x0 + 22.0, cy, th.c[15], a, &txt);
        hits.push(Hit {
            x: ix,
            y: iy,
            w: iw,
            h: 40.0,
            act: Act::TimerExpand,
        });
    }

    pub(super) fn draw_timer_expanded(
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
        let t = cx.timer;
        let x0 = ix + 18.0;
        let w = iw - 36.0;
        let red = th.c[1];
        // header
        let hy = iy + 26.0;
        let (title, tcol) = if t.finished {
            ("Time's up", red)
        } else {
            ("Timer", th.c[8])
        };
        draw_text(pm, &cx.fonts.regular, 13.0, x0, hy, tcol, a, title);
        draw_x(pm, x0 + w - 7.0, hy, 4.5, rgba(th.c[8], a));
        hits.push(Hit {
            x: x0 + w - 22.0,
            y: hy - 15.0,
            w: 30.0,
            h: 30.0,
            act: Act::TimerClose,
        });
        // big time
        let big = fmt_clock(cx.timer_rem);
        text_centered(
            pm,
            &cx.fonts.bold,
            40.0,
            ix + iw / 2.0,
            iy + 78.0,
            th.c[15],
            a,
            &big,
        );
        text_centered(
            pm,
            &cx.fonts.bold,
            40.0,
            ix + iw / 2.0 + 0.4,
            iy + 78.0,
            th.c[15],
            if cx.fonts.fake_bold { a } else { 0.0 },
            &big,
        );
        // progress
        let by = iy + 118.0;
        fill_rrect(pm, x0, by, w, 4.0, 2.0, rgba([255, 255, 255], 0.05 * a));
        if t.total > 0 {
            let f = (cx.timer_rem as f32 / t.total as f32).clamp(0.0, 1.0);
            if f > 0.0 {
                fill_rrect(pm, x0, by, (w * f).max(4.0), 4.0, 2.0, rgba(th.c[4], a));
            }
        }
        // buttons
        let bw = (w - 16.0) / 3.0;
        let y = iy + 156.0;
        fill_rrect(pm, x0, y, bw, 36.0, 10.0, rgba([255, 255, 255], 0.05 * a));
        text_centered(
            pm,
            &cx.fonts.regular,
            12.0,
            x0 + bw / 2.0,
            y + 18.0,
            th.c[15],
            a,
            "+1m",
        );
        hits.push(Hit {
            x: x0,
            y,
            w: bw,
            h: 36.0,
            act: Act::TimerAddMin,
        });
        let x1 = x0 + bw + 8.0;
        fill_rrect(pm, x1, y, bw, 36.0, 10.0, rgba(th.c[4], a));
        let lbl = if t.running { "Pause" } else { "Resume" };
        Self::bold(
            pm,
            cx,
            12.0,
            x1 + bw / 2.0 - text_width(&cx.fonts.bold, 12.0, lbl) / 2.0,
            y + 18.0,
            [0, 0, 0],
            a,
            lbl,
        );
        hits.push(Hit {
            x: x1,
            y,
            w: bw,
            h: 36.0,
            act: Act::TimerPause,
        });
        let x2 = x1 + bw + 8.0;
        fill_rrect(pm, x2, y, bw, 36.0, 10.0, rgba(red, 0.15 * a));
        text_centered(
            pm,
            &cx.fonts.regular,
            12.0,
            x2 + bw / 2.0,
            y + 18.0,
            red,
            a,
            "Cancel",
        );
        hits.push(Hit {
            x: x2,
            y,
            w: bw,
            h: 36.0,
            act: Act::TimerCancel,
        });
    }

    pub(super) fn draw_timer_setup(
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
        let t = cx.timer;
        let x0 = ix + 16.0;
        let w = iw - 32.0;
        // title + close
        let ty = iy + 16.0 + 10.0;
        Self::bold(pm, cx, 16.0, x0, ty, th.c[15], a, "Set Timer");
        draw_x(pm, x0 + w - 7.0, ty, 4.5, rgba(th.c[8], a));
        hits.push(Hit {
            x: x0 + w - 22.0,
            y: ty - 15.0,
            w: 30.0,
            h: 30.0,
            act: Act::TimerClose,
        });
        // presets (configurable, 1..6 entries)
        let presets = &cx.cfg.timer_presets;
        let n = presets.len().max(1) as f32;
        let pw = (w - 8.0 * (n - 1.0)) / n;
        let py = iy + 50.0;
        for (i, m) in presets.iter().enumerate() {
            let x = x0 + i as f32 * (pw + 8.0);
            let sel = t.total == *m as i64 * 60;
            fill_rrect(
                pm,
                x,
                py,
                pw,
                34.0,
                10.0,
                if sel {
                    rgba(th.c[4], a)
                } else {
                    rgba([255, 255, 255], 0.05 * a)
                },
            );
            let lbl = format!("{m}m");
            let col = if sel { [0, 0, 0] } else { th.c[15] };
            text_centered(
                pm,
                &cx.fonts.regular,
                12.0,
                x + pw / 2.0,
                py + 17.0,
                col,
                a,
                &lbl,
            );
            hits.push(Hit {
                x,
                y: py,
                w: pw,
                h: 34.0,
                act: Act::TimerPreset(i as u8),
            });
        }
        // custom row
        let ry = iy + 98.0;
        draw_text(
            pm,
            &cx.fonts.regular,
            12.0,
            x0,
            ry + 17.0,
            th.c[8],
            a,
            "Custom",
        );
        let set_x = x0 + w - 46.0;
        let min_x = set_x - 8.0 - 54.0;
        let hr_x = min_x - 8.0 - 54.0;
        for (bx, field, unit, which) in [(hr_x, &t.h, "h", 1u8), (min_x, &t.m, "m", 2u8)] {
            fill_rrect(
                pm,
                bx,
                ry,
                54.0,
                34.0,
                10.0,
                rgba([255, 255, 255], 0.05 * a),
            );
            let focused = t.focus == which;
            if focused {
                stroke_rrect(
                    pm,
                    bx + 0.5,
                    ry + 0.5,
                    53.0,
                    33.0,
                    10.0,
                    1.0,
                    rgba(th.c[4], a),
                );
            }
            let uw = text_width(&cx.fonts.regular, 11.0, unit);
            let content = 16.0 + 3.0 + uw;
            let sx = bx + (54.0 - content) / 2.0;
            let dw = text_width(&cx.fonts.regular, 13.0, field);
            draw_text(
                pm,
                &cx.fonts.regular,
                13.0,
                sx + 16.0 - dw,
                ry + 17.0,
                th.c[15],
                a,
                field,
            );
            if focused {
                line(
                    pm,
                    sx + 17.0,
                    ry + 9.0,
                    sx + 17.0,
                    ry + 25.0,
                    1.2,
                    rgba(th.c[15], a * 0.8),
                );
            }
            draw_text(
                pm,
                &cx.fonts.regular,
                11.0,
                sx + 19.0,
                ry + 17.0,
                th.c[8],
                a,
                unit,
            );
            hits.push(Hit {
                x: bx,
                y: ry,
                w: 54.0,
                h: 34.0,
                act: Act::TimerFocus(which),
            });
        }
        fill_rrect(pm, set_x, ry, 46.0, 34.0, 10.0, rgba(th.c[4], a));
        let sw = text_width(&cx.fonts.bold, 12.0, "Set");
        Self::bold(
            pm,
            cx,
            12.0,
            set_x + 23.0 - sw / 2.0,
            ry + 17.0,
            [0, 0, 0],
            a,
            "Set",
        );
        hits.push(Hit {
            x: set_x,
            y: ry,
            w: 46.0,
            h: 34.0,
            act: Act::TimerSet,
        });
        // start
        let sy = iy + 254.0 - 16.0 - 40.0;
        fill_rrect(pm, x0, sy, w, 40.0, 12.0, rgba(th.c[4], a));
        let lbl = format!("Start {}", fmt_clock(t.total));
        let lw = text_width(&cx.fonts.bold, 14.0, &lbl);
        Self::bold(
            pm,
            cx,
            14.0,
            ix + iw / 2.0 - lw / 2.0,
            sy + 20.0,
            [0, 0, 0],
            a,
            &lbl,
        );
        hits.push(Hit {
            x: x0,
            y: sy,
            w,
            h: 40.0,
            act: Act::TimerStart,
        });
    }
}

pub(super) fn draw_timer_bubble(pm: &mut Pixmap, cx: &Ctx, x: f32, y: f32) {
    let th = cx.theme;
    let t = cx.timer;
    let (mx, my) = (x + 16.0, y + 16.0);
    let bg = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
    fill_circle(pm, mx, my, 16.0, rgba(bg, 1.0));
    stroke_rrect(
        pm,
        x + 0.5,
        y + 0.5,
        31.0,
        31.0,
        15.5,
        1.0,
        rgba([255, 255, 255], 0.08),
    );
    let r = 13.0 - 1.25;
    arc_stroke(pm, mx, my, r, 0.0, 360.0, 2.5, rgba([255, 255, 255], 0.12));
    let prog = if t.total > 0 {
        (cx.timer_rem as f32 / t.total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if prog > 0.0 {
        let col = if t.running { th.c[3] } else { th.c[8] };
        arc_stroke(
            pm,
            mx,
            my,
            r,
            -90.0,
            -90.0 + 360.0 * prog,
            2.5,
            rgba(col, 1.0),
        );
    }
    let fr = r * 0.42;
    clock_icon(pm, mx, my, fr, rgba(th.c[15], 1.0));
}
