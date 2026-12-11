# TASK: Settings screen for island-shell (Rust Wayland "dynamic island")

You are continuing an existing, working project. Read `CLAUDE.md` first. It lists rules you must not
break (motion contract, RAM, opaque-cover rule). Work in small steps and run `cargo build --release`
(and `cargo test`) after every step. Fix all errors before moving on. Do not refactor unrelated code.

## What the project is

A Hyprland layer-shell "dynamic island": one 1000x680 logical surface drawn with tiny-skia (CPU),
one `Island` that morphs between states (`St` enum in `src/island.rs`). `src/main.rs` owns the
Wayland client, the event loop (calloop), the `App` struct and all input handling.
Everything is immediate-mode: `Island::render` draws, returns a `Vec<Hit>` of clickable rectangles
(`Hit { x, y, w, h, act: Act }`), and `App::click` / `App::tray_press` react to them.

RAM target: under 70-100 MB total (currently about 15-25 MB). Do not add heavy dependencies and do not
keep large data alive.

## Goal

Add a **Settings** screen to the **Dashboard**. A gear button sits at the top right of the dashboard
(next to the battery readout). It opens a new dashboard sub-view `DView::Settings` that shows a
scrolling list of settings. Changes apply live and are saved to `~/.config/island-shell/config.json`.

## Already done (do NOT redo; verify they compile)

- `src/config.rs`: `Config` (serde, `#[serde(default)]`), global access `config::get()` / `set()` /
  `load()` / `save(&Config)` / `mtime()` / `path()` / `expand()`, the settings row table `config::ROWS`
  (`Row { kind: RowKind::{Section,Toggle,Text}, label, id }`), `toggle_value/toggle_set`,
  `text_get/text_set`, `row_height(kind)`, constants `T_OMNI, T_MUSIC, T_LYRICS, T_TIMER, T_24H,
  T_TRAY, TOGGLES, X_WALLPAPER, X_GIF`, and unit tests.
- `Cargo.toml`: `serde = { version = "1", features = ["derive"] }` added.
- `src/timeinfo.rs`: `set_24h(bool)`, `is_24h()`, `Now::dash_time()`, and `Now::time_string()` honours
  the 24-hour flag.
- `src/wallpaper.rs`: scan root comes from `config::get().wallpaper_dir`.
- `src/gifpicker.rs`: `root()` comes from `config::get().gif_dir`.
- `src/tray.rs`: hidden app ids come from `config::get().tray_hidden`; `TrayCmd::SetActive(bool)`
  makes the worker thread stop polling and report no items.

`mod config;` is NOT declared in `main.rs` yet, so the project does not compile until step 0.

## Settings to expose (v1)

| id (config.rs) | Row | Effect when changed (live) |
|---|---|---|
| `T_OMNI` | Omni pill | Omni island leaves/enters the swipe + `nextIsland` rotation |
| `T_MUSIC` | Music player | Music compact island leaves/enters the rotation |
| `T_LYRICS` | Lyrics | Lyrics island + the `lyricsmpris` backend process start/stop |
| `T_TIMER` | Timer | Timer compact island leaves/enters the rotation |
| `T_24H` | 24-hour clock | Every clock redraws in 24 h (already implemented in `timeinfo`) |
| `T_TRAY` | Show tray icons | Tray bubbles hidden/shown, polling stops/starts |
| `X_WALLPAPER` | Wallpapers folder (text) | Used next time the wallpaper picker opens |
| `X_GIF` | GIFs folder (text) | Used next time the GIF picker opens |

The clock island is always present (the rotation must never be empty).

## Implementation steps

### Step 0 - make it compile
Add `mod config;` to `src/main.rs` (modules are declared at the top, alphabetical). `cargo build`.

### Step 1 - load at startup, keep a copy in `App`
In `main()` (before the `App { .. }` literal): `let cfg = config::load(); timeinfo::set_24h(cfg.clock_24h);`
Add to `struct App`: `cfg: config::Config`, `cfg_mtime: Option<std::time::SystemTime>`; init with
`cfg` and `config::mtime()`.

