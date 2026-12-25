use crate::*;
use super::overlay::*;

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        time: u32,
    ) {
        let expected = if self.frame_panel {
            self.panel_layer.wl_surface()
        } else {
            self.layer.wl_surface()
        };
        if surface.id() != expected.id() {
            return;
        }
        self.cb_dt = self.frame_cb_ms.map(|prev| {
            (time.wrapping_sub(prev) as f32 / 1000.0).min(0.05)
        });
        self.frame_cb_ms = Some(time);
        // The compositor presented the last commit: the next frame may be drawn now. Pumping
        // here (and not only on buffer release) is what keeps the loop alive: when a release
        // arrives before this callback it finds `frame_pending` set and stands down, so this is
        // the event that has to start the next frame. Without it the redraw loop died as soon as
        // a release came first and the morphs froze mid-flight.
        self.frame_pending = false;
        self.got_callback = true;
        if matches!(self.appearance_state, AppearanceState::AwaitBlank { .. }) {
            let cfg = match std::mem::replace(&mut self.appearance_state, AppearanceState::Idle) {
                AppearanceState::AwaitBlank { cfg, .. } => cfg,
                _ => unreachable!(),
            };
            self.appearance_state = AppearanceState::ApplyTarget { finishing: false };
            self.apply_config_with(cfg);
            self.appearance_state = AppearanceState::Idle;
            self.pump_frame();
            return;
        }
        self.pump_frame();
    }
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.exit = true;
    }
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        cfg: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (w, h) = cfg.new_size;
        if layer == &self.panel_layer {
            if let Some(ov) = self.preset_overlay.as_ref() {
                // The panel layer may still deliver a configure from its previous hidden-strip /
                // dropdown size after the overlay requested its canvas size. Do not mark the
                // overlay ready or replace its allocation until the configure matches the
                // canvas we asked for.
                let target = (ov.old.width(), ov.old.height());
                if !overlay_configure_matches(w, h, target, gfx::gscale()) {
                    return;
                }
            }
            self.panel_configured = true;
            if w > 0 && h > 0 {
                self.set_panel_surface_size(w as f32, h as f32);
            }
            if self.preset_overlay.is_some() {
                self.overlay_panel_ready();
            } else if self.cfg.appearance.is_bar() {
                self.ensure_panel_alloc();
            }
            self.dirty = true;
            if self.configured {
                self.redraw();
            }
            return;
        }
        self.configured = true;
        if w > 0 && h > 0 {
            self.set_surface_size(w as f32, h as f32);
        }
        self.dirty = true;
        self.draw();
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Pointer && self.pointer.is_none() {
            // own cursor surface + system theme; SCTK prefers cursor-shape-v1 and falls
            // back to loading XCursor images when the compositor does not support it
            let cursor_surface = self.compositor.create_surface(qh);
            self.pointer = self
                .seat_state
                .get_pointer_with_theme(
                    qh,
                    &seat,
                    self.shm.wl_shm(),
                    cursor_surface,
                    ThemeSpec::System,
                )
                .ok();
            self.cursor_icon = CursorIcon::Default;
        }
        if cap == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Pointer {
            // drops the ThemedPointer: releases the wl_pointer and destroys the cursor surface
            self.pointer = None;
            self.cursor_icon = CursorIcon::Default;
        }
        if cap == Capability::Keyboard {
            if let Some(k) = self.keyboard.take() {
                k.release();
            }
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for ev in events {
            // The Top Bar panel surface starts at screen y = BAR_H; its pointer events are local
            // to that surface, while hits are kept in screen coordinates.
            let panel_event = self.cfg.appearance.is_bar()
                && ev.surface.id() == self.panel_layer.wl_surface().id();
            let py = if panel_event {
                ev.position.1 + self.cfg.bar_height as f64
            } else {
                ev.position.1
            };
            let pos =
                appearance::to_logical_point(self.cfg.appearance, ev.position.0, py, self.surf_w);
            match ev.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    self.ptr = pos;
                    self.update_hover();
                    // Hover-expand follows the media control, not the whole layer surface: the
                    // omni pill's clock/calendar, tray/update bubbles and other regions must not
                    // open the player. Moving onto the media hit arms it; moving off cancels a
                    // pending expand.
                    let over_media = self.over_media_hit();
                    if over_media != self.media_hover {
                        self.media_hover = over_media;
                        if self.hover && self.can_hover_expand() && self.cfg.music_hover_expand {
                            self.hgen += 1;
                            if over_media {
                                self.schedule(250, TimerEv::HoverExpand(self.hgen));
                            }
                        }
                    }
                    self.update_cursor(matches!(ev.kind, PointerEventKind::Enter { .. }));
                }
                PointerEventKind::Leave { .. } => {
                    self.island.set_press(None);
                    self.island.set_gif_press(false);
                    self.island.set_wall_press(false);
                    self.cursor_icon = CursorIcon::Default;
                    if self.hover_act.is_some() {
                        self.hover_act = None;
                        self.redraw();
                    }
                }
                PointerEventKind::Release { .. } => {
                    // button released: transport icons spring back to scale 1.0 (100 ms)
                    self.island.set_press(None);
                    self.island.set_gif_press(false);
                    self.island.set_wall_press(false);
                    self.redraw();
                }
                _ => {}
            }
            match ev.kind {
                PointerEventKind::Press { button, .. } if self.tray_press(button, pos) => {}
                PointerEventKind::Enter { .. } => {
                    self.hover = true;
                    self.hgen += 1;
                    if self.media_hover && self.can_hover_expand() && self.cfg.music_hover_expand {
                        self.schedule(250, TimerEv::HoverExpand(self.hgen));
                    }
                }
                PointerEventKind::Leave { .. } => {
                    self.hover = false;
                    self.media_hover = false;
                    self.hgen += 1;
                    // a lost grab cancels the scrub without seeking (QML `onCanceled`)
                    if self.seek_drag.take().is_some() {
                        self.redraw();
                    }
                    if self.hover_expanded
                        && matches!(self.island.state, St::MusicExpanded | St::OmniExpanded)
                    {
                        self.schedule(250, TimerEv::HoverCollapse(self.hgen));
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_MIDDLE => {
                    let hit = self.hits.iter().find(|h| h.contains(pos.0, pos.1)).copied();
                    if hit.map(|h| h.act) == Some(Act::BarVolume) {
                        self.muted = !self.muted;
                        sys::toggle_mute();
                        self.redraw();
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    let hit = self.hits.iter().find(|h| h.contains(pos.0, pos.1)).copied();
                    if self.island.state == St::GifPicker
                        && hit.map(|h| h.act) == Some(Act::GifCard(0))
                    {
                        self.island.set_gif_press(true);
                        self.redraw();
                    }
                    if self.island.state == St::Wallpaper
                        && hit.map(|h| h.act) == Some(Act::WallCard(0))
                    {
                        self.island.set_wall_press(true);
                        self.redraw();
                    }
                    if matches!(self.island.state, St::OmniExpanded | St::MusicExpanded) {
                        let idx = match hit.map(|h| h.act) {
                            Some(Act::Prev) => Some(0u8),
                            Some(Act::PlayPause) => Some(1),
                            Some(Act::Next) => Some(2),
                            Some(Act::Like) => Some(3),
                            _ => None,
                        };
                        if idx.is_some() {
                            self.island.set_press(idx);
                            self.redraw();
                        }
                        // press on the timeline grabs the playhead; the release seeks
                        if let Some(h) = hit {
                            if h.act == Act::SeekBar {
                                let frac = ((pos.0 as f32 - h.x) / h.w).clamp(0.0, 1.0);
                                self.seek_drag = Some((h.x, h.w, frac));
                                self.press = None;
                                self.redraw();
                                continue;
                            }
                        }
                    }
                    if matches!(
                        self.island.state,
                        St::Dashboard | St::Settings | St::BarVolume
                    ) {
                        if let Some(h) = hit {
                            if let Act::Slider(k) = h.act {
                                let cur = if k == 0 {
                                    self.bright.max(0.0)
                                } else {
                                    self.vol
                                };
                                self.dash.drag = Some((k, h.x + 4.0, h.w - 8.0, cur));
                                let v = self.slider_frac(k, pos.0);
                                self.set_slider(k, v);
                                self.press = None;
                                self.update_cursor(false);
                                continue;
                            }
                            if let Act::AppVolume(id) = h.act {
                                let x0 = h.x + 16.0;
                                let w = (h.w - 32.0).max(1.0);
                                self.app_vol_drag = Some((id, x0, w));
                                let v = ((pos.0 as f32 - x0) / w).clamp(0.0, 1.0);
                                self.set_app_volume_ui(id, v);
                                self.press = None;
                                self.update_cursor(false);
                                continue;
                            }
                        }
                    }
                    if self.island.state == St::OmniCalendar {
                        if let Some(h) = hit {
                            if h.act == Act::CalEditor {
                                self.editor_press(pos);
                                self.press = None;
                                continue;
                            }
                        }
                    }
                    self.press = Some(pos);
                }
                PointerEventKind::Motion { .. } => {
                    if let Some((bx, bw, _)) = self.seek_drag {
                        let frac = ((pos.0 as f32 - bx) / bw).clamp(0.0, 1.0);
                        self.seek_drag = Some((bx, bw, frac));
                        self.redraw();
                    }
                    if self.edit_drag {
                        self.editor_drag(pos);
                    }
                    if let Some((k, ..)) = self.dash.drag {
                        let v = self.slider_frac(k, pos.0);
                        self.set_slider(k, v);
                    }
                    if let Some((id, x0, w)) = self.app_vol_drag {
                        let v = ((pos.0 as f32 - x0) / w).clamp(0.0, 1.0);
                        self.set_app_volume_ui(id, v);
                    }
                }
                PointerEventKind::Press { button, .. } if button == BTN_RIGHT => {
                    let hit = self.hits.iter().find(|h| h.contains(pos.0, pos.1)).copied();
                    match (self.island.state, hit.map(|h| h.act)) {
                        (St::AppLauncher, Some(Act::AppPick(i))) => {
                            self.launcher.toggle_fav_at(i as usize);
                            self.redraw();
                        }
                        (St::Wallpaper, _) => self.go_resting(),
                        _ => self.go(St::Wallpaper),
                    }
                }
                PointerEventKind::Release { button, .. }
                    if button == BTN_LEFT && self.seek_drag.is_some() =>
                {
                    // scrub release: seek once, to where the finger let go (QML `onReleased`)
                    if let Some((_, _, frac)) = self.seek_drag.take() {
                        self.seek_frac(frac);
                    }
                    self.update_cursor(false);
                }
                PointerEventKind::Release { button, .. }
                    if button == BTN_LEFT && self.edit_drag =>
                {
                    self.edit_drag = false;
                }
                PointerEventKind::Release { button, .. }
                    if button == BTN_LEFT
                        && (self.dash.drag.is_some() || self.app_vol_drag.is_some()) =>
                {
                    self.dash.drag = None;
                    self.app_vol_drag = None;
                    self.update_cursor(false);
                    self.redraw();
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    if let Some(p) = self.press.take() {
                        let dx = pos.0 - p.0;
                        let dy = pos.1 - p.1;
                        if dx.abs() < 6.0 && dy.abs() < 6.0 {
                            self.click(pos.0, pos.1);
                        } else if dx.abs() >= 55.0 && dy.abs() < dx.abs() * 0.6 + 45.0 {
                            self.swipe(dx);
                        }
                    }
                    self.update_cursor(false);
                }
                PointerEventKind::Axis {
                    horizontal,
                    vertical,
                    ..
                } => {
                    let under = self
                        .hits
                        .iter()
                        .find(|h| h.contains(self.ptr.0, self.ptr.1))
                        .map(|h| h.act);
                    if let Some(Act::TrayItem(i)) = under {
                        self.tray_scroll(i as usize, horizontal.absolute, vertical.absolute);
                        continue;
                    }
                    if under == Some(Act::BarVolume) || self.island.state == St::BarVolume {
                        let d = if vertical.discrete != 0 {
                            vertical.discrete as f32
                        } else {
                            vertical.absolute as f32
                        };
                        if d != 0.0 {
                            sys::volume_step(if d > 0.0 { -3 } else { 3 });
                        }
                        continue;
                    }
                    if under == Some(Act::BarBrightness) {
                        let d = if vertical.discrete != 0 {
                            vertical.discrete as f32
                        } else {
                            vertical.absolute as f32
                        };
                        if d != 0.0 && self.bright >= 0.0 {
                            let v =
                                (self.bright + if d > 0.0 { -0.05 } else { 0.05 }).clamp(0.01, 1.0);
                            self.bright = v;
                            sys::run_detached(&format!(
                                "brightnessctl set {}%",
                                (v * 100.0).round().max(1.0) as i32
                            ));
                            self.redraw();
                        }
                        continue;
                    }
                    if matches!(self.island.state, St::OmniExpanded | St::MusicExpanded) {
                        let d = if vertical.discrete != 0 {
                            vertical.discrete as f32
                        } else {
                            vertical.absolute as f32
                        };
                        if d != 0.0 {
                            sys::volume_step(if d > 0.0 { -3 } else { 3 });
                        }
                    } else if matches!(self.island.state, St::Dashboard | St::Settings) {
                        let d = if vertical.discrete != 0 {
                            vertical.discrete as f32 * 40.0
                        } else {
                            vertical.absolute as f32
                        };
                        self.island.dash_scroll = (self.island.dash_scroll + d).max(0.0);
                        self.redraw();
                    } else if self.island.state == St::AppLauncher {
                        let d = if vertical.discrete != 0 {
                            vertical.discrete as f32
                        } else {
                            vertical.absolute as f32
                        };
                        if d != 0.0 {
                            if self.cfg.appearance.is_bar() {
                                self.launcher.grid_page(if d > 0.0 { 1 } else { -1 });
                            } else {
                                self.launcher.step(if d > 0.0 { 1 } else { -1 });
                            }
                            self.redraw();
                        }
                    } else if self.island.state == St::GifPicker {
                        let d = if vertical.discrete != 0 {
                            vertical.discrete as f32
                        } else {
                            vertical.absolute as f32
                        };
                        if d != 0.0 {
                            let tx = self.gif_tx.clone();
                            self.gif.step(if d > 0.0 { 1 } else { -1 }, &tx);
                            self.redraw();
                        }
                    } else if self.island.state == St::Wallpaper {
                        let d = if vertical.discrete != 0 {
                            vertical.discrete as f32
                        } else {
                            vertical.absolute as f32
                        };
                        if d != 0.0 {
                            let tx = self.wall_tx.clone();
                            self.wall.step(if d > 0.0 { 1 } else { -1 }, &tx);
                            self.redraw();
                        }
                    } else if matches!(self.island.state, St::Notifications | St::BarNotifs) {
                        let d = if vertical.discrete != 0 {
                            vertical.discrete as f32 * 40.0
                        } else {
                            vertical.absolute as f32
                        };
                        self.island.notif_scroll = (self.island.notif_scroll + d).max(0.0);
                        self.redraw();
                    } else if self.island.state == St::OmniCalendar {
                        let d = if vertical.discrete != 0 {
                            vertical.discrete as f32 * 40.0
                        } else {
                            vertical.absolute as f32
                        };
                        let (px, py) = (self.ptr.0 as f32, self.ptr.1 as f32);
                        let over = |r: Option<(f32, f32, f32, f32)>| {
                            r.map(|(x, y, w, h)| px >= x && px <= x + w && py >= y && py <= y + h)
                                .unwrap_or(false)
                        };
                        if d != 0.0 && over(self.island.note_view) {
                            let vh = self.cal_view_h();
                            self.cal
                                .editor
                                .scroll_by(&self.fonts.regular, cal_ui::EDITOR_W, vh, d);
                            self.redraw();
                        } else if d != 0.0 && over(self.island.left_rect) {
                            let max = self.island.left_max;
                            self.island.left_scroll = (self.island.left_scroll + d).clamp(0.0, max);
                            self.redraw();
                        } else if vertical.absolute != 0.0 {
                            self.cal_shift_month(if vertical.absolute > 0.0 { 1 } else { -1 });
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }
    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
        self.stop_repeat();
    }
    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(event.clone());
        self.start_repeat(event);
    }
    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if self.held_key.as_ref().map(|k| k.raw_code) == Some(event.raw_code) {
            self.stop_repeat();
        }
    }
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: u32,
    ) {
        self.mods = modifiers;
    }
}

impl Dispatch<WlBuffer, ()> for App {
    fn event(
        state: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            state.pump_frame();
        }
    }
}

impl Dispatch<WpFractionalScaleManagerV1, ()> for App {
    fn event(
        _: &mut Self,
        _: &WpFractionalScaleManagerV1,
        _: <WpFractionalScaleManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for App {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state.set_scale(scale as f32 / 120.0);
        }
    }
}

impl Dispatch<WpViewporter, ()> for App {
    fn event(
        _: &mut Self,
        _: &WpViewporter,
        _: <WpViewporter as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpViewport, ()> for App {
    fn event(
        _: &mut Self,
        _: &WpViewport,
        _: <WpViewport as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

