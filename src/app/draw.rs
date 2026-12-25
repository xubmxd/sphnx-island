use crate::*;

impl App {
    pub(crate) fn redraw(&mut self) {
        // A request in the middle of a frame period only marks the frame dirty; the draw happens
        // from `pump_frame`, once the compositor is ready for it.
        self.dirty = true;
        self.pump_frame();
    }
    /// Draw one frame if the compositor is ready for it. Called from input/bus paths (via
    /// `redraw`) and again when the compositor reports the previous frame was presented
    /// (`frame`) or a buffer came back (`release`): either event can be the last one of a frame
    /// period, so both must be able to start the next frame. Gating on `frame_pending` keeps one
    /// draw per frame period (a bus event used to paint a second, redundant frame inside the
    /// same period, which is what made the pacing jitter). Startup draws directly: the first
    /// callback has not been serviced yet, so there is no frame to wait for.
    pub(crate) fn pump_frame(&mut self) {
        let cb_dt = self.cb_dt.take();
        if !frame_ready(
            self.got_callback,
            self.frame_pending,
            self.dirty,
            self.busy(),
        ) {
            return;
        }
        self.cb_dt = cb_dt;
        self.draw();
    }
    pub(crate) fn draw(&mut self) {
        if !self.prof.on {
            self.draw_inner();
        } else {
            let t0 = Instant::now();
            self.draw_inner();
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            self.prof.record(t0, ms);
        }
        if matches!(self.appearance_state, AppearanceState::Handoff)
            && self.layer_geometry_matches(self.cfg.appearance, self.cfg.bar_height)
        {
            // The target surface has committed its first frame under the frozen final overlay
            // frame; now the overlay can be cleared and shrunk without any visible gap.
            self.hide_overlay_panel();
            self.appearance_state = AppearanceState::Idle;
        }
    }
    pub(crate) fn draw_inner(&mut self) {
        let t = Instant::now();
        let dt = match self.cb_dt.take() {
            Some(d) => d,
            None => match self.last_frame {
                Some(l) => t.duration_since(l).as_secs_f32().min(0.05),
                None => 1.0 / 60.0,
            },
        } * self.anim_speed;
        if self.preset_overlay.as_ref().is_some_and(|o| o.ready) {
            self.last_frame = Some(t);
            self.draw_preset_overlay(dt);
            return;
        }
        if !self.configured {
            return;
        }
        self.last_frame = Some(t);
        if self.cfg.appearance.is_bar() {
            self.draw_inner_bar(t, dt);
            return;
        }

        let pos_s = self.est_pos_us() as f64 / 1e6;
        // cava is a continuous audio capture + FFT: run it only while the pill is on screen.
        self.sync_vis();
        if self.island.state == St::AppLauncher {
            self.launcher.ensure_icons();
        }
        {
            let cx = Ctx {
                fonts: &self.fonts,
                theme: &self.theme,
                cfg: &self.cfg,
                ws_ids: &self.hypr.ids,
                ws_active: self.hypr.active,
                ws_name: &self.hypr.active_name,
                now: self.now,
                batt: self.batt.as_ref(),
                notifs: &self.store.list,
                latest: self.store.latest.as_ref(),
                music: self.music.as_ref(),
                liked: self.track_liked(),
                art: self.art.as_ref(),
                pos_s,
                seek_preview: self.seek_drag.map(|d| d.2),
                vis_phase: self.start.elapsed().as_secs_f32() * 4.0,
                osd_kind: self.osd_kind,
                osd_value: self.osd_value,
                muted: self.muted,
                power_idx: self.power_idx,
                power_armed: self.power_armed,
                launcher: &self.launcher,
                wall: &self.wall,
                gif: &self.gif,
                cal: &self.cal,
                lyrics: &self.lyrics,
                vis: &self.vis,
                tray: &self.tray,
                tray_hover: self.tray_hover,
                hover: self.hover_act,
                timer: &self.timer,
                timer_rem: self.timer.remaining_now(),
                dash: &self.dash,
                bright: self.bright,
                vol: self.vol,
            };
            // measure a *settled* island once, with the pixel snapping the static frame will use:
            // `targets()` renders a static frame for the notification height and a snapping flip
            // half a pixel later re-measures it, which snaps the notification pill one pixel
            if self.island.settled() {
                gfx::set_snap(true);
            }
            if self.snap_island_on_draw {
                self.snap_island_on_draw = false;
                self.island.snap_to_target(&cx);
            } else {
                self.island.retarget(&cx);
            }
            self.island.step(dt);
            gfx::set_snap(
                !(self.island.morphing()
                    || (self.island.state == St::Wallpaper && self.wall.animating())
                    || (self.island.state == St::GifPicker && self.gif.animating())),
            );
            // clear only the rows that may hold old pixels (last 3 frames: triple buffering)
            let cur_rows = self.full_frame_rows();
            self.row_hist = [self.row_hist[1], self.row_hist[2], cur_rows];
            let rows = *self.row_hist.iter().max().unwrap();
            let pw = self.pixmap.width();
            let rows_p =
                (((rows as f32) * gfx::gscale()).ceil() as u32 + 1).min(self.pixmap.height());
            let n = (rows_p * pw * 4) as usize;
            self.pixmap.data_mut()[..n].fill(0);
            self.hits = self.island.render(&mut self.pixmap, &cx);
        }
        // layout changes under a stationary pointer (view switch, IPC) still update the shape
        self.update_cursor(false);
        if !self.island.animating() {
            self.last_frame = None;
            self.frame_cb_ms = None;
            self.cb_dt = None;
        }

        // input region follows the island rect; everything else click-through
        let sw = self.surf_w;
        let preset = self.cfg.appearance;
        let rect = self.island.rect();
        // the Curved Notch shoulders are part of the panel, so they take clicks too
        let flare = self.island.appearance_flare(rect.2, rect.3) * appearance::scale(preset);
        let (x, y, w, h) = appearance::to_screen_rect(preset, rect, sw);
        if let Ok(region) = Region::new(&self.compositor) {
            let x0 = (x - flare).max(0.0);
            let x1 = (x + w + flare).min(sw);
            region.add(
                x0.floor() as i32,
                y.floor() as i32,
                (x1 - x0).ceil() as i32 + 1,
                h.ceil() as i32 + 1,
            );
            if let Some(r) = self.island.timer_bubble {
                let (bx, by, bw, bh) = appearance::to_screen_rect(preset, r, sw);
                region.add(
                    bx.floor() as i32,
                    by.floor() as i32,
                    bw.ceil() as i32 + 1,
                    bh.ceil() as i32 + 1,
                );
            }
            if let Some(r) = self.island.update_bubble {
                let (bx, by, bw, bh) = appearance::to_screen_rect(preset, r, sw);
                region.add(
                    bx.floor() as i32,
                    by.floor() as i32,
                    bw.ceil() as i32 + 1,
                    bh.ceil() as i32 + 1,
                );
            }
            if let Some(r) = self.island.tray_bar {
                let (bx, by, bw, bh) = appearance::to_screen_rect(preset, r, sw);
                region.add(
                    bx.floor() as i32,
                    by.floor() as i32,
                    bw.ceil() as i32 + 1,
                    bh.ceil() as i32 + 1,
                );
            }
            if self.island.tray_menu_visible() {
                // an open menu catches clicks everywhere (click outside closes it)
                region.add(0, 0, self.surf_w.ceil() as i32, self.surf_h.ceil() as i32);
            }
            self.layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }

        let (sw, sh) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        let (buffer, canvas) = self
            .pool
            .create_buffer(sw, sh, sw * 4, wl_shm::Format::Argb8888)
            .expect("create buffer");
        // tiny-skia: RGBA premultiplied. wl_shm Argb8888 (LE): B G R A.
        let rows = *self.row_hist.iter().max().unwrap();
        let rows = (((rows as f32) * gfx::gscale()).ceil() as u32 + 1).min(sh as u32);
        let n = (rows * sw as u32 * 4) as usize;
        let (dst, src) = (&mut canvas[..n], &self.pixmap.data()[..n]);
        copy_swizzled(dst, src);
        // Rows past the damaged band are not repainted by a damage-driven compositor, but a full
        // surface repaint (cursor, screenshot, another layer) samples the *whole* buffer, and the
        // pool hands back slots that still hold an older frame. Without this, closing a tall panel
        // left a slice of its content on screen (old bytes sampled below the damage).
        canvas[n..].fill(0);
        let surf = self.layer.wl_surface().clone();
        // damage = where this frame can differ from the last committed one:
        // union of this and the previous frame's horizontal extent (less to upload / composite)
        // Vertical damage covers the last frames' rows, so a narrow band is only kept while the
        // bands of this and the previous frame overlap; otherwise the rows outside them would
        // never be cleared (the band above a popup that closed stays on screen).
        let gs = gfx::gscale();
        let cur = self.damage_x();
        let (dx0, dx1) = match self.prev_dmg {
            Some((p0, p1)) if p0 < cur.1 && cur.0 < p1 => (cur.0.min(p0), cur.1.max(p1)),
            _ => (0.0, self.surf_w),
        };
        self.prev_dmg = Some(cur);
        let px0 = ((dx0 * gs).floor() as i32).clamp(0, sw);
        let px1 = ((dx1 * gs).ceil() as i32).clamp(px0, sw);
        surf.damage_buffer(px0, 0, (px1 - px0).max(1), rows as i32);
        // Ask for the next frame callback *before* committing: a callback requested after the
        // commit is not served by this frame, and an idle island then never commits again, so
        // the redraw loop would wait forever for a callback that needs a new frame to exist.
        if !self.frame_pending {
            self.request_frame();
        }
        buffer.attach_to(&surf).expect("attach");
        self.layer.commit();
        self.dirty = false;

        self.ensure_dash_anim();
        if self.vis_active() && !self.vis_scheduled {
            self.vis_scheduled = true;
            self.schedule(16, TimerEv::Vis);
        }
    }
    /// Top Bar frame: renders the fixed bar strip on `self.layer` and (when needed) the
    /// dropdown/popup panel on `self.panel_layer`. The bar surface never resizes after its initial
    /// configure, so opening/closing panels cannot trigger a compositor layer-resize animation or
    /// flex the top bar.
    pub(crate) fn draw_inner_bar(&mut self, _t: Instant, dt: f32) {
        let pos_s = self.est_pos_us() as f64 / 1e6;
        self.sync_vis();
        if self.island.state == St::AppLauncher {
            self.launcher.ensure_icons();
        }
        let mut panel_commit = false;
        let mut shrink_after = false;
        {
            let cx = Ctx {
                fonts: &self.fonts,
                theme: &self.theme,
                cfg: &self.cfg,
                ws_ids: &self.hypr.ids,
                ws_active: self.hypr.active,
                ws_name: &self.hypr.active_name,
                now: self.now,
                batt: self.batt.as_ref(),
                notifs: &self.store.list,
                latest: self.store.latest.as_ref(),
                music: self.music.as_ref(),
                liked: self.track_liked(),
                art: self.art.as_ref(),
                pos_s,
                seek_preview: self.seek_drag.map(|d| d.2),
                vis_phase: self.start.elapsed().as_secs_f32() * 4.0,
                osd_kind: self.osd_kind,
                osd_value: self.osd_value,
                muted: self.muted,
                power_idx: self.power_idx,
                power_armed: self.power_armed,
                launcher: &self.launcher,
                wall: &self.wall,
                gif: &self.gif,
                cal: &self.cal,
                lyrics: &self.lyrics,
                vis: &self.vis,
                tray: &self.tray,
                tray_hover: self.tray_hover,
                hover: self.hover_act,
                timer: &self.timer,
                timer_rem: self.timer.remaining_now(),
                dash: &self.dash,
                bright: self.bright,
                vol: self.vol,
            };
            if self.island.settled() {
                gfx::set_snap(true);
            }
            if self.snap_island_on_draw {
                self.snap_island_on_draw = false;
                self.island.snap_to_target(&cx);
            } else {
                self.island.retarget(&cx);
            }
            self.island.step(dt);
            gfx::set_snap(
                !(self.island.morphing()
                    || (self.island.state == St::Wallpaper && self.wall.animating())
                    || (self.island.state == St::GifPicker && self.gif.animating())),
            );

            // Panel surface height: hidden 1 px at idle, grows for a dropdown / tray menu and
            // shrinks back only after a completely transparent frame has been committed.
            if self.panel_configured {
                let panel_vis = self.island.bar_panel_visible();
                let popup_vis = self.island.tray_popup_visible();
                let mut need = 1.0f32;
                if panel_vis || popup_vis {
                    if panel_vis {
                        need = need.max(self.island.bar_panel_target_bottom() + 2.0);
                    }
                    if popup_vis {
                        need = need.max(self.island.tray_popup_bottom + 2.0);
                    }
                    // grow-only while something below the bar is visible
                    need = need.max(self.panel_h);
                }
                let want = need.ceil().max(1.0);
                if (want - self.panel_h).abs() > 0.5 {
                    let shrinking = want < self.panel_h;
                    if !shrinking || (self.panel_blank && !panel_vis && !popup_vis) {
                        self.panel_layer.set_size(0, want as u32);
                        self.panel_layer.commit();
                        self.panel_configured = false;
                        self.panel_blank = false;
                    }
                }
            }

            // Bar strip (fixed 36 px tall surface).
            self.pixmap.data_mut().fill(0);
            let bar_hits = self.island.render_bar_strip(&mut self.pixmap, &cx);

            // Dropdown panel + tray popups on the panel surface.
            let mut panel_hits = Vec::new();
            if self.panel_configured {
                let active_content = self.island.bar_panel_visible()
                    || self.island.tray_popup_visible()
                    || self.island.tray_popup_bottom > 0.0
                    || !self.panel_blank;
                if active_content {
                    if let Some(ppm) = self.panel_pixmap.as_ref() {
                        let (ppw, pph) = (ppm.width(), ppm.height());
                        if self.mask_size != (ppw, pph) {
                            self.island.resize_mask(ppw, pph);
                            self.mask_size = (ppw, pph);
                        }
                    }
                    let mut became_blank = false;
                    if let Some(ppm) = self.panel_pixmap.as_mut() {
                        ppm.data_mut().fill(0);
                        let mut ph =
                            self.island
                                .render_bar_panel(ppm, &cx, self.panel_w, self.panel_h);
                        let off = self.cfg.bar_height;
                        for h in &mut ph {
                            h.y += off;
                        }
                        panel_hits = ph;
                        panel_commit = true;
                        if let Some(r) = self.island.left_rect.as_mut() {
                            r.1 += off;
                        }
                        if let Some(r) = self.island.note_view.as_mut() {
                            r.1 += off;
                        }
                        became_blank = !self.island.bar_panel_visible()
                            && self.island.tray_popup_bottom <= 0.0;
                        self.panel_blank = became_blank;
                    }
                    if became_blank && self.panel_h > 1.0 {
                        shrink_after = true;
                    }
                }
            }
            panel_hits.extend(bar_hits);
            self.hits = panel_hits;
        }
        self.update_cursor(false);
        if !self.island.animating() {
            self.last_frame = None;
            self.frame_cb_ms = None;
            self.cb_dt = None;
        }

        // Input regions: the bar strip captures clicks on the bar (the Floating Bar trims the
        // transparent side margins, following the Bar <-> Floating morph); the panel surface
        // only captures its visible panel card and tray menu.
        let floating = self.island.bar_floating() > 0.5;
        if let Ok(region) = Region::new(&self.compositor) {
            let bar_h = self.cfg.bar_height;
            let margin = (appearance::floating_margin(bar_h) * self.island.bar_floating()).floor();
            region.add(
                margin as i32,
                0,
                (self.surf_w - 2.0 * margin).ceil() as i32,
                bar_h.ceil() as i32,
            );
            self.layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }
        if let Ok(region) = Region::new(&self.compositor) {
            if self.island.bar_panel_visible() {
                let (x, y, w, h) = self.island.bar_panel_rect_for(self.panel_w);
                let flank = if floating {
                    0.0
                } else {
                    appearance::bar_shoulder(w, h).0
                };
                if floating {
                    region.add(
                        x.floor() as i32,
                        y.floor() as i32,
                        w.ceil() as i32 + 1,
                        h.ceil() as i32 + 1,
                    );
                } else if self.island.bar_panel_left_flush() {
                    region.add(
                        0,
                        y.floor() as i32,
                        (x + w + flank).ceil() as i32 + 1,
                        h.ceil() as i32 + 1,
                    );
                } else if self.island.bar_panel_right_flush() {
                    let x0 = (x - flank).max(0.0);
                    region.add(
                        x0.floor() as i32,
                        y.floor() as i32,
                        (self.panel_w - x0).ceil() as i32 + 1,
                        h.ceil() as i32 + 1,
                    );
                } else {
                    region.add(
                        (x - flank).floor() as i32,
                        y.floor() as i32,
                        (w + 2.0 * flank).ceil() as i32 + 1,
                        h.ceil() as i32 + 1,
                    );
                }
            }
            if let Some((x, y, w, h)) = self.island.tray_menu_rect {
                let flank = if floating {
                    0.0
                } else {
                    appearance::bar_shoulder(w, h).0
                };
                region.add(
                    (x - flank).floor() as i32,
                    y.floor() as i32,
                    (w + 2.0 * flank).ceil() as i32 + 1,
                    h.ceil() as i32 + 1,
                );
            }
            self.panel_layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }

        // Commit the bar strip.
        let (bw, bh) = (self.pixmap.width() as i32, self.pixmap.height() as i32);
        if let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(bw, bh, bw * 4, wl_shm::Format::Argb8888)
        {
            let n = (bw as usize) * (bh as usize) * 4;
            let (dst, src) = (&mut canvas[..n], &self.pixmap.data()[..n]);
            copy_swizzled(dst, src);
            let surf = self.layer.wl_surface().clone();
            surf.damage_buffer(0, 0, bw, bh);
            if !self.frame_pending {
                self.request_frame();
            }
            let _ = buffer.attach_to(&surf);
            self.layer.commit();
        }

        // Commit the panel surface when it was rendered (or cleared to transparent).
        if panel_commit {
            let pw = self
                .panel_pixmap
                .as_ref()
                .map(|p| p.width() as i32)
                .unwrap_or(0);
            let ph = self
                .panel_pixmap
                .as_ref()
                .map(|p| p.height() as i32)
                .unwrap_or(0);
            if pw > 0 && ph > 0 {
                if let (Some(pool), Some(ppm)) =
                    (self.panel_pool.as_mut(), self.panel_pixmap.as_ref())
                {
                    if let Ok((buffer, canvas)) =
                        pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
                    {
                        let n = (pw as usize) * (ph as usize) * 4;
                        let (dst, src) = (&mut canvas[..n], &ppm.data()[..n]);
                        copy_swizzled(dst, src);
                        let surf = self.panel_layer.wl_surface().clone();
                        let gs = gfx::gscale();
                        let sw_log = self.panel_w;
                        let (mut x0, mut x1) = if self.island.bar_panel_visible() {
                            let (rx, _, rw, rh) = self.island.bar_panel_rect_for(self.panel_w);
                            if floating {
                                (rx - 4.0, rx + rw + 4.0)
                            } else {
                                let flank = appearance::bar_shoulder(rw, rh).0;
                                if self.island.bar_panel_left_flush() {
                                    (0.0, rx + rw + flank)
                                } else if self.island.bar_panel_right_flush() {
                                    ((rx - flank).max(0.0), sw_log)
                                } else {
                                    (rx - flank, rx + rw + flank)
                                }
                            }
                        } else {
                            (sw_log / 2.0, sw_log / 2.0)
                        };
                        if let Some(r) = self.island.tray_bar {
                            x0 = x0.min(r.0 - 160.0);
                            x1 = x1.max(r.0 + r.2 + 160.0);
                        }
                        if let Some((mx, _, mw, _)) = self.island.tray_menu_rect {
                            x0 = x0.min(mx - 30.0);
                            x1 = x1.max(mx + mw + 30.0);
                        }
                        let cur = ((x0 - 6.0).max(0.0), (x1 + 6.0).min(sw_log));
                        let (dx0, dx1) = match self.prev_dmg {
                            Some((p0, p1)) if p0 < cur.1 && cur.0 < p1 => {
                                (cur.0.min(p0), cur.1.max(p1))
                            }
                            _ => (0.0, sw_log),
                        };
                        self.prev_dmg = Some(cur);
                        let px0 = ((dx0 * gs).floor() as i32).clamp(0, pw);
                        let px1 = ((dx1 * gs).ceil() as i32).clamp(px0, pw);
                        surf.damage_buffer(px0, 0, (px1 - px0).max(1), ph);
                        let _ = buffer.attach_to(&surf);
                        self.panel_layer.commit();
                    }
                }
            }
        }
        self.dirty = false;

        self.ensure_dash_anim();
        if self.vis_active() && !self.vis_scheduled {
            self.vis_scheduled = true;
            self.schedule(16, TimerEv::Vis);
        }
        if shrink_after {
            self.redraw();
        }
    }
}
