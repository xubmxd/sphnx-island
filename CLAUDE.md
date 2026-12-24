# island-shell

Rust Wayland layer-shell "dynamic island" for Hyprland. Immediate-mode rendering
with tiny-skia into one 1100x680 logical surface (`SURF_W`/`SURF_H` in
`src/island.rs`), scaled by `gfx::gscale()`.

## Motion contract (do not regress)

The animation is a direct port of the user's quickshell config
(`~/.config/quickshell/shell.qml` and `components/*.qml`). That config is the
source of truth. If it changes, re-read it and update this file; do not invent
new timings.

Exact reference values:

| Element | Timing | Easing |
|---|---|---|
| Island width, height, radius | 400 ms | `OutQuint` |
| Content opacity | 400 ms | `OutQuint` |
| Content scale | 400 ms | `OutQuint` |
| Toggle knob / slider fill | 150 ms | `OutCubic` |
| OSD bar | 150 ms | `OutQuad` |
| Power item selection | 200 ms | `OutQuint` |
| Dashboard view fade | 230 ms | `OutCubic` |
| Scroll | 200 ms | `OutQuint` |

Content scale: `0.45 -> 1.0` when a state becomes active, `1.0 -> 0.45` when it
leaves, about the island center (`transformOrigin: Item.Center`).
`St::OmniExpanded` is the exception: `0.92 -> 1.0` from the island's **top**
edge (`transformOrigin: Item.Top`).

### Where it lives

- `src/motion.rs` — `Tween { from, to, t, dur, ease }` and the easings.
  `Tween::set()` mimics a QML `Behavior`: when the target changes it restarts
  from the *current* value and runs the full duration again. `jump()` is
  instant. There are no springs in this project.
- `src/island.rs`
  - `w`, `h`, `r` are `Tween::new(..., 0.4, out_quint)`.
  - `set_state()` captures the currently visible content into the outgoing
    slot and starts a new 400 ms cross-fade. Rapid A->B->A reversals resume
    from the current opacity/scale (`out_a0/out_s0/in_a0/in_s0`).
  - `content_anim()` = incoming `(alpha, scale)`, `outgoing_anim()` =
    outgoing `(alpha, scale)`.
  - `draw_content_pair()` renders **both** states during the fade, ordered by
    `z_rank()` so the QML sibling stacking is preserved.
  - Content is laid out in the **animating** island rect (`anchors.fill:
    parent`), never in the destination size.
- `src/gfx.rs` — `set_content_scale(scale, cx, cy)` / `reset_content_scale()`
  apply a global scale-about-a-point to every shape (`tf()`) and to text
  (`draw_text()` re-rasterizes at the scaled size). This is what makes the
  0.45 -> 1.0 content scale crisp without an offscreen buffer.

### Invariants

- Never replace the island tweens with springs, lerp, or exponential
  smoothing. OutQuint has no overshoot and a long tail; that is the look.
- Never change a duration/easing without checking the quickshell reference.
- Content must keep being laid out in the animating rect. Laying it out at the
  target size causes a visible reflow/pop.
- Keep the cross-fade: outgoing content fades to 0 and scales back to its base
  while incoming fades in and scales up. Drawing only the incoming state
  leaves the island empty for most of the 400 ms.
- Any new state must be added to `base_scale()` (0.45 unless it is a top-origin
  panel) and `z_rank()`.
- `set_content_scale()` must be followed by `reset_content_scale()` before the
  island mask is built, the timer bubble is drawn, or the background is drawn.
  A leaked scale silently scales the clip mask.
- Every animated value must be advanced in `step()`, retargeted in
  `retarget()`, and included in `animating()`. Missing it in `animating()`
  freezes the redraw loop mid-transition.
- `main.rs` calls `gfx::set_snap(!island.morphing())`. `draw_text()` also
  disables glyph snapping internally whenever content scale != 1.

### Verifying animation changes

1. `cargo test` (motion tests cover endpoints, retargeting, OutQuint shape).
2. `cargo build --release`.
3. For visual checks, temporarily add a `#[cfg(test)]` module in
   `src/island.rs` that builds a `Ctx` (`Fonts::load`, `Theme::new`,
   `Dash::new`, `Launcher::new`, `TimerModel::new`, empty notifications/music),
   calls `retarget()` + `step(1.0/60.0)` + `render()` per frame, and saves
   `Pixmap::save_png()` frames. Remove the module afterwards.

## Working on this repo

- `cargo test` and `cargo build --release` must pass.
- The app is a live Wayland client. Do not kill a running `island-shell`
  without asking; it is usually started manually from `target/release`.
- Pre-existing warnings: unused `viewport` field (`main.rs`) and `tH` naming in
  `slider()` (`island.rs`).

## Appearance presets (Classic / Notch)

`src/appearance.rs` owns presentation only; `island.rs` still lays every state out in *logical*,
unscaled pixels with Classic's own numbers. The config key is `appearance` (`"classic"` default,
`"notch"`, `"curved-notch"`, `"bar"`, `"floating-bar"`; the draft name `"capsule"` still loads and
is written back as `"notch"`). IPC: `island-shell ipc appearance` prints the current slug,
`nextAppearance` cycles, `setAppearance <slug|label>` sets one (also accepts `capsule`,
`top bar`, `floating`, `pill`); both persist to the config and apply live through the same path
as the Settings row.

### Appearance switching motion

Switching appearance is animated in `Island` (driven from `App::apply_config`), and the switch
must be interruptible (cycling fast resumes from the current blend).

- **Classic <-> Notch <-> Curved Notch morphs in place** (400 ms `OutQuint`, `PRESET_MORPH`):
  the three presets share one layer geometry (anchors TOP, size `SURF_W x SURF_H`, margin 0),
  so `apply_config` does **not** reconfigure the layer for these switches.
  Classic's 5 px float is `Appearance::top_offset()` added to the island rect (`bar_panel_rect_for`
  non-bar branch), never a layer margin; its exclusive zone is `NOTCH_ZONE + top_offset` (45 px)
  so application windows still clear the pill's bottom edge. `Island::set_appearance_look` blends `(classic, curved)`
  weights (`appearance::look_weights`) from the current look to the new preset; `preset_look()`
  drives `appearance::morph_clip_path` / `draw_morph_surface` — one cubic top-corner family
  (signed offset `ex`: Classic rounded inward, Curved Notch flared outward; `ey` drop; animated
  bottom radius `r`) whose pure weights reproduce the old Classic/Notch/Curved shapes exactly.
  The Classic border alpha is scaled by the classic weight, `state_content_rect` eases the PAD
  inset by the same weight, the top-corner flare (`appearance_flare`) feeds the mask/clear/damage/
  input boxes, the Classic-transparent calendar panel fades in with `notch_panel = 1 - classic`,
  and the timer bubble blends between its Classic and notch positions. `w/h/r` keep tweening to
  the new preset's metrics with the same 400 ms `OutQuint`, so rect and shell morph together.
- **Entering / leaving Top Bar** swaps the layer geometry in two phases so the outgoing look never
  pops out: `apply_config` first starts `preset_exit` (`PRESET_EXIT` = 0.16 s `OutQuad`) and
  stores the change as pending (`preset_swap_pending`); the current surface retracts upward into
  the top edge with the shared wipe/feather (`render`, `render_bar_strip`, `render_bar_panel`),
  and `TimerEv::PresetSwap` then runs the actual config swap. `preset_swapping` lets that call
  through the pending guard; the new surface starts `preset_in` (`PRESET_REVEAL` = 0.26 s
  `OutCubic`) and unfolds downward from the same top edge (top rows first, 10-16 px soft leading
  edge; `reveal_rows_from_top`). Repeated config applies while pending either keep the target or
  cancel it (reverted / back to the current side) and abort the retract. Both tweens are part of
  `animating()` (and `preset_in/exit` feed `morphing()`), so the redraw loop drives them.
  `TimerEv::PresetSwap` retries every 16 ms until `island.preset_exit_done()` before swapping:
  reconfiguring while any of the old look is still painted makes the compositor show the last
  old buffer stretched into the new layer geometry (a flash most visible coming from the notch
  presets, which attach at y=0); the geometry swap also clears `last_frame` so the incoming
  reveal starts at t=0 instead of skipping the reconfiguration gap.
- **Bar <-> Floating Bar** share one layer geometry, so the strip morphs in place over the same
  400 ms `OutQuint` (`Island::floating_t`, exposed as `bar_floating()` 0..1).
  `appearance::floating_shape_blend` interpolates the silhouette from the flat full-width strip
  to the floating capsule (side margins, rounded caps, clock tab depth and curved seams);
  `draw_bar` blends the fill colour/alpha, edge padding, text/accent colours, clock hit span and
  outline alpha from the same value, and the bar input region follows it in `main.rs`. The tween
  is retargeted with `Tween::set`, so cycling Bar/Floating mid-flight resumes from the current
  blend; it is stepped in `step()`, checked in `animating()`/`morphing()`, and auto-snapped in
  `retarget()` when settled.
