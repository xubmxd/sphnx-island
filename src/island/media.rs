use super::*;

impl Island {
    pub(super) fn draw_lyrics(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        ih: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let Some(_) = cx.music else { return };
        let th = cx.theme;
        let cy = iy + 20.0;
        draw_art(pm, cx.art, ix + 14.0, cy - 12.0, 24.0, 7.0, a, th.c[8]);
        // paused: the bars settle to the balanced pattern (same as the omni strip), never hidden.
        // The bars keep their size, so the line band is `band` and the row is vertically centred
        // in the content box (which is the whole notch panel at rest, but not when it expands).
        let band = 12.0;
        draw_visualizer(
            pm,
            ix + iw - 14.0 - 16.0,
            iy + ih / 2.0,
            cx.vis_phase,
            self.vis_mix.value(),
            true,
            a,
            th.c[5],
            th.c[8],
            band,
        );
        // text stack between the art and the visualizer (22 px band, 22 px slide)
        let sx = ix + 14.0 + 24.0 + 16.0;
        let sw = iw - (14.0 + 24.0 + 16.0) - (16.0 + 32.0 + 14.0);
        // The line owns the room between the art and the bars and always starts there: centring it
        // in that room left the first glyphs under the 24 px artwork ("the lyrics are on top of the
        // album art"), and a line shorter than the room drifted with every width change. It is
        // left-aligned at `sx` and elided at the room's edge, so it can never reach the bars.
        // Only the *final* width decides the elision (the pill is still growing while a new line
        // slides in), so a row does not re-elide twice during its own open morph.
        let final_iw = crate::appearance::content_width(cx.cfg.appearance, self.w.to);
        let final_sw = final_iw - (14.0 + 24.0 + 16.0) - (16.0 + 32.0 + 14.0);
        let limit = sw.max(final_sw).max(10.0);
        let (ly, la) = (self.lyr_y.value(), self.lyr_a.value());
        let mut line_at = |s: &str, y: f32, al: f32| {
            if s.is_empty() || al <= 0.01 {
                return;
            }
            let t = ui::elide_to(cx.fonts, &ui::LYRIC, s, limit);
            ui::draw(pm, cx.fonts, &ui::LYRIC, sx, y, th.c[15], a * al, &t);
        };
        line_at(&self.lyr_prev, cy - 22.0 * ly, 1.0 - la);
        line_at(&self.lyr_cur, cy + 22.0 * (1.0 - ly), la);
        hits.push(Hit {
            x: ix,
            y: iy,
            w: iw,
            h: 40.0,
            act: Act::MediaToggle,
        });
    }

