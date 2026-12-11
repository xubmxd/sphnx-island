# Wallpaper picker: integration (stage 7)

New files (copy into `src/`):
  wallpaper.rs       model, scanning, thumbnails, backend calls, key handling
  wallpaper_ui.rs    drawing (cover-flow, search pill, back label, delete overlay)

Nothing here touches the Tween / motion system. The cover-flow slide uses its own
400 ms InOutQuad clock inside `Wallpaper::pos()` (QML `highlightMoveDuration: 400`),
because PathView's slide is separate from the island morph. If you prefer, replace
`pos()` with one of your `Tween`s: it only needs "unwrapped float position" and
"is it still moving".

## 1. Cargo.toml
    image = { version = "0.25", default-features = false, features = ["jpeg", "png", "webp"] }

## 2. main.rs
    mod wallpaper;
    mod wallpaper_ui;
    use wallpaper::{KeyRes, WallMsg, Wallpaper};

App fields:
    wall: Wallpaper,
    wall_tx: Sender<WallMsg>,          // calloop channel sender

Create next to the other channels (before `App { .. }`):
    let (wtx, wrx) = channel::<WallMsg>();
    ... wall: Wallpaper::new(), wall_tx: wtx,
    lh.insert_source(wrx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            let tx = app.wall_tx.clone();
            if app.wall.on_msg(m, &tx) { app.redraw(); }
        }
    }).expect("wall channel");

go() hooks (same place as launcher.open/close):
    if s == St::Wallpaper { let tx = self.wall_tx.clone(); self.wall.open(&tx); }
    if prev == St::Wallpaper { self.wall.close(); }

apply_kb_focus(): add `St::Wallpaper` to the exclusive-focus list.

key():
    St::Wallpaper => {
        let tx = self.wall_tx.clone();
        let shift = self.mods.shift;
        let ctrl = self.mods.ctrl;
        match self.wall.handle_key(ev.keysym, ev.utf8.as_deref(), shift, ctrl, &tx) {
            KeyRes::Close => return self.go_resting(),
            KeyRes::Redraw => self.redraw(),
            KeyRes::Ignored => {}
        }
    }

click():
    Some(Act::WallCard(d)) => { let tx = self.wall_tx.clone(); self.wall.click_offset(d as i64, &tx); self.redraw(); }
    Some(Act::WallBack)    => { let tx = self.wall_tx.clone(); self.wall.back(&tx); self.redraw(); }

Axis (scroll) in St::Wallpaper:
    let tx = self.wall_tx.clone();
    self.wall.step(if d > 0.0 { 1 } else { -1 }, &tx); self.redraw();

Right-click (quickshell toggles the picker with right-click):
    in the BTN_RIGHT arm: `if state == St::Wallpaper { go_resting } else { go(St::Wallpaper) }`
    (keep launcher right-click = star as is)

IPC: "toggleWallpaper" / "openWallpaper" / "closeWallpaper" (same shape as togglePower).

Redraw loop: the cover-flow slide must keep frames coming. In the frame callback
condition and wherever you test `island.animating()` for "keep drawing", OR in:
    || (self.island.state == St::Wallpaper && self.wall.animating())

## 3. island.rs
St: add `Wallpaper` (name "wallpaper").
CLAUDE.md invariants: add it to `base_scale()` (0.45) and `z_rank()` (same rank as AppLauncher).
Act: add `WallCard(i8)`, `WallBack`.
Ctx: add `pub wall: &'a crate::wallpaper::Wallpaper,`  and pass `wall: &self.wall` in main.rs.
targets(): `St::Wallpaper => (cx.wall.picker_width(), crate::wallpaper_ui::PICKER_H, 28.0)`
render dispatch: `St::Wallpaper => crate::wallpaper_ui::draw(pm, cx, x, y, w, h, a, &mut hits)`
(use the *animating* rect for x, y, w, h as for every other state).

## Runtime
Uses `~/.config/hypr/scripts/wallpaper-backend.sh` (reindex_all / apply / delete), same as quickshell.
Folder: ~/Pictures/wallpapers/<category>/... (edit FOLDERS in wallpaper.rs).
RAM: at most 7 thumbnails (320x196, ~250 KB each) are kept; everything is freed on close.
Decoding a very large image (8K PNG) briefly allocates its full size in a worker thread.
