use crate::*;

/// Pixel dimensions of a logical panel surface at the current output scale.
pub(crate) fn panel_pixel_size(w: u32, h: u32, gs: f32) -> (u32, u32) {
    (
        ((w as f32 * gs).ceil() as u32).max(1),
        ((h as f32 * gs).ceil() as u32).max(1),
    )
}

/// Apply a panel configure to the tracked logical size. Returns `(changed, new_size,
/// viewport_destination)`. The viewport destination is returned even when the logical size is
/// unchanged: under fractional scaling Hyprland derives the layer geometry of a buffer-only
/// commit from the viewport destination, so a stale destination after a hidden 1 px commit lets
/// the compositor keep the old geometry and silently skip the configure for the next overlay.
pub(crate) fn panel_size_apply(current: (f32, f32), w: f32, h: f32) -> (bool, (f32, f32), (i32, i32)) {
    let changed = (w - current.0).abs() >= 0.01 || (h - current.1).abs() >= 0.01;
    (
        changed,
        (w, h),
        (w.round() as i32, h.round() as i32),
    )
}

/// Configure the layer surface geometry for an appearance preset.
pub(crate) fn configure_layer(layer: &LayerSurface, preset: appearance::Appearance, bar_h: f32) {
    if preset.is_bar() {
        // Full output width: two opposite anchors + width 0 asks the compositor for the width in
        // the configure event; height is the configurable Top Bar height.
        layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
        layer.set_size(0, bar_h.clamp(28.0, 56.0).ceil() as u32);
    } else {
        layer.set_anchor(Anchor::TOP);
        layer.set_size(SURF_W, SURF_H);
    }
    // Margin stays 0 for every preset: Classic's 5 px float is part of the island rect
    // (`Appearance::top_offset`), so Classic/Notch/Curved Notch share one layer geometry and a
    // preset switch never reconfigures or moves the layer surface.
    layer.set_margin(0, 0, 0, 0);
    // The Top Bar's exclusive zone must follow the configured height; keeping the default
    // BAR_H made taller bars overlap the window gap by the extra height.
    let zone = if preset.is_bar() {
        bar_h.clamp(28.0, 56.0).ceil() as i32
    } else {
        preset.exclusive_zone()
    };
    layer.set_exclusive_zone(zone);
}