    pub(super) fn draw_music_compact(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let Some(m) = cx.music else { return };
        let th = cx.theme;
        let cy = iy + 20.0;
        draw_art(pm, cx.art, ix + 14.0, cy - 14.0, 28.0, 7.0, a, th.c[8]);
        let (title, artist) = music_strings(cx);
        let tx = ix + 14.0 + 28.0 + 12.0;
        let tw = (iw - 100.0).min(180.0).max(20.0);
        let t = ui::elide_to(cx.fonts, &ui::TRACK_TITLE, &title, tw);
        let ar = ui::elide_to(cx.fonts, &ui::ARTIST, &artist, tw);
        // title + artist are one two-line group (4 px apart), centered as a unit
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            tx,
            cy - 9.0,
            th.c[15],
            a,
            &t,
        );
        ui::draw(pm, cx.fonts, &ui::ARTIST, tx, cy + 10.0, th.c[8], a, &ar);
        let bx = ix + iw - 14.0 - 10.0;
        icon(
            pm,
            if m.playing { Icon::Pause } else { Icon::Play },
            bx,
            cy,
            20.0,
            rgba(th.c[15], a),
        );
        hits.push(Hit {
            x: bx - 16.0,
            y: cy - 16.0,
            w: 32.0,
            h: 32.0,
            act: Act::PlayPause,
        });
        hits.push(Hit {
            x: ix,
            y: iy,
            w: iw,
            h: 40.0,
            act: Act::MediaToggle,
        });
    }

    /// Music visualizer pill: nothing but cava's bar heights. Each bar is one FFT band of the
    /// audio actually playing on the default sink (`vis.rs`), so this is a real spectrum, not a
    /// decoration; silence reads as a row of dots instead of hiding the pill.
    ///
    /// `iw/ih` are the bare row in either appearance. The Notch does not inset this state, so the
    /// panel stays 190 x 44; draw in the panel rect so the bars use the full pill height.
    pub(super) fn draw_visualizer_pill(
        &self,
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
        let cy = iy + ih / 2.0;
        // 8 px top/bottom margin at the settled 44 px height. While the pill morphs, the band
        // shrinks with it and the bars are skipped once it is too short for a 3 px dot: a bar
        // painted past the island box would survive, since the clip only covers that box.
        let band = ih - 16.0;
        let span = (crate::vis::BARS - 1) as f32 * (VIS_BAR_W + VIS_BAR_GAP) + VIS_BAR_W;
        // Centered in the pill itself: Classic's pill is exactly the row plus the 16 px padding, so
        // this is that padding to the pixel; the Notch's pill is the same row, nothing to keep.
        let x0 = ix + (iw - span) / 2.0;
        if band >= 4.0 && span + 2.0 * VIS_PAD <= iw {
            for (i, v) in cx.vis.bars.iter().enumerate() {
                let f = *v as f32 / crate::vis::MAX as f32;
                let bhh = 3.0 + (band - 3.0) * f;
                let x = x0 + i as f32 * (VIS_BAR_W + VIS_BAR_GAP);
                // silence still reads as a floor of dots instead of an empty pill
                let col = if *v == 0 {
                    rgba(th.c[8], 0.75 * a)
                } else {
                    rgba(th.c[5], a)
                };
                fill_rrect(pm, x, cy - bhh / 2.0, VIS_BAR_W, bhh, VIS_BAR_W / 2.0, col);
            }
        }
        hits.push(Hit {
            x: ix,
            y: iy,
            w: iw,
            h: ih,
            act: Act::MediaToggle,
        });
    }

    pub(super) fn draw_player(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let Some(m) = cx.music else { return };
        let th = cx.theme;
        let x0 = ix + 20.0;
        let w = iw - 40.0;
        // The player content is 117 px tall inside a 165 px area. This 17 px top inset balances
        // the remaining space below the transport row and lifts the block out of the visual gap.
        let top = iy + crate::appearance::PLAYER_TOP;

        // header: 60x60 artwork (radius 10), 16 px gap, title/artist group, 32x22 visualizer
        draw_art(pm, cx.art, x0, top, 60.0, 10.0, a, th.c[8]);
        let (title, artist) = music_strings(cx);
        let tx = x0 + 60.0 + 16.0;
        let tw = (w - 60.0 - 16.0 - 32.0 - 16.0).max(20.0);
        let t = ui::elide_to(cx.fonts, &ui::TRACK_TITLE, &title, tw);
        let ar = ui::elide_to(cx.fonts, &ui::ARTIST, &artist, tw);
        // two-line group (19 + 4 + 17) centered in the 60 px header as one unit
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            tx,
            top + 19.5,
            th.c[15],
            a,
            &t,
        );
        ui::draw(pm, cx.fonts, &ui::ARTIST, tx, top + 41.5, th.c[8], a, &ar);
        draw_visualizer(
            pm,
            x0 + w - 16.0,
            top + 30.0,
            cx.vis_phase,
            self.vis_mix.value(),
            false,
            a,
            th.c[5],
            th.c[8],
            32.0,
        );

        // progress row (16 px): 12 px labels, 6 px track, 12 px insets
        let py = top + 60.0 + 6.5 + 8.0;
        let len_s = (m.length_us.max(0) as f64) / 1e6;
        let pos_s = cx.pos_s.clamp(
            0.0,
            if len_s > 0.0 {
                len_s
            } else {
                cx.pos_s.max(0.0)
            },
        );
        let (ts, te) = (fmt_time(pos_s), fmt_time(len_s));
        let tsw = ui::width(cx.fonts, &ui::TIMELINE, &ts);
        let tew = ui::width(cx.fonts, &ui::TIMELINE, &te);
        ui::draw(pm, cx.fonts, &ui::TIMELINE, x0, py, th.c[8], a, &ts);
        ui::draw(
            pm,
            cx.fonts,
            &ui::TIMELINE,
            x0 + w - tew,
            py,
            th.c[8],
            a,
            &te,
        );
        let bx = x0 + tsw + 12.0;
        let bw = (w - tsw - tew - 24.0).max(10.0);
        fill_rrect(pm, bx, py - 3.0, bw, 6.0, 3.0, rgba(th.c[8], 0.2 * a));
        let live = if len_s > 0.0 {
            (pos_s / len_s).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        // while scrubbing the fill follows the finger instead of the playback position
        let frac = cx.seek_preview.unwrap_or(live).clamp(0.0, 1.0);
        fill_rrect(
            pm,
            bx,
            py - 3.0,
            (bw * frac).max(if frac > 0.0 { 6.0 } else { 0.0 }),
            6.0,
            3.0,
            rgba(th.c[4], a),
        );
        if cx.seek_preview.is_some() {
            // 12 px scrub handle, only while dragging (QML `progressTrack.dragging`)
            fill_circle(pm, bx + bw * frac, py, 6.0, rgba(th.c[4], a));
        }
        if m.can_seek && len_s > 0.0 {
            // the hit rect is the track itself, taller than the 6 px bar so it is easy to grab
            hits.push(Hit {
                x: bx,
                y: py - 12.0,
                w: bw,
                h: 24.0,
                act: Act::SeekBar,
            });
        }

        // transport row (36 px): 28 px boxes, 50 px apart, press feedback scale 0.8
        let cy = top + 60.0 + 6.5 + 16.0 + 6.5 + 18.0;
        let mx = ix + iw / 2.0;
        let step = 28.0 + 50.0;
        let dim = |ok: bool| if ok { a } else { a * 0.3 };
        let col = |ok: bool| rgba(th.c[15], dim(ok));
        let kinds = [
            (Ctl::Prev, mx - step, m.can_prev, Act::Prev, 0usize),
            (
                if m.playing { Ctl::Pause } else { Ctl::Play },
                mx,
                m.can_control,
                Act::PlayPause,
                1usize,
            ),
            (Ctl::Next, mx + step, m.can_next, Act::Next, 2usize),
        ];
        for (kind, x, ok, act, i) in kinds {
            ctl_icon(pm, kind, x, cy, self.ctl_scale[i].value(), col(ok));
            if ok {
                // hit target is larger than the 28 px visual box
                hits.push(Hit {
                    x: x - 22.0,
                    y: cy - 20.0,
                    w: 44.0,
                    h: 40.0,
                    act,
                });
            }
        }
        // favorite / like toggle at the right of the transport row (local list, works for any
        // MPRIS source: music players and video players alike)
        let like_x = mx + 2.0 * step;
        let like_col = if cx.liked {
            rgba(th.c[5], a)
        } else {
            rgba(th.c[8], a)
        };
        heart(
            pm,
            like_x,
            cy,
            20.0 * self.ctl_scale[3].value(),
            cx.liked,
            like_col,
        );
        hits.push(Hit {
            x: like_x - 22.0,
            y: cy - 20.0,
            w: 44.0,
            h: 40.0,
            act: Act::Like,
        });
        hits.push(Hit {
            x: ix,
            y: iy,
            w: iw,
            h: 165.0,
            act: Act::MediaToggle,
        });
    }
}