### Step 2 - island rotation flags (`src/island.rs`)
Add to `Island`: `en_omni: bool, en_music: bool, en_timer: bool` (default `true` in `Island::new`) and
```rust
pub fn set_enabled(&mut self, omni: bool, music: bool, timer: bool) { /* store */ }
```
- `cycle()` builds `order`: `Sel::Clock`, then `Sel::Omni` only if `en_omni`, `Sel::Music` only if
  `has_track && en_music`, `Sel::Lyrics` if `has_track && has_lyrics` (lyrics gating is done in main, step 3),
  `Sel::Timer` only if `has_timer && en_timer`.
- `resting()`: a selected island that is disabled returns `St::Idle`:
  `Sel::Omni => if self.en_omni { St::Omni } else { St::Idle }`, same for Music (`has_track && en_music`)
  and Timer (`has_timer && en_timer`).
- IPC `toggleOmniCalendar` etc. keep working even when Omni is disabled (do not touch them).

### Step 3 - `App::apply_config()` (`src/main.rs`)
```rust
fn apply_config(&mut self) {
    let c = config::get();
    self.cfg = c.clone();
    timeinfo::set_24h(c.clock_24h);
    self.island.set_enabled(c.islands.omni, c.islands.music, c.islands.timer);
    // a now-disabled selected island falls back to the clock
    let still_ok = match self.island.sel { Sel::Omni => c.islands.omni, Sel::Music => c.islands.music,
        Sel::Timer => c.islands.timer, Sel::Lyrics => c.islands.lyrics, Sel::Clock => true };
    if !still_ok { self.island.sel = Sel::Clock; if /* state is that island's compact state */ { self.go_resting(); } }
    // lyrics: start/stop the external backend
    if c.islands.lyrics { self.start_lyrics(); }
    else { /* kill self.lyrics_child (kill + wait), let ch = self.lyrics.reset(); self.lyrics_changed(ch); */ }
    self.sync_lyrics_flag();          // must also require c.islands.lyrics (edit the function)
    // tray
    let _ = self.tray_tx.send(TrayCmd::SetActive(c.tray_enabled));
    if !c.tray_enabled { self.tray.close_menu(); self.tray.items.clear(); }
    self.redraw();
}
```
- Edit `sync_lyrics_flag()` so `has_lyrics = music.is_some() && lyrics.available() && config::get().islands.lyrics`.
- Edit `start_lyrics()` / the restart timer (`TimerEv::LyricsRestart`): do nothing when lyrics are disabled.
- When the tray is switched back on, the worker re-sends items on the next poll (already handled by `SetActive`).
- Call `apply_config()` once after the app is built (before the event loop runs).

### Step 4 - dashboard UI

**`src/dash.rs`**: add `DView::Settings`. Add to `Dash`: `pub set_edit: Option<u8>` and
`pub set_buf: String`. In `Dash::close()` reset both (`set_edit = None; set_buf.clear()`).
Compiler errors from non-exhaustive `match`es on `DView` will tell you every place to extend.

**`src/island.rs`**
1. `Act` enum: add `DashSettings`, `SetToggle(u8)`, `SetText(u8)`.
2. `Ctx`: add `pub cfg: &'a crate::config::Config,` and pass `cfg: &self.cfg` where `Ctx { .. }` is
   built in `main.rs` (`App::draw_inner`).
3. Gear button in `dash_main` (top row, same row as the time/date/battery):
   - Replace the manual 12/24 formatting (`h12`, `am/pm`) with `let time = cx.now.dash_time();`.
   - Gear: 28 px round button at the far right: center `(ix + iw - 16 - 14, tcy)`. Fill white 0.08*a.
     Icon: a filled circle radius 6.2 with 8 teeth (short thick lines from radius 6 to 8.6, width 2.4,
     round caps, every 45 degrees) and a hole (small circle radius 2.4 in color `th.c[0]`). Color `th.c[15]`
     with alpha `a`. Hit rect 32x32 -> `Act::DashSettings`. Push it BEFORE the dashboard background hit.
   - Move the battery readout left so it ends at `gear_left - 10` (gear_left = `ix + iw - 16 - 28`).
