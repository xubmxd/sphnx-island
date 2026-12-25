use crate::*;

impl App {
    pub(crate) fn apply_config(&mut self) {
        let c = config::get();
        self.apply_config_with(c);
    }
    pub(crate) fn apply_config_with(&mut self, c: config::Config) {
        let appearance_changed = self.cfg.appearance != c.appearance;
        let crosses_bar = self.cfg.appearance.is_bar() != c.appearance.is_bar();
        // A change between the bar presets and Classic/Notch/Curved Notch retracts the old look,
        // swaps the geometry, then unfolds the new one.
        if !matches!(self.appearance_state, AppearanceState::ApplyTarget { .. }) {
            match self.appearance_state.clone() {
                AppearanceState::Overlay => {
                    // A cross-bar morph is already on screen: finish it, then apply the newest
                    // config instead of restarting halfway through the transition.
                    self.config_reapply_pending = true;
                    return;
                }
                AppearanceState::Retract { .. } => {
                    // still retracting toward the other side: let it finish, the swap reads the
                    // newest config
                    if crosses_bar {
                        return;
                    }
                    self.dirty = true;
                    self.appearance_state = AppearanceState::Idle;
                    self.preset_swap_gen += 1;
                    self.island.cancel_preset_exit();
                }
                AppearanceState::AwaitBlank { gen, .. } => {
                    // A config apply that arrived while a cross-bar switch was waiting for its
                    // blank frame: keep waiting with the newest target, or drop the wait when it
                    // reverted to this side.
                    if crosses_bar {
                        self.appearance_state = AppearanceState::AwaitBlank { gen, cfg: c };
                        return;
                    }
                    self.appearance_state = AppearanceState::Idle;
                    self.preset_swap_gen += 1;
                    self.frame_pending = false;
                }
                _ => {}
            }
        }
        if appearance_changed
            && crosses_bar
            && self.configured
            && !matches!(self.appearance_state, AppearanceState::ApplyTarget { .. })
        {
            // Morph the old shell into the new one on the full-width panel overlay whenever
            // neither side has a Top Bar dropdown open (a dropdown lives on the panel surface,
            // which the overlay repurposes for the transition).
            let old_bar_panel =
                self.cfg.appearance.is_bar() && crate::island::bar_panel_state(self.island.state);
            let target_state = if self.cfg.appearance.is_bar()
                && !c.appearance.is_bar()
                && matches!(
                    self.island.state,
                    St::BarVolume | St::BarBattery | St::BarNotifs | St::AppLauncher
                ) {
                St::Idle
            } else {
                self.island.state
            };
            let new_bar_panel =
                c.appearance.is_bar() && crate::island::bar_panel_state(target_state);
            if !old_bar_panel && !new_bar_panel {
                if self.start_preset_overlay(c.clone(), target_state) {
                    self.redraw();
                    return;
                }
            }
            // Fallback when the overlay cannot start (e.g. panel width not configured yet):
            // retract the outgoing look first; TimerEv::PresetSwap then swaps the geometry.
            self.preset_swap_gen += 1;
            let g = self.preset_swap_gen;
            self.appearance_state = AppearanceState::Retract { gen: g };
            self.island.start_preset_exit();
            self.last_frame = None;
            self.frame_cb_ms = None;
            self.cb_dt = None;
            self.redraw();
            let ms = (island::PRESET_EXIT * 1000.0).ceil() as u64;
            self.schedule(ms, TimerEv::PresetSwap(g));
            return;
        }
        let bar_height_changed = (self.cfg.bar_height - c.bar_height).abs() > 0.01;
        let was_bar = self.cfg.appearance.is_bar();
        // The height only drives the Top Bar's layer geometry. Changing it while Classic /
        // Notch / Curved Notch is active must not reconfigure that layer.
        let bar_height_changed = bar_height_changed && (was_bar || c.appearance.is_bar());
        let saver_changed = self.cfg.power_saver != c.power_saver;
        let bubble_before = self.cfg.update_bubble;
        self.cfg = c.clone();
        let now_bar = c.appearance.is_bar();
        // Drive the appearance transition: Classic / Notch / Curved Notch share one layer
        // geometry and morph their shell in place; a switch between the Top Bar presets and
        // Classic/Notch swaps the surface geometry and snaps the shell (no transition animation).
        if !self.configured {
            self.island.set_appearance_look(c.appearance, false);
        } else if appearance_changed {
            if was_bar == now_bar {
                self.island.set_appearance_look(c.appearance, true);
            } else {
                self.island.set_appearance_look(c.appearance, false);
                self.snap_island_on_draw = true;
                // unfold the incoming look from the top edge; not after the overlay morph,
                // which already ends on the finished look (unfolding again flashed it)
                if !matches!(
                    self.appearance_state,
                    AppearanceState::ApplyTarget { finishing: true }
                ) {
                    self.island.start_preset_reveal();
                }
            }
        }
        if appearance_changed || bar_height_changed {
            // the cached destination carries the previous preset's dimensions/radius
            self.island.invalidate_target();
            self.prev_dmg = None;
            if appearance_changed && was_bar != now_bar {
                if was_bar {
                    if matches!(
                        self.island.state,
                        St::BarVolume | St::BarBattery | St::BarNotifs | St::AppLauncher
                    ) {
                        self.go_resting();
                    }
                    if !matches!(
                        self.appearance_state,
                        AppearanceState::ApplyTarget { finishing: true }
                    ) {
                        self.hide_panel_surface();
                    }
                } else if !matches!(
                    self.appearance_state,
                    AppearanceState::ApplyTarget { finishing: true }
                ) {
                    self.ensure_panel_alloc();
                }
                // Re-home exclusive keyboard focus (bar surface vs panel surface).
                self.kb_exclusive = false;
                self.panel_layer
                    .set_keyboard_interactivity(KeyboardInteractivity::None);
                self.panel_layer.commit();
                self.layer
                    .set_keyboard_interactivity(KeyboardInteractivity::None);
                self.layer.commit();
                self.apply_kb_focus();
            }
            if self.configured {
                if appearance_changed && was_bar == now_bar {
                    // Same layer geometry (Classic / Notch / Curved Notch): morph in place
                    // without reconfiguring or moving the layer surface.
                    self.redraw();
                } else if appearance_changed || bar_height_changed {
                    // Layer geometry: fixed centred buffer for Classic/Notch; full-width
                    // adjustable strip for the Top Bar. Height changes while in Bar also
                    // reconfigure the bar surface and move the panel surface's top margin.
                    if was_bar != now_bar
                        && !matches!(self.appearance_state, AppearanceState::ApplyTarget { .. })
                    {
                        // A cross-bar switch must never show the old look stretched into the new
                        // layer geometry: detach the last buffer with a transparent commit first.
                        self.blank_main_surface();
                    }
                    configure_layer(&self.layer, c.appearance, c.bar_height);
                    self.layer.commit();
                    if (now_bar || was_bar)
                        && !matches!(
                            self.appearance_state,
                            AppearanceState::ApplyTarget { finishing: true }
                        )
                    {
                        self.panel_layer.set_margin(
                            c.bar_height.clamp(28.0, 56.0).ceil() as i32,
                            0,
                            0,
                            0,
                        );
                        self.panel_layer.commit();
                    }
                    self.configured = false;
                    self.frame_pending = false;
                    // The incoming surface must start its reveal from the first frame, not with
                    // a dt that spans the reconfiguration gap (which jumped the unfold ahead).
                    self.last_frame = None;
                    self.frame_cb_ms = None;
                    self.cb_dt = None;
                }
            }
        }
        timeinfo::set_24h(c.clock_24h);
        timeinfo::set_seconds(c.clock_seconds);
        self.theme.set_pywal(c.pywal);
        self.island.set_enabled(
            c.islands.omni,
            c.islands.music,
            c.islands.visualizer,
            c.islands.timer,
        );
        // a now-disabled selected island falls back to the clock
        let still_ok = match self.island.sel {
            Sel::Omni => c.islands.omni,
            Sel::Music => c.islands.music,
            Sel::Timer => c.islands.timer,
            Sel::Lyrics => c.islands.lyrics,
            Sel::Visualizer => c.islands.visualizer,
            Sel::Clock => true,
        };
        if !still_ok {
            let was = self.island.sel;
            self.island.sel = Sel::Clock;
            let active = match was {
                Sel::Omni => matches!(self.island.state, St::Omni | St::OmniExpanded),
                Sel::Music => matches!(self.island.state, St::MusicCompact | St::MusicExpanded),
                Sel::Timer => matches!(self.island.state, St::TimerCompact | St::TimerExpanded),
                Sel::Lyrics => self.island.state == St::Lyrics,
                Sel::Visualizer => self.island.state == St::Visualizer,
                Sel::Clock => false,
            };
            if active {
                self.go_resting();
            }
        }
        // lyrics: start/stop the external backend
        if c.islands.lyrics {
            self.start_lyrics();
        } else {
            if let Some(mut ch) = self.lyrics_child.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
            let ch = self.lyrics.reset();
            self.lyrics_changed(ch);
        }
        self.sync_lyrics_flag();
        // persistent workspaces belong to the Top Bar presets only: keep 1..N alive in Hyprland
        // while the toggle and a bar appearance are active, and clear the rules we added when
        // it is turned off, the count changes, or Classic/Notch/Curved Notch is selected.
        let keep_ws = c.bar_ws_persistent && c.appearance.is_bar();
        if keep_ws {
            let want = c.bar_ws_count.clamp(1, 10);
            if self.ws_rules != Some(want) {
                hypr::set_persistent_workspaces(Some(want));
                self.ws_rules = Some(want);
            }
        } else {
            // Always clear (not only when this process previously enabled them): a stale
            // persistent rule from an earlier run would otherwise keep the extra workspaces
            // alive, and the Classic/Notch workspace popup would still show them.
            self.ws_rules = None;
            hypr::set_persistent_workspaces(None);
        }
        // tray
        let _ = self.tray_tx.send(TrayCmd::SetActive(c.tray_enabled));
        if !c.tray_enabled {
            self.tray.close_menu();
            self.tray.items.clear();
        }
        if saver_changed {
            self.set_power_saver(c.power_saver);
        }
        if c.update_bubble && !bubble_before {
            self.update_gen += 1;
            let g = self.update_gen;
            self.schedule(1500, TimerEv::UpdatePoll(g));
        } else if !c.update_bubble && bubble_before {
            self.update_gen += 1;
        }
        if c.music_hover_expand && self.hover && self.over_media_hit() && self.can_hover_expand() {
            self.hgen += 1;
            self.schedule(250, TimerEv::HoverExpand(self.hgen));
        }
        self.redraw();
    }
}