- **Cross-bar switch (Classic / Notch / Curved Notch <-> Bar / Floating Bar) morphs through the
  full-width `PresetOverlay`** (unless a Top Bar dropdown is open, or the panel width is not
  configured yet, in which case it falls back to the `preset_exit`/`preset_reveal` retract/reveal).
  `apply_config_with` starts the overlay, which morphs the shell shape from one preset into the
  other over 400 ms `OutQuint` (e.g. Curved Notch's attached flare growing into the full Top Bar
  strip) while the layer geometry is swapped underneath at the end. Switching Bar <-> Floating Bar
  and Classic <-> Notch <-> Curved Notch still animate in place as described above.
  It captures content-only frames via `Island::snapshot_frame` (`Island::snapshot_only` skips the
  shell background; `bar_ui::draw_bar(..., chrome=false)` skips the bar background/outline), builds
  old/new `appearance::ShellShape` (`ShellShape::island` / `flat` / `floating`), and morphs the
  shell with `ShellShape::lerp` over 400 ms `OutQuint` while `panel_layer` is reconfigured to
  margin 0 / full-width overlay height (`overlay_height` covers both shells and any snapshot alpha
  below them, e.g. tray popups, input region empty). The overlay is only started once the panel
  layer's first configure has reported the output width (`panel_w` starts at 0, so an early switch
  falls back to the retract/reveal path instead of guessing 1100 px); stale panel configures whose
  size does not match the requested overlay canvas are ignored.
  The old main surface is cleared to transparent but keeps its old geometry during the whole
  transition; `request_frame` / `frame()` keep the loop on the panel surface while the overlay is
  active. Both snapshots are clipped through the same morphed shell mask used for the background,
  so old floating-bar content can never leak outside the shrinking pill. The target main-layer
  geometry is applied only at handoff, and the frozen final overlay frame stays visible until the
  target surface has configured and committed its first frame, then `hide_overlay_panel` clears and
  shrinks the panel surface back to its hidden 1 px strip at margin `bar_height`, so the compositor
  never shows stale surface content below the overlay. Old content dissolves in raw progress
  0.0-0.20 while the shell is still morphing and new content fades in 0.18-0.70, so the outgoing
  floating bar never stays pinned through the shape change and the incoming layout is already
  visible while the shell settles. When the target is Floating Bar its center tab is scaled in only
  once the shell is essentially full width (and scaled out immediately when leaving Floating), so
  the tab never lingers as a bottom notch/top seam on an intermediate pill. At t=1
  (`TimerEv::OverlayFinish`) the target config is applied with `preset_overlay_finishing` (snaps
  look, keeps the panel surface up, reconfigures the main layer to the target geometry); the next
  main configure sets `snap_island_on_draw` so `Island::snap_to_target` jumps w/h/r and content
  state (no second 400 ms rect morph after the overlay), draws the target underneath the final
  overlay frame, and `draw()` calls `hide_overlay_panel` once `layer_geometry_matches` confirms the
  target geometry. Config applies arriving during the overlay set `config_reapply_pending` and run
  again after it finishes.
  The panel layer's `wp_viewport` destination must always track the logical panel size; under
  fractional scaling Hyprland derives the layer geometry of a buffer-only commit from the viewport
  destination. Never force `panel_h` ahead of the configure (it made the hidden 1 px configure
  early-return without refreshing the viewport, so Hyprland kept the old geometry and skipped the
  next overlay's configure, leaving `preset_overlay` unready/stuck). `set_panel_surface_size`
  refreshes the destination even when the size is unchanged (`panel_size_apply`), and the overlay
  configure filter (`overlay_configure_matches`) only accepts the requested canvas dimensions.
- `retarget()` auto-snaps the look to `cx.cfg.appearance` whenever `preset_t` and `floating_t`
  are done, which keeps direct `Island` users/tests in sync; the App starts the morph before the
  next retarget.
- IPC `nextAppearance` / `setAppearance` and the Settings appearance row all go through
  `apply_config`, so they get the same animation.

- **The Notch is one projection, not a second layout.** `appearance::scale()` is applied by
  `gfx::set_scene_scale(scale, SURF_W/2, 0)` around the whole island `render()`, so the panel, its
  content, every glyph (re-rasterized at the projected size), the bubbles and the tray are all
  drawn through that one transform. It is **1.0** (see below); the projection stays in place so the
  rendered size is one constant, but never lay content out in a scaled space: a second layout
  drifts and text ends up out of proportion with the components beside it.
- Input goes the other way: `appearance::to_logical_point()` maps the pointer back, and
  `to_screen_rect()` projects a logical rect for resize/hit/damage math (all in screen px).
- Geometry (`metrics`): a state with its own padded surface (`own_surface`: dashboard, calendar,
  wallpaper/GIF picker, chat, launcher, notification centre, timer setup) grows by `PAD_X` / `PAD_Y`
  on every side, so its content keeps Classic's size; every other state is a row of at least the
  resting notch (`max(notch, w) x max(40, h)`) and gets `content_rect` = the panel itself.
- **Curved Notch** is the same attached black panel with the sides flaring outward into the top
  edge: each top corner is a concave shoulder fillet (`appearance::shoulder()`: `fx` out, `fy`
  down, both shrinking with the panel), then a straight side, then the large rounded bottom
  corners (`CURVED_NOTCH_EXPANDED_RADIUS`, 48). The flare reaches `appearance::flare()` past the
  panel rect on each side, so the shape is wider than the rect it is laid out in:
  `Island::render()` grows its mask/clear box by the flare and `main.rs` grows the damage band and
  the input region by it. Content stays inside the rect, so nothing is clipped, and the flare tip
  is tangent to the top edge (the panel is only `fx` wider at `y = 0`). `SURF_W` is 1100 so the
  widest panel (three-card calendar 982, or a 1000 px lyric row) plus its 26 px flare on each side
  and the floating timer / update bubble (10 + 32) stay inside the buffer; at 1000 the three-card
  calendar's shoulders hit the surface edge and were cut into a straight vertical edge.
- The resting notch is **exactly Classic's clock pill, 1:1 on screen** (`140 x 40`, radius 20): the
  resting notch reading as "small" was the bug that made `NOTCH_SCALE` 1.0. It draws the time
  (`ui::CLOCK`, no date). A tall Notch panel places the timer bubble inside its right edge with
  `appearance::timer_pos()`; a timer on the resting pill floats 10 px beyond the edge.
- `state_content_rect()` insets only `own_surface` states. Taller row states such as the 50 px
  notification toast and 60 px OSD still draw in the full panel rect; height alone must not turn a
  row into a padded panel or clip its contents.
- The layer's exclusive zone is `NOTCH_ZONE` (40 px, the resting height, same as Classic), so a
  resting island never overlays a window; tall panels are overlays, exactly like Classic's.
  The resting notch must never be taller than Classic's pill: that height is the exclusive zone.

## Top Bar preset (stage 19)

`Appearance::Bar` (config `"bar"`, label "Top Bar") is the Waybar-inspired layout (the
`Floating Bar` preset below shares this layout with a different strip silhouette). It is a
different shell layout on top of the same content renderers, not just a container skin:

- **Two layer surfaces (do not merge them back into one).** The bar surface (`self.layer`,
  namespace `custom-island`, anchored `TOP | LEFT | RIGHT`, requested height
  `cfg.bar_height` — default `BAR_H` = 36, configurable 36/40/44 via `C_BAR_HEIGHT`, exclusive
  zone = bar height) is a fixed full-width strip that **never resizes when panels open or
  close**. The panel surface (`self.panel_layer`, same namespace, anchored `TOP | LEFT | RIGHT`
  with `margin_top = bar_height` and `exclusive_zone = -1` so it ignores the bar's zone) sits
  below it and hosts every dropdown panel plus tray tooltips/menus. Changing `bar_height` in
  Settings reconfigures the bar surface and moves the panel margin (then waits for configure). A single full-width surface that
  grew/shrunk with panels made Hyprland's layer animation flex the whole top bar on every open
  (`animation = layers`); the bar strip must keep its geometry constant. Panel local y=0 is the
  screen's y=`cfg.bar_height` (`rect()` returns the panel's local rect starting at `BAR_GAP` = 0).
- **Panel surface lifecycle**: at startup it is committed as a 1 px transparent strip and stays
  mapped. `draw_inner_bar` grows it on demand (`panel_layer.set_size(0, ceil(need))` +
  `panel_configured = false`, wait for configure) for a dropdown (`bar_panel_target_bottom()` +
  2) or tray popup; while anything below the bar is visible it only grows. When a close finishes
  (`!bar_panel_visible()` and `!settled()` is false) it renders/commits a completely transparent
  frame (`panel_blank`), then shrinks back to 1 px and releases its pixmap/mask/shm pool
  (`reset_panel_pool`). The bar surface itself is only reconfigured by `configure_layer` when
  entering/leaving `Bar`. `configure` distinguishes `self.panel_layer` from `self.layer`.
- **Hits stay in screen coordinates**: panel-surface hits are translated by `+BAR_H` when merged
  into `self.hits` (stored island rect fields `left_rect`, `note_view` are shifted the same way),
  and `PointerEvent`s on the panel surface
  add `BAR_H` to their local y before hit-testing. Panel input region is its local panel card +
  tray menu rect (empty at idle); bar input region is the full strip. Keyboard focus
  (`apply_kb_focus`) switches to `panel_layer` in bar mode.
- `src/bar_ui.rs` draws the bar: left = workspace pills (active accent pill, click
  `Act::BarWorkspace(id)` -> `hypr::switch_workspace`, which must use the Hyprland 0.57 Lua
  dispatcher `hl.dispatch(hl.dsp.focus({ workspace = N }))`; `hyprctl dispatch workspace N`
  fails to parse in Lua) + divider + media pill (art, elided
  title, 5-bar visualizer; `Act::BarMedia`) + lyrics pill; **centre** = date/time clock
  (`Act::BarCalendar`); right = settings sliders (`BarSettings`), bell + unread badge (`BarNotif`),
  battery (`BarBattery` -> compact battery popover), volume + brightness (sun icon + %, `BarVolume` /
  `BarBrightness` -> compact volume+brightness popover anchored under whichever module opened it;
  wheel adjusts volume/brightness), active timer (`TimerExpand`), updates arrow (`BarUpdates`),
  then the tray bubbles via
  `tray_ui::draw_bubbles` (its `TrayParams::surf_w` clamps the menu; `draw_popups` renders
  tooltip/menu on the panel surface with a vertically translated `cy`).
  **Workspace overflow**: the clock never moves. With up to 5 workspace pills the media pill
  sits after the workspace pills and the lyric pill follows it on the left, both elided into the
  room left of the centred clock. With **more than 5** workspace pills (`ws_ids.len() > 5`) the
  lyric pill relocates to the free span right of the clock (between the clock and the right
  cluster/tray, centred in that span) while the media pill keeps the left span, so the lyrics
  still get room to load instead of colliding with the clock. `draw_bar` draws the right cluster
  first only to learn its left edge (and reserves the tray bubble width from `layout.tray_right`).
  **Persistent workspaces**: `cfg.bar_ws_persistent` (`T_BAR_WS_PERSISTENT`) + `cfg.bar_ws_count`
  (`C_BAR_WS_COUNT`, 1-10) keep workspaces 1..N alive in Hyprland: `apply_config` calls
  `hypr::set_persistent_workspaces` (`hl.workspace_rule({ workspace = "i", persistent = true/false })`
  for 1..=10, tracked in `App::ws_rules` so turning it off clears the rules we added) and
  `bar_ui` unions 1..=N into the displayed workspace pills so they appear immediately and stay
  visible even before Hyprland creates a workspace.
  Modules can be hidden from Settings (`cfg.bar_workspaces`, `bar_media`, `bar_lyrics`,
  `bar_clock`, `bar_volume`, `bar_brightness`, `bar_battery`, `bar_notifications`,
  `bar_settings`) and `cfg.bar_labels` hides the percentage text next to volume/brightness/battery
  (icon-only compact modules).
  When `islands.lyrics` and `cfg.bar_lyrics` are on and the backend has/loading lyrics, a lyrics
  pill follows the media pill (`Act::BarLyrics`, current synced line or "Searching lyrics…", click
  opens the player). On the left it shares the span up to the centred clock; with >5 workspace
  pills it moves to the right-of-clock span. The media title yields space (max 110 px) when
  lyrics are shown on the same side, and both elide to the available width. Line changes use the same animation as
  the Classic lyrics pill (`lyr_y`/`lyr_a` tweens: previous line slides up 22 px and fades out,
  new line rises from below; 260 ms y / 220 ms alpha OutCubic); the pill width covers the wider of
  current/previous line during the transition. The module can be hidden with `cfg.bar_lyrics`.
  The media visualizer runs off `cx.vis_phase`, and `vis_active()` includes the Top Bar while a
  track is playing so the 16 ms `TimerEv::Vis` redraw loop keeps the bar pill animating even when
  no island panel is open (`on_mpris` also redraws the bar for non-position changes).
  Workspace switches animate the active pill: `bar_ws_switch` (260 ms `OutQuint`, restarted in
  `retarget` when `ws_active` changes, stepped/awaited in `step`/`animating`) slides and slightly
  stretches the accent indicator between the previous/current workspace pills (label colours
  cross-fade); a newly created workspace pops in from 0.65 scale because it has no previous pill
  rect. This replaces the Classic `WorkspaceOsd` in Bar mode.
  Hover washes use `cx.hover` (bar acts are allowed in `update_hover`) and active accents.
- **Start menu (Bar app launcher)**: a left-side four-square start button
  (`cfg.bar_start`, `Act::BarStart`) toggles `St::AppLauncher`; `App::go` calls
  `Launcher::open_bar` in Bar mode (loads the full app list once, favorites pinned first) and
  the ordinary `open` otherwise. `src/start_ui.rs` draws the Top Bar version inside the attached
  dropdown as a Windows-style 560x464 panel **docked completely flush to the screen's left edge**
  (`bar_panel_left_flush`; square bottom-left, straight left side, no left shoulder/curve, while
  the right side keeps the curved bar join + rounded bottom-right corner via
  `appearance::bar_popup_path_left_flush`, also used while it collapses): search
  field (reuses `Launcher`'s `LineEdit`/clipboard/selection), "All apps" header + count,
  pageable 4x3 grid (12 tiles; `GRID_COLS`/`GRID_ROWS`/`GRID_VISIBLE` in `apps.rs`, 48 px icons
  loaded lazily for the visible page only, bounded 64-entry icon cache, missing-icon letter
  tiles, favorite dot, hover/selected washes and `Act::AppPick(idx)`), and a footer with
  keyboard hints + page indicator. Keyboard uses `grid_move` (arrows/Tab), `grid_page`
  (PageUp/PageDown/wheel), Enter launches, Ctrl+F pins, Esc clears search then closes; clicks
  launch, right-click pins. Classic/Notch keep the original horizontal carousel
  (`draw_launcher`). `Act::AppPick` is in the Top Bar hover whitelist so tiles get hover washes.
- `gfx::bell()` is one smooth bell silhouette (dome + rim + clapper) shared by the bar bell,
  notification cards/toasts and both empty states, instead of the old rounded-rect blob; the empty
  states use a smaller 2.4/1.8 scale.
- **Settings is docked flush to the right screen edge** (`bar_panel_right_flush`): mirror of the
  Start menu's left-flush docking — `appearance::bar_popup_path_right_flush` keeps a straight
  right side and square bottom-right corner (no right shoulder/bottom curve) while the left side
  keeps the curved shoulder join and rounded bottom-left corner. `bar_panel_rect_for` puts it at
  `surf_w - w`, and the panel surface input region / damage band extend from `x - flank` to the
  right edge (`main.rs` `bar_panel_right_flush()` branches).
- **Custom compact bar popovers**: volume, battery and the notification bell no longer open the
  island Dashboard / big notification centre in Bar mode. `St::BarVolume` (236x140: speaker/mute
  button `Act::BarMute`, volume percentage + `Act::Slider(1)` track, then brightness percentage +
  `Act::Slider(0)` track when `cx.bright >= 0`), `St::BarBattery`
  (236x108: level, charging/remaining and health/cycles) and `St::BarNotifs` (330 wide, compact
  newest-first rows with Dismiss/Clear all and wheel scrolling) are drawn in `island.rs` and
  anchored under their modules. Volume module also accepts wheel (step volume) and middle-click
  (mute); leaving Bar closes these popovers and restores the resting island state. Dashboard is
  still reachable via IPC but is not triggered from the bar.
- The volume/brightness OSD works in Bar mode too (`show_osd` allows the resting states, and
  the `self.hover` guard is skipped for Bar because the full-width strip is almost always under
  the pointer). `poll_volume` and the brightness tick must not short-circuit Bar mode to a plain
  redraw, or the OSD never appears.
- **Resting island states live in the bar modules, not in a panel.** `bar_panel_state()` is
  false for Idle, Omni, MusicCompact, Lyrics, Visualizer and TimerCompact; `draw_incoming` /
  `draw_outgoing` skip them in Bar mode, and `render_bar_panel` draws no panel unless
  `bar_panel_visible()` (a panel state is current, or fading out). Expanded states
  (Dashboard, Calendar, player, Settings, Notifications, launcher, pickers, OSD, toasts, updates,
  timer setup) reuse the ordinary `draw_state` inside the animating dropdown rect.
  `WorkspaceOsd` is suppressed in bar mode (workspace pills show the state in place).
- **Panel positioning**: panels anchor horizontally under the bar module that opened them
  (`bar_ui::BarLayout` stores each module's centre: Dashboard under volume/battery depending on
  which was clicked, Notifications/toasts under the bell, Settings under the gear, Calendar under
  the clock, player/lyrics under the media/lyrics pill, timer/updates under their modules; others
  centre). `bar_panel_rect_for()` clamps the panel to an 8 px screen margin.
- **Panel motion (Top Bar has its own Waybar-style animation, not the 400 ms island morph)**:
  opening `BAR_MORPH` = 0.24 s `OutCubic`, closing `BAR_CLOSE` = 0.20 s `OutQuad`
  (`morph_dur()` uses the faster close when `bar_closing`). Collapse guidance in full:
  `bar-popup-motion.md`. The collapse content dissolves and settles toward the bar join
  (alpha = shell remaining height, scale 1.0 -> 0.965, top-origin pivot) instead of clipping
  opaque rows; the shell background stays opaque; the opened bar module stays highlighted until
  the shell is gone; a mid-collapse re-open resumes from the drawn alpha/scale. Content scales
  0.94 -> 1.0 on open, top-origin (bar join) for panel states, never 0.45.
  **Panel-to-panel switches** (`bar_switching`) use
  `BAR_SWITCH` = 0.30 s `OutQuint`: `bar_anchor_x` updates under the new module over that time
  (rather than the rect jumping sideways), `w`/`h`/`r` morph concurrently with the same curve,
  and the two contents slide on a shared axis (`bar_switch_slide`: outgoing drifts 12 px opposite
  the travel while fading/scaling back, incoming enters 18 px from the travel direction and
  settles; direction = sign(new anchor - current anchor), 0 for same-module size changes).
  Never jump `bar_panel_anchor` on a panel-to-panel change; only the resting -> open drop-in
  snaps to the module.
  `BAR_GAP` is 0 and panels are **curved-notch attached** tabs — the join with the bar flares
  outward through concave shoulders (`appearance::bar_popup_path`, 20 px rounded bottom corners; no outline/hairline). Top Bar popups use
  their own softer shoulder geometry (`bar_shoulder`: `BAR_FLARE_X` 34 / `BAR_FLARE_Y` 56, capped
  by panel size) with **quintic Bezier shoulders** (zero curvature at both ends, so the curve eases
  out of the bar edge and into the straight side) instead of the Curved Notch preset's single
  cubic. The flare reaches past the panel rect, so the mask/`clear_outside_rect` box, input region,
  horizontal anchor clamp (`8 + bar_shoulder fx`) and panel damage band all grow by
  `bar_shoulder().0`. Neither the bar nor attached popups draw a hairline (`bar_ui` paints only
  the near-black strip and `render_bar_panel`/tray popups skip the outline), so the popup joins
  seamlessly with no light border. `render_bar_panel` **unfolds the notch downward from the
  bar edge and collapses it back up**: the panel shape and its clip mask use height
  `ah * presence`, while the content is drawn at full size underneath and revealed by the mask.
  Opening fades/scales the content in (`0.94 -> 1`). Closing keeps the shell background opaque
  (`bg_a = 1.0`) while the content alpha follows the remaining shell height and its scale settles
  to 0.965 (`outgoing_anim` bar-closing branch, top-origin pivot), so the notch visibly retracts
  upward into the bar and nothing is sliced at full opacity; `bar_panel_visible()` ends at
  `BAR_CLOSE`. While the shell is partially unfolded (`reveal_h < ah`), `draw_edge_feather` paints
  a 20 px gradient of `NOTCH_BG` along the moving bottom edge so text dissolves instead of being
  cut. The bar module's active highlight stays on through the closing transition
  (`render_bar_strip` passes `prev_state` while the panel is still retracting).
  A dropdown opens at its final size immediately (`bar_open_done` jumps w/h/r on
  the resting -> panel transition; no grow-from-pill), panel-to-panel size changes tween over
  240 ms `OutCubic`, and closing holds the panel dimensions while it collapses before the panel
  surface commits a transparent frame and shrinks back to 1 px. Tray tooltips/menus use
  `TrayParams::bar_attached` for the same curved-notch shape (2 px below the bubble row, flush
  under the bar). Classic and
  Notch keep the 400 ms OutQuint motion contract untouched (`morph_dur`/`morph_ease` branch);
  leaving Bar clears `bar_panel_anchor`/`bar_open_done` and restores the shared w/h/r tween
  duration/easing, and `bar_panel_rect_for` centres Classic/Notch rects instead of using the Bar
  module anchor.
  `content_origin_y` is added to the content rect's `y` (top-origin panels still scale from their
  top edge). In Bar mode a panel state instead pivots its content scale at the bar join (`ay`),
  in both `draw_incoming` and `draw_outgoing`.
- **Render order in Bar mode** (`draw_inner_bar`): `render_bar_strip` draws the fixed bar + tray
  bubbles; `render_bar_panel` draws the dropdown background (alpha-faded by the content
  cross-fade), content, mask clip to the rounded panel, `clear_outside_rect`, then tray popups.
- **Damage/input stay cheap**: the bar surface is small (36 logical rows) and damaged full width;
  the panel surface uses a narrow x band around the panel/tray popup with the overlap-union rule.
- **Memory (verified in nested headless Sway at 1.25 scale)**: idle ~13 MB RSS (tiny bar strip +
  1 px panel surface), Dashboard open ~20 MB, Settings open ~24 MB transient, back to ~14 MB after
  close. `reset_pool`/`reset_panel_pool` replace SCTK's doubling `SlotPool` with exactly two
  current-size slots on resize/scale change and `sys::malloc_trim()` runs on shrink. Do not
  return to a fixed-height full-width surface (~35 MB RSS) or share the bar surface with panels.

## Floating Bar preset

`Appearance::Floating` (config `"floating-bar"`, label "Floating Bar"; aliases `floating`, `pill`,
`pill-bar`) is the same Top Bar layout, modules, popovers and dropdown panels as `Appearance::Bar`:
`Appearance::is_bar()` is true for both, so the two layer surfaces, panel lifecycle, workspace
settings, input handling and motion contract are shared. `is_floating()` selects the bar strip's
visual style in `bar_ui::draw_bar` and trims the bar input region to the body between the side
margins in `main.rs`. Switching between Bar and Floating keeps the same layer geometry and morphs
the strip style in place via `floating_t` / `floating_shape_blend`; crossing between a bar preset
and Classic/Notch/Curved uses the overlay morph above (see Appearance switching motion).

- **Geometry** lives in `appearance.rs`: `floating_margin`, `floating_side_top/bottom`,
  `floating_center_depth`, `floating_center_halves` and `floating_shape_blend`. The silhouette is
  a floating translucent capsule (`FLOATING_BG` at 0.86 alpha) with rounded side caps and a center
  clock tab that is flush with the screen top and whose bottom edge sits ~13% of the bar height
  above the side pills. Two curved seam strokes join the tab to the wings. Changing `bar_height`
  scales all of it; `floating_shape_blend(..., 0.0)` is the flat Bar rect (rounded radius/margins
  zero) and `1.0` returns the settled fill path plus seam paths.
- **Outline**: a soft 3.2 px glow and a 1.4 px light-periwinkle rim (fixed floating blue accent
  mixed with white) are stroked around the silhouette and along the seams last, over the modules;
  their alpha scales with the Bar <-> Floating blend.
- **Styling**: floating mode uses brighter white text/icons, a blue active workspace pill with
  white label, a lavender brightness sun and a white updates arrow; the active module wash uses
  the same floating accent. The original `Bar` preset keeps the opaque edge-to-edge near-black
  strip with no outline and its original theme-coloured styling.

## Wallpaper thumbnails: memory (do not regress)

Browsing wallpapers used to peak around 110 MB RSS because every 4K image was fully decoded.
`wallpaper.rs::decode_thumb()` now decodes thumbnail-sized data only:
JPEG via `jpeg_decoder` DCT scaling, PNG streamed row by row with a box filter, other formats
via the generic decoder. The format is sniffed from the header (JPEGs named `.png` exist).
`sys::tune_malloc()` (called first in `main`) sends big buffers to mmap, and
`sys::malloc_trim()` runs after each decode and when the picker closes.

## Calendar notes (stage 8)

QML source of truth: `CalendarView.qml`, `CalendarNoteCard.qml`, `CalendarUpcomingCard.qml`,
`CalendarNotesService.qml`, `TodoCheckRow.qml`, and the `omni-calendar` block in `shell.qml`.

- `St::OmniCalendar` has a **transparent island** in Classic (no fill, no border). Three cards are
  drawn inside it by `cal_ui.rs`: Today/Upcoming (300), calendar (324), note editor (300), 12 px
  gaps. Width = 24 + 324 (+312 if the left card exists) (+312 if the note is open).
- The island itself stays centered (`rect()` has no horizontal shift) and the cards flow
  left-to-right inside it, so the **whole card row is centered on screen**: calendar alone,
  calendar + one side card, all three. With one side card the calendar is off-center by half a
  side card; do not re-introduce the QML `horizontalCenterOffset` shift that kept the calendar
  card centered instead of the pair (requested behaviour change).
- Tweens (all in `Island`): `cal_x` 400 ms OutQuint (slides the calendar when the left card
  appears), `note_reveal` 380 ms OutBack(0.45) opening / 180 ms InCubic closing (`out_back_045`,
  `in_cubic` in `motion.rs`), `note_scroll_a` and `left_scroll_a` 200 ms OutQuint.
- **The island width follows `note_open` (the selection), not `note_mounted`.** On close the
  destination drops to the no-note width on the first retarget, so the panel collapses
  concurrently with the 180 ms note fade instead of staying full-width (a vacant note-sized
  strip) until the reveal finishes. `note_mounted` only keeps the card drawn during the close
  reveal. Calendar targets are re-measured every frame (`target_cache = None`) because
  `has_left` / note state can change mid-morph.
- The note card's inner column scales from its left edge (`gfx::set_local_transform`, applied
  before the content scale) while the card background only fades.