4. New state in `Island`: `knob_set: [Tween; config::TOGGLES]` (150 ms, `out_cubic`, same as the existing
   Wi-Fi/Bluetooth toggle knob tweens - look at how those are declared, primed in `retarget()`
   (`primed` / `jump`), stepped in `step()` and checked in `animating()`, and copy that pattern exactly).
   Target per toggle = `config::toggle_value(cx.cfg, id)` as 1.0/0.0. Existing `draw_toggle(pm, x, y, t, green, a)`
   draws a toggle for a 0..1 knob value; reuse it.
5. `draw_dash_view`: add `DView::Settings => self.dash_settings(pm, cx, ix, iy, iw, a, hits)`.
6. `fn dash_settings(&mut self, ...)`: copy the structure of `dash_wifi` (scrolling list under a 64 px
   header):
   - rows from `config::ROWS`; heights from `config::row_height(kind)`; 8 px gap between rows;
     list top `iy + 64`, view height `336 - 64 - 16`.
   - scroll: same clamp + `dash_scroll_a` tween pattern as `dash_wifi` (`self.dash_scroll` is the target,
     the tween value is used for drawing).
   - **Section**: label text, 10 px bold, color `th.c[8]`, at left margin 20.
   - **Toggle**: rounded rect (r 12) filled white 0.05*a, 44 px high, x from `ix+16` width `iw-32`;
     label 13 px regular `th.c[15]` at x+14; toggle 38x22 at right (x + w - 14 - 38). Hit: the whole row
     -> `Act::SetToggle(id)`.
   - **Text**: 58 px high row: label 11 px `th.c[8]` at the top, then a 28 px high input box (r 8, white
     0.08*a, border 1 px `th.c[4]` while editing, else white 0.12) with the value (12 px). While
     `cx.dash.set_edit == Some(id)` show `cx.dash.set_buf` plus a caret line; when not editing show
     `config::text_get(cx.cfg, id)` elided at the start (long paths: keep the tail). Hit: the row ->
     `Act::SetText(id)`.
   - Draw the header LAST: `fill_rect(pm, ix, iy, iw, 64.0, rgba(th.c[0], a))` (**alpha must be `a`,
     never 1.0, see CLAUDE.md**) then `Self::dash_header(pm, cx, ix, iy, "Settings", a, hits)`.
   - Only push hits for rows that are at least partly inside the list area.
   - Use `ui::draw` / `ui::width` / `ui::elide_to` with `TextStyle` where you need weights, or the
     existing `draw_text` / `Self::bold` helpers as the neighbouring code does.

### Step 5 - input handling (`src/main.rs`)
1. `click()` match (it must stay exhaustive): add
   - `Some(Act::DashSettings) => self.dash_set_view(DView::Settings)`
   - `Some(Act::SetToggle(id))`: `let mut c = config::get(); let v = !config::toggle_value(&c, id);
     config::toggle_set(&mut c, id, v); config::save(&c); self.cfg_mtime = config::mtime(); self.apply_config();`
   - `Some(Act::SetText(id))`: `self.dash.set_edit = Some(id); self.dash.set_buf = config::text_get(&self.cfg, id);
     self.apply_kb_focus(); self.redraw();`
2. `Act::DashBack` match: `DView::Settings` => if `self.dash.set_edit.is_some()` cancel the edit
   (`set_edit = None; set_buf.clear(); apply_kb_focus(); redraw()`) else `self.dash_set_view(DView::Main)`.
3. `apply_kb_focus()`: the keyboard must also be exclusive while `state == St::Dashboard &&
   dash.view == DView::Settings && dash.set_edit.is_some()`.
