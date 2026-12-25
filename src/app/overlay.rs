use crate::*;
use super::surfaces::panel_pixel_size;

/// Cross-bar appearance morph rendered on the panel layer while both the old and new surfaces
/// swap geometry underneath. `t` runs 0..1 over the standard 400 ms OutQuint appearance morph;
/// old/new natural frames are frozen snapshots and the shell shape interpolates between them.
pub(crate) struct PresetOverlay {
    pub(crate) to: appearance::Appearance,
    pub(crate) to_cfg: config::Config,
    pub(crate) elapsed: f32,
    pub(crate) old: tiny_skia::Pixmap,
    pub(crate) new: tiny_skia::Pixmap,
    pub(crate) old_shape: appearance::ShellShape,
    pub(crate) new_shape: appearance::ShellShape,
    pub(crate) old_fill: ([u8; 3], f32),
    pub(crate) new_fill: ([u8; 3], f32),
    pub(crate) mask: tiny_skia::Mask,
    pub(crate) ready: bool,
    pub(crate) started: bool,
    pub(crate) finish_scheduled: bool,
}

pub(crate) fn mix_color(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

pub(crate) fn appearance_fill(preset: appearance::Appearance, fmix: f32) -> ([u8; 3], f32) {
    if preset.is_bar() {
        let fmix = fmix.clamp(0.0, 1.0);
        (
            mix_color(appearance::NOTCH_BG, appearance::FLOATING_BAR_BG, fmix),
            1.0 + (appearance::FLOATING_BAR_BG_ALPHA - 1.0) * fmix,
        )
    } else {
        (appearance::NOTCH_BG, 1.0)
    }
}

/// Lowest non-transparent row (1-based pixel index) in a premultiplied pixmap, or 0 if empty.
pub(crate) fn alpha_bottom(pm: &tiny_skia::Pixmap) -> u32 {
    let w = pm.width() as usize;
    let h = pm.height() as usize;
    let data = pm.data();
    for y in (0..h).rev() {
        let row = &data[y * w * 4..(y + 1) * w * 4];
        if row.chunks_exact(4).any(|p| p[3] != 0) {
            return (y + 1) as u32;
        }
    }
    0
}

/// Place a snapshot's natural shell rect in the full-width overlay panel surface. Bar snapshots
/// already span the surface; Classic/Notch snapshots live in a fixed `SURF_W` layer centered on
/// the output.
pub(crate) fn overlay_rect(
    bar: bool,
    nat: (f32, f32, f32, f32),
    overlay_w: f32,
) -> (f32, f32, f32, f32) {
    if bar {
        (0.0, 0.0, overlay_w, nat.3)
    } else {
        let xoff = (overlay_w - SURF_W as f32) * 0.5;
        (nat.0 + xoff, nat.1, nat.2, nat.3)
    }
}

/// Horizontal pixel offset of a fixed-width Classic/Notch snapshot centered in the overlay.
pub(crate) fn overlay_canvas_offset(bar: bool, overlay_w: f32, gs: f32) -> i32 {
    if bar {
        0
    } else {
        ((overlay_w - SURF_W as f32) * 0.5 * gs).round() as i32
    }
}

/// Height of the overlay panel surface: covers both shells and any snapshot content that hangs
/// below them (update/timer bubbles, tray popups), capped to the Classic layer height.
pub(crate) fn overlay_height(
    old_rect: (f32, f32, f32, f32),
    new_rect: (f32, f32, f32, f32),
    old_pm: &tiny_skia::Pixmap,
    new_pm: &tiny_skia::Pixmap,
    gs: f32,
) -> f32 {
    let content_bottom =
        (alpha_bottom(old_pm).max(alpha_bottom(new_pm)) as f32 / gs.max(0.01)).max(0.0);
    (old_rect.1 + old_rect.3)
        .max(new_rect.1 + new_rect.3)
        .max(content_bottom)
        .max(24.0)
        .ceil()
        .min(SURF_H as f32)
        .max(1.0)
}

/// Bar silhouette for a snapshot at the given Flat/Floating blend (`fmix`).
pub(crate) fn bar_shell_shape(
    preset: appearance::Appearance,
    surf_w: f32,
    bar_h: f32,
    fmix: f32,
    clock_w: f32,
) -> appearance::ShellShape {
    if preset.is_floating() {
        appearance::ShellShape::floating(surf_w, bar_h, clock_w, fmix)
            .unwrap_or_else(|| appearance::ShellShape::flat(surf_w, bar_h))
    } else {
        appearance::ShellShape::flat(surf_w, bar_h)
    }
}

/// Shell shape of the cross-preset overlay at raw progress `q` (0..1). The Floating Bar's
/// center tab is scaled in only once the shell is essentially full width (expanding toward
/// Floating) and scaled out immediately (shrinking away), so it never lingers as a small
/// bottom notch / top seam on an intermediate pill.
pub(crate) fn overlay_shape(
    old: appearance::ShellShape,
    new: appearance::ShellShape,
    q: f32,
) -> appearance::ShellShape {
    let q = q.clamp(0.0, 1.0);
    let t = motion::out_quint(q);
    let mut shell = appearance::ShellShape::lerp(old, new, t);
    if old.has_tab() != new.has_tab() {
        let k = if new.has_tab() {
            ((q - 0.75) / 0.25).clamp(0.0, 1.0)
        } else {
            (1.0 - (q / 0.02)).clamp(0.0, 1.0)
        };
        shell = shell.scale_tab(k);
    }
    shell
}

/// Raw-progress content opacities of the cross-preset overlay: the outgoing layout dissolves
/// during the fast start of the OutQuint shell morph, then the incoming layout fades up while
/// the shell settles.
pub(crate) fn overlay_content_alpha(q: f32) -> (f32, f32) {
    let q = q.clamp(0.0, 1.0);
    (
        (1.0 - (q / 0.20).clamp(0.0, 1.0)).clamp(0.0, 1.0),
        ((q - 0.18) / 0.52).clamp(0.0, 1.0),
    )
}

/// Whether a compositor configure matches the overlay canvas. Stale configures from the
/// previous hidden strip / dropdown size must not mark the overlay ready. `false` also covers
/// zero-sized configures.
pub(crate) fn overlay_configure_matches(w: u32, h: u32, target_px: (u32, u32), gs: f32) -> bool {
    if w == 0 || h == 0 {
        return false;
    }
    panel_pixel_size(w, h, gs) == target_px
}

/// Draw one cross-preset overlay frame `q` into `pm` using `mask` as the shell clip. Shell path,
/// fill interpolation and clip mask all derive from the same `overlay_shape`, so content can
/// never leak outside the visible shell. Returns the shell shape used.
pub(crate) fn draw_overlay_frame(
    pm: &mut tiny_skia::Pixmap,
    mask: &mut tiny_skia::Mask,
    old: tiny_skia::PixmapRef<'_>,
    new: tiny_skia::PixmapRef<'_>,
    old_shape: appearance::ShellShape,
    new_shape: appearance::ShellShape,
    old_fill: ([u8; 3], f32),
    new_fill: ([u8; 3], f32),
    q: f32,
) -> appearance::ShellShape {
    let q = q.clamp(0.0, 1.0);
    let t = motion::out_quint(q);
    gfx::reset_content_scale();
    gfx::reset_local_transform();
    gfx::reset_scene_scale();
    let shell = overlay_shape(old_shape, new_shape, q);
    mask.clear();
    if let Some(path) = shell.path() {
        let fill = mix_color(old_fill.0, new_fill.0, t);
        let alpha = old_fill.1 + (new_fill.1 - old_fill.1) * t;
        let mut paint = tiny_skia::Paint::default();
        paint.set_color(gfx::rgba(fill, alpha));
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, gfx::tf(), None);
        mask.fill_path(&path, tiny_skia::FillRule::Winding, true, gfx::tf());
        let base = tiny_skia::PixmapPaint::default();
        let (old_a, new_a) = overlay_content_alpha(q);
        if old_a > 0.001 {
            let mut p = base;
            p.opacity = old_a;
            pm.draw_pixmap(
                0,
                0,
                old,
                &p,
                tiny_skia::Transform::identity(),
                Some(mask),
            );
        }
        if new_a > 0.001 {
            let mut p = base;
            p.opacity = new_a;
            pm.draw_pixmap(
                0,
                0,
                new,
                &p,
                tiny_skia::Transform::identity(),
                Some(mask),
            );
        }
    }
    shell
}