- Content scale centre is the *animating island centre* (`x + w/2`); the island is centered on
  the surface, but content must still be laid out in the animating rect.
- `notes.rs`: `~/.config/quickshell/calendar-notes.json` (same file/format as the QML shell),
  loaded when the calendar opens, flushed on close / month change / day change, autosaved 400 ms
  after an edit, dropped 700 ms after the calendar closes (RAM).
- `editor.rs`: multi-line editor (word wrap, caret, selection, mouse + double/triple click,
  Ctrl+A/C/X/V/Z/Y, word jumps, PageUp/Down, undo grouping). Clipboard goes through
  `wl-copy` / `wl-paste` (internal fallback). There is no clipping in the renderer, so
  lines and rows are only drawn when fully inside their viewport.
- Hover washes use `hover_act` (updated from pointer motion); `Act::CalClose` is the × button,
  the background `Act::ToggleCalendar` hit collapses the calendar, `Act::Noop` shields the side cards.

## Lyrics pill (stage 9)

QML source of truth: `LyricsService.qml`, `LyricsPill.qml`, island order / eviction in `shell.qml`.

- `lyrics.rs` runs the external `~/.local/bin/lyricsmpris --pipe` (JSON lines: `status` and
  `line`), exactly like the QML service, including the `pkill` of orphaned backends, the 400 ms
  bounce filter and the 2 s restart after the backend exits. The shell does no networking.