impl App {
    /// True when the main layer's configured geometry matches the given appearance.
    pub(crate) fn layer_geometry_matches(&self, app: appearance::Appearance, bar_height: f32) -> bool {
        if !self.configured {
            return false;
        }
        if app.is_bar() {
            let bh = bar_height.clamp(28.0, 56.0);
            (self.surf_h - bh).abs() < 0.6 && (self.surf_w - self.panel_w).abs() < 1.5
        } else {
            (self.surf_w - SURF_W as f32).abs() < 0.5 && (self.surf_h - SURF_H as f32).abs() < 0.5
        }
    }
    /// Rebuild the shm pool sized for exactly two current-size buffers. SCTK's SlotPool only
    /// grows (doubling), so a surface that grew for a dropdown panel and then shrank back would
    /// otherwise keep the old memfd resident; replacing the pool drops the old mapping and its
    /// pages. Two aligned slots fit in `2 * one` bytes, so the pool never doubles again.
    pub(crate) fn reset_pool(&mut self) {
        let bytes = (self.pixmap.width() as usize)
            .saturating_mul(self.pixmap.height() as usize)
            .saturating_mul(4);
        let one = (bytes + 63) & !63;
        let need = one.saturating_mul(2).max(4096);
        let new_pool = SlotPool::new(need, &self.shm);
        if let Ok(pool) = new_pool {
            self.pool = pool;
        }
    }
    pub(crate) fn reset_panel_pool(&mut self) {
        let Some(pm) = self.panel_pixmap.as_ref() else {
            self.panel_pool = None;
            return;
        };
        let bytes = (pm.width() as usize)
            .saturating_mul(pm.height() as usize)
            .saturating_mul(4);
        let one = (bytes + 63) & !63;
        let need = one.saturating_mul(2).max(4096);
        let new_pool = SlotPool::new(need, &self.shm);
        if let Ok(pool) = new_pool {
            self.panel_pool = Some(pool);
        }
    }
    pub(crate) fn ensure_panel_alloc(&mut self) {
        let s = gfx::gscale();
        let pw = ((self.panel_w * s).ceil() as u32).max(1);
        let ph = ((self.panel_h * s).ceil() as u32).max(1);
        let reuse = self
            .panel_pixmap
            .as_ref()
            .is_some_and(|p| p.width() == pw && p.height() == ph)
            && self.panel_pool.is_some();
        if !reuse {
            if let Some(pm) = tiny_skia::Pixmap::new(pw, ph) {
                self.panel_pixmap = Some(pm);
            }
            self.reset_panel_pool();
        }
        if self.cfg.appearance.is_bar() {
            self.ensure_mask(pw, ph);
        }
    }
    /// Resize the bar surface's main layer (Classic / Notch / bar strip). The bar surface in Top
    /// Bar mode stays at BAR_H and only changes when entering/leaving the preset.
    pub(crate) fn set_surface_size(&mut self, w: f32, h: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if (w - self.surf_w).abs() < 0.01 && (h - self.surf_h).abs() < 0.01 {
            return;
        }
        let old_px = self.pixmap.width() as u64 * self.pixmap.height() as u64;
        self.surf_w = w;
        self.surf_h = h;
        self.island.set_surf_size(w, h);
        let s = gfx::gscale();
        let pw = (w * s).ceil() as u32;
        let ph = (h * s).ceil() as u32;
        if let Some(pm) = tiny_skia::Pixmap::new(pw, ph) {
            self.pixmap = pm;
        }
        if !self.cfg.appearance.is_bar() {
            self.ensure_mask(pw, ph);
        }
        self.reset_pool();
        if let Some(vp) = &self.viewport {
            vp.set_destination(w.round() as i32, h.round() as i32);
        }
        self.row_hist = [0; 3];
        self.prev_dmg = None;
        self.dirty = true;
        if (pw as u64 * ph as u64) < old_px {
            crate::sys::malloc_trim();
        }
    }
    pub(crate) fn set_panel_surface_size(&mut self, w: f32, h: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let (changed, size, dest) = panel_size_apply((self.panel_w, self.panel_h), w, h);
        // Always refresh the destination, even for a same-size configure: see panel_size_apply.
        if let Some(vp) = &self.panel_viewport {
            vp.set_destination(dest.0, dest.1);
        }
        if !changed {
            return;
        }
        self.panel_w = size.0;
        self.panel_h = size.1;
        if self.cfg.appearance.is_bar()
            || self.panel_pixmap.is_some()
            || self.preset_overlay.is_some()
        {
            let old_px = self
                .panel_pixmap
                .as_ref()
                .map(|p| p.width() as u64 * p.height() as u64)
                .unwrap_or(0);
            let s = gfx::gscale();
            let pw = ((w * s).ceil() as u32).max(1);
            let ph = ((h * s).ceil() as u32).max(1);
            if let Some(pm) = tiny_skia::Pixmap::new(pw, ph) {
                self.panel_pixmap = Some(pm);
            }
            if self.cfg.appearance.is_bar() && self.preset_overlay.is_none() {
                self.ensure_mask(pw, ph);
            }
            self.reset_panel_pool();
            if (pw as u64 * ph as u64) < old_px {
                crate::sys::malloc_trim();
            }
        }
        self.prev_dmg = None;
        self.panel_blank = false;
        self.dirty = true;
    }
    /// Paint the main layer surface fully transparent and commit once, before its geometry is
    /// reconfigured. The compositor keeps showing the last committed buffer stretched into the
    /// new layer geometry until the first new frame arrives, so a Classic buffer stretched over
    /// the bar strip (or a bar buffer stretched over the full SURF_W panel) was a visible flash
    /// on a cross-bar switch.
    pub(crate) fn blank_main_surface(&mut self) {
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
                // frame request is surface state: must precede the commit
                surf.frame(&self.qh, surf.clone());
                self.layer.commit();
            }
        }
        self.prev_dmg = None;
        // Wait for this transparent frame to be presented before any geometry change: swapping
        // the layer while the old look is still the last presented buffer makes the compositor
        // stretch that old buffer into the new geometry (the cyan boxes flash).
        self.frame_panel = false;
        self.frame_pending = true;
    }
    /// Leave Top Bar mode: make the panel surface fully transparent, shrink it back to its
    /// hidden 1 px strip, and release its panel-sized pixmap/pool.
    pub(crate) fn hide_panel_surface(&mut self) {
        if self.panel_configured {
            if let Some(ppm) = self.panel_pixmap.as_ref() {
                let sw = ppm.width() as i32;
                let sh = ppm.height() as i32;
                if let Some(pool) = self.panel_pool.as_mut() {
                    if let Ok((buffer, canvas)) = pool.create_buffer(
                        sw,
                        sh,
                        sw * 4,
                        smithay_client_toolkit::reexports::client::protocol::wl_shm::Format::Argb8888,
                    ) {
                        canvas.fill(0);
                        let surf = self.panel_layer.wl_surface().clone();
                        let _ = buffer.attach_to(&surf);
                        surf.damage_buffer(0, 0, sw, sh);
                    }
                }
            }
            if let Ok(region) = Region::new(&self.compositor) {
                self.panel_layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
            }
            self.panel_layer.commit();
        }
        if self.panel_h > 1.5 {
            self.panel_layer.set_size(0, 1);
            self.panel_layer.commit();
            self.panel_configured = false;
        }
        self.panel_blank = false;
        self.panel_pixmap = None;
        self.panel_pool = None;
        self.island.tray_popup_bottom = 0.0;
        self.island.tray_menu_rect = None;
        crate::sys::malloc_trim();
    }
}