4. `key()` has an `St::Dashboard => { .. }` arm that currently only handles the Wi-Fi password. Extend it:
   when `view == Settings && set_edit.is_some()`:
   - `Keysym::Escape` cancel edit; `Keysym::Return`/`KP_Enter` commit: `let mut c = config::get();
     config::text_set(&mut c, id, std::mem::take(&mut self.dash.set_buf)); config::save(&c);
     self.cfg_mtime = config::mtime(); self.dash.set_edit = None; self.apply_config(); self.apply_kb_focus();`
   - `Keysym::BackSpace` pop; printable `ev.utf8` (no control chars, no ctrl modifier) push (limit 256 chars).
   - Always `self.redraw()` after.
   Key repeat already works through `start_repeat` for backspace/text (nothing to do).
5. `dash_set_view(DView::Settings)`: no network refresh needed. Make sure the Wi-Fi/Bluetooth refresh code
   in that function is only run for those views (it already matches on the view).
6. Mouse wheel over the dashboard already adjusts `island.dash_scroll`; confirm it works for Settings.

### Step 6 - external edits
In `App::tick()` (runs every 500 ms) every 4th tick: `if config::mtime() != self.cfg_mtime { self.cfg_mtime
= config::mtime(); config::load(); self.apply_config(); }`. Our own saves set `cfg_mtime` first, so they
do not trigger a reload.

### Step 7 - tests and docs
- `cargo test` must pass (config tests already exist; add a test for the rotation order in `Island::cycle`
  if easy: with `set_enabled(false, ..)` Omni must not appear).
- Update `CLAUDE.md` (a "Settings" section: config file location, how to add a setting = add a row in
  `config::ROWS` + getter/setter + apply in `apply_config`) and `README.md`.

## Rules you must follow

- **Motion contract (CLAUDE.md): do not change any existing animation timing or easing.** New tweens must
  use `crate::motion::Tween`, be stepped in `Island::step`, retargeted/primed in `retarget`, and counted in
  `animating()`. Never use springs or lerp smoothing.
- **Opaque covers must use the content alpha `a`** (header cover rects), never `1.0`.
- Every `match` on `Act`, `St` or `DView` must stay exhaustive (the compiler will point them out).
- No per-frame or per-transition file logging. Config is written only on user changes.
- No new heavy crates. `serde` (derive) is already pulled in by `zbus`.
- Coordinates are logical pixels; use the helpers in `gfx.rs` (`fill_rrect`, `stroke_rrect`, `fill_circle`,
  `line`, `draw_text`, `rgba`) so content scale and output scale apply.
- The only text input is via `App::key` with `KeyEvent.utf8`. Key repeat and `Modifiers` already exist.

## Acceptance checklist (test by hand after building)

1. Dashboard shows a gear at the top right; battery sits left of it; the 24-hour setting changes the dashboard clock.
2. Gear opens "Settings" with fade (existing dashboard sub-view fade); back arrow returns to the dashboard.
3. Toggling Omni/Music/Timer removes/restores that island in `island-shell ipc nextIsland` rotation and swipes.
4. Toggling Lyrics starts/stops the `lyricsmpris` process (`pgrep -f lyricsmpris`).
5. 24-hour clock flips every clock (idle pill, omni pill, dashboard) immediately.
6. Tray off hides the bubbles; on shows them again within about 2 seconds.
7. Editing a folder path: type, Enter saves; Esc cancels; the next wallpaper/GIF picker open uses it.
8. `~/.config/island-shell/config.json` is created on the first change; editing it by hand (e.g. `"clock_24h": true`)
   takes effect within 2 seconds.
9. Restart: settings persist.
10. `cargo build --release` has no new warnings you introduced, `cargo test` passes, idle RSS stays under 30 MB.

## Out of scope for this task

Accent color, fonts, island margins, OSD style, notification options. These come later; keep the row table
and `apply_config` easy to extend.