- Island order is clock, omni, music, **lyrics**, timer. `Sel::Lyrics` / `St::Lyrics` exist only
  while a track plays and the backend `has || loading`; a 150 ms eviction timer drops it.
  `restore_lyrics` mirrors `restoreLyricsAfterTrackChange`.
- State size: 40 px high, radius 20, width `clamp(138 + text, 200, 1000)` (morphs 400 ms OutQuint).
  Click / swipe behave like `music-compact` (click opens `MusicExpanded`; hover-expand when
  `music_hover_expand` is on, collapsing back to the lyrics pill on leave).
- Line change: old line slides up 22 px and fades, new line slides in from below:
  y 260 ms OutCubic, opacity 220 ms OutCubic (`lyr_y`, `lyr_a`). The visualizer is never hidden: when paused
  it shows the balanced paused pattern (`vis_mix`), like the omni strip.
- `z_rank(St::Lyrics) = 7`, `base_scale` default 0.45.
- **Row layout: `[24 px art] 16 gap [line] gap [32 px bars]`, the line left-aligned at
  `14 + 24 + 16` and elided at the room's right edge.** The line used to be *centred* in that
  room, so a row whose text nearly filled it pushed the first glyphs under the album art
  (reported as "the lyrics is on top of the album art") and a short line drifted with every width
  change. Never centre it again; a new line still slides vertically.
- The lyric row is vertically centred in the *content* box (`iy + ih / 2`), not at a fixed
  `iy + 20`, so a lyric line inside the taller Notch pill (Notch pads the content) does not sit
  against the top edge. `draw_lyrics` takes the content `h` like every other row.
- Lyrics text is not assumed to be Latin: the pill goes through the same shaped/fallback path as
  the rest of the UI (see "Non-Latin text" below), so Hindi/Japanese/Urdu lines render normally.

## Visualizer pill