impl App {
    /// Capture old/new appearance frames and start the cross-bar overlay morph on the panel
    /// layer. Returns false when there is nothing to morph (or the surface is too small).
    pub(crate) fn start_preset_overlay(&mut self, target_cfg: config::Config, target_state: St) -> bool {
        let from = self.cfg.appearance;
        let to = target_cfg.appearance;
        if from == to || self.panel_w < 1.0 {
            // Before the panel layer's first configure the full output width is unknown; fall
            // back to the retract/reveal swap rather than sizing the overlay to a guessed width.
            return false;
        }
        let overlay_w = self.panel_w;
        let gs = gfx::gscale();
        let pos_s = self.est_pos_us() as f64 / 1e6;
        let old_cfg = self.cfg.clone();
        let old_state = self.island.state;
        let (old_pm, old_rect_nat, old_r) = {
            let mut oi = self.island.clone();
            let cx = self.ctx_for(&old_cfg, pos_s);
            let Some(v) = oi.snapshot_frame(&cx, overlay_w, old_state) else {
                return false;
            };
            v
        };
        let (target_pm, target_rect, target_r) = {
            let mut ti = self.island.clone();
            let cx = self.ctx_for(&target_cfg, pos_s);
            let Some(v) = ti.snapshot_frame(&cx, overlay_w, target_state) else {
                return false;
            };
            v
        };
        let old_bar = from.is_bar();
        let new_bar = to.is_bar();
        let old_rect = overlay_rect(old_bar, old_rect_nat, overlay_w);
        let new_rect = overlay_rect(new_bar, target_rect, overlay_w);
        let old_clock = if self.cfg.bar_clock {
            self.bar_clock_width(&self.cfg)
        } else {
            0.0
        };
        let new_clock = if target_cfg.bar_clock {
            self.bar_clock_width(&target_cfg)
        } else {
            0.0
        };
        let old_shape = if old_bar {
            let fmix = if from.is_floating() {
                self.island.bar_floating()
            } else {
                0.0
            };
            bar_shell_shape(from, overlay_w, old_rect.3, fmix, old_clock)
        } else {
            appearance::ShellShape::island(from, old_rect, old_r)
        };
        let new_shape = if new_bar {
            let fmix = if to.is_floating() { 1.0 } else { 0.0 };
            bar_shell_shape(to, overlay_w, new_rect.3, fmix, new_clock)
        } else {
            appearance::ShellShape::island(to, new_rect, target_r)
        };
        let overlay_h = overlay_height(old_rect, new_rect, &old_pm, &target_pm, gs);
        let ow_px = ((overlay_w * gs).ceil() as u32).max(1);
        let oh_px = ((overlay_h * gs).ceil() as u32).max(1);
        let Some(mut old_canvas) = tiny_skia::Pixmap::new(ow_px, oh_px) else {
            return false;
        };
        let Some(mut new_canvas) = tiny_skia::Pixmap::new(ow_px, oh_px) else {
            return false;
        };
        old_canvas.data_mut().fill(0);
        new_canvas.data_mut().fill(0);
        let old_x = overlay_canvas_offset(old_bar, overlay_w, gs);
        let new_x = overlay_canvas_offset(new_bar, overlay_w, gs);
        let img_paint = tiny_skia::PixmapPaint::default();
        old_canvas.draw_pixmap(
            old_x,
            0,
            old_pm.as_ref(),
            &img_paint,
            tiny_skia::Transform::identity(),
            None,
        );
        new_canvas.draw_pixmap(
            new_x,
            0,
            target_pm.as_ref(),
            &img_paint,
            tiny_skia::Transform::identity(),
            None,
        );
        let Some(mask) = tiny_skia::Mask::new(ow_px, oh_px) else {
            return false;
        };
        let old_fmix = if old_bar && from.is_floating() {
            self.island.bar_floating()
        } else {
            0.0
        };
        let new_fmix = if new_bar && to.is_floating() {
            1.0
        } else {
            0.0
        };
        let old_fill = appearance_fill(from, old_fmix);
        let new_fill = appearance_fill(to, new_fmix);
        self.preset_overlay = Some(PresetOverlay {
            to,
            to_cfg: target_cfg,
            elapsed: 0.0,
            old: old_canvas,
            new: new_canvas,
            old_shape,
            new_shape,
            old_fill,
            new_fill,
            mask,
            ready: false,
            started: false,
            finish_scheduled: false,
        });
        self.appearance_state = AppearanceState::Overlay;
        self.preset_swap_gen += 1;
        // Repurpose the panel layer as the full-width transition canvas; it was transparent or
        // held only dropdown/tray content that this transition's eligibility check excluded.
        self.panel_pixmap = None;
        self.panel_pool = None;
        self.panel_h = 1.0;
        self.panel_blank = false;
        if let Ok(region) = Region::new(&self.compositor) {
            self.panel_layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }
        self.panel_layer.set_margin(0, 0, 0, 0);
        self.panel_layer.set_size(0, overlay_h.ceil() as u32);
        self.panel_layer.commit();
        self.panel_configured = false;
        true
    }
    pub(crate) fn overlay_panel_ready(&mut self) {
        let dims = self
            .panel_pixmap
            .as_ref()
            .map(|p| (p.width(), p.height()))
            .unwrap_or((0, 0));
        let Some(ov) = self.preset_overlay.as_mut() else {
            return;
        };
        // Ignore a late configure from the panel's hidden 1 px strip (or any previous height):
        // only the configure answering this overlay's set_size may start the transition.
        if dims.0 != ov.old.width() || dims.1 != ov.old.height() {
            return;
        }
        if let Some(m) = tiny_skia::Mask::new(dims.0, dims.1) {
            ov.mask = m;
        }
        ov.ready = true;
        self.frame_pending = false;
        self.dirty = true;
        if self.configured {
            self.redraw();
        }
    }
    pub(crate) fn begin_overlay_layers(&mut self) {
        // Hide the old main surface while keeping its current geometry for the whole transition.
        // Reconfiguring it to the target geometry this early made the compositor stretch/show
        // stale main-layer buffers below the overlay (the two translucent boxes artifact). The
        // target geometry is only applied after the overlay has reached its final frame.
        let bw = self.pixmap.width() as i32;
        let bh = self.pixmap.height() as i32;
        if bw > 0 && bh > 0 {
            if let Ok((buffer, canvas)) =
                self.pool
                    .create_buffer(bw, bh, bw * 4, wl_shm::Format::Argb8888)
            {
                canvas.fill(0);
                let surf = self.layer.wl_surface().clone();
                let _ = buffer.attach_to(&surf);
                // no damage = compositor keeps the old texture
                surf.damage_buffer(0, 0, bw, bh);
                if let Ok(region) = Region::new(&self.compositor) {
                    self.layer
                        .wl_surface()
                        .set_input_region(Some(region.wl_region()));
                }
                self.layer.commit();
            }
        }
        self.prev_dmg = None;
        self.frame_pending = false;
        self.frame_panel = true;
    }
    pub(crate) fn draw_preset_overlay(&mut self, dt: f32) {
        let Some(mut ov) = self.preset_overlay.take() else {
            return;
        };
        let mut just_started = false;
        if !ov.started {
            self.begin_overlay_layers();
            ov.started = true;
            just_started = true;
        }
        if !just_started {
            ov.elapsed = (ov.elapsed + dt).min(0.4);
        }
        let q = (ov.elapsed / 0.4).clamp(0.0, 1.0);
        let done = ov.elapsed >= 0.4;
        if let Some(ppm) = self.panel_pixmap.as_mut() {
            ppm.data_mut().fill(0);
            draw_overlay_frame(
                ppm,
                &mut ov.mask,
                ov.old.as_ref(),
                ov.new.as_ref(),
                ov.old_shape,
                ov.new_shape,
                ov.old_fill,
                ov.new_fill,
                q,
            );
        }
        self.preset_overlay = Some(ov);
        self.commit_overlay_panel();
        let need_finish = done;
        if need_finish {
            if let Some(ov) = self.preset_overlay.as_mut() {
                if !ov.finish_scheduled {
                    ov.finish_scheduled = true;
                    let g = self.preset_swap_gen;
                    self.schedule(1, TimerEv::OverlayFinish(g));
                }
            }
        }
    }
    pub(crate) fn commit_overlay_panel(&mut self) {
        let (pw, ph) = match self.panel_pixmap.as_ref() {
            Some(pm) => (pm.width() as i32, pm.height() as i32),
            None => return,
        };
        if pw <= 0 || ph <= 0 {
            return;
        }
        let Some(pool) = self.panel_pool.as_mut() else {
            return;
        };
        let Some(pm) = self.panel_pixmap.as_ref() else {
            return;
        };
        if let Ok((buffer, canvas)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) {
            let n = (pw as usize) * (ph as usize) * 4;
            let (dst, src) = (&mut canvas[..n], &pm.data()[..n]);
            copy_swizzled(dst, src);
            let surf = self.panel_layer.wl_surface().clone();
            surf.damage_buffer(0, 0, pw, ph);
            if !self.frame_pending {
                self.request_frame();
            }
            let _ = buffer.attach_to(&surf);
            self.panel_layer.commit();
        }
        self.dirty = false;
    }
    pub(crate) fn finish_preset_overlay(&mut self) {
        let Some(ov) = self.preset_overlay.take() else {
            return;
        };
        self.snap_island_on_draw = true;
        self.frame_pending = false;
        self.frame_panel = false;
        self.appearance_state = AppearanceState::ApplyTarget { finishing: true };
        self.apply_config_with(ov.to_cfg);
        self.appearance_state = AppearanceState::Handoff;
        self.dirty = true;
        if self.config_reapply_pending {
            self.config_reapply_pending = false;
            if config::get() != self.cfg {
                self.schedule(1, TimerEv::ReapplyConfig);
            }
        }
    }
    pub(crate) fn hide_overlay_panel(&mut self) {
        if let (Some(pm), Some(pool)) = (self.panel_pixmap.as_ref(), self.panel_pool.as_mut()) {
            let (pw, ph) = (pm.width() as i32, pm.height() as i32);
            if pw > 0 && ph > 0 {
                if let Ok((buffer, canvas)) =
                    pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
                {
                    canvas.fill(0);
                    let surf = self.panel_layer.wl_surface().clone();
                    let _ = buffer.attach_to(&surf);
                    surf.damage_buffer(0, 0, pw, ph);
                }
            }
        }
        if let Ok(region) = Region::new(&self.compositor) {
            self.panel_layer
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }
        let bar_h = self.cfg.bar_height.clamp(28.0, 56.0).ceil() as i32;
        self.panel_layer.set_margin(bar_h, 0, 0, 0);
        self.panel_layer.set_size(0, 1);
        self.panel_layer.commit();
        self.panel_configured = false;
        // Do not force panel_h here: let the hidden-strip configure update both the tracked size
        // and the viewport destination in lockstep (see panel_size_apply).
        self.panel_pixmap = None;
        self.panel_pool = None;
        self.panel_blank = false;
        self.island.tray_popup_bottom = 0.0;
        self.island.tray_menu_rect = None;
        crate::sys::malloc_trim();
    }
}