/// Tide visualizer: 5 bars, 3 px wide with 3 px gaps. Expanded 6..22 px, compact 5..16 px.
/// While playing the bars follow staggered phase offsets (deterministic, no randomness);
/// `mix` (0 paused .. 1 playing, animated by the island) blends to the balanced paused pattern.
/// `band` caps the tallest bar: a row inside a pill uses the pill's inner height.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_visualizer(
    pm: &mut Pixmap,
    cx: f32,
    cy: f32,
    phase: f32,
    mix: f32,
    compact: bool,
    a: f32,
    active: [u8; 3],
    idle: [u8; 3],
    band: f32,
) {
    const OMEGA: [f32; 5] = [9.0, 11.5, 8.0, 12.5, 10.0];
    const PHASE: [f32; 5] = [0.0, 1.3, 2.6, 0.7, 1.9];
    const PAUSED: [f32; 5] = [0.35, 0.65, 1.0, 0.65, 0.35];
    let (min, max) = if compact { (5.0, 16.0) } else { (6.0, 22.0) };
    let max = (max as f32).min((band as f32).max(min as f32));
    let t = phase / 4.0; // seconds
    let mix = mix.clamp(0.0, 1.0);
    let x0 = cx - 13.5;
    for i in 0..5 {
        let w = 0.7 * (OMEGA[i] * t + PHASE[i]).sin()
            + 0.3 * (OMEGA[i] * 1.7 * t + PHASE[i] * 2.0).sin();
        let wave = (0.5 + 0.5 * w).clamp(0.0, 1.0);
        let f = PAUSED[i] + (wave - PAUSED[i]) * mix;
        let h = min + (max - min) * f;
        let col = [
            (idle[0] as f32 + (active[0] as f32 - idle[0] as f32) * mix) as u8,
            (idle[1] as f32 + (active[1] as f32 - idle[1] as f32) * mix) as u8,
            (idle[2] as f32 + (active[2] as f32 - idle[2] as f32) * mix) as u8,
        ];
        fill_rrect(
            pm,
            x0 + i as f32 * 6.0,
            cy - h / 2.0,
            3.0,
            h,
            1.5,
            rgba(col, a),
        );
    }
}