`Sel::Visualizer` / `St::Visualizer` (`draw_visualizer_pill`) is a **visualizer only**: no artwork,
no title, no controls. It draws 18 bars fed by `crate::vis`, one per FFT band of whatever is
actually playing on the default sink, like cava. Bar heights are the real spectrum, not phases.

- `vis.rs` runs the external `cava` (a hard runtime dependency) in raw-output mode, like `lyrics.rs`
  runs `lyricsmpris`: a generated config in `$XDG_RUNTIME_DIR/island-cava.conf` (never
  `~/.config/cava/config`), `bars = 18`, `framerate = 60`, `ascii_max_range = 100`,
  `bar_delimiter = 59` (`;`), `frame_delimiter = 10` (newline), and `[input] method = pulse`
  with `source = auto`. cava ends each frame with a trailing `;`, so a frame is 18 non-empty fields plus
  an empty one; `parse_frame` skips empty fields and requires exactly `BARS` numbers, rejecting
  anything else. Orphaned cava processes are reaped with a `pkill -f` on the patterns
  `(^|/)cava -p .*island-cava\.conf`, which never matches the user's own cava.
  `spawn()` tries `cava` from PATH, then `/usr/bin/cava`, and skips a candidate that exits within
  60 ms: a broken local cava (e.g. `/usr/local/bin/cava` missing `libsndio.so.7`) spawns fine but
  the dynamic loader exits it immediately, which previously left the visualizer retrying an empty
  stream forever instead of falling back to the distro package.
- cava is an audio capture + FFT loop, so it only runs while the pill is on screen:
  `App::sync_vis()` (called from `draw_inner`) starts it when the state becomes `St::Visualizer`
  and kills it when it leaves, so an idle island pays nothing. A read callback on its stdout feeds
  `App::vis.bars` and redraws; if it exits, `TimerEv::VisRestart` retries in 2 s (5 s when the
  binary is missing). `vis_gen` is bumped on every start/stop so a late callback from an old stream
  is a no-op. `stop_vis()` also runs at shutdown.
- Layout: 18 bars, 5 px wide with 4 px gaps, 16 px side padding, so the settled pill is 190 x 44,
  radius 22. Bars grow from 3 px (a dot, used for silence too, in `th.c[8]`) to fill the
  `ih - 16` band in `th.c[5]`; the band shrinks with the pill while it morphs.
- **The pill is drawn in the animating rect and the renderer only clips to that rect**, so a bar
  taller or wider than the pill at that frame would survive. The draw skips the whole row of bars
  while `ih - 16 < 4` or the pill is narrower than the bars; `visualizer_bars_stay_inside_the_pill`
  covers the whole morph range.
- **It is drawn in the panel rect, not in the padded content rect.** `appearance::metrics` inflates
  an `own_surface` state by `PAD` (24) on each side, and the visualizer pill is only 44 px tall, so
  its content box was `142 x 0`: the bars were skipped and the pill came out empty ("the
  visualizer is not working"). `draw_state` therefore receives both the panel rect `(ax, ay, aw,
  ah)` and the content box `(x, y, w, h)`; a pill that is not a padded card draws across the
  panel. `the_visualizer_bars_are_drawn_in_both_presets` renders both presets and counts painted
  rows, so this cannot regress silently. The same hollow-pill bug
  would come back for any other non-`own_surface` state that starts using the content box
  (`draw_osd` does: it is 60 px, its box is 252 x 12, so it centres the row in it).
- It exists only while a track plays and `config::islands.visualizer` is on (`T_VISUAL` settings
  row); click opens `MusicExpanded` and it does not hover-expand like `MusicCompact`. There is no
  tween of its own: the bars are live data. IPC: `toggleVisualizer`, `openVisualizer`,
  `closeVisualizer`.

## Non-Latin text (fallback + shaping)

- `gfx::text_width` / `gfx::draw_text` handle every script; callers (including `ui.rs`) never branch.
- A string is shaped when any char is not covered by the primary face or belongs to a complex
  script (Hebrew, Arabic, Indic, Thai, Lao, Myanmar, Khmer, Hangul, Kana, Han, combining marks).
  Shaping = unicode-bidi visual runs -> rustybuzz (HarfBuzz) with the run direction -> per-face
  sub-runs -> ab_glyph rasterization of the shaped glyph ids/offsets, so Devanagari conjuncts,
  Arabic joining and RTL order are correct. Everything Inter covers keeps the old char-by-char
  ab_glyph path, so Latin metrics, kerning and cost are unchanged.
- Every glyph is outlined at exactly the size it is drawn (`px * gscale() * content_scale`).
  ab_glyph caches outlines per `(glyph id, scale, position)` and the regular face shares that
  cache, so a face askable at 1:1 (`gscale == 1.0 && content_scale == 1.0`, i.e. every 100%-scale
  text line) could pick up another face's 1:1 outline. On the 100%-scale lyrics pill this made the
  Devanagari->Latin fallback glyphs (a gap character, punctuation) 2048/1762 too wide, so the
  spacing around those words jumped. Do not reintroduce a "nicer" scale for shaped runs.
- Fallback faces are the Regular Noto files chosen per script by `preferred_face()` (Devanagari,
  Arabic/Urdu, Hebrew, Thai, CJK, ...), found through a font-name index of the usual font dirs,
  loaded lazily on first use and cached as `FontArc`s in one global over **read-only mmap** of the
  file (file-backed pages, so even the 19 MB CJK collection only charges RSS for touched tables).
  Never scan every candidate for unsupported chars: an emoji in a track title used to load all
  Noto faces including the 19 MB CJK `.ttc` (~+23 MB RSS); `FbCache::find` now loads only the
  script's preferred face and returns `None` for emoji/symbols (primary face fallback). No bold
  CJK is loaded, so fallback text is always Regular.

## Tide-island UI (stage 11) — look only, motion untouched

Source: `tide-island-ui-implementation-spec.md`. **Only typography, the expanded player layout and
the visualizer were taken from Tide. All motion stays ours** (400 ms OutQuint morph, content
cross-fade/scale): do not adopt the spec's 280 ms timings.

- `src/ui.rs`: named text styles (size / weight / tracking) used for both measuring and drawing:
  `TRACK_TITLE`/`WORKSPACE`/`LYRIC` 16 DemiBold -0.15, `ARTIST` 14 Medium, `TIMELINE` 12 Medium,
  `CLOCK` 17 Bold -0.25, `OSD_VALUE` 20 Bold -0.35.
- `gfx::Fonts` resolves Inter Display -> Inter -> variable Inter (wght 400/500/600/700 through
  ab_glyph `variable-fonts`) -> DejaVu/Liberation/Noto. Missing Medium falls back to Regular, missing
  DemiBold to Bold. `gfx::set_tracking()` adds letter spacing in `text_width`/`draw_text`.
- Expanded player (`OmniExpanded` and `MusicExpanded`): 410 x 165, radius 32, 20 px inset;
  60 px artwork (radius 10), 16 px gap, title/artist group, 32x22 visualizer, 6 px progress track
  with 12 px labels, 28 px transport boxes 50 px apart. Icons are vector (rounded double-triangles),
  press feedback scales to 0.8 over 100 ms (`ctl_scale` tweens, `Island::set_press`).
  The block starts `PLAYER_TOP` (17) below the player's top: its 117 px have no frame under
  the transport row, so centring them in the 165 px pill left 2 px below and 26 px above (the
  reported "buttons almost at the bottom"). Do not re-centre it in the taller Notch panel either:
  the player is an `own_surface`, the Notch adds `PAD` on every side and the block keeps Classic's
  place inside the padded box, one padding lower than Classic on screen.
- Visualizer (`draw_visualizer`): 5 bars, 3 px wide / 3 px gap, expanded 6..22 px, compact 5..16 px,
  deterministic staggered sine phases, balanced paused pattern; `vis_mix` tween blends playing
  (120 ms) and paused (260 ms).
- Omni strip: groups 16 px apart, 14 px padding, 220 px minimum, track name capped at 180 px,
  no divider lines. Idle clock is 140 px wide.

## Volume / brightness OSD

`St::Osd` (`draw_osd`, 300 x 60, radius 30) is a transient pill, not a panel with a title:

- One row, vertically centred in the content box: `[glyph] 18 gap [fill bar] [value]`, 20 px side
  padding. The glyph is the plain speaker / sun (no level-scaled wave marks: they read as noise at
  20 px); the **bar** carries the level, filled with the tweened `osd` value (150 ms OutQuad,
  motion-contract table) so a key repeat slides instead of jumping.
- The label reserves the width of `100%`, so the bar never shifts while the digits change, and
  the fill is `th.c[5]` normally and `th.c[1]` while the sink is muted (the level is still shown).
- `App::show_osd` only fires from the resting states (idle/omni/music-compact/visualizer/osd/ws
  osd), skips the first second and any hover, and re-arms a 2 s `St::Osd` deadline on every
  change, so holding volume keys keeps it up.

## Timeline seek (expanded player)

QML source of truth: the `progressTrack` block in `MusicPlayer.qml`.

- The track is a scrub surface, not just a click target: a left press on `Act::SeekBar` grabs the
  playhead (`App::seek_drag` = bar x/w + fraction), motion moves the fill and draws the 12 px
  handle (`Ctx::seek_preview`), and the release seeks once. A press never falls through to
  `Act::MediaToggle`, so grabbing the playhead cannot collapse the player, and a long drag does not
  reach `swipe()`. A lost grab (`Leave`) cancels without seeking.
- `App::seek_frac()` sends `Cmd::SeekTo { track, pos_us, rel }`: `mpris::send_cmd` calls
  `SetPosition(mpris:trackid, pos_us)` and only falls back to the relative `Seek(rel)` when the
  player rejects it. **The absolute call is what makes the timeline work at all**: Chromium/Electron
  players (Brave, Chrome, Spotify, ...) clamp a relative `Seek` to ±5 s and ignore the offset, so
  dragging to 40% of a 2 h video moved the playhead five seconds (`SetPosition` on the same player
  lands with 0 µs error). `mpris:trackid` is a D-Bus object path, not a string —
  `String::try_from` fails on it with "incorrect type" and `SetPosition` would never be used.
  A `Cmd::Refresh` follows the seek so a paused player (2 s poll) re-reads immediately.
- **Never let the poll overwrite the playhead right after a seek.** The backend applies it
  asynchronously over D-Bus; a poll that reads back the old position snaps the bar to the pre-seek
  spot and keeps ticking from there, then jerks forward when the real seek lands. `seek_hold`
  `(target, at)` reports `target + elapsed` from `est_pos_us()` and is dropped when a poll lands
  within `SEEK_LANDED_US` (0.8 s) of that expectation, or after `SEEK_HOLD_MS` (1500 ms, the QML
  `seekOverrideTimer`), or when the track changes.
- The bar geometry (`bx`, `bw`) is derived from the label widths, so the label must keep showing the
  playback/override time while scrubbing; a label that changed width mid-drag would move the bar
  under the finger (`timeline_scrub_keeps_the_bar_geometry`).

## Liked tracks (favorites)

- `src/favorites.rs` owns a local liked-track list at `~/.config/island-shell/favorites.json`
  (`{ "tracks": [{ "title": ..., "artist": ... }] }`), shared by every MPRIS source (music and
  video players alike). Matching is trimmed, whitespace-collapsed and case-insensitive on the
  cleaned title + artist, so the list survives player bus IDs and metadata rewrites; writes are
  atomic (tmp + rename).
- MPRIS has no standard like/favorite interface, so this is the shell's own list, not a player
  state. The expanded player draws the heart control at the right of the transport row
  (`Act::Like`, 44x40 hit, press feedback reuses `ctl_scale[3]`): filled `th.c[5]` when liked,
  outlined `th.c[8]` otherwise. `Ctx::liked` is computed from the current track.
- IPC: `island-shell ipc toggleLike` returns `liked` / `unliked` / `no-track`;
  `island-shell ipc isLiked` returns the current state. Bind either to a Hyprland shortcut.

## Album art (stage 11)

- Art is loaded by `mpris::load_art()` in a short-lived thread: `file://` / absolute paths are read
  directly, `http(s)` is fetched with external `curl` (fallback `wget`) into `$XDG_RUNTIME_DIR`, decoded
  and the temp file removed. The shell has no TLS/HTTP stack.
- Decoding goes through `thumb::decode_cover()` (shared with the wallpaper picker): JPEG DCT scaling,
  streamed PNG, generic fallback, format sniffed from the header. **Never use `image::open` for
  these files: it guesses the format from the extension and the downloaded temp file has none.**
- One 128x128 pixmap (64 KB) is kept for the current track; it is dropped when the track changes.
- Failures are logged to `/tmp/island-ipc.log` (`art: ...`).
- **Never fade the art with `Pattern`'s opacity.** tiny-skia applies a pattern's opacity to fully
  covered pixels only and paints the anti-aliased edge of the shape at full strength, so a fading
  thumbnail kept a bright 1 px rounded-rect outline (visible while the expanded player collapses).
  `island::draw_art` multiplies the art's premultiplied pixels by the content alpha into a reused
  thread-local pixmap and draws that at opacity 1.0; `fading_album_art_has_no_opaque_outline`
  covers it. The same pattern applies to any fading `Pattern` fill (tray icons, picker thumbnails).

## System tray (stage 13)

QML source of truth: `TrayBar.qml`, `TrayItem.qml`, `TrayMenu.qml`, tray block in `shell.qml`.

- `tray.rs`: we own `org.kde.StatusNotifierWatcher` (fallback: mirror an existing watcher) and act
  as host. One worker thread polls every item (GetAll, 1.5 s), resolves icons (`icons.rs`: theme
  lookup, PNG, SVG via resvg without text support, IconPixmap ARGB) and sends changes only. Menus are
  fetched on demand (`com.canonical.dbusmenu` GetLayout, whole tree). `nm-applet` is hidden (`HIDDEN_IDS`).
- `tray_ui.rs`: 32 px bubbles right-to-left from the island's left edge (-10 px), 8 px apart, fill
  color0, ring = icon accent (2.5 px; attention = color1, 3 px, red dot). Entrance 300 ms OutQuint
  (fade + scale 0.5->1), tooltip 200 ms OutQuint, menu 180 ms OutQuint (fade + scale 0.95->1, origin top).
  Bubbles follow the *animating* island rect; they are drawn after the island mask (never clipped).
- Mouse: left = Activate (or menu when `ItemIsMenu`), middle = SecondaryActivate, right = menu
  (ContextMenu when the app has no dbusmenu), wheel = Scroll. Menu rows 32 px, submenus expand inline.
  While a menu is open the input region is the whole surface; any other click closes it.
- Memory: icon pixmaps are 36x36 (5 KB) per item; menus only exist while open.

## Opaque covers must use the content alpha (do not regress)

Scrolled lists (notification center, Wi-Fi list, Bluetooth list) draw a header "cover" rectangle over
rows that scrolled underneath. The cover must be `rgba(color0, a)` with the content alpha `a`, never
`1.0`: during a state cross-fade the outgoing content is drawn *on top of* the incoming one
(z_rank), and an opaque cover stays visible until the outgoing content is dropped, then pops off.

## Wallpaper picker (stage 14)

QML source of truth: `WallpaperPicker.qml` + the `wallpaper` block in `shell.qml`.

- `wallpaper.rs` (model: categories, wallpapers, search, cover-flow position, thumbnail cache) and
  `wallpaper_ui.rs` (search pill, back label, cover-flow, names, delete overlay).
- Width is `420 + 380 * (min(count,5)-1)/4` (420 for 0/1 items) and follows the *visible* count: a
  search or a category with 2 files shrinks the pill, 5+ files give the full 800 x 280, radius 28.
- Cover-flow path/scale/opacity identical to the QML PathView (`slot()`), 400 ms InOutQuad slide
  (`MOVE_SECS`). Category cards centre the name at 16 DemiBold over a black 0.55 scrim (0.35 while
  hovered). Wallpaper cards draw the 13 px file name under the card (elided in the middle, white
  for the current one) and the QML white-0.1 2 px border.
- Current card hover 1.03 / press 0.95 + white wash 0.1, 200 ms OutQuint (`wall_scale`,
  `wall_hover`, `Island::set_wall_press`), identical to the gif picker.
- Keys: Left/Right/Up/Down/Tab step, Enter opens/applies, Shift+Delete asks to delete. Esc clears
  the search first, then leaves a category, then closes.
- Thumbnails are 320x196, cached for the ±3 window only; decoding goes through
  `thumb::decode_cover` (the low-memory path), never a full-size decode.
- `open()` starts the same `reindex_all` backend process as the QML picker; its completion rescans.

## GIF picker (stage 14)

QML source of truth: `GifPicker.qml` + the `gif-picker` block in `shell.qml`. Local collection only
(`~/Pictures/gifs`), no network.

- `gifpicker.rs` (model, scan, re-index to `gifNN.gif` oldest-first, delete, apply via
  `wallpaper-backend.sh apply`) and `gif_ui.rs` (cover-flow, names, search button/field, delete overlay).
- Same cover-flow path and 400 ms in-out slide as the wallpaper picker. 800 x 280, radius 28.
- Current card hover 1.03 / press 0.95 + white wash 0.1, 200 ms OutQuint (`gif_scale`, `gif_hover`).
- **RAM rule:** a GIF is never decoded whole. Non-current cards show a cached first-frame thumbnail
  (max 7). Only the current GIF plays: one worker thread decodes frame by frame
  (`image` GifDecoder frames iterator), scales each frame to 320x196 and sends it; the UI reuses one
  pixmap. Playback stops (thread quits) when the picker closes.
- Keys: Left/Right, Enter applies, Shift+Delete asks to delete, Esc closes / leaves search. The search
  field only takes text while focused (button toggles; Enter hands focus back to navigation).

## Frame profiling and damage (stage 14)

- All drawing is CPU (tiny-skia into shm buffers); the GPU only composites. A slow frame is either
  slow drawing (`draw()` ms) or slow pacing (compositor / blur / big buffer).
- `ISLAND_PROF=1 ./island-shell` logs every 2 s to `/tmp/island-ipc.log`:
  `prof: frames=N draw avg/max ms | frame period avg/max ms late(>20ms)=K`.
  draw ms high -> optimize our rendering (glyph cache, smaller mask work). draw ms low but period
  high -> compositor side (Hyprland blur on the layer, iGPU load).
- `targets()` is measure-heavy (text widths re-run shaping, so non-Latin text costs a HarfBuzz
  call per string) and `retarget()` runs every draw, ~24 times per 400 ms morph. Destinations are
  therefore cached in `target_cache` and re-measured on the frame the island settles
  (`Island::settled()`); `draw_inner` sets `gfx::set_snap(true)` for that frame, because a settled
  frame is snapped and the notification height is measured by rendering. `set_state()` must clear
  the cache: the cached size belongs to the previous state, and while the cache survives the
  cross-fade the island keeps the old rect (content animates inside a stale pill) and only resizes
  after `trans` reaches `MORPH`. Anything else measured per draw should stay cheap.
- **A destination measured before its data arrives must be re-measured.** `Island::invalidate_target()`
  drops the cache when the model behind the size changes (`App` calls it when the wallpaper
  count/view changes or a `Cats`/`Walls` scan lands), so the morph retargets to the final size
  mid-flight. If a model change slips through, `targets_cached()` leaves `remeasure` set while the
  shape is moving; `animating()` then asks for one more frame after the tween ends, and that
  settled frame re-measures. Without this the wallpaper picker opened at its empty-list width
  (420 px) with 13 categories, because the scan landed during the opening morph and the cached
  420 was never revisited until the next key press.
- A profiled run at a 1.25 monitor scale showed `draw` ~5-6 ms (p99 ~12-16 ms) inside a morph; the
  frame period (18-20 ms average, 37-100 ms max) then sits above the 16.7 ms budget, which is what
  reads as an inconsistent FPS. Part of that `draw` was avoidable fixed cost, see below.

### Per-frame cost: the clip mask is applied to the island, not the surface (stage 17)

Reported symptom: morphs sometimes drop frames and the pacing feels uneven. A profiled run on the
user's machine (Tiger Lake UHD G4, 1.25 monitor scale, `/tmp/island-ipc.log`) showed a *single*
settled redraw at `draw avg=6.8-8.5 ms` and morph windows with `frame period avg=18-20 ms,
max=37-101 ms`. Measured with a temporary release-mode bench that called `retarget()` +
`step()` + `render()` at 1250x850:

| per-frame step | before | after |
|---|---|---|
| `Mask` clear + rrect fill | ~0.06 ms | ~0.06 ms |
| mask apply | **3.1-4.6 ms** (whole 1250x850 surface) | **0.16 ms** (island bbox only) |
| RGBA -> BGRA copy into the shm buffer | 1.18 ms (byte loop) | 0.76 ms (u32 word loop) |
| pixmap row clear | ~0.3 ms | ~0.3 ms |
| island render (content + mask) | — | 0.36 ms idle, ~1.4-1.7 ms in a morph |
| clear outside the island box | — | ~0.3 ms (needed, see below) |

The cause was `Pixmap::apply_mask(&self.mask)`, which walks the **entire** pixmap (1.06 M px at
1.25 scale) even when the island is a 140x40 pill. That is ~4 ms of CPU on every frame, before the
compositor gets anything, so on a weak iGPU (whose blur/composite of the ~1250x850 layer shares the
same memory bandwidth) a frame has very little headroom left in 16.7 ms. It was not the drawing
itself: the content render is ~1-2 ms even for the calendar cards.

- `gfx::apply_mask_rect(pm, mask, x0, y0, x1, y1)` does the same premultiplied RGBA multiply as
  `Pixmap::apply_mask`, over one rect only. `Island::render()` applies it over the island bbox.
  Both helpers take **pixmap (device) pixels**, so the logical island rect goes through
  `gscale()`. Passing logical coords silently clips only the left/top 1/gscale of the island.
- **The mask is not a full-surface wipe any more, so the spill outside the island must be cleared
  explicitly.** `gfx::clear_outside_rect(pm, ...)` runs right after the mask, still before the
  timer/update bubbles and the tray (which are drawn unclipped on purpose). It is required because
  some content really does draw outside the island rect: while a tall panel collapses, its outgoing
  layout is laid out at its own y offsets and sticks out below the shrinking pill. Under the old
  full-surface `apply_mask` those pixels were wiped; with the bbox-only mask they were committed,
  and once the damage band shrank the compositor kept them on screen (the reported artifact: a
  ghost of the dashboard's green volume slider hanging under the clock pill after closing it).
  The clear costs ~0.3 ms (a memset of the surface minus the island box) and must stay.
- `mask` must stay the same size as the pixmap (`resize_mask()` on configure);
  `apply_mask_rect` returns without clipping on a size mismatch.
- `main.rs::copy_swizzled` swizzles RGBA -> BGRA a `u32` at a time; it runs over the full surface
  width on every frame and feeds the same bytes as the old byte loop (`gfx` test
  `rect_mask_matches_the_full_surface_mask` covers the mask equivalence).
- What is left is compositor-side: the layer is still a 1100x680 logical (~1375x850 px) buffer, so
  Hyprland's blur/composite cost and the iGPU remain the pacing floor even when our draw is ~2 ms.
  Shrinking the committed surface to the island bounds would be the next step; do not "fix" the
  remaining jitter by flattening the morphs or shortening the tweens.

### The island layer must not be compositor-blurred (stage 18)

The layer rule for `custom-island` (`~/.config/hypr/source-configs/layer-rules.lua`) used to be
`blur = true, ignore_alpha = 0.2`. That blur can never be seen: `appearance::style()` paints both
presets with `bg_alpha: 1.0`, so the panel covers every blurred pixel, and `ignore_alpha = 0.2`
already drops the transparent ring around it. It is pure per-frame cost, and it was the whole of the
"the Notch is a bit slower" report.

Measured on the user's machine (UHD G4, 1.25 scale, Hyprland 0.57.2), Notch, ten dashboard
open/close morphs, `ISLAND_PROF=1`, same binary, only the rule flipped:

| rule | frame period avg | late(>20ms) per ~50 frames | draw avg |
|---|---|---|---|
| `blur = true` | 26-34 ms | 33-48 | 4.2-5.3 ms |
| `blur = false` | 16.9-18.4 ms | 3-10 | 4.7-4.8 ms |

`draw` is unchanged, so the difference is entirely the compositor's blur pass over the island's
damage box. The Notch is worse than Classic for the same animation because `metrics()` pads every
`own_surface` state by `PAD` (24) on each side - the dashboard is 428x384 instead of 380x336, so the
box that gets blurred is ~29% bigger. Keep the rule at `blur = false`; the panel already reads the
same on screen (screenshots with the rule on and off differ only in the dashboard pulse and the
clock).

The client cannot turn it off by itself: creating an `ext_background_effect_v1` object for the
surface and never setting a blur region (Hyprland's `CLayerSurface::shouldBlur()` returns
`!m_blurRegion.empty()` for such a surface, i.e. false) was tried and measured - no change on
0.57.2, so it was removed rather than left in as dead code. The layer rule is the lever.

**The same layer rule must also set `no_anim = true`** (alongside `blur = false`). Hyprland
animates layer surface geometry changes through the animation variables (`layersIn` inherits
the global `enabled 1 / speed 8` config on 0.57.2, regardless of an `animation = layers, ...`
rule), so the Classic/Notch -> Top Bar swap (1100x680 centered surface -> full-width bar strip)
got compositor-interpolated in size for ~0.8 s: the bar first grew to the old 680 px box and then
shrank back ("expands lower than it should and then gets back up"). This client animates its own
transitions, so layer animations for `custom-island` must stay off; verified in Hyprland
0.57.2's `AnimationManager::handleUpdate`, which warps animated layer variables to their goal
when the matched layer rule has `no_anim = true`.

- Live A/B on the same IPC sequence (dashboard/music/calendar/notifications/launcher open+close,
  warm-up pass first): whole-surface mask `draw avg=7.6-8.6 ms`, bbox mask + clear
  `draw avg=1.9-5.8 ms`. Frame period stayed ~17-19 ms in both, i.e. the remaining unevenness is
  not our drawing.
- Damage is the union of this and the previous frame's horizontal extent (`damage_x()`), full rows;
  first frame / scale change / open tray menu = full width.

- The damage narrowing and the opt-in profiler are permanent. Do not add per-frame or per-transition
  file logging (the old `daemon state` / `daemon key` debug lines were removed for that reason;
  only the IPC client and `art:` failures still log).
- **Ghost content (ghost album art after collapsing the player): one draw per presented frame,
  never a second draw while `frame_pending` is set.** tiny-skia paints over premultiplied pixels,
  so the rows are zeroed every frame; the rows that get zeroed are the buffers' rows, not the
  *visible* ones, so a draw made while the compositor still shows the previous frame clears the
  wrong band. `App::redraw()` therefore only sets `dirty` and calls `pump_frame()`;
  `frame_ready()` allows the draw only after the last commit's frame callback was delivered
  (startup, before the first callback, still draws on every request). `pump_frame()` is called
  from both the frame callback and the buffer `release`: either can be the last event of a frame
  period, so both must be able to start the next frame. Pumping from `release` alone froze the
  loop whenever the release arrived before the callback (the callback then found `frame_pending`
  clear but did not draw), and every morph stalled mid-flight until an unrelated event.
  The frame callback must be requested **before** `commit()`: a callback requested afterwards is
  only served by the next commit's presentation, which an idle island never makes. `row_hist`
  keeps the last 3 frames' row extents (triple buffering), so the clear band still covers the
  tall buffer the compositor shows while a collapse is being presented.
- **Every pixel of a buffer that is not freshly drawn must be zero, not just the damaged band.**
  The shm pool recycles slots, so the bytes past `rows` hold an older frame; damage-driven
  compositing normally ignores them, but any full surface repaint (cursor, screencopy, another
  layer) samples the whole buffer and leaves a slice of the old panel on screen. `draw_inner()`
  fills `canvas[n..]` with zeros after copying the drawn rows.
- Damage width falls back to the full surface when this frame's band and the previous one do not
  overlap (`px0 < prev1 && prev0 < px1`). Patching only their union would leave side boxes (timer /
  update bubbles, tray tooltips) uncleared at the rows where a previous band was narrower.

## Settings (stage 15)

User settings live in `~/.config/island-shell/config.json` (`src/config.rs`). The file is optional:
missing keys fall back to the defaults (`#[serde(default)]`). `config::get()` returns a copy of the
global, `config::load()` reloads it, `config::save()` writes it atomically. Nothing polls or writes the
file per frame: `App::tick()` checks `config::mtime()` once every 2 s for external edits, and the shell
writes only when the user changes a setting.

The gear button at the dashboard's top right opens `St::Settings`, a full settings window
(760 x 520, radius 28, `own_surface`): a 200 px sidebar of categories from `config::CATEGORIES`
grouped into `ISLAND` (Islands, Notifications, Appearance, Time, System Tray, Folders) and
`SYSTEM` (Network, Sound & Display, Desktop, Power), plus a scrolling content pane with the
selected category's rows (sidebar rows are 32 px / 33 px step so all 11 fit above the footer).
`setting.md` documents the full control-center design. There are 11 categories (compact 29 px rows /
30 px step); `System` carries host/kernel/Hyprland/IP/uptime info, dependency availability and a
two-step Reset all action. The content header has a global search box (`Dash::set_search`, cursor + selection in
`set_search_cursor`/`set_search_anchor`, `config::search_rows`; supports Ctrl+A/C/X/V/W/U,
Ctrl+Backspace/Delete, Shift+arrows/Home/End and plain arrows), rows draw a focus ring for `Dash::set_focus`, and Up/Down + Enter keyboard
navigation drives `App::settings_focus_acts` (Enter synthesizes a click on the matching hit).
Resettable categories append a synthetic `A_RESET_CATEGORY` row (`config::reset_category`);
`Dash::set_cat` holds the selected
category; `Act::SetCat(i)` switches it with the dashboard `pulse` fade. Back / Esc first cancels
a text edit, then closes an in-Settings picker subpage (`Dash::set_page`), then returns to the
dashboard. Every picker subpage also draws its own circular back button in the content header
(`Act::SettingsPageBack`) so the way back to the parent category is explicit. The window uses the normal 400 ms OutQuint morph and content cross-fade. Rows
carry an optional hint line; `RowKind::Slider` rows drag the shared brightness/volume/gaps/
rounding state (same `Act::Slider` drag path as the dashboard cards, kinds 0..3), `RowKind::Info`
rows are read-only status (battery), and `RowKind::Action` rows navigate or run a session action.
Toggle changes apply immediately through `App::apply_config()` (island toggles), or live through
the system backends:

- **Notifications**: `T_DND` / `T_POPUPS` config toggles suppress `show_pill()` in `on_notif`
while still storing history; `A_CLEAR_NOTIF` empties the store.
- **System Tray**: `X_TRAY_HIDDEN` text row edits the comma-separated `tray_hidden` IDs; saving
  triggers `TrayCmd::SetActive` so the list re-filters immediately.
- **Network**: Wi-Fi / Bluetooth radio toggles (`T_WIFI`, `T_BT`), airplane mode (`T_AIRPLANE`
flips both radios), disconnect Wi-Fi (`A_WIFI_DISC`), an `I_NETWORK` connection-summary info row
(`NetMsg::Summary` from `nmcli device`), `A_WIFI` opens the dashboard Wi-Fi list (whose detail view
shows IP/gateway/DNS from `NetMsg::WifiDetails`) and `A_BT` opens the in-Settings Bluetooth manager
(`SetPage::Bluetooth`: scan, connect/disconnect/pair). Entering Settings polls `wifi_status` + `bt_poll`
+ `net_summary` and the `DashPoll` timer keeps them fresh; `on_net` accepts `NetMsg` updates while
Settings is open, not just Dashboard.
- **Sound & Display**: `S_VOLUME` / `S_MIC_VOLUME` / `S_BRIGHT` sliders, `T_MUTE`, `T_MIC_MUTE`,
  `A_AUDIO_PROFILE` (card profile list) and `A_APP_VOLUME` (per-app sink-input volume sliders with
  drag),
output/input device picker subpages (`A_AUDIO_OUT` / `A_AUDIO_IN` -> `Dash::set_page`) backed by
`audio.rs` (`pactl list sinks/sources`, monitor filtering, `pactl set-default-*`, `wpctl` mic
mute/volume).
- **Folders**: also `A_OPEN_WALL` / `A_OPEN_GIF` quick-open actions.
- **Desktop**: runtime Hyprland controls via `hyprctl repl 'hl.config({...})'` and `hyprctl
getoption` (`T_ANIM`, `T_BLUR`, `S_GAPS`, `S_ROUNDING`, `S_BORDER`, `S_ACTIVE_OPACITY`,
`S_INACTIVE_OPACITY`, `S_POINTER_SENS`, `S_REPEAT_RATE`, `S_REPEAT_DELAY`, `T_NATURAL_SCROLL`,
`T_TAP_CLICK`, `A_HYPR_RELOAD`) plus `T_GTK`, `S_CURSOR`, and theme pickers
(`A_CURSOR_THEME`, `A_ICON_THEME`, `A_GTK_THEME` -> `SetPage::CursorTheme/IconTheme/GtkTheme`;
lists come from icon/theme directories and apply via `gsettings`, cursor also `hyprctl setcursor`).
`X_THEME_INSTALL` runs `themes.rs`: downloads/extracts a local path or URL archive, finds the theme
root with `cursors/`, `gtk-2.0/3.0/4.0/` or `index.theme`, auto-detects cursor/icon/GTK, installs into
`~/.local/share/icons` or `~/.local/share/themes`, refreshes the matching picker and applies it.
Hyprland changes are runtime-only, not persisted. `gaps_out` reads as
`css gap data:` on Hyprland 0.57; opacity options are `float:`.
- **Keybinds**: `A_EDIT_KEYBINDS` opens `SetPage::Keybinds` (from Desktop). `keybinds.rs` parses every
  `hl.bind(...)` call in `~/.config/hypr/source-configs/keybinds.lua` with byte spans for the
  shortcut expression and the `exec_cmd` argument. Clicking a row's top half captures the next key
  chord (`Act::BindKey`), clicking the command half edits it with `input::LineEdit`
  (`Act::BindCmd`); both rewrite only that span, then run `hyprctl reload`. Non-literal exec_cmd
  arguments (e.g. `terminal`) display their identifier and an edit replaces it with a literal string.
  `Act::BindAdd` (top row of the page) starts a two-step add flow (`Dash::keybind_add`):
  capture the chord, then edit the command; Enter appends `hl.bind(...)` to `keybinds.lua` via
  `keybinds::add()` and reloads. Escape cancels either step; leaving the page clears all modes and
  keyboard focus.
- **Desktop / Applications**: `A_DEFAULT_BROWSER`, `A_FILE_MANAGER`, `A_TERMINAL`, `A_IMAGE_VIEWER`
  open an in-Settings picker for `.desktop` entries by category, applying via `xdg-settings` /
  `xdg-mime` (terminal via gsettings `org.gnome.desktop.default-applications.terminal exec`).
- **Updates**: `updates.rs` runs `checkupdates` on startup (3 s delay) and every 30 min while
  `T_UPDATE_BUBBLE` is on, plus on Settings enter / `A_CHECK_UPDATES`; a 32 px bubble floats on the
  island's **left** (tray bubbles shift left to make room) and opens `St::Updates` with Update now /
  Later. `A_UPDATE_SYSTEM` is two-step confirmed; the `St::Updates` panel asks for the password in-island
  (masked input, cleared on submit) and `updates.rs` pipes it to `sudo -S -p '' pacman -Syu
  --noconfirm` over stdin (no pkexec/polkit agent needed) while streaming output lines as
  `UpdateMsg::Progress` for live status in the panel and Settings info row. Pacman runs with
  `--disable-download-timeout`; download failures retry up to 3 times (resuming cached packages)
  and persistent failures surface the real pacman error. Auth failures re-open the prompt with an
  error. Update state lives in `Dash`.
- **Power**: battery info (with estimated time left from sysfs energy/power), `T_POWER_SAVER`
  (App `set_power_saver`: snapshots and restores brightness + Hyprland animations/blur; lowers
  brightness to <=30%; edits foot.ini `[colors-dark]` alpha to 0.95 / blur=no with backup restore), `A_LOCK` (`hyprlock`), `A_SUSPEND`, `A_POWER` (opens `St::Power`), and
two-step confirmed `A_REBOOT` / `A_POWEROFF` (`Dash::set_armed`, clears on category/page/leave).

In Notch/Curved Notch the Settings sidebar is redesigned as a floating rounded rail inset 15 px
inside the black panel (10 px inside the padded content rect): rounded card background + hairline
border, no vertical divider, with its own header/category/footer insets parallel to the panel's
rounded bottom corners. Classic keeps the flat full-height column and divider. `appearance::style`
/ `surface_bg` use the same near-black `NOTCH_BG` for Classic and Notch so switching presets does
not change the panel's black.

Settings navigation keeps the sidebar and window background opaque and transitions only the content
pane (`Island::draw_settings_pane`): the outgoing page leaves quickly, then the incoming page slides
~14 px from the navigation direction and fades in using the existing 230 ms OutCubic `pulse`.
Never multiply the whole Settings window (sidebar included) by `pulse`; that made category switches
blink the entire panel. The audio device subpage uses the same transition with a horizontal
drill-in/back direction.

- island rotation flags (`Island::set_enabled` for omni/music/visualizer/timer),
- 24-hour clock and seconds (`timeinfo::set_24h` / `set_seconds`; every clock reads them on draw;
  the 500 ms tick only redraws every second when `show_seconds()` is on),
- music compact hover expand (`T_MUSIC_HOVER` -> `config.music_hover_expand`, checked before
  scheduling/acting on `TimerEv::HoverExpand`). Hover-expand only arms when the pointer is over
  an `Act::MediaToggle` hit (the compact music/lyrics pill or the omni media group), never from
  the rest of the layer surface: hovering the omni clock/calendar, tray or update bubbles must not
  open the player.
- pywal colours (`Theme::set_pywal`; off = the static Tide Island fallback palette, on =
  `~/.cache/wal/colors.json` when present, still polled by mtime for live wallpaper changes).
  The fallback panel is near-black `#131417` rather than Tide's `#202125`: this shell paints the
  panel opaque, so the documented charcoal read lighter than the dark content behind it,
- lyrics backend start/stop (`start_lyrics` is a no-op while disabled; `sync_lyrics_flag` also
  requires `islands.lyrics`),
- tray polling (`TrayCmd::SetActive`) and the bubble model,
- folder paths are read when the wallpaper / GIF picker next opens.

To add a setting: add a `Row` to a category in `config::CATEGORIES`, add its field to `Config` (with a `Default`), add a
getter/setter (`toggle_value`/`toggle_set`, `text_get`/`text_set`, or an `S_*`/`A_*` id handled in
`App::click`), and apply the field in `App::apply_config()`. If it needs an animation, add a `Tween` to `Island` following the motion
contract (`retarget`/`step`/`animating`). The list is immediate-mode, so a new row needs no layout code.

The dashboard gear/battery row uses `Now::dash_time()`; the clock island and omni pill use
`Now::time_string()`, so the 24-hour flag needs no extra redraw plumbing.

