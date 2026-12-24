mod appearance;
mod apps;
mod audio;
mod bar_ui;
mod cal;
mod cal_ui;
mod config;
mod dash;
mod editor;
mod favorites;
mod gfx;
mod gif_ui;
mod gifpicker;
mod hypr;
mod icons;
mod input;
mod island;
mod keybinds;
mod lyrics;
mod motion;
mod mpris;
mod net;
mod notes;
mod notif;
mod start_ui;
mod sys;
mod theme;
mod themes;
mod thumb;
mod timeinfo;
mod timer;
mod tray;
mod tray_ui;
mod ui;
mod updates;
mod vis;
mod wallpaper;
mod wallpaper_ui;

use apps::{AppIconMsg, IconReq, Launcher};
use audio::AudioMsg;
use cal::CalModel;
use dash::{DView, Dash, Flow, KeybindAdd, SetPage};
use favorites::Favorites;
use gifpicker::{GifMsg, GifPicker};
use island::*;
use lyrics::Lyrics;
use mpris::{Cmd, MprisMsg, PlayerState};
use net::NetMsg;
use notif::{Msg, Store};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};
use themes::{ThemeMsg, ThemeType};
use timer::TimerModel;
use tray::{TrayCmd, TrayModel, TrayMsg};
use updates::UpdateMsg;
use wallpaper::{KeyRes, WallMsg, Wallpaper};

use smithay_client_toolkit::reexports::client::{
    globals::registry_queue_init,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
    },
    Connection, Dispatch, Proxy, QueueHandle,
};
use smithay_client_toolkit::reexports::protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat, delegate_shm,
    output::{OutputHandler, OutputState},
    reexports::calloop::{
        channel::{channel, Event as ChanEvent, Sender},
        generic::Generic,
        timer::{TimeoutAction, Timer},
        EventLoop, Interest, LoopHandle, Mode, PostAction,
    },
    reexports::calloop_wayland_source::WaylandSource,
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers},
        pointer::{
            CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer,
        },
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

/// How long an optimistic seek target wins over the polled position (QML `seekOverrideTimer`).
const SEEK_HOLD_MS: u64 = 1500;
/// A polled position this close to the held target means the backend applied the seek, so its
/// value can take over immediately instead of waiting out `SEEK_HOLD_MS`.
const SEEK_LANDED_US: i64 = 800_000;

fn runtime_dir() -> String {
    // keybind-launched processes may lack XDG_RUNTIME_DIR: fall back to /run/user/<uid>
    match std::env::var("XDG_RUNTIME_DIR") {
        Ok(v) if !v.is_empty() => v,
        _ => format!("/run/user/{}", unsafe { libc::getuid() }),
    }
}

fn ipc_path() -> String {
    format!("{}/island-shell.sock", runtime_dir())
}

/// Tiny diagnostic log for the IPC client (keybind launches have no visible stdout/stderr).
fn ipc_log(line: &str) {
    let p = "/tmp/island-ipc.log";
    if std::fs::metadata(p)
        .map(|m| m.len() > 65536)
        .unwrap_or(false)
    {
        let _ = std::fs::remove_file(p);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p)
    {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{t}] {line}");
    }
}

fn read_battery() -> Option<Batt> {
    let rd = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for e in rd.flatten() {
        let name = e.file_name();
        if !name.to_string_lossy().starts_with("BAT") {
            continue;
        }
        let p = e.path();
        let cap = std::fs::read_to_string(p.join("capacity")).ok()?;
        let pct: u32 = cap.trim().parse().ok()?;
        let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
        let s = status.trim();
        let charging = s == "Charging" || s == "Full";
        let power_now: i64 = std::fs::read_to_string(p.join("power_now"))
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        let full_wh: f32 = std::fs::read_to_string(p.join("energy_full"))
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .map(|v| v as f32 / 1_000_000.0)
            .unwrap_or(0.0);
        let design_wh: f32 = std::fs::read_to_string(p.join("energy_full_design"))
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .map(|v| v as f32 / 1_000_000.0)
            .unwrap_or(0.0);
        let cycles: Option<u32> = std::fs::read_to_string(p.join("cycle_count"))
            .ok()
            .and_then(|v| v.trim().parse().ok());
        let energy_now: i64 = std::fs::read_to_string(p.join("energy_now"))
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        let mins_left = if !charging && power_now > 0 && energy_now > 0 {
            Some((energy_now * 60 / power_now) as u32)
        } else {
            None
        };
        let health_pct = if design_wh > 0.0 {
            ((full_wh / design_wh) * 100.0).round() as u32
        } else {
            0
        };
        return Some(Batt {
            pct,
            charging,
            mins_left,
            full_wh,
            design_wh,
            health_pct,
            cycles,
        });
    }
    None
}

/// Frame profiler (ISLAND_PROF=1): tells CPU-bound drawing from compositor/GPU-bound pacing.
struct Prof {
    on: bool,
    win: Instant,
    n: u32,
    sum: f64,
    max: f64,
    last_end: Option<Instant>,
    gap_sum: f64,
    gap_n: u32,
    gap_max: f64,
    late: u32,
    /// Frames whose period exceeded the 60 Hz budget (gap + draw > 16.6 ms).
    slow: u32,
}

impl Prof {
    fn new() -> Self {
        Prof {
            on: std::env::var("ISLAND_PROF").is_ok(),
            win: Instant::now(),
            n: 0,
            sum: 0.0,
            max: 0.0,
            last_end: None,
            gap_sum: 0.0,
            gap_n: 0,
            gap_max: 0.0,
            late: 0,
            slow: 0,
        }
    }

    fn record(&mut self, start: Instant, draw_ms: f64) {
        self.n += 1;
        self.sum += draw_ms;
        self.max = self.max.max(draw_ms);
        // gap between the end of one draw and the start of the next, only inside an animation
        if let Some(e) = self.last_end {
            let gap = start.duration_since(e).as_secs_f64() * 1000.0;
            if gap < 100.0 {
                self.gap_sum += gap + draw_ms;
                self.gap_n += 1;
                self.gap_max = self.gap_max.max(gap + draw_ms);
                if gap + draw_ms > 20.0 {
                    self.late += 1;
                }
                if gap + draw_ms > 16.6 {
                    self.slow += 1;
                }
            }
        }
        self.last_end = Some(Instant::now());
        if self.win.elapsed() >= Duration::from_secs(2) {
            let period = if self.gap_n > 0 {
                self.gap_sum / self.gap_n as f64
            } else {
                0.0
            };
            ipc_log(&format!(
                "prof: frames={} draw avg={:.2}ms max={:.2}ms | frame period avg={:.1}ms max={:.1}ms slow(>16.6ms)={} late(>20ms)={}",
                self.n,
                self.sum / self.n.max(1) as f64,
                self.max,
                period,
                self.gap_max,
                self.slow,
                self.late
            ));
            *self = Prof {
                on: true,
                ..Prof::new()
            };
        }
    }
}

#[derive(Clone, Copy)]
enum TimerEv {
    Deadline(u64),
    HoverExpand(u64),
    HoverCollapse(u64),
    Vis,
    VolPoll(u64),
    TimerTick(u64),
    DashPoll(u64),
    DashAnim,
    SliderFlush,
    FlowDone(u64),
    KeyRepeat(u64),
    NotesSave(u64),
    LyricsEvict(u64),
    LyricsRestart,
    CaretBlink(u64),
    CalUnload(u64),
    /// cava died while the visualizer pill was on screen: try it again
    VisRestart(u64),
    /// an optimistic seek target expires and the polled position takes over again
    SeekHold(u64),
    UpdatePoll(u64),
    /// the outgoing appearance finished retracting into the top edge: swap to the pending one
    PresetSwap(u64),
    /// a cross-bar appearance switch's blank frame did not report a frame callback: swap anyway
    CrossBarSwap(u64),
    /// the overlay appearance morph reached t=1 and the target layer is configured: finish it
    OverlayFinish(u64),
    /// apply a config change that arrived while the overlay morph was running
    ReapplyConfig,
}

/// Copy premultiplied RGBA (tiny-skia) into a wl_shm Argb8888 (little endian: B G R A) buffer.
/// Word-sized instead of byte-by-byte: `dst` is the same length as `src`, and this runs over the
/// full width of the surface on every frame.
fn copy_swizzled(dst: &mut [u8], src: &[u8]) {
    let n = dst.len().min(src.len()) & !3;
    for (d, s) in dst[..n].chunks_exact_mut(4).zip(src[..n].chunks_exact(4)) {
        // LE u32 of RGBA is A<<24|B<<16|G<<8|R; swap the red and blue bytes
        let v = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
        let w = (v & 0xFF00_FF00) | ((v >> 16) & 0xFF) | ((v & 0xFF) << 16);
        d.copy_from_slice(&w.to_le_bytes());
    }
}

fn build_pixmap(data: &[u8]) -> Option<tiny_skia::Pixmap> {
    let n = mpris::ART_PX;
    if data.len() != (n * n * 4) as usize {
        return None;
    }
    let mut pm = tiny_skia::Pixmap::new(n, n)?;
    for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(data.chunks_exact(4)) {
        let a = s[3] as u32;
        d[0] = ((s[0] as u32 * a + 127) / 255) as u8;
        d[1] = ((s[1] as u32 * a + 127) / 255) as u8;
        d[2] = ((s[2] as u32 * a + 127) / 255) as u8;
        d[3] = s[3];
    }
    Some(pm)
}

#[derive(Clone, Copy)]
struct PowerSaverSaved {
    bright: Option<f32>,
    anim: bool,
    blur: bool,
}

/// Cross-bar appearance morph rendered on the panel layer while both the old and new surfaces
/// swap geometry underneath. `t` runs 0..1 over the standard 400 ms OutQuint appearance morph;
/// old/new natural frames are frozen snapshots and the shell shape interpolates between them.
struct PresetOverlay {
    to: appearance::Appearance,
    to_cfg: config::Config,
    elapsed: f32,
    old: tiny_skia::Pixmap,
    new: tiny_skia::Pixmap,
    old_shape: appearance::ShellShape,
    new_shape: appearance::ShellShape,
    old_fill: ([u8; 3], f32),
    new_fill: ([u8; 3], f32),
    mask: tiny_skia::Mask,
    ready: bool,
    started: bool,
    finish_scheduled: bool,
}

fn mix_color(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

fn appearance_fill(preset: appearance::Appearance, fmix: f32) -> ([u8; 3], f32) {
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
fn alpha_bottom(pm: &tiny_skia::Pixmap) -> u32 {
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
fn overlay_rect(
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
fn overlay_canvas_offset(bar: bool, overlay_w: f32, gs: f32) -> i32 {
    if bar {
        0
    } else {
        ((overlay_w - SURF_W as f32) * 0.5 * gs).round() as i32
    }
}

/// Height of the overlay panel surface: covers both shells and any snapshot content that hangs
/// below them (update/timer bubbles, tray popups), capped to the Classic layer height.
fn overlay_height(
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
fn bar_shell_shape(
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
fn overlay_shape(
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
fn overlay_content_alpha(q: f32) -> (f32, f32) {
    let q = q.clamp(0.0, 1.0);
    (
        (1.0 - (q / 0.20).clamp(0.0, 1.0)).clamp(0.0, 1.0),
        ((q - 0.18) / 0.52).clamp(0.0, 1.0),
    )
}

/// Pixel dimensions of a logical panel surface at the current output scale.
fn panel_pixel_size(w: u32, h: u32, gs: f32) -> (u32, u32) {
    (
        ((w as f32 * gs).ceil() as u32).max(1),
        ((h as f32 * gs).ceil() as u32).max(1),
    )
}

/// Whether a compositor configure matches the overlay canvas. Stale configures from the
/// previous hidden strip / dropdown size must not mark the overlay ready. `false` also covers
/// zero-sized configures.
fn overlay_configure_matches(w: u32, h: u32, target_px: (u32, u32), gs: f32) -> bool {
    if w == 0 || h == 0 {
        return false;
    }
    panel_pixel_size(w, h, gs) == target_px
}

/// Apply a panel configure to the tracked logical size. Returns `(changed, new_size,
/// viewport_destination)`. The viewport destination is returned even when the logical size is
/// unchanged: under fractional scaling Hyprland derives the layer geometry of a buffer-only
/// commit from the viewport destination, so a stale destination after a hidden 1 px commit lets
/// the compositor keep the old geometry and silently skip the configure for the next overlay.
fn panel_size_apply(current: (f32, f32), w: f32, h: f32) -> (bool, (f32, f32), (i32, i32)) {
    let changed = (w - current.0).abs() >= 0.01 || (h - current.1).abs() >= 0.01;
    (
        changed,
        (w, h),
        (w.round() as i32, h.round() as i32),
    )
}

/// Draw one cross-preset overlay frame `q` into `pm` using `mask` as the shell clip. Shell path,
/// fill interpolation and clip mask all derive from the same `overlay_shape`, so content can
/// never leak outside the visible shell. Returns the shell shape used.
fn draw_overlay_frame(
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

/// Appearance switch state machine. Replaces the scattered preset_swap_pending /
/// preset_swapping / blank_frame_pending / overlay_handoff / preset_overlay_finishing flags.
#[derive(Clone, Debug)]
enum AppearanceState {
    /// Nothing in flight.
    Idle,
    /// Old look retracting into the top edge; target config is read when the exit completes.
    Retract { gen: u64 },
    /// Main surface was blanked and committed; waiting for its frame callback before the swap.
    AwaitBlank { gen: u64, cfg: config::Config },
    /// Cross-bar overlay morph is on screen (panel layer repurposed as the transition canvas).
    Overlay,
    /// Overlay finished and the target config was applied; final overlay frame stays frozen
    /// until the main surface reports the target geometry and commits its first frame.
    Handoff,
    /// Transient synchronous state while `apply_config_with` applies a target. `finishing` is
    /// the old `preset_overlay_finishing` (skip reveal/panel teardown); being in this state is
    /// also the old `preset_swapping` re-entrancy guard.
    ApplyTarget { finishing: bool },
}

struct App {
    prof: Prof,
    prev_dmg: Option<(f32, f32)>,
    /// Logical surface size (Classic/Notch are the fixed 1100 x 680 buffer; the Top Bar surface
    /// is resized by the compositor to the output's full logical width).
    surf_w: f32,
    surf_h: f32,
    gif: GifPicker,
    gif_tx: smithay_client_toolkit::reexports::calloop::channel::Sender<GifMsg>,
    tray: TrayModel,
    tray_tx: std::sync::mpsc::Sender<TrayCmd>,
    tray_hover: Option<usize>,
    lyrics: Lyrics,
    lyrics_child: Option<std::process::Child>,
    lyr_gen: u64,
    restore_lyrics: bool,
    vis: vis::Vis,
    vis_child: Option<std::process::Child>,
    /// bumped on every start/stop, so a late fd callback from an old stream is a no-op
    vis_gen: u64,
    /// whether the cava process should be running (the pill was on screen on the last frame)
    vis_want: bool,
    cal: CalModel,
    ptr: (f64, f64),
    hover_act: Option<Act>,
    edit_drag: bool,
    click_n: u8,
    click_t: Instant,
    click_pos: (f64, f64),
    held_key: Option<KeyEvent>,
    rep_gen: u64,
    dash: Dash,
    /// Settings category to return to when a Settings action opened a Dashboard sub-view
    /// (Wi-Fi / Bluetooth). `None` means the dashboard back button behaves normally.
    settings_back: Option<usize>,
    power_saver_saved: Option<PowerSaverSaved>,
    app_vol_drag: Option<(u32, f32, f32)>,
    app_vol_pending: Option<(u32, f32)>,
    cfg: config::Config,
    cfg_mtime: Option<std::time::SystemTime>,
    /// A Top Bar <-> Classic/Notch appearance change waits for the outgoing appearance to
    /// retract into the top edge before the layer geometry swaps (config::get() already holds
    /// the target; `cfg` keeps the old appearance until the swap).
    /// Current appearance transition (single state machine for retract/blank/overlay/handoff).
    appearance_state: AppearanceState,
    preset_swap_gen: u64,
    /// Cross-bar appearance morph overlay (panel layer repurposed as a temporary full-width
    /// transition canvas); `None` outside such a transition.
    preset_overlay: Option<PresetOverlay>,
    /// A config apply arrived mid-overlay; pick it up again once the morph finishes.
    config_reapply_pending: bool,
    /// Snap the island to its target geometry on the first draw after an overlay finishes.
    snap_island_on_draw: bool,
    /// Which surface the outstanding frame callback belongs to (false = main layer).
    frame_panel: bool,
    /// Persistent Hyprland workspaces currently applied (1..=n), None = disabled.
    ws_rules: Option<u8>,
    net_tx: smithay_client_toolkit::reexports::calloop::channel::Sender<NetMsg>,
    audio_tx: smithay_client_toolkit::reexports::calloop::channel::Sender<AudioMsg>,
    theme_tx: smithay_client_toolkit::reexports::calloop::channel::Sender<ThemeMsg>,
    update_tx: smithay_client_toolkit::reexports::calloop::channel::Sender<UpdateMsg>,
    update_gen: u64,
    dpgen: u64,
    flow_gen: u64,
    slider_pending: Option<(u8, f32)>,
    slider_last: Instant,
    slider_sched: bool,
    timer: TimerModel,
    tgen: u64,
    viewport: Option<WpViewport>,
    _frac: Option<WpFractionalScaleV1>,
    /// Top Bar: separate layer surface below the bar for dropdown panels + tray popups, so the
    /// bar surface itself never resizes (no compositor layer-resize animation/flex).
    panel_layer: LayerSurface,
    panel_viewport: Option<WpViewport>,
    _panel_frac: Option<WpFractionalScaleV1>,
    panel_configured: bool,
    panel_w: f32,
    panel_h: f32,
    panel_pixmap: Option<tiny_skia::Pixmap>,
    panel_pool: Option<SlotPool>,
    panel_blank: bool,
    mask_size: (u32, u32),
    keyboard: Option<wl_keyboard::WlKeyboard>,
    mods: Modifiers,
    kb_exclusive: bool,
    launcher: Launcher,
    wall: Wallpaper,
    wall_tx: Sender<WallMsg>,
    power_idx: usize,
    power_armed: Option<usize>,
    vol: f32,
    muted: bool,
    bright: f32,
    osd_kind: OsdKind,
    osd_value: f32,
    vgen: u64,
    pactl: Option<std::process::Child>,
    lh: LoopHandle<'static, App>,
    music: Option<PlayerState>,
    music_stamp: Instant,
    /// Optimistic playhead after a seek: `(target_us, when)`. The backend applies a seek
    /// asynchronously over D-Bus, so a poll that reads back the OLD position before it lands
    /// would snap the bar back to the pre-seek spot and keep ticking from there, then jerk
    /// forward once the real seek arrives. Hold our own value for `SEEK_HOLD_MS` so a stale
    /// poll cannot clobber it (QML `progressTrack.seekOverrideTimer`).
    seek_hold: Option<(i64, Instant)>,
    /// Active timeline scrub: `(bar x, bar w, fraction)`. The release seeks to `fraction`.
    seek_drag: Option<(f32, f32, f32)>,
    seek_gen: u64,
    art: Option<tiny_skia::Pixmap>,
    art_url: String,
    favorites: Favorites,
    cmd_tx: std::sync::mpsc::Sender<Cmd>,
    art_tx: smithay_client_toolkit::reexports::calloop::channel::Sender<MprisMsg>,
    start: Instant,
    /// Animation time scale from `ISLAND_ANIM_SPEED` (default 1.0, clamped to 0.05..=4.0).
    anim_speed: f32,
    restore_music: bool,
    hover: bool,
    /// Pointer is currently over an `Act::MediaToggle` hit (the compact media pill itself, not
    /// the omni clock/calendar or a bubble).
    media_hover: bool,
    hover_expanded: bool,
    hgen: u64,
    dgen: u64,
    vis_scheduled: bool,
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    shm: Shm,
    compositor: CompositorState,
    pool: SlotPool,
    layer: LayerSurface,
    qh: QueueHandle<App>,
    conn: Connection,
    pointer: Option<ThemedPointer>,
    cursor_icon: CursorIcon,

    configured: bool,
    frame_pending: bool,
    /// A frame callback has been serviced at least once (see `frame_ready`).
    got_callback: bool,
    dirty: bool,
    exit: bool,
    last_frame: Option<Instant>,
    /// Presentation timestamp (ms) from the last frame callback.
    frame_cb_ms: Option<u32>,
    /// `dt` computed from two frame callback timestamps for the callback-started draw.
    cb_dt: Option<f32>,

    pixmap: tiny_skia::Pixmap,
    fonts: gfx::Fonts,
    theme: theme::Theme,
    hypr: hypr::Hypr,
    island: Island,
    now: timeinfo::Now,
    batt: Option<Batt>,
    hits: Vec<Hit>,

    press: Option<(f64, f64)>,
    deadline: Option<(u64, St)>,
    ticks: u64,
    store: Store,
    nret: St,
    row_hist: [u32; 3],
    _dbus: Option<zbus::blocking::Connection>,
}

/// Configure the layer surface geometry for an appearance preset.
fn configure_layer(layer: &LayerSurface, preset: appearance::Appearance, bar_h: f32) {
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
    layer.set_exclusive_zone(preset.exclusive_zone());
}

/// One draw per compositor frame. Before the first callback is serviced (startup) requests draw
/// immediately, because no frame is being presented yet; afterwards a pending callback means the
/// previous commit has not been shown yet, so the frame waits for it.
fn frame_ready(got_callback: bool, frame_pending: bool, dirty: bool, busy: bool) -> bool {
    !(got_callback && frame_pending) && (dirty || busy)
}

impl App {
    /// Something is animating: the next frame must be drawn even without an input event.
    fn busy(&self) -> bool {
        self.preset_overlay.is_some()
            || self.island.animating()
            || (self.island.state == St::Wallpaper && self.wall.animating())
            || (self.island.state == St::GifPicker && self.gif.animating())
    }

    fn redraw(&mut self) {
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
    fn pump_frame(&mut self) {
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

    #[allow(dead_code)]
    fn ctx_for<'a>(&'a self, cfg: &'a config::Config, pos_s: f64) -> Ctx<'a> {
        Ctx {
            fonts: &self.fonts,
            theme: &self.theme,
            cfg,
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
        }
    }

    #[allow(dead_code)]
    fn bar_clock_width(&self, cfg: &config::Config) -> f32 {
        let clock = if cfg.clock_date {
            format!(
                "{} {}  {}",
                timeinfo::WEEKDAYS_SHORT[(self.now.wday as usize) % 7],
                self.now.date_string(),
                self.now.time_string()
            )
        } else {
            self.now.time_string()
        };
        ui::width(&self.fonts, &ui::BAR_CLOCK, &clock)
    }

    /// Capture old/new appearance frames and start the cross-bar overlay morph on the panel
    /// layer. Returns false when there is nothing to morph (or the surface is too small).
    fn start_preset_overlay(&mut self, target_cfg: config::Config, target_state: St) -> bool {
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

    fn overlay_panel_ready(&mut self) {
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

    /// True when the main layer's configured geometry matches the given appearance.
    fn layer_geometry_matches(&self, app: appearance::Appearance, bar_height: f32) -> bool {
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

    fn begin_overlay_layers(&mut self) {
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

    fn draw_preset_overlay(&mut self, dt: f32) {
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

    fn commit_overlay_panel(&mut self) {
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

    fn finish_preset_overlay(&mut self) {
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

    fn hide_overlay_panel(&mut self) {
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

    fn request_frame(&mut self) {
        let use_panel = self
            .preset_overlay
            .as_ref()
            .is_some_and(|o| o.ready && o.started);
        self.frame_panel = use_panel;
        let surf = if use_panel {
            self.panel_layer.wl_surface().clone()
        } else {
            self.layer.wl_surface().clone()
        };
        surf.frame(&self.qh, surf.clone());
        self.frame_pending = true;
    }

    fn go(&mut self, s: St) {
        let prev = self.island.state;
        if prev != s {
            if s == St::AppLauncher {
                if self.cfg.appearance.is_bar() {
                    self.launcher.open_bar(&self.dash.icon_theme);
                } else {
                    self.launcher.open(&self.dash.icon_theme);
                }
            }
            if prev == St::AppLauncher {
                self.launcher.close();
            }
            if s == St::Wallpaper {
                let tx = self.wall_tx.clone();
                self.wall.open(&tx);
            }
            if prev == St::Wallpaper {
                self.wall.close();
            }
            if s == St::GifPicker {
                let tx = self.gif_tx.clone();
                self.gif.open(&tx);
            }
            if prev == St::GifPicker {
                self.gif.close();
            }
            if s == St::OmniCalendar {
                let n = self.now;
                self.cal.open_calendar(&n);
                self.island.snap_note_scroll();
            }
            if prev == St::OmniCalendar {
                // flush right away, free the notes after the fade-out finishes
                self.cal_flush();
                self.cal.leave_calendar();
                self.cal.unload_gen += 1;
                self.hover_act = None;
                self.schedule(700, TimerEv::CalUnload(self.cal.unload_gen));
            }
            if s == St::Power {
                self.power_idx = 0;
                self.power_armed = None;
            }
            if s == St::Dashboard {
                self.settings_back = None;
                self.dash.view = DView::Main;
                self.island.dash_scroll = 0.0;
                net::wifi_status(self.net_tx.clone());
                net::bt_poll(self.net_tx.clone());
                self.dpgen += 1;
                self.schedule(2000, TimerEv::DashPoll(self.dpgen));
            }
            if prev == St::Dashboard {
                self.dash.close();
                self.dpgen += 1;
                if s != St::Settings {
                    self.settings_back = None;
                }
            }
            if s == St::Settings {
                self.island.dash_scroll = 0.0;
                self.dash.set_cat = self.settings_back.take().unwrap_or(0);
                self.dash.set_page = None;
                self.dash.set_armed = None;
                self.dash.keybind_key = None;
                self.dash.keybind_cmd = None;
                self.dash.keybind_add = None;
                self.dash.set_search.clear();
                self.dash.set_search_edit = false;
                self.dash.set_search_cursor = 0;
                self.dash.set_search_anchor = None;
                self.dash.set_focus = None;
                self.dash.poll_n = 0;
                self.dash.gtk_dark = sys::read_gtk_dark();
                self.dash.cursor_theme = sys::read_cursor_theme();
                self.dash.icon_theme = sys::read_icon_theme();
                self.dash.gtk_theme = sys::read_gtk_theme();
                for kind in 0..4u8 {
                    self.dash.default_apps[kind as usize] = sys::read_default_app(kind);
                }
                self.refresh_default_app_names();
                self.dash.ntp_enabled = sys::read_ntp();
                self.dash.timezone = sys::read_timezone();
                self.refresh_cursor_themes();
                self.refresh_icon_themes();
                self.refresh_gtk_themes();
                self.dash.sys_info = sys::collect_sys_info();
                if !self.dash.update_checked && !self.dash.update_checking {
                    self.dash.update_checking = true;
                    updates::check(self.update_tx.clone());
                }
                if let Some(size) = sys::read_cursor_size() {
                    self.dash.cursor_size = ((size - sys::CURSOR_MIN)
                        / (sys::CURSOR_MAX - sys::CURSOR_MIN))
                        .clamp(0.0, 1.0);
                }
                if let Some(b) = sys::read_brightness() {
                    self.bright = b;
                }
                if let Some((v, m)) = sys::read_volume() {
                    self.vol = v;
                    self.muted = m;
                }
                audio::poll(self.audio_tx.clone());
                net::wifi_status(self.net_tx.clone());
                net::bt_poll(self.net_tx.clone());
                net::net_summary(self.net_tx.clone());
                self.refresh_hypr_settings();
                self.dpgen += 1;
                self.schedule(2000, TimerEv::DashPoll(self.dpgen));
            }
            if prev == St::Updates && self.dash.update_auth {
                self.dash.update_auth = false;
                self.dash.update_password.clear();
                self.dash.update_auth_error.clear();
            }
            if prev == St::Settings {
                self.dash.set_edit = None;
                self.dash.set_buf.clear();
                self.dash.set_buf_edit.reset();
                self.dash.set_page = None;
                self.dash.set_armed = None;
                self.dash.keybind_key = None;
                self.dash.keybind_cmd = None;
                self.dash.keybind_add = None;
                self.dash.set_search.clear();
                self.dash.set_search_edit = false;
                self.dash.set_search_cursor = 0;
                self.dash.set_search_anchor = None;
                self.dash.set_focus = None;
                if s != St::Dashboard {
                    self.dpgen += 1;
                }
            }
            if s == St::TimerSetup {
                self.timer.sync_fields();
                self.timer.focus = 0;
            }
        }
        let now = self.now;
        self.island.set_state(s, &now);
        if let Some((_, st)) = self.deadline {
            if st != s {
                self.deadline = None;
            }
        }
        if s != St::MusicExpanded {
            self.hover_expanded = false;
        }
        // Entering a compact media island while the pointer is already over it (swipe/keyboard/
        // island rotation) does not emit a fresh pointer Enter, so arm hover-expand here too.
        // Do not re-arm when collapsing from the expanded state by an explicit click.
        let hover_arm = ((s == St::MusicCompact || s == St::Lyrics) && prev != St::MusicExpanded)
            || (s == St::Omni && prev != St::OmniExpanded && self.music.is_some());
        if hover_arm && self.hover && self.cfg.music_hover_expand {
            self.hgen += 1;
            self.schedule(250, TimerEv::HoverExpand(self.hgen));
        }
        self.apply_kb_focus();
        self.redraw();
    }

    fn set_scale(&mut self, s: f32) {
        let s = s.clamp(1.0, 4.0);
        if (s - gfx::gscale()).abs() < 1e-3 {
            return;
        }
        gfx::set_gscale(s);
        let pw = (self.surf_w * s).ceil() as u32;
        let ph = (self.surf_h * s).ceil() as u32;
        if let Some(pm) = tiny_skia::Pixmap::new(pw, ph) {
            self.pixmap = pm;
        }
        if !self.cfg.appearance.is_bar() {
            self.ensure_mask(pw, ph);
        }
        self.reset_pool();
        // Panel surface (Top Bar) scales too when it is allocated.
        if let Some(old) = self.panel_pixmap.as_ref() {
            let _ = old;
            let ppw = (self.panel_w * s).ceil() as u32;
            let pph = (self.panel_h * s).ceil() as u32;
            if let Some(pm) = tiny_skia::Pixmap::new(ppw, pph) {
                self.panel_pixmap = Some(pm);
            }
            if self.cfg.appearance.is_bar() {
                self.ensure_mask(ppw, pph);
            }
            self.reset_panel_pool();
        }
        self.row_hist = [0; 3];
        self.prev_dmg = None;
        self.dirty = true;
        if self.configured {
            self.redraw();
        }
    }

    /// Keep `island.mask` sized to whichever pixmap is currently rendering through it (the main
    /// pixmap in Classic/Notch, the panel pixmap in Top Bar mode).
    fn ensure_mask(&mut self, w: u32, h: u32) {
        if self.mask_size != (w, h) {
            self.island.resize_mask(w, h);
            self.mask_size = (w, h);
        }
    }

    /// Rebuild the shm pool sized for exactly two current-size buffers. SCTK's SlotPool only
    /// grows (doubling), so a surface that grew for a dropdown panel and then shrank back would
    /// otherwise keep the old memfd resident; replacing the pool drops the old mapping and its
    /// pages. Two aligned slots fit in `2 * one` bytes, so the pool never doubles again.
    fn reset_pool(&mut self) {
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

    fn reset_panel_pool(&mut self) {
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

    fn ensure_panel_alloc(&mut self) {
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
    fn set_surface_size(&mut self, w: f32, h: f32) {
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

    fn set_panel_surface_size(&mut self, w: f32, h: f32) {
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
    fn blank_main_surface(&mut self) {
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
    fn hide_panel_surface(&mut self) {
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

    /// Keys that may auto-repeat: arrows, Backspace/Delete and text. Never Enter/Esc/Tab.
    fn repeatable(ev: &KeyEvent) -> bool {
        if matches!(
            ev.keysym,
            Keysym::Left
                | Keysym::Right
                | Keysym::Up
                | Keysym::Down
                | Keysym::BackSpace
                | Keysym::Delete
        ) {
            return true;
        }
        match &ev.utf8 {
            Some(t) => !t.is_empty() && t.chars().all(|c| !c.is_control()),
            None => false,
        }
    }

    fn start_repeat(&mut self, ev: KeyEvent) {
        self.rep_gen += 1;
        let editing_note = self.island.state == St::OmniCalendar && self.cal.sel_day.is_some();
        let enter_tab =
            editing_note && matches!(ev.keysym, Keysym::Return | Keysym::KP_Enter | Keysym::Tab);
        if self.kb_exclusive && (Self::repeatable(&ev) || enter_tab) {
            self.held_key = Some(ev);
            self.schedule(450, TimerEv::KeyRepeat(self.rep_gen));
        } else {
            self.held_key = None;
        }
    }

    fn stop_repeat(&mut self) {
        self.held_key = None;
        self.rep_gen += 1;
    }

    fn apply_kb_focus(&mut self) {
        let want = matches!(
            self.island.state,
            St::Power | St::AppLauncher | St::Wallpaper | St::GifPicker | St::TimerSetup
        ) || (self.island.state == St::OmniCalendar && self.cal.sel_day.is_some())
            || (self.island.state == St::Dashboard
                && self.dash.view == DView::WifiPassword
                && self.dash.flow == Flow::Password)
            || (self.island.state == St::Settings
                && (self.dash.set_edit.is_some()
                    || self.dash.set_search_edit
                    || self.dash.keybind_key.is_some()
                    || self.dash.keybind_cmd.is_some()
                    || self.dash.keybind_add.is_some()))
            || (self.island.state == St::Updates && self.dash.update_auth);
        if want != self.kb_exclusive {
            if !want {
                self.stop_repeat();
            }
            self.kb_exclusive = want;
            let mode = if want {
                KeyboardInteractivity::Exclusive
            } else {
                KeyboardInteractivity::None
            };
            if self.cfg.appearance.is_bar() {
                // Keyboard focus belongs to the dropdown surface in Top Bar mode.
                self.panel_layer.set_keyboard_interactivity(mode);
                self.panel_layer.commit();
            } else {
                self.layer.set_keyboard_interactivity(mode);
                self.layer.commit();
            }
        }
    }

    fn apply_config(&mut self) {
        let c = config::get();
        self.apply_config_with(c);
    }

    fn apply_config_with(&mut self, c: config::Config) {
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
        // persistent workspaces: keep 1..N alive in Hyprland while the toggle is on, and clear
        // the rules we added when it is turned off or the count changes.
        if c.bar_ws_persistent {
            let want = c.bar_ws_count.clamp(1, 10);
            if self.ws_rules != Some(want) {
                hypr::set_persistent_workspaces(Some(want));
                self.ws_rules = Some(want);
            }
        } else if self.ws_rules.take().is_some() {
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

    /// Switch the appearance preset on the fly (IPC `setAppearance` / `nextAppearance`), persist
    /// it to the config like the Settings row does, and apply it live. Returns the preset slug.
    fn set_appearance_ipc(&mut self, preset: appearance::Appearance) -> String {
        if self.cfg.appearance != preset {
            let mut c = config::get();
            c.appearance = preset;
            config::save(&c);
            self.cfg_mtime = config::mtime();
            self.apply_config();
        }
        preset.slug().to_string()
    }

    /// Apply / restore the user-space power saver bundle: lower screen brightness and turn off
    /// Hyprland animations + blur. The previous values are restored when the mode is turned off.
    fn set_power_saver(&mut self, on: bool) {
        if on {
            if self.power_saver_saved.is_none() {
                let bright = if self.bright >= 0.0 {
                    Some(self.bright)
                } else {
                    sys::read_brightness()
                };
                let anim = self
                    .dash
                    .hypr_anim
                    .or_else(|| hypr::get_bool("animations:enabled"))
                    .unwrap_or(true);
                let blur = self
                    .dash
                    .hypr_blur
                    .or_else(|| hypr::get_bool("decoration:blur:enabled"))
                    .unwrap_or(true);
                self.power_saver_saved = Some(PowerSaverSaved { bright, anim, blur });
            }
            let saved_bright = self
                .power_saver_saved
                .and_then(|s| s.bright)
                .unwrap_or(0.72);
            let target = (saved_bright * 0.5).clamp(0.18, 0.30);
            self.bright = target;
            sys::run_detached(&format!(
                "brightnessctl set {}%",
                (target * 100.0).round().max(1.0) as i32
            ));
            hypr::set_animations(false);
            hypr::set_blur(false);
            self.dash.hypr_anim = Some(false);
            self.dash.hypr_blur = Some(false);
            sys::set_foot_power_saver(true);
        } else {
            let (bright, anim, blur) = if let Some(s) = self.power_saver_saved.take() {
                (s.bright.unwrap_or(0.72), s.anim, s.blur)
            } else {
                (0.72, true, true)
            };
            self.bright = bright;
            sys::run_detached(&format!(
                "brightnessctl set {}%",
                (bright * 100.0).round().max(1.0) as i32
            ));
            hypr::set_animations(anim);
            hypr::set_blur(blur);
            self.dash.hypr_anim = Some(anim);
            self.dash.hypr_blur = Some(blur);
            sys::set_foot_power_saver(false);
        }
    }

    fn show_osd(&mut self, kind: OsdKind, value: f32) {
        // The Top Bar strip spans the full width, so merely resting the pointer on it must not
        // suppress the OSD (Classic/Notch keep the hover guard to avoid interrupting the island).
        let hover_blocks = self.hover && !self.cfg.appearance.is_bar();
        if self.start.elapsed() < Duration::from_millis(1000) || hover_blocks {
            return;
        }
        if !matches!(
            self.island.state,
            St::Idle
                | St::Omni
                | St::MusicCompact
                | St::Visualizer
                | St::Lyrics
                | St::TimerCompact
                | St::Osd
                | St::WorkspaceOsd
        ) {
            return;
        }
        self.osd_kind = kind;
        self.osd_value = value;
        let now = self.now;
        self.island.set_state(St::Osd, &now);
        self.set_deadline(2000, St::Osd);
        self.apply_kb_focus();
        self.redraw();
    }

    fn refresh_cursor_themes(&mut self) {
        let current = self.dash.cursor_theme.clone();
        let mut themes = sys::list_cursor_themes();
        if !current.is_empty() && !themes.iter().any(|t| *t == current) {
            themes.insert(0, current);
        }
        self.dash.cursor_themes = themes;
    }

    fn refresh_icon_themes(&mut self) {
        let current = self.dash.icon_theme.clone();
        let mut themes = sys::list_icon_themes();
        if !current.is_empty() && !themes.iter().any(|t| *t == current) {
            themes.insert(0, current);
        }
        self.dash.icon_themes = themes;
    }

    fn refresh_gtk_themes(&mut self) {
        let current = self.dash.gtk_theme.clone();
        let mut themes = sys::list_gtk_themes();
        if !current.is_empty() && !themes.iter().any(|t| *t == current) {
            themes.insert(0, current);
        }
        self.dash.gtk_themes = themes;
    }

    fn refresh_default_app_names(&mut self) {
        for kind in 0..4u8 {
            let current = self.dash.default_apps[kind as usize].clone();
            let list = sys::list_default_apps(kind);
            let name = list
                .iter()
                .find(|(_, id)| *id == current)
                .map(|(name, _)| name.clone())
                .unwrap_or_else(|| current.clone());
            self.dash.default_app_names[kind as usize] = name;
        }
    }

    fn refresh_app_choices(&mut self, kind: u8) {
        let current = self.dash.default_apps[kind as usize].clone();
        let mut apps = sys::list_default_apps(kind);
        if !current.is_empty() && !apps.iter().any(|(_, id)| *id == current) {
            apps.insert(0, (current.clone(), current));
        }
        self.dash.app_choices = apps;
        self.dash.app_pick_kind = kind;
    }

    fn refresh_hypr_settings(&mut self) {
        if let Some(v) = hypr::get_gaps() {
            self.dash.gaps = (v / hypr::GAPS_MAX).clamp(0.0, 1.0);
        }
        if let Some(v) = hypr::get_rounding() {
            self.dash.rounding = (v / hypr::ROUNDING_MAX).clamp(0.0, 1.0);
        }
        if let Some(v) = hypr::get_border_size() {
            self.dash.border_size = (v / hypr::BORDER_MAX).clamp(0.0, 1.0);
        }
        if let Some(v) = hypr::get_active_opacity() {
            self.dash.active_opacity = ((v - hypr::ACTIVE_OPACITY_MIN)
                / (hypr::ACTIVE_OPACITY_MAX - hypr::ACTIVE_OPACITY_MIN))
                .clamp(0.0, 1.0);
        }
        if let Some(v) = hypr::get_inactive_opacity() {
            self.dash.inactive_opacity = ((v - hypr::INACTIVE_OPACITY_MIN)
                / (hypr::INACTIVE_OPACITY_MAX - hypr::INACTIVE_OPACITY_MIN))
                .clamp(0.0, 1.0);
        }
        if let Some(v) = hypr::get_sensitivity() {
            self.dash.sensitivity = ((v - hypr::SENSITIVITY_MIN)
                / (hypr::SENSITIVITY_MAX - hypr::SENSITIVITY_MIN))
                .clamp(0.0, 1.0);
        }
        if let Some(v) = hypr::get_repeat_rate() {
            self.dash.repeat_rate = ((v - hypr::REPEAT_RATE_MIN)
                / (hypr::REPEAT_RATE_MAX - hypr::REPEAT_RATE_MIN))
                .clamp(0.0, 1.0);
        }
        if let Some(v) = hypr::get_repeat_delay() {
            self.dash.repeat_delay = ((v - hypr::REPEAT_DELAY_MIN)
                / (hypr::REPEAT_DELAY_MAX - hypr::REPEAT_DELAY_MIN))
                .clamp(0.0, 1.0);
        }
        self.dash.hypr_anim = hypr::get_bool("animations:enabled");
        self.dash.hypr_blur = hypr::get_bool("decoration:blur:enabled");
        self.dash.hypr_natural_scroll = hypr::get_bool("input:touchpad:natural_scroll");
        self.dash.hypr_tap_click = hypr::get_bool("input:touchpad:tap-to-click");
    }

    fn poll_volume(&mut self) {
        if self.dash.drag.map(|d| d.0) == Some(1) {
            return;
        }
        if let Some((v, m)) = sys::read_volume() {
            let changed = (v - self.vol).abs() > 0.004 || m != self.muted;
            self.vol = v;
            self.muted = m;
            if changed {
                if matches!(
                    self.island.state,
                    St::Dashboard | St::Settings | St::BarVolume
                ) {
                    self.redraw();
                } else {
                    self.show_osd(OsdKind::Volume, v);
                }
            }
        }
    }

    fn dash_set_view(&mut self, v: DView) {
        self.dash.view = v;
        self.island.snap_dash_scroll();
        self.island.pulse();
        match v {
            DView::Wifi => {
                self.dash.wifi_scanning = true;
                net::wifi_status(self.net_tx.clone());
                net::wifi_list(self.net_tx.clone(), true);
            }
            DView::Bt => {
                net::bt_poll(self.net_tx.clone());
                if self.dash.bt_powered {
                    self.dash.bt_scanning = true;
                    net::bt_scan(self.net_tx.clone());
                }
            }
            DView::WifiDetail => net::wifi_details(self.net_tx.clone()),
            _ => {}
        }
        self.apply_kb_focus();
        self.redraw();
    }

    fn ensure_dash_anim(&mut self) {
        if self.island.state == St::Dashboard && self.dash.needs_anim() && !self.dash.anim_scheduled
        {
            self.dash.anim_scheduled = true;
            self.schedule(16, TimerEv::DashAnim);
        }
    }

    fn set_slider(&mut self, k: u8, v: f32) {
        if let Some(d) = self.dash.drag.as_mut() {
            d.3 = v;
        }
        match k {
            0 => self.bright = v,
            1 => {
                self.vol = v;
                self.muted = false;
            }
            2 => self.dash.gaps = v,
            3 => self.dash.rounding = v,
            4 => self.dash.audio.mic_volume = v,
            5 => self.dash.cursor_size = v,
            6 => self.dash.active_opacity = v,
            7 => self.dash.inactive_opacity = v,
            8 => self.dash.border_size = v,
            9 => self.dash.sensitivity = v,
            10 => self.dash.repeat_rate = v,
            11 => self.dash.repeat_delay = v,
            _ => {}
        }
        self.slider_pending = Some((k, v));
        let el = self.slider_last.elapsed();
        if el >= Duration::from_millis(70) {
            self.flush_slider();
        } else if !self.slider_sched {
            self.slider_sched = true;
            let ms = (70 - el.as_millis() as u64).max(5);
            self.schedule(ms, TimerEv::SliderFlush);
        }
        self.redraw();
    }

    fn flush_slider(&mut self) {
        if self.slider_pending.is_some() || self.app_vol_pending.is_some() {
            self.slider_last = Instant::now();
        }
        if let Some((k, v)) = self.slider_pending.take() {
            match k {
                0 => sys::run_detached(&format!(
                    "brightnessctl set {}%",
                    ((v * 100.0).round() as i32).max(1)
                )),
                1 => sys::run_detached(&format!(
                    "wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ {:.2}",
                    v
                )),
                2 => hypr::set_gaps((v * hypr::GAPS_MAX).round() as i32),
                3 => hypr::set_rounding((v * hypr::ROUNDING_MAX).round() as i32),
                4 => audio::set_mic_volume(self.audio_tx.clone(), v),
                5 => {
                    let px =
                        (sys::CURSOR_MIN + v * (sys::CURSOR_MAX - sys::CURSOR_MIN)).round() as i32;
                    let theme = self.dash.cursor_theme.clone();
                    sys::set_cursor_size(px, &theme);
                }
                6 => {
                    let value = hypr::ACTIVE_OPACITY_MIN
                        + v * (hypr::ACTIVE_OPACITY_MAX - hypr::ACTIVE_OPACITY_MIN);
                    hypr::set_active_opacity(value);
                }
                7 => {
                    let value = hypr::INACTIVE_OPACITY_MIN
                        + v * (hypr::INACTIVE_OPACITY_MAX - hypr::INACTIVE_OPACITY_MIN);
                    hypr::set_inactive_opacity(value);
                }
                8 => hypr::set_border_size((v * hypr::BORDER_MAX).round() as i32),
                9 => {
                    let value =
                        hypr::SENSITIVITY_MIN + v * (hypr::SENSITIVITY_MAX - hypr::SENSITIVITY_MIN);
                    hypr::set_sensitivity(value);
                }
                10 => {
                    let hz =
                        hypr::REPEAT_RATE_MIN + v * (hypr::REPEAT_RATE_MAX - hypr::REPEAT_RATE_MIN);
                    hypr::set_repeat_rate(hz.round() as i32);
                }
                11 => {
                    let ms = hypr::REPEAT_DELAY_MIN
                        + v * (hypr::REPEAT_DELAY_MAX - hypr::REPEAT_DELAY_MIN);
                    hypr::set_repeat_delay(ms.round() as i32);
                }
                _ => {}
            }
        }
        if let Some((id, v)) = self.app_vol_pending.take() {
            audio::set_app_volume(self.audio_tx.clone(), id, v);
        }
    }

    fn set_app_volume_ui(&mut self, id: u32, v: f32) {
        let v = v.clamp(0.0, 1.0);
        if let Some(a) = self.dash.audio.apps.iter_mut().find(|a| a.id == id) {
            a.volume = v;
            if v > 0.0 {
                a.muted = false;
            }
        }
        self.app_vol_pending = Some((id, v));
        let el = self.slider_last.elapsed();
        if el >= Duration::from_millis(70) {
            self.flush_slider();
        } else if !self.slider_sched {
            self.slider_sched = true;
            let ms = (70 - el.as_millis() as u64).max(5);
            self.schedule(ms, TimerEv::SliderFlush);
        }
        self.redraw();
    }

    fn slider_frac(&self, k: u8, x: f64) -> f32 {
        let Some((_, x0, w, _)) = self.dash.drag else {
            return 0.0;
        };
        let f = ((x as f32 - x0) / w).clamp(0.0, 1.0);
        if k == 0 {
            f.max(0.01)
        } else {
            f
        }
    }

    fn bt_toggle_device(&mut self, mac: String, connected: bool, paired: bool) {
        let tx = self.net_tx.clone();
        if connected {
            net::bt_cmd(tx, vec!["disconnect".into(), mac]);
        } else if paired {
            net::bt_cmd(tx, vec!["connect".into(), mac]);
        } else {
            net::bt_pair(tx, mac);
        }
    }

    fn on_theme(&mut self, m: ThemeMsg) {
        match m {
            ThemeMsg::Done {
                ok,
                kind,
                theme,
                message,
            } => {
                self.dash.theme_install_busy = false;
                if ok {
                    match kind {
                        ThemeType::Cursor => {
                            self.dash.cursor_theme = theme.clone();
                            self.refresh_cursor_themes();
                            let px = (sys::CURSOR_MIN
                                + self.dash.cursor_size * (sys::CURSOR_MAX - sys::CURSOR_MIN))
                                .round() as i32;
                            sys::set_cursor_theme(&theme, px);
                        }
                        ThemeType::Icon => {
                            self.dash.icon_theme = theme.clone();
                            self.refresh_icon_themes();
                            sys::set_icon_theme(&theme);
                        }
                        ThemeType::Gtk => {
                            self.dash.gtk_theme = theme.clone();
                            self.refresh_gtk_themes();
                            sys::set_gtk_theme(&theme);
                        }
                    }
                    self.dash.theme_install_status =
                        format!("Installed {} theme {theme} and applied", kind.label());
                } else {
                    self.dash.theme_install_status = format!("Failed: {message}");
                }
                if self.island.state == St::Settings {
                    self.redraw();
                }
            }
        }
    }

    fn on_update(&mut self, m: UpdateMsg) {
        match m {
            UpdateMsg::Checked {
                ok,
                count,
                packages,
                error,
            } => {
                self.dash.update_checking = false;
                self.dash.update_checked = true;
                if ok {
                    self.dash.update_count = count;
                    self.dash.update_packages = packages;
                    self.dash.update_status.clear();
                } else {
                    self.dash.update_status = format!("Check failed: {error}");
                }
            }
            UpdateMsg::Progress(line) => {
                self.dash.update_progress = line;
            }
            UpdateMsg::Done {
                ok,
                auth_failed,
                message,
            } => {
                self.dash.update_running = false;
                if ok {
                    self.dash.update_count = 0;
                    self.dash.update_packages.clear();
                    self.dash.update_progress.clear();
                    self.dash.update_status = "System updated".to_string();
                } else if auth_failed {
                    self.dash.update_auth = true;
                    self.dash.update_password.clear();
                    self.dash.update_auth_error = message;
                    self.dash.update_progress.clear();
                    self.apply_kb_focus();
                } else {
                    self.dash.update_status = format!("Update failed: {message}");
                }
            }
        }
        if matches!(self.island.state, St::Settings | St::Updates) {
            self.redraw();
        }
    }

    fn begin_update_prompt(&mut self) {
        if self.dash.update_running || self.dash.update_count == 0 {
            return;
        }
        self.dash.update_auth = true;
        self.dash.update_password.clear();
        self.dash.update_auth_error.clear();
        self.dash.update_status.clear();
        if self.island.state != St::Updates {
            self.go(St::Updates);
        } else {
            self.apply_kb_focus();
            self.redraw();
        }
    }

    fn submit_update_password(&mut self) {
        if !self.dash.update_auth || self.dash.update_running {
            return;
        }
        if self.dash.update_password.is_empty() {
            self.dash.update_auth_error = "Enter your password".to_string();
            self.redraw();
            return;
        }
        let password = std::mem::take(&mut self.dash.update_password);
        self.dash.update_auth = false;
        self.dash.update_auth_error.clear();
        self.dash.update_running = true;
        self.dash.update_checking = false;
        self.dash.update_progress.clear();
        self.dash.update_status.clear();
        updates::run_update(self.update_tx.clone(), password);
        self.apply_kb_focus();
        self.redraw();
    }

    fn cancel_update_prompt(&mut self) {
        self.dash.update_auth = false;
        self.dash.update_password.clear();
        self.dash.update_auth_error.clear();
        self.dash.update_password_edit.reset();
        self.apply_kb_focus();
        self.redraw();
    }

    fn update_key(&mut self, ev: KeyEvent) {
        if !self.dash.update_auth {
            if ev.keysym == Keysym::Escape {
                self.go_resting();
            }
            return;
        }
        match ev.keysym {
            Keysym::Escape => self.cancel_update_prompt(),
            Keysym::Return | Keysym::KP_Enter => self.submit_update_password(),
            _ => {
                let (ctrl, shift) = (self.mods.ctrl, self.mods.shift);
                let d = &mut self.dash;
                if d.update_password_edit
                    .handle(
                        &mut d.update_password,
                        ev.keysym,
                        ev.utf8.as_deref(),
                        ctrl,
                        shift,
                    )
                    .is_some()
                {
                    self.redraw();
                }
            }
        }
    }

    fn on_audio(&mut self, m: AudioMsg) {
        match m {
            AudioMsg::State(st) => self.dash.audio = st,
        }
        if self.island.state == St::Settings {
            self.redraw();
        }
    }

    fn on_net(&mut self, m: NetMsg) {
        let dash_open = self.island.state == St::Dashboard;
        let settings_open = self.island.state == St::Settings;
        let open = dash_open || settings_open;
        match m {
            NetMsg::WifiStatus { enabled, ssid } => {
                self.dash.wifi_enabled = enabled;
                self.dash.wifi_ssid = if enabled && !ssid.is_empty() {
                    ssid
                } else {
                    "Disconnected".into()
                };
            }
            NetMsg::WifiList(list) => {
                if !dash_open {
                    return;
                }
                self.dash.wifi_list = list;
                self.dash.wifi_scanning = false;
            }
            NetMsg::WifiConnect { ssid, ok, quick } => {
                if !dash_open
                    || self.dash.view != DView::WifiPassword
                    || self.dash.target_ssid != ssid
                {
                    return;
                }
                if ok {
                    self.dash.flow = Flow::Success;
                    net::wifi_status(self.net_tx.clone());
                    self.flow_gen += 1;
                    self.schedule(1500, TimerEv::FlowDone(self.flow_gen));
                } else if quick && self.dash.target_secured {
                    self.dash.flow = Flow::Password;
                } else {
                    self.dash.flow = Flow::Error;
                }
                self.apply_kb_focus();
            }
            NetMsg::WifiCmdDone => {
                net::wifi_status(self.net_tx.clone());
                if dash_open {
                    match self.dash.view {
                        DView::WifiDetail => self.dash_set_view(DView::Wifi),
                        DView::Wifi => net::wifi_list(self.net_tx.clone(), false),
                        _ => {}
                    }
                }
            }
            NetMsg::Bt {
                available,
                powered,
                devices,
            } => {
                if !open {
                    return;
                }
                self.dash.set_bt(available, powered, devices);
            }
            NetMsg::BtScanDone => {
                self.dash.bt_scanning = false;
                if open {
                    net::bt_poll(self.net_tx.clone());
                }
            }
            NetMsg::BtCmdDone => {
                if open {
                    net::bt_poll(self.net_tx.clone());
                }
            }
            NetMsg::Summary(s) => {
                self.dash.net_summary = s;
            }
            NetMsg::WifiDetails { ip, gateway, dns } => {
                self.dash.wifi_ip = ip;
                self.dash.wifi_gateway = gateway;
                self.dash.wifi_dns = dns;
            }
        }
        if open {
            self.redraw();
        }
    }

    fn wifi_connect_with_password(&mut self) {
        if self.dash.flow != Flow::Password {
            return;
        }
        let pw = std::mem::take(&mut self.dash.password);
        self.dash.password_edit.reset();
        self.dash.flow = Flow::Connecting;
        net::wifi_connect(
            self.net_tx.clone(),
            self.dash.target_ssid.clone(),
            Some(pw),
            false,
        );
        self.apply_kb_focus();
        self.redraw();
    }

    // ---------------- calendar notes ----------------

    fn cal_key_str(&self) -> Option<String> {
        let d = self.cal.sel_day?;
        let (y, m) = self.island.cal_ym();
        Some(notes::date_key(y, m, d))
    }

    fn cal_view_h(&self) -> f32 {
        cal_ui::editor_h(notes::parse_todos(&self.cal.editor.text()).len())
    }

    fn cal_schedule_save(&mut self) {
        self.cal.save_gen += 1;
        self.schedule(400, TimerEv::NotesSave(self.cal.save_gen));
    }

    /// Write the open note into the store and the file (no-op when nothing is open).
    fn cal_flush(&mut self) {
        if let Some(key) = self.cal_key_str() {
            let n = self.now;
            self.cal.commit(&key, &n);
        }
        self.cal.notes.flush();
    }

    fn cal_start_blink(&mut self) {
        self.cal.blink_gen += 1;
        self.cal.caret_on = true;
        self.schedule(530, TimerEv::CaretBlink(self.cal.blink_gen));
    }

    fn cal_close_note(&mut self) {
        self.cal_flush();
        self.cal.sel_day = None;
        self.cal.blink_gen += 1;
        self.edit_drag = false;
        self.apply_kb_focus();
        self.redraw();
    }

    fn cal_open_date(&mut self, y: i32, m0: u32, d: u32) {
        self.cal_flush();
        self.island.set_cal_ym(y, m0);
        let key = notes::date_key(y, m0, d);
        self.cal.open_note(&key, d);
        let vh = self.cal_view_h();
        self.cal
            .editor
            .ensure_visible(&self.fonts.regular, cal_ui::EDITOR_W, vh);
        self.island.jump_note_scroll();
        self.apply_kb_focus();
        self.cal_start_blink();
        self.redraw();
    }

    fn cal_select_day(&mut self, d: u32) {
        if self.cal.sel_day == Some(d) {
            return self.cal_close_note();
        }
        let (y, m) = self.island.cal_ym();
        self.cal_open_date(y, m, d);
    }

    fn cal_shift_month(&mut self, delta: i32) {
        self.cal_close_note();
        self.island.cal_shift(delta);
        self.redraw();
    }

    /// After a text change: store, autosave, keep the caret in view.
    fn cal_commit(&mut self) {
        if let Some(key) = self.cal_key_str() {
            let n = self.now;
            self.cal.commit(&key, &n);
            self.cal_schedule_save();
        }
        self.cal_caret_moved();
    }

    fn cal_caret_moved(&mut self) {
        self.cal.caret_on = true;
        let vh = self.cal_view_h();
        self.cal
            .editor
            .ensure_visible(&self.fonts.regular, cal_ui::EDITOR_W, vh);
        self.redraw();
    }

    fn cal_key(&mut self, ev: KeyEvent) {
        let (ctrl, shift) = (self.mods.ctrl, self.mods.shift);
        let w = cal_ui::EDITOR_W;
        let vh = self.cal_view_h();
        let font = &self.fonts.regular;
        let mut changed = false;
        match ev.keysym {
            Keysym::Escape => return self.cal_close_note(),
            Keysym::Left => self.cal.editor.left(ctrl, shift),
            Keysym::Right => self.cal.editor.right(ctrl, shift),
            Keysym::Up => self.cal.editor.vertical(font, w, -1, shift),
            Keysym::Down => self.cal.editor.vertical(font, w, 1, shift),
            Keysym::Page_Up => {
                let n = ((vh / editor::LINE_H) as i32 - 1).max(1);
                self.cal.editor.vertical(font, w, -n, shift)
            }
            Keysym::Page_Down => {
                let n = ((vh / editor::LINE_H) as i32 - 1).max(1);
                self.cal.editor.vertical(font, w, n, shift)
            }
            Keysym::Home => self.cal.editor.home(font, w, ctrl, shift),
            Keysym::End => self.cal.editor.end(font, w, ctrl, shift),
            Keysym::BackSpace => changed = self.cal.editor.backspace(ctrl),
            Keysym::Delete => changed = self.cal.editor.delete_fwd(ctrl),
            Keysym::Return | Keysym::KP_Enter => changed = self.cal.editor.insert("\n"),
            Keysym::Tab => changed = self.cal.editor.insert("    "),
            Keysym::a | Keysym::A if ctrl => self.cal.editor.select_all(),
            Keysym::c | Keysym::C if ctrl => {
                let t = self.cal.editor.selected_text();
                if !t.is_empty() {
                    sys::clipboard_set(&t);
                    self.cal.editor.clip = t;
                }
            }
            Keysym::x | Keysym::X if ctrl => {
                if let Some(t) = self.cal.editor.cut() {
                    sys::clipboard_set(&t);
                    self.cal.editor.clip = t;
                    changed = true;
                }
            }
            Keysym::v | Keysym::V if ctrl => {
                let t = sys::clipboard_get()
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| self.cal.editor.clip.clone());
                changed = self.cal.editor.paste(&t);
            }
            Keysym::z | Keysym::Z if ctrl => {
                changed = if shift {
                    self.cal.editor.do_redo()
                } else {
                    self.cal.editor.do_undo()
                };
            }
            Keysym::y | Keysym::Y if ctrl => changed = self.cal.editor.do_redo(),
            _ => {
                if ctrl {
                    return;
                }
                let Some(t) = &ev.utf8 else { return };
                let t: String = t.chars().filter(|c| !c.is_control()).collect();
                if t.is_empty() {
                    return;
                }
                changed = self.cal.editor.insert(&t);
            }
        }
        if changed {
            self.cal_commit();
        } else {
            self.cal_caret_moved();
        }
    }

    fn editor_index(&self, pos: (f64, f64)) -> Option<usize> {
        let (ex, ey, ew, _) = self.island.note_view?;
        let font = &self.fonts.regular;
        let lines = self.cal.editor.layout(font, ew);
        let x = pos.0 as f32 - ex;
        let y = pos.1 as f32 - ey + self.island.note_scroll_value();
        Some(self.cal.editor.index_at(font, &lines, x, y))
    }

    fn editor_press(&mut self, pos: (f64, f64)) {
        let Some(idx) = self.editor_index(pos) else {
            return;
        };
        let near = (pos.0 - self.click_pos.0).abs() < 5.0 && (pos.1 - self.click_pos.1).abs() < 5.0;
        if near && self.click_t.elapsed() < Duration::from_millis(400) {
            self.click_n = (self.click_n + 1).min(3);
        } else {
            self.click_n = 1;
        }
        self.click_t = Instant::now();
        self.click_pos = pos;
        match self.click_n {
            1 => {
                self.cal.editor.move_to(idx, false);
                self.edit_drag = true;
            }
            2 => self.cal.editor.select_word_at(idx),
            _ => self.cal.editor.select_paragraph_at(idx),
        }
        self.cal_caret_moved();
    }

    fn editor_drag(&mut self, pos: (f64, f64)) {
        if let Some(idx) = self.editor_index(pos) {
            self.cal.editor.move_to(idx, true);
            self.cal_caret_moved();
        }
    }

    /// Whether the track currently shown is in the local favorites list.
    fn track_liked(&self) -> bool {
        self.music
            .as_ref()
            .is_some_and(|m| self.favorites.is_liked(&m.title, &m.artist))
    }

    /// Toggle the current track's favorite state; None when nothing is playing.
    fn toggle_like(&mut self) -> Option<bool> {
        let m = self.music.as_ref()?;
        let (title, artist) = (m.title.clone(), m.artist.clone());
        let liked = self.favorites.toggle(&title, &artist);
        self.redraw();
        Some(liked)
    }

    /// Compact states whose media pill opens the player on hover.
    fn can_hover_expand(&self) -> bool {
        matches!(self.island.state, St::MusicCompact | St::Lyrics)
            || (self.island.state == St::Omni && self.music.is_some())
    }

    /// True when the pointer is over the media control itself (`Act::MediaToggle`), not merely
    /// somewhere on the island or a bubble.
    fn over_media_hit(&self) -> bool {
        self.hits
            .iter()
            .any(|h| h.act == Act::MediaToggle && h.contains(self.ptr.0, self.ptr.1))
    }

    fn update_hover(&mut self) {
        let under = self
            .hits
            .iter()
            .find(|h| h.contains(self.ptr.0, self.ptr.1))
            .map(|h| h.act);
        // tray bubble under the pointer (tooltip)
        let tray_h = match under {
            Some(Act::TrayItem(i)) => Some(i as usize),
            _ => None,
        };
        let act = if self.island.state == St::OmniCalendar {
            under.filter(|a| !matches!(a, Act::Noop | Act::ToggleCalendar | Act::CalEditor))
        } else if matches!(
            under,
            Some(Act::TrayMenuItem(_) | Act::GifCard(_) | Act::WallCard(_) | Act::WallBack)
        ) {
            under
        } else if self.island.state == St::Settings {
            under.filter(|a| !matches!(a, Act::Noop))
        } else {
            // Top Bar modules stay hoverable in every state (the resting states live in the bar).
            under.filter(|a| {
                matches!(
                    a,
                    Act::BarStart
                        | Act::AppPick(_)
                        | Act::BarWorkspace(_)
                        | Act::BarMedia
                        | Act::BarLyrics
                        | Act::BarCalendar
                        | Act::BarNotif
                        | Act::BarSettings
                        | Act::BarVolume
                        | Act::BarBrightness
                        | Act::BarBattery
                        | Act::BarUpdates
                        | Act::TimerExpand
                        | Act::BarMute
                        | Act::Slider(_)
                        | Act::ClearAll
                        | Act::Dismiss(_)
                )
            })
        };
        let changed = act != self.hover_act || tray_h != self.tray_hover;
        self.hover_act = act;
        self.tray_hover = tray_h;
        if changed {
            self.redraw();
        }
    }

    /// Cursor shape for whatever is under the pointer. Read-only backgrounds stay an arrow.
    fn cursor_target(&self) -> CursorIcon {
        if self.dash.drag.is_some() || self.app_vol_drag.is_some() || self.seek_drag.is_some() {
            return CursorIcon::Grabbing;
        }
        let Some(hit) = self
            .hits
            .iter()
            .find(|h| h.contains(self.ptr.0, self.ptr.1))
        else {
            return CursorIcon::Default;
        };
        match hit.act {
            Act::Noop | Act::DashClose | Act::TrayMenuBg => CursorIcon::Default,
            Act::SetText(_) | Act::CalEditor => CursorIcon::Text,
            Act::Slider(_) | Act::AppVolume(_) => CursorIcon::Grab,
            _ => CursorIcon::Pointer,
        }
    }

    /// Push the cursor to the compositor only when the shape actually changes.
    fn update_cursor(&mut self, force: bool) {
        let icon = self.cursor_target();
        if !force && icon == self.cursor_icon {
            return;
        }
        self.cursor_icon = icon;
        if let Some(p) = &self.pointer {
            let _ = p.set_cursor(&self.conn, icon);
        }
    }

    // ---------------- system tray ----------------

    fn on_tray(&mut self, m: TrayMsg) {
        match m {
            TrayMsg::Items(v) => {
                self.tray.apply(v);
                self.redraw();
            }
            TrayMsg::Menu { service, items } => {
                let ok = self
                    .tray
                    .menu_for
                    .and_then(|i| self.tray.items.get(i))
                    .map(|e| e.service == service)
                    .unwrap_or(false);
                if ok {
                    self.tray.menu = items;
                    self.tray.menu_loading = false;
                    self.redraw();
                }
            }
        }
    }

    fn tray_toggle_menu(&mut self, i: usize) {
        if self.tray.menu_for == Some(i) {
            self.tray.close_menu();
            return self.redraw();
        }
        self.tray.close_menu();
        let Some(e) = self.tray.items.get(i) else {
            return;
        };
        let svc = e.service.clone();
        match e.menu_path.clone() {
            Some(path) => {
                self.tray.menu_for = Some(i);
                self.tray.menu_loading = true;
                let _ = self.tray_tx.send(TrayCmd::FetchMenu(svc, path));
            }
            // no dbusmenu: ask the app to show its own menu
            None => {
                let _ = self.tray_tx.send(TrayCmd::Context(svc));
            }
        }
        self.redraw();
    }

    fn tray_row_click(&mut self, r: usize) {
        let (id, has_children, enabled) = match self.tray.rows().get(r) {
            Some(row) => (row.item.id, !row.item.children.is_empty(), row.item.enabled),
            None => return,
        };
        if !enabled {
            return;
        }
        if has_children {
            if !self.tray.expanded.remove(&id) {
                self.tray.expanded.insert(id);
            }
        } else {
            if let Some(e) = self.tray.menu_for.and_then(|i| self.tray.items.get(i)) {
                if let Some(path) = e.menu_path.clone() {
                    let _ = self
                        .tray_tx
                        .send(TrayCmd::MenuEvent(e.service.clone(), path, id));
                }
            }
            self.tray.close_menu();
        }
        self.redraw();
    }

    /// Returns true when the press was consumed by the tray (bubble, menu or menu backdrop).
    fn tray_press(&mut self, button: u32, pos: (f64, f64)) -> bool {
        let act = self
            .hits
            .iter()
            .find(|h| h.contains(pos.0, pos.1))
            .map(|h| h.act);
        match act {
            Some(Act::TrayItem(i)) => {
                let i = i as usize;
                let Some(e) = self.tray.items.get(i) else {
                    return true;
                };
                let (svc, only_menu) = (e.service.clone(), e.only_menu);
                match button {
                    BTN_LEFT => {
                        if only_menu {
                            self.tray_toggle_menu(i);
                        } else {
                            self.tray.close_menu();
                            let _ = self.tray_tx.send(TrayCmd::Activate(svc));
                            self.redraw();
                        }
                    }
                    BTN_MIDDLE => {
                        let _ = self.tray_tx.send(TrayCmd::Secondary(svc));
                    }
                    BTN_RIGHT => self.tray_toggle_menu(i),
                    _ => {}
                }
                true
            }
            Some(Act::TrayMenuItem(r)) => {
                if button == BTN_LEFT {
                    self.tray_row_click(r as usize);
                }
                true
            }
            Some(Act::TrayMenuBg) => true,
            Some(Act::TrayMenuClose) => {
                self.tray.close_menu();
                self.redraw();
                true
            }
            _ => {
                if self.tray.menu_for.is_some() {
                    self.tray.close_menu();
                    self.redraw();
                }
                false
            }
        }
    }

    fn tray_scroll(&mut self, i: usize, horizontal: f64, vertical: f64) {
        let Some(e) = self.tray.items.get(i) else {
            return;
        };
        let svc = e.service.clone();
        let (delta, horiz) = if horizontal.abs() > vertical.abs() {
            (if horizontal > 0.0 { 120 } else { -120 }, true)
        } else if vertical != 0.0 {
            // Wayland: positive = down; SNI/Qt: positive = up
            (if vertical > 0.0 { -120 } else { 120 }, false)
        } else {
            return;
        };
        let _ = self.tray_tx.send(TrayCmd::Scroll(svc, delta, horiz));
    }

    fn timer_visible(&self) -> bool {
        self.timer.has_session()
    }

    fn schedule_timer_tick(&mut self) {
        if self.timer.running {
            self.tgen += 1;
            let ms = self.timer.ms_to_next_second();
            self.schedule(ms, TimerEv::TimerTick(self.tgen));
        }
    }

    /// Call after the timer session started or ended.
    fn timer_session_changed(&mut self) {
        self.island.has_timer = self.timer.has_session();
        if !self.island.has_timer {
            if self.island.sel == Sel::Timer {
                self.island.sel = Sel::Clock;
            }
            if matches!(
                self.island.state,
                St::TimerSetup | St::TimerCompact | St::TimerExpanded
            ) {
                return self.go_resting();
            }
        }
        self.redraw();
    }

    fn power_activate(&mut self, i: usize) {
        if i >= 2 && self.power_armed != Some(i) {
            self.power_armed = Some(i);
            self.redraw();
            return;
        }
        let cmd = [
            "hyprlock",
            "systemctl suspend",
            "systemctl reboot",
            "systemctl poweroff",
        ][i.min(3)];
        sys::run_detached(cmd);
        self.power_armed = None;
        self.go_resting();
    }

    fn key(&mut self, ev: KeyEvent) {
        match self.island.state {
            St::OmniCalendar => {
                if self.cal.sel_day.is_some() {
                    self.cal_key(ev);
                }
            }
            St::Updates => {
                self.update_key(ev);
                return;
            }
            St::Power => {
                match ev.keysym {
                    Keysym::Left => {
                        self.power_armed = None;
                        self.power_idx = (self.power_idx + 3) % 4;
                    }
                    Keysym::Right => {
                        self.power_armed = None;
                        self.power_idx = (self.power_idx + 1) % 4;
                    }
                    Keysym::Return | Keysym::KP_Enter => {
                        let i = self.power_idx;
                        return self.power_activate(i);
                    }
                    Keysym::Escape => {
                        if self.power_armed.is_some() {
                            self.power_armed = None;
                        } else {
                            return self.go_resting();
                        }
                    }
                    _ => return,
                }
                self.redraw();
            }
            St::Settings => {
                if self.dash.keybind_add.is_some() {
                    self.keybind_add_key(ev);
                    return;
                }
                if self.dash.keybind_key.is_some() {
                    self.keybind_capture_key(ev);
                    return;
                }
                if self.dash.keybind_cmd.is_some() {
                    self.keybind_cmd_key(ev);
                    return;
                }
                if self.dash.set_search_edit {
                    self.search_key(ev);
                    return;
                }
                if let Some(id) = self.dash.set_edit {
                    match ev.keysym {
                        Keysym::Escape => {
                            self.dash.set_edit = None;
                            self.dash.set_buf.clear();
                            self.dash.set_buf_edit.reset();
                            self.apply_kb_focus();
                        }
                        Keysym::Return | Keysym::KP_Enter => {
                            let v = std::mem::take(&mut self.dash.set_buf);
                            self.dash.set_edit = None;
                            self.dash.set_buf_edit.reset();
                            if id == config::X_THEME_INSTALL {
                                let spec = v.trim().to_string();
                                if !spec.is_empty() && !self.dash.theme_install_busy {
                                    self.dash.theme_install_busy = true;
                                    self.dash.theme_install_status = "Installing…".into();
                                    themes::install_theme(self.theme_tx.clone(), spec);
                                }
                                self.apply_kb_focus();
                                self.redraw();
                            } else {
                                let mut c = config::get();
                                config::text_set(&mut c, id, v);
                                config::save(&c);
                                self.cfg_mtime = config::mtime();
                                self.apply_config();
                                self.apply_kb_focus();
                            }
                        }
                        _ => {
                            let (ctrl, shift) = (self.mods.ctrl, self.mods.shift);
                            let d = &mut self.dash;
                            if d.set_buf_edit
                                .handle(&mut d.set_buf, ev.keysym, ev.utf8.as_deref(), ctrl, shift)
                                .is_some()
                            {
                                self.redraw();
                            }
                            return;
                        }
                    }
                    self.redraw();
                    return;
                }
                match ev.keysym {
                    Keysym::Up | Keysym::Down => {
                        let dir = if ev.keysym == Keysym::Down { 1 } else { -1 };
                        let len = self.settings_focus_acts().len();
                        if len > 0 {
                            let next = match self.dash.set_focus {
                                None => {
                                    if dir > 0 {
                                        0
                                    } else {
                                        len - 1
                                    }
                                }
                                Some(cur) => {
                                    if dir > 0 {
                                        (cur + 1) % len
                                    } else if cur == 0 {
                                        len - 1
                                    } else {
                                        cur - 1
                                    }
                                }
                            };
                            self.dash.set_focus = Some(next);
                            self.redraw();
                        }
                        return;
                    }
                    Keysym::Return | Keysym::KP_Enter => {
                        if let Some(i) = self.dash.set_focus {
                            let acts = self.settings_focus_acts();
                            if let Some(a) = acts.get(i).copied() {
                                if let Some(hit) = self.hits.iter().find(|h| h.act == a).copied() {
                                    self.click(
                                        (hit.x + hit.w / 2.0) as f64,
                                        (hit.y + hit.h / 2.0) as f64,
                                    );
                                }
                            }
                        }
                        return;
                    }
                    Keysym::Escape => {
                        if !self.dash.set_search.trim().is_empty() {
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            self.redraw();
                        } else if self.dash.set_page.is_some() {
                            self.clear_settings_page();
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        } else {
                            self.go(St::Dashboard);
                        }
                        return;
                    }
                    _ => return,
                }
            }
            St::Dashboard => {
                if self.dash.view != DView::WifiPassword || self.dash.flow != Flow::Password {
                    return;
                }
                match ev.keysym {
                    Keysym::Escape => {
                        self.dash.password.clear();
                        self.dash.password_edit.reset();
                        return self.dash_set_view(DView::Wifi);
                    }
                    Keysym::Return | Keysym::KP_Enter => {
                        return self.wifi_connect_with_password();
                    }
                    _ => {
                        let (ctrl, shift) = (self.mods.ctrl, self.mods.shift);
                        let d = &mut self.dash;
                        if d.password_edit
                            .handle(&mut d.password, ev.keysym, ev.utf8.as_deref(), ctrl, shift)
                            .is_some()
                        {
                            self.redraw();
                        }
                        return;
                    }
                }
            }
            St::TimerSetup => {
                match ev.keysym {
                    Keysym::Escape => {
                        if self.timer.focus != 0 {
                            self.timer.focus = 0;
                        } else {
                            return self.go_resting();
                        }
                    }
                    Keysym::Tab | Keysym::ISO_Left_Tab => {
                        self.timer.focus = if self.timer.focus == 1 { 2 } else { 1 };
                    }
                    Keysym::Return | Keysym::KP_Enter => {
                        if self.timer.focus != 0 {
                            self.timer.apply_custom();
                            self.timer.sync_fields();
                            self.timer.focus = 0;
                        } else {
                            self.timer.start();
                            self.timer_session_changed();
                            self.schedule_timer_tick();
                            return self.go_resting();
                        }
                    }
                    Keysym::BackSpace => match self.timer.focus {
                        1 => {
                            if self.mods.ctrl {
                                self.timer.h.clear();
                            } else {
                                self.timer.h.pop();
                            }
                        }
                        2 => {
                            if self.mods.ctrl {
                                self.timer.m.clear();
                            } else {
                                self.timer.m.pop();
                            }
                        }
                        _ => {}
                    },
                    _ => {
                        if let Some(t) = &ev.utf8 {
                            for c in t.chars().filter(|c| c.is_ascii_digit()) {
                                let f = match self.timer.focus {
                                    1 => &mut self.timer.h,
                                    2 => &mut self.timer.m,
                                    _ => return,
                                };
                                if f.len() >= 2 {
                                    f.clear();
                                }
                                if f.as_str() == "0" {
                                    f.clear();
                                }
                                f.push(c);
                            }
                        } else {
                            return;
                        }
                    }
                }
                self.redraw();
            }
            St::AppLauncher => {
                let ctrl = self.mods.ctrl;
                let shift = self.mods.shift;
                let grid = self.cfg.appearance.is_bar();
                match ev.keysym {
                    Keysym::Escape => {
                        if !self.launcher.query.is_empty() {
                            self.launcher.clear_query();
                        } else {
                            return self.go_resting();
                        }
                    }
                    Keysym::Return | Keysym::KP_Enter => {
                        if self.launcher.launch_current() {
                            return self.go_resting();
                        }
                    }
                    Keysym::Down => {
                        if grid {
                            self.launcher.grid_move(0, 1);
                        } else {
                            self.launcher.step(1);
                        }
                    }
                    Keysym::Up => {
                        if grid {
                            self.launcher.grid_move(0, -1);
                        } else {
                            self.launcher.step(-1);
                        }
                    }
                    Keysym::Tab => {
                        if grid {
                            self.launcher.grid_move(1, 0);
                        } else {
                            self.launcher.step(1);
                        }
                    }
                    Keysym::ISO_Left_Tab => {
                        if grid {
                            self.launcher.grid_move(-1, 0);
                        } else {
                            self.launcher.step(-1);
                        }
                    }
                    Keysym::Page_Down if grid => self.launcher.grid_page(1),
                    Keysym::Page_Up if grid => self.launcher.grid_page(-1),
                    Keysym::f if ctrl => {
                        let c = self.launcher.cur;
                        self.launcher.toggle_fav_at(c);
                    }
                    Keysym::Left if self.launcher.query.is_empty() => {
                        if grid {
                            self.launcher.grid_move(-1, 0);
                        } else {
                            self.launcher.step(-1);
                        }
                    }
                    Keysym::Right if self.launcher.query.is_empty() => {
                        if grid {
                            self.launcher.grid_move(1, 0);
                        } else {
                            self.launcher.step(1);
                        }
                    }
                    _ => {
                        if self
                            .launcher
                            .edit_key(ev.keysym, ev.utf8.as_deref(), ctrl, shift)
                            .is_some()
                        {
                            self.redraw();
                        }
                        return;
                    }
                }
                self.redraw();
            }
            St::GifPicker => {
                let tx = self.gif_tx.clone();
                let (shift, ctrl) = (self.mods.shift, self.mods.ctrl);
                match self
                    .gif
                    .handle_key(ev.keysym, ev.utf8.as_deref(), shift, ctrl, &tx)
                {
                    KeyRes::Close => return self.go_resting(),
                    KeyRes::Redraw => self.redraw(),
                    KeyRes::Ignored => {}
                }
            }
            St::Wallpaper => {
                let tx = self.wall_tx.clone();
                let shift = self.mods.shift;
                let ctrl = self.mods.ctrl;
                let before = (self.wall.view, self.wall.count());
                let res = self
                    .wall
                    .handle_key(ev.keysym, ev.utf8.as_deref(), shift, ctrl, &tx);
                if (self.wall.view, self.wall.count()) != before {
                    self.island.invalidate_target();
                }
                match res {
                    KeyRes::Close => return self.go_resting(),
                    KeyRes::Redraw => self.redraw(),
                    KeyRes::Ignored => {}
                }
            }
            _ => {}
        }
    }

    fn schedule(&self, ms: u64, ev: TimerEv) {
        let _ = self.lh.insert_source(
            Timer::from_duration(Duration::from_millis(ms)),
            move |_, _, app: &mut App| {
                app.on_timer(ev);
                TimeoutAction::Drop
            },
        );
    }

    fn set_deadline(&mut self, ms: u64, st: St) {
        self.dgen += 1;
        self.deadline = Some((self.dgen, st));
        self.schedule(ms, TimerEv::Deadline(self.dgen));
    }

    fn vis_active(&self) -> bool {
        let playing = self.music.as_ref().map(|m| m.playing).unwrap_or(false);
        if !playing {
            return false;
        }
        // In Top Bar mode the media pill's visualizer is always on screen, so it needs the same
        // ~60 fps redraw cadence while a track plays even when no island panel is open.
        if self.cfg.appearance.is_bar() {
            return true;
        }
        matches!(
            self.island.state,
            St::Omni | St::OmniExpanded | St::MusicExpanded | St::Lyrics | St::Visualizer
        )
    }

    fn on_timer(&mut self, ev: TimerEv) {
        match ev {
            TimerEv::Deadline(g) => {
                if let Some((dg, st)) = self.deadline {
                    if dg == g {
                        self.deadline = None;
                        if self.island.state == st {
                            match st {
                                St::NotificationPill => self.go_nret(),
                                _ => self.go_resting(),
                            }
                        }
                    }
                }
            }
            TimerEv::HoverExpand(g) => {
                if g == self.hgen
                    && self.hover
                    && self.over_media_hit()
                    && config::get().music_hover_expand
                    && self.can_hover_expand()
                {
                    match self.island.state {
                        St::MusicCompact | St::Lyrics => {
                            self.go(St::MusicExpanded);
                            self.hover_expanded = true;
                        }
                        St::Omni if self.music.is_some() => {
                            self.go(St::OmniExpanded);
                            self.hover_expanded = true;
                        }
                        _ => {}
                    }
                }
            }
            TimerEv::HoverCollapse(g) => {
                if g == self.hgen && !self.hover && self.hover_expanded {
                    match self.island.state {
                        St::MusicExpanded => {
                            self.hover_expanded = false;
                            self.go_resting();
                        }
                        St::OmniExpanded => {
                            self.hover_expanded = false;
                            self.go(St::Omni);
                        }
                        _ => {}
                    }
                }
            }
            TimerEv::TimerTick(g) => {
                if g == self.tgen {
                    if self.timer.refresh() {
                        self.timer_session_changed();
                        self.go(St::TimerExpanded);
                    } else {
                        if self.timer_visible() {
                            self.redraw();
                        }
                        self.schedule_timer_tick();
                    }
                }
            }
            TimerEv::DashPoll(g) => {
                if g == self.dpgen {
                    match self.island.state {
                        St::Dashboard => {
                            self.dash.poll_n += 1;
                            let n = self.dash.poll_n;
                            match self.dash.view {
                                DView::Main => {
                                    if n % 5 == 0 {
                                        net::wifi_status(self.net_tx.clone());
                                        net::bt_poll(self.net_tx.clone());
                                    }
                                }
                                DView::Wifi => {
                                    if n % 2 == 0 {
                                        net::wifi_list(self.net_tx.clone(), n % 4 == 0);
                                    }
                                }
                                DView::Bt => net::bt_poll(self.net_tx.clone()),
                                DView::WifiDetail => {
                                    if n % 5 == 0 {
                                        net::wifi_details(self.net_tx.clone());
                                    }
                                }
                                _ => {}
                            }
                            self.schedule(2000, TimerEv::DashPoll(g));
                        }
                        St::Settings => {
                            self.dash.poll_n += 1;
                            if self.dash.poll_n % 5 == 0 {
                                audio::poll(self.audio_tx.clone());
                                net::wifi_status(self.net_tx.clone());
                                net::bt_poll(self.net_tx.clone());
                                net::net_summary(self.net_tx.clone());
                                self.dash.ntp_enabled = sys::read_ntp();
                                self.dash.timezone = sys::read_timezone();
                                self.dash.sys_info = sys::collect_sys_info();
                                if !self.dash.update_checked && !self.dash.update_checking {
                                    self.dash.update_checking = true;
                                    updates::check(self.update_tx.clone());
                                }
                                if self.dash.drag.is_none() {
                                    self.refresh_hypr_settings();
                                }
                            }
                            self.schedule(2000, TimerEv::DashPoll(g));
                        }
                        _ => {}
                    }
                }
            }
            TimerEv::DashAnim => {
                self.dash.anim_scheduled = false;
                if self.island.state == St::Dashboard && self.dash.needs_anim() {
                    self.redraw();
                    self.ensure_dash_anim();
                }
            }
            TimerEv::SliderFlush => {
                self.slider_sched = false;
                self.flush_slider();
            }
            TimerEv::FlowDone(g) => {
                if g == self.flow_gen
                    && self.island.state == St::Dashboard
                    && self.dash.view == DView::WifiPassword
                    && self.dash.flow == Flow::Success
                {
                    self.dash.flow = Flow::Password;
                    self.dash_set_view(DView::Wifi);
                }
            }
            TimerEv::LyricsEvict(g) => {
                if g == self.lyr_gen && !self.lyrics.available() {
                    if self.island.sel == Sel::Lyrics {
                        self.island.sel = Sel::Clock;
                    }
                    if self.island.state == St::Lyrics {
                        self.go_resting();
                    }
                }
            }
            TimerEv::LyricsRestart => self.start_lyrics(),
            TimerEv::NotesSave(g) => {
                if g == self.cal.save_gen {
                    self.cal.notes.flush();
                }
            }
            TimerEv::CaretBlink(g) => {
                if g == self.cal.blink_gen
                    && self.island.state == St::OmniCalendar
                    && self.cal.sel_day.is_some()
                {
                    self.cal.caret_on = !self.cal.caret_on;
                    self.redraw();
                    self.schedule(530, TimerEv::CaretBlink(g));
                }
            }
            TimerEv::CalUnload(g) => {
                if g == self.cal.unload_gen && self.island.state != St::OmniCalendar {
                    self.cal.unload();
                    sys::malloc_trim();
                }
            }
            TimerEv::KeyRepeat(g) => {
                if g == self.rep_gen && self.kb_exclusive {
                    if let Some(ev) = self.held_key.clone() {
                        self.key(ev);
                        self.schedule(35, TimerEv::KeyRepeat(g));
                    }
                }
            }
            TimerEv::VolPoll(g) => {
                if g == self.vgen {
                    self.poll_volume();
                }
            }
            TimerEv::Vis => {
                self.vis_scheduled = false;
                if self.vis_active() {
                    self.redraw();
                }
            }
            TimerEv::VisRestart(g) => {
                // cava died (or never started) while the pill was up: try again
                if g == self.vis_gen && self.island.state == St::Visualizer {
                    self.start_vis();
                }
            }
            TimerEv::SeekHold(g) => {
                if g == self.seek_gen && self.seek_hold.take().is_some() {
                    self.redraw();
                }
            }
            TimerEv::OverlayFinish(g) => {
                if g == self.preset_swap_gen
                    && self.preset_overlay.is_some()
                    && matches!(self.appearance_state, AppearanceState::Overlay)
                {
                    self.finish_preset_overlay();
                }
            }
            TimerEv::ReapplyConfig => {
                self.apply_config();
            }
            TimerEv::CrossBarSwap(g) => {
                let cfg = match &self.appearance_state {
                    AppearanceState::AwaitBlank { gen, cfg } if *gen == g => Some(cfg.clone()),
                    _ => None,
                };
                if let Some(cfg) = cfg {
                    self.frame_pending = false;
                    self.appearance_state = AppearanceState::ApplyTarget { finishing: false };
                    self.apply_config_with(cfg);
                    self.appearance_state = AppearanceState::Idle;
                }
            }
            TimerEv::PresetSwap(g) => {
                if matches!(self.appearance_state, AppearanceState::Retract { gen } if gen == g) {
                    if !self.island.preset_exit_done() {
                        // Never reconfigure while any of the outgoing look is still painted:
                        // the compositor keeps showing the old buffer at the new layer geometry
                        // until the first new commit, so swapping early flashed the retracting
                        // surface stretched across the bar (most visible from the notch presets,
                        // which attach at y=0). Retry until the retract has presented its fully
                        // transparent frame.
                        self.schedule(16, TimerEv::PresetSwap(g));
                        return;
                    }
                    let target = config::get();
                    if target.appearance.is_bar() != self.cfg.appearance.is_bar() {
                        // Swap only once a blank frame has been presented.
                        self.preset_swap_gen += 1;
                        let d = self.preset_swap_gen;
                        self.appearance_state = AppearanceState::AwaitBlank { gen: d, cfg: target };
                        self.blank_main_surface();
                        self.schedule(80, TimerEv::CrossBarSwap(d));
                    } else {
                        self.island.cancel_preset_exit();
                        self.appearance_state = AppearanceState::ApplyTarget { finishing: false };
                        self.apply_config();
                        self.appearance_state = AppearanceState::Idle;
                    }
                }
            }
            TimerEv::UpdatePoll(g) => {
                if g == self.update_gen && config::get().update_bubble {
                    if !self.dash.update_checking && !self.dash.update_running {
                        self.dash.update_checking = true;
                        updates::check(self.update_tx.clone());
                    }
                    self.schedule(30 * 60 * 1000, TimerEv::UpdatePoll(g));
                }
            }
        }
    }

    fn est_pos_us(&self) -> i64 {
        // A seek is applied by the player asynchronously: while our own target is still fresh,
        // report it instead of the (possibly stale) polled position.
        if let Some((target, at)) = self.seek_hold {
            let mut p = target;
            if self.music.as_ref().map(|m| m.playing).unwrap_or(false) {
                p += at.elapsed().as_micros() as i64;
            }
            if let Some(m) = &self.music {
                if m.length_us > 0 {
                    p = p.min(m.length_us);
                }
            }
            return p.max(0);
        }
        match &self.music {
            Some(m) => {
                let mut p = m.position_us;
                if m.playing {
                    p += self.music_stamp.elapsed().as_micros() as i64;
                }
                if m.length_us > 0 {
                    p = p.min(m.length_us);
                }
                p.max(0)
            }
            None => 0,
        }
    }

    /// Seek the current track to `frac` (0..1) of its length.
    fn seek_frac(&mut self, frac: f32) {
        let Some(m) = self.music.as_ref() else { return };
        if !m.can_seek || m.length_us <= 0 {
            return;
        }
        let target = ((frac.clamp(0.0, 1.0) as f64) * m.length_us as f64) as i64;
        let track = m.track_id.clone();
        // relative offset against our best estimate of where the player is right now; only used
        // by players that do not implement `SetPosition`
        let rel = target - self.est_pos_us();
        let _ = self.cmd_tx.send(Cmd::SeekTo {
            track,
            pos_us: target,
            rel,
        });
        // re-read immediately: a paused player only polls every 2 s, which would leave the bar
        // showing the old spot long after the seek landed
        let _ = self.cmd_tx.send(Cmd::Refresh);
        // hold the target for a beat so the poll cannot snap the bar back to the old spot
        self.seek_hold = Some((target, Instant::now()));
        self.seek_gen += 1;
        self.schedule(SEEK_HOLD_MS, TimerEv::SeekHold(self.seek_gen));
        self.music_stamp = Instant::now();
        self.redraw();
    }

    fn on_mpris(&mut self, m: MprisMsg) {
        match m {
            MprisMsg::Music(st) => {
                let had = self.music.is_some();
                let new_url = st.as_ref().map(|s| s.art_url.clone()).unwrap_or_default();
                let only_pos = match (&self.music, &st) {
                    (Some(old), Some(new)) => {
                        let mut o = old.clone();
                        o.position_us = new.position_us;
                        o == *new
                    }
                    _ => false,
                };
                // a different track (or no track) makes any pending seek target meaningless
                let same_track = match (&self.music, &st) {
                    (Some(old), Some(new)) => old.bus == new.bus && old.title == new.title,
                    (None, None) => true,
                    _ => false,
                };
                if !same_track {
                    self.seek_hold = None;
                } else if let Some((target, at)) = self.seek_hold {
                    // the backend has applied our seek: its own position is the truth again
                    let expect = target
                        + match st.as_ref() {
                            Some(s) if s.playing => at.elapsed().as_micros() as i64,
                            _ => 0,
                        };
                    let landed = st
                        .as_ref()
                        .map(|s| (s.position_us - expect).abs() < SEEK_LANDED_US)
                        .unwrap_or(false);
                    if landed {
                        self.seek_hold = None;
                    }
                }
                self.music = st;
                self.music_stamp = Instant::now();
                if new_url != self.art_url {
                    self.art = None;
                    self.art_url = new_url;
                    mpris::spawn_art(self.art_url.clone(), self.art_tx.clone());
                }
                let has = self.music.is_some();
                self.island.has_track = has;
                self.sync_lyrics_flag();
                if had != has {
                    self.track_presence_changed(has);
                }
                let shows_progress =
                    matches!(self.island.state, St::OmniExpanded | St::MusicExpanded);
                let uses_music = self.cfg.appearance.is_bar()
                    || matches!(
                        self.island.state,
                        St::Omni
                            | St::OmniExpanded
                            | St::MusicCompact
                            | St::MusicExpanded
                            | St::Visualizer
                    );
                if uses_music && (!only_pos || shows_progress) {
                    self.redraw();
                }
            }
            MprisMsg::Art(url, data) => {
                if url == self.art_url {
                    self.art = build_pixmap(&data);
                    self.redraw();
                }
            }
        }
    }

    fn track_presence_changed(&mut self, has: bool) {
        self.sync_lyrics_flag();
        if !has {
            match self.island.sel {
                Sel::Lyrics => {
                    self.restore_lyrics = true;
                    self.restore_music = false;
                    self.island.sel = Sel::Clock;
                }
                Sel::Music => {
                    self.restore_music = true;
                    self.restore_lyrics = false;
                    self.island.sel = Sel::Clock;
                }
                Sel::Visualizer => {
                    self.island.sel = Sel::Clock;
                }
                _ => {}
            }
            if matches!(
                self.island.state,
                St::Idle
                    | St::MusicCompact
                    | St::MusicExpanded
                    | St::OmniExpanded
                    | St::Lyrics
                    | St::Visualizer
            ) {
                self.go_resting();
            }
        } else {
            if self.restore_lyrics {
                self.restore_lyrics = false;
                if self.lyrics.available() {
                    self.island.sel = Sel::Lyrics;
                }
            } else if self.restore_music {
                self.restore_music = false;
                self.island.sel = Sel::Music;
            }
            if matches!(
                self.island.state,
                St::Idle | St::MusicCompact | St::MusicExpanded | St::Lyrics | St::Visualizer
            ) {
                self.go_resting();
            }
        }
    }

    /// Lyrics island exists only while a track plays and the backend has / is looking for lyrics.
    fn sync_lyrics_flag(&mut self) {
        self.island.has_lyrics =
            self.music.is_some() && self.lyrics.available() && config::get().islands.lyrics;
    }

    fn lyrics_changed(&mut self, c: lyrics::Changed) {
        if c.avail {
            self.sync_lyrics_flag();
            self.lyr_gen += 1;
            self.schedule(150, TimerEv::LyricsEvict(self.lyr_gen));
        }
        if c.avail || c.line {
            self.redraw();
        }
    }

    fn start_lyrics(&mut self) {
        if !config::get().islands.lyrics || self.lyrics_child.is_some() {
            return;
        }
        let Some((child, out)) = lyrics::spawn_backend() else {
            return;
        };
        self.lyrics_child = Some(child);
        let mut carry = String::new();
        let _ = self.lh.insert_source(
            Generic::new(out, Interest::READ, Mode::Level),
            move |_, o, app| {
                // SAFETY: the stream is owned by the source and never dropped here.
                let (open, lines) = lyrics::read_lines(unsafe { o.get_mut() }, &mut carry);
                for l in lines {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&l) {
                        let c = app.lyrics.handle(&v);
                        app.lyrics_changed(c);
                    }
                }
                if !open {
                    // backend died: clear the pill and restart it after 2 s
                    if let Some(mut ch) = app.lyrics_child.take() {
                        let _ = ch.wait();
                    }
                    let c = app.lyrics.reset();
                    app.lyrics_changed(c);
                    app.schedule(2000, TimerEv::LyricsRestart);
                    return Ok(PostAction::Remove);
                }
                Ok(PostAction::Continue)
            },
        );
    }

    /// Start cava when the visualizer pill comes on screen, stop it when it leaves. Runs from
    /// `draw_inner`, so every transition path (swipe, IPC, settings, track loss) is covered
    /// without touching them individually.
    fn sync_vis(&mut self) {
        let want = self.island.state == St::Visualizer;
        if want == self.vis_want {
            return;
        }
        self.vis_want = want;
        if want {
            self.start_vis();
        } else {
            self.stop_vis();
        }
    }

    fn start_vis(&mut self) {
        if self.vis_child.is_some() {
            return;
        }
        self.vis_gen += 1;
        let gen = self.vis_gen;
        let Some((child, out)) = vis::spawn() else {
            ipc_log("vis: could not start cava (is it installed?)");
            self.vis.bars = [0; vis::BARS];
            self.schedule(5000, TimerEv::VisRestart(gen));
            return;
        };
        self.vis_child = Some(child);
        self.vis.bars = [0; vis::BARS];
        let mut carry: Vec<u8> = Vec::new();
        let _ = self.lh.insert_source(
            Generic::new(out, Interest::READ, Mode::Level),
            move |_, o, app| {
                // SAFETY: the stream is owned by the source and never dropped here.
                let (open, frames) = vis::read_frames(unsafe { o.get_mut() }, &mut carry);
                if app.vis_gen != gen {
                    // the pill left while this read was queued: the stream is not ours any more
                    return Ok(PostAction::Remove);
                }
                if let Some(f) = frames.last() {
                    app.vis.bars = *f;
                    app.redraw();
                }
                if !open {
                    if let Some(mut ch) = app.vis_child.take() {
                        let _ = ch.kill();
                        let _ = ch.wait();
                    }
                    app.vis.bars = [0; vis::BARS];
                    app.redraw();
                    app.schedule(2000, TimerEv::VisRestart(gen));
                    return Ok(PostAction::Remove);
                }
                Ok(PostAction::Continue)
            },
        );
    }

    /// Kill cava. The bars are left as they are: the pill is still fading out with its last frame.
    fn stop_vis(&mut self) {
        self.vis_gen += 1;
        if let Some(mut ch) = self.vis_child.take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
    }

    fn pill_active(&self) -> bool {
        matches!(
            self.island.state,
            St::NotificationPill | St::NotificationExpanded
        )
    }

    fn go_nret(&mut self) {
        let s = self.nret;
        self.go(s);
    }

    fn show_pill(&mut self) {
        let cur = self.island.state;
        if !self.pill_active() {
            self.nret = match cur {
                St::Idle | St::Omni | St::Notifications | St::BarNotifs => cur,
                _ => self.island.resting(),
            };
        }
        self.go(St::NotificationPill);
        self.set_deadline(
            self.cfg.notification_timeout_ms as u64,
            St::NotificationPill,
        );
    }

    fn after_remove(&mut self) {
        if self.store.list.is_empty() {
            match self.island.state {
                St::NotificationPill => return self.go_nret(),
                St::NotificationExpanded => return self.go_nret(),
                _ => {}
            }
        } else if self.island.state == St::NotificationExpanded && self.store.latest.is_none() {
            return self.go_nret();
        }
        if self.island.state == St::BarNotifs {
            // the compact popover height follows the visible notification count
            self.island.invalidate_target();
        }
        self.redraw();
    }

    fn on_notif(&mut self, m: Msg) {
        match m {
            Msg::Notify(n) => {
                self.store.add(n);
                if self.cfg.dnd || !self.cfg.notification_popups {
                    if self.island.state == St::BarNotifs {
                        self.island.invalidate_target();
                    }
                    if matches!(self.island.state, St::Notifications | St::BarNotifs) {
                        self.redraw();
                    }
                } else {
                    self.show_pill();
                }
            }
            Msg::Close(id) => {
                self.store.remove(id);
                self.after_remove();
            }
        }
    }

    fn go_resting(&mut self) {
        let r = self.island.resting();
        self.go(r);
    }

    fn toggle_calendar(&mut self) {
        if self.cfg.appearance.is_bar() {
            if self.island.state == St::OmniCalendar {
                self.go_resting();
            } else {
                self.go(St::OmniCalendar);
            }
            return;
        }
        match self.island.state {
            St::OmniCalendar => self.go(St::Omni),
            St::Omni | St::OmniExpanded => self.go(St::OmniCalendar),
            _ => {}
        }
    }

    fn draw(&mut self) {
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

    /// Rows (logical px) that everything drawn this frame can reach from the island's top edge:
    /// the island itself, and the tray tooltip / menu, which hang below it. (Classic / Notch.)
    fn full_frame_rows(&self) -> u32 {
        let preset = self.cfg.appearance;
        let (_, ry, _, h) = appearance::to_screen_rect(preset, self.island.rect(), self.surf_w);
        let (_, _, _, tray_bottom) =
            appearance::to_screen_rect(preset, self.island.tray_bottom_rect(), self.surf_w);
        let bubble_bottom = self
            .island
            .update_bubble
            .map(|r| {
                let (_, _, _, bh) = appearance::to_screen_rect(preset, r, self.surf_w);
                bh
            })
            .unwrap_or(0.0);
        ((ry + h).ceil() as u32 + 3)
            .max(tray_bottom.ceil() as u32 + 3)
            .max(bubble_bottom.ceil() as u32 + 3)
            .min(self.surf_h.ceil() as u32)
    }

    /// Horizontal extent (logical px) of everything drawn this frame.
    fn damage_x(&self) -> (f32, f32) {
        if self.island.tray_menu_visible() {
            return (0.0, self.surf_w);
        }
        let preset = self.cfg.appearance;
        let sc = appearance::scale(preset);
        let sw = self.surf_w;
        let (rx, _, rw, rh) = self.island.rect();
        // a Curved Notch flares outside its rect at the top edge, so the damage band must cover it
        let flare = self.island.appearance_flare(rw, rh) * sc;
        let (ix, _, iw, _) = appearance::to_screen_rect(preset, (rx, 0.0, rw, rh), sw);
        let (mut x0, mut x1) = (ix - flare, ix + iw + flare);
        if let Some(r) = self.island.timer_bubble {
            let (bx, _, bw, _) = appearance::to_screen_rect(preset, r, sw);
            x1 = x1.max(bx + bw);
        }
        if let Some(r) = self.island.update_bubble {
            let (bx, _, bw, _) = appearance::to_screen_rect(preset, r, sw);
            x0 = x0.min(bx);
            x1 = x1.max(bx + bw);
        }
        if let Some(r) = self.island.tray_bar {
            let (bx, _, bw, _) = appearance::to_screen_rect(preset, r, sw);
            x0 = x0.min(bx - 120.0 * sc); // tooltip hangs ~110 px to each side of its bubble
            x1 = x1.max(bx + bw + 120.0 * sc);
        }
        ((x0 - 4.0).max(0.0), (x1 + 4.0).min(sw))
    }

    fn draw_inner(&mut self) {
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
    fn draw_inner_bar(&mut self, _t: Instant, dt: f32) {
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
                let flank = appearance::bar_shoulder(w, h).0;
                if self.island.bar_panel_left_flush() {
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
                let flank = appearance::bar_shoulder(w, h).0;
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
                            let flank = appearance::bar_shoulder(rw, rh).0;
                            if self.island.bar_panel_left_flush() {
                                (0.0, rx + rw + flank)
                            } else if self.island.bar_panel_right_flush() {
                                ((rx - flank).max(0.0), sw_log)
                            } else {
                                (rx - flank, rx + rw + flank)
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

    fn clear_settings_page(&mut self) {
        self.dash.set_page = None;
        self.dash.set_armed = None;
        self.dash.set_focus = None;
        self.dash.keybind_key = None;
        self.dash.keybind_cmd = None;
        self.dash.keybind_add = None;
        self.apply_kb_focus();
    }

    fn reload_keybinds(&mut self) {
        self.dash.keybinds = keybinds::load();
    }

    fn combo_for_key(keysym: Keysym, mods: &Modifiers) -> Option<String> {
        let raw = keysym.name()?;
        // xkeysym returns X11 names with the `XK_` prefix (XK_Super_L, XK_Return, XK_q, ...).
        let name = raw.strip_prefix("XK_").unwrap_or(raw);
        if matches!(
            name,
            "Shift_L"
                | "Shift_R"
                | "Control_L"
                | "Control_R"
                | "Alt_L"
                | "Alt_R"
                | "Super_L"
                | "Super_R"
                | "Meta_L"
                | "Meta_R"
                | "Hyper_L"
                | "Hyper_R"
                | "Caps_Lock"
                | "Num_Lock"
                | "ISO_Level3_Shift"
                | "ISO_Level5_Shift"
                | "Mode_switch"
        ) {
            return None;
        }
        let key = match name {
            "Return" => "RETURN".to_string(),
            "space" => "space".to_string(),
            "Escape" => "Escape".to_string(),
            "apostrophe" => "apostrophe".to_string(),
            "semicolon" => "semicolon".to_string(),
            "Period" => "Period".to_string(),
            "comma" => "comma".to_string(),
            "Down" => "DOWN".to_string(),
            "Up" => "UP".to_string(),
            "Left" => "LEFT".to_string(),
            "Right" => "RIGHT".to_string(),
            s if s.chars().count() == 1 => s.to_uppercase(),
            s => s.to_string(),
        };
        let mut parts: Vec<&str> = Vec::new();
        if mods.logo {
            parts.push("SUPER");
        }
        if mods.ctrl {
            parts.push("CTRL");
        }
        if mods.alt {
            parts.push("ALT");
        }
        if mods.shift {
            parts.push("SHIFT");
        }
        parts.push(&key);
        if parts.len() == 1 && parts[0].eq_ignore_ascii_case("ESC") {
            return None;
        }
        Some(parts.join(" + "))
    }

    fn keybind_add_key(&mut self, ev: KeyEvent) {
        let waiting_key = matches!(self.dash.keybind_add, Some(KeybindAdd::Key));
        if waiting_key {
            if ev.keysym == Keysym::Escape
                && !self.mods.ctrl
                && !self.mods.alt
                && !self.mods.shift
                && !self.mods.logo
            {
                self.dash.keybind_add = None;
                self.apply_kb_focus();
                self.redraw();
                return;
            }
            let Some(combo) = Self::combo_for_key(ev.keysym, &self.mods) else {
                return;
            };
            let mut edit = crate::input::LineEdit::new(1024);
            edit.reset();
            self.dash.keybind_add = Some(KeybindAdd::Cmd {
                key: combo,
                buf: String::new(),
                edit,
            });
            self.redraw();
            return;
        }
        if ev.keysym == Keysym::Escape {
            self.dash.keybind_add = None;
            self.apply_kb_focus();
            self.redraw();
            return;
        }
        if matches!(ev.keysym, Keysym::Return | Keysym::KP_Enter) {
            let ready = matches!(
                &self.dash.keybind_add,
                Some(KeybindAdd::Cmd { buf, .. }) if !buf.trim().is_empty()
            );
            if ready {
                if let Some(KeybindAdd::Cmd { key, buf, .. }) = self.dash.keybind_add.take() {
                    if let Err(e) = keybinds::add(&key, &buf) {
                        ipc_log(&format!("keybind: {e}"));
                    }
                }
                self.reload_keybinds();
                self.apply_kb_focus();
                self.redraw();
            }
            return;
        }
        let (ctrl, shift) = (self.mods.ctrl, self.mods.shift);
        let changed =
            if let Some(KeybindAdd::Cmd { buf, edit, .. }) = self.dash.keybind_add.as_mut() {
                edit.handle(buf, ev.keysym, ev.utf8.as_deref(), ctrl, shift)
                    .is_some()
            } else {
                false
            };
        if changed {
            self.redraw();
        }
    }

    fn keybind_capture_key(&mut self, ev: KeyEvent) {
        if ev.keysym == Keysym::Escape
            && !self.mods.ctrl
            && !self.mods.alt
            && !self.mods.shift
            && !self.mods.logo
        {
            self.dash.keybind_key = None;
            self.apply_kb_focus();
            self.redraw();
            return;
        }
        let Some(combo) = Self::combo_for_key(ev.keysym, &self.mods) else {
            return;
        };
        let Some(idx) = self.dash.keybind_key.take() else {
            return;
        };
        if let Some(b) = self.dash.keybinds.get(idx) {
            if let Err(e) = keybinds::set_key(b, &combo) {
                ipc_log(&format!("keybind: {e}"));
            }
        }
        self.reload_keybinds();
        self.apply_kb_focus();
        self.redraw();
    }

    fn keybind_cmd_key(&mut self, ev: KeyEvent) {
        if ev.keysym == Keysym::Escape {
            self.dash.keybind_cmd = None;
            self.apply_kb_focus();
            self.redraw();
            return;
        }
        if matches!(ev.keysym, Keysym::Return | Keysym::KP_Enter) {
            let Some((idx, buf, _)) = self.dash.keybind_cmd.take() else {
                return;
            };
            if let Some(b) = self.dash.keybinds.get(idx) {
                if let Err(e) = keybinds::set_command(b, &buf) {
                    ipc_log(&format!("keybind: {e}"));
                }
            }
            self.reload_keybinds();
            self.apply_kb_focus();
            self.redraw();
            return;
        }
        let (ctrl, shift) = (self.mods.ctrl, self.mods.shift);
        let changed = if let Some((_, buf, edit)) = self.dash.keybind_cmd.as_mut() {
            edit.handle(buf, ev.keysym, ev.utf8.as_deref(), ctrl, shift)
                .is_some()
        } else {
            false
        };
        if changed {
            self.redraw();
        }
    }

    fn byte_at_char(s: &str, idx: usize) -> usize {
        s.char_indices().nth(idx).map(|(b, _)| b).unwrap_or(s.len())
    }

    fn search_sel(&self) -> Option<(usize, usize)> {
        let len = self.dash.set_search.chars().count();
        let anchor = self.dash.set_search_anchor?.min(len);
        let cur = self.dash.set_search_cursor.min(len);
        if anchor == cur {
            None
        } else {
            Some((anchor.min(cur), anchor.max(cur)))
        }
    }

    fn search_delete_range(&mut self, a: usize, b: usize) {
        let (a, b) = (a.min(b), a.max(b));
        let s = &mut self.dash.set_search;
        let ba = Self::byte_at_char(s, a);
        let bb = Self::byte_at_char(s, b);
        s.replace_range(ba..bb, "");
        self.dash.set_search_cursor = a;
        self.dash.set_search_anchor = None;
    }

    fn search_delete_selection(&mut self) -> bool {
        if let Some((a, b)) = self.search_sel() {
            self.search_delete_range(a, b);
            true
        } else {
            false
        }
    }

    fn search_insert(&mut self, text: &str) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if text.is_empty() {
            return;
        }
        self.search_delete_selection();
        let cur = self.dash.set_search_cursor;
        let len = self.dash.set_search.chars().count();
        let room = 64usize.saturating_sub(len);
        if room == 0 {
            return;
        }
        let add: String = text.chars().take(room).collect();
        let nchars = add.chars().count();
        let b = Self::byte_at_char(&self.dash.set_search, cur.min(len));
        self.dash.set_search.insert_str(b, &add);
        self.dash.set_search_cursor = (cur + nchars).min(64);
        self.dash.set_search_anchor = None;
    }

    fn prev_word(s: &str, cur: usize) -> usize {
        let chars: Vec<char> = s.chars().collect();
        let mut i = cur.min(chars.len());
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    fn next_word(s: &str, cur: usize) -> usize {
        let chars: Vec<char> = s.chars().collect();
        let mut i = cur.min(chars.len());
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        i
    }

    fn search_key(&mut self, ev: KeyEvent) -> bool {
        let ctrl = self.mods.ctrl;
        let shift = self.mods.shift;
        let len = self.dash.set_search.chars().count();
        let cur = self.dash.set_search_cursor.min(len);
        match ev.keysym {
            Keysym::Escape => {
                self.dash.set_search.clear();
                self.dash.set_search_edit = false;
                self.dash.set_search_cursor = 0;
                self.dash.set_search_anchor = None;
                self.dash.set_focus = None;
                self.apply_kb_focus();
                self.redraw();
                return true;
            }
            Keysym::Return | Keysym::KP_Enter => {
                self.dash.set_search_edit = false;
                self.dash.set_search_anchor = None;
                self.dash.set_search_cursor = len;
                self.dash.set_focus = None;
                self.apply_kb_focus();
                self.redraw();
                return true;
            }
            Keysym::a | Keysym::A if ctrl => {
                self.dash.set_search_anchor = Some(0);
                self.dash.set_search_cursor = len;
            }
            Keysym::c | Keysym::C if ctrl => {
                if let Some((a, b)) = self.search_sel() {
                    let text: String = self.dash.set_search.chars().skip(a).take(b - a).collect();
                    sys::clipboard_set(&text);
                }
            }
            Keysym::x | Keysym::X if ctrl => {
                if let Some((a, b)) = self.search_sel() {
                    let text: String = self.dash.set_search.chars().skip(a).take(b - a).collect();
                    sys::clipboard_set(&text);
                    self.search_delete_range(a, b);
                }
            }
            Keysym::v | Keysym::V if ctrl => {
                if let Some(t) = sys::clipboard_get() {
                    self.search_insert(&t);
                }
            }
            Keysym::u | Keysym::U if ctrl => {
                self.search_delete_range(0, len);
            }
            Keysym::w | Keysym::W if ctrl => {
                if !self.search_delete_selection() {
                    let a = Self::prev_word(&self.dash.set_search, cur);
                    if a < cur {
                        self.search_delete_range(a, cur);
                    }
                }
            }
            Keysym::BackSpace => {
                if !self.search_delete_selection() {
                    if ctrl {
                        let a = Self::prev_word(&self.dash.set_search, cur);
                        if a < cur {
                            self.search_delete_range(a, cur);
                        }
                    } else if cur > 0 {
                        self.search_delete_range(cur - 1, cur);
                    }
                }
            }
            Keysym::Delete => {
                if !self.search_delete_selection() {
                    if ctrl {
                        let b = Self::next_word(&self.dash.set_search, cur);
                        if b > cur {
                            self.search_delete_range(cur, b);
                        }
                    } else if cur < len {
                        self.search_delete_range(cur, cur + 1);
                    }
                }
            }
            Keysym::Left => {
                let next = if let Some((a, _)) = self.search_sel().filter(|_| !shift) {
                    a
                } else if ctrl {
                    Self::prev_word(&self.dash.set_search, cur)
                } else {
                    cur.saturating_sub(1)
                };
                if shift {
                    self.dash.set_search_anchor.get_or_insert(cur);
                } else {
                    self.dash.set_search_anchor = None;
                }
                self.dash.set_search_cursor = next;
            }
            Keysym::Right => {
                let next = if let Some((_, b)) = self.search_sel().filter(|_| !shift) {
                    b
                } else if ctrl {
                    Self::next_word(&self.dash.set_search, cur)
                } else {
                    (cur + 1).min(len)
                };
                if shift {
                    self.dash.set_search_anchor.get_or_insert(cur);
                } else {
                    self.dash.set_search_anchor = None;
                }
                self.dash.set_search_cursor = next;
            }
            Keysym::Home => {
                if shift {
                    self.dash.set_search_anchor.get_or_insert(cur);
                } else {
                    self.dash.set_search_anchor = None;
                }
                self.dash.set_search_cursor = 0;
            }
            Keysym::End => {
                if shift {
                    self.dash.set_search_anchor.get_or_insert(cur);
                } else {
                    self.dash.set_search_anchor = None;
                }
                self.dash.set_search_cursor = len;
            }
            _ => {
                if ctrl {
                    return true;
                }
                let Some(t) = &ev.utf8 else { return true };
                let t: String = t.chars().filter(|c| !c.is_control()).collect();
                if t.is_empty() {
                    return true;
                }
                self.search_insert(&t);
            }
        }
        self.dash.set_focus = None;
        self.redraw();
        true
    }

    fn slider_kind_for_row(id: u8) -> Option<u8> {
        Some(match id {
            config::S_BRIGHT => 0,
            config::S_VOLUME => 1,
            config::S_GAPS => 2,
            config::S_ROUNDING => 3,
            config::S_MIC_VOLUME => 4,
            config::S_CURSOR => 5,
            config::S_ACTIVE_OPACITY => 6,
            config::S_INACTIVE_OPACITY => 7,
            config::S_BORDER => 8,
            config::S_POINTER_SENS => 9,
            config::S_REPEAT_RATE => 10,
            config::S_REPEAT_DELAY => 11,
            _ => return None,
        })
    }

    fn row_focus_act(row: &config::Row) -> Option<Act> {
        Some(match row.kind {
            config::RowKind::Toggle => Act::SetToggle(row.id),
            config::RowKind::Choice => Act::SetChoice(row.id),
            config::RowKind::Text => Act::SetText(row.id),
            config::RowKind::Action => Act::SetAction(row.id),
            config::RowKind::Slider => Act::Slider(Self::slider_kind_for_row(row.id)?),
            config::RowKind::Section | config::RowKind::Info => return None,
        })
    }

    /// Actionable items on the current Settings view in top-to-bottom order; matches the visual
    /// keyboard focus order in `island::draw_settings*`.
    fn settings_focus_acts(&self) -> Vec<Act> {
        let mut acts = Vec::new();
        if let Some(page) = self.dash.set_page {
            match page {
                SetPage::AudioOut => {
                    for i in 0..self.dash.audio.sinks.len() {
                        acts.push(Act::SetAudioDevice(0, i as u16));
                    }
                }
                SetPage::AudioIn => {
                    for i in 0..self.dash.audio.sources.len() {
                        acts.push(Act::SetAudioDevice(1, i as u16));
                    }
                }
                SetPage::CursorTheme => {
                    for i in 0..self.dash.cursor_themes.len() {
                        acts.push(Act::SetThemeChoice(0, i as u16));
                    }
                }
                SetPage::IconTheme => {
                    for i in 0..self.dash.icon_themes.len() {
                        acts.push(Act::SetThemeChoice(1, i as u16));
                    }
                }
                SetPage::GtkTheme => {
                    for i in 0..self.dash.gtk_themes.len() {
                        acts.push(Act::SetThemeChoice(2, i as u16));
                    }
                }
                SetPage::DefaultApp(_) => {
                    for i in 0..self.dash.app_choices.len() {
                        acts.push(Act::SetBrowser(i as u16));
                    }
                }
                SetPage::AudioProfile => {
                    for (ci, card) in self.dash.audio.cards.iter().enumerate() {
                        for (pi, p) in card.profiles.iter().enumerate() {
                            if p.available || p.name == card.active {
                                acts.push(Act::SetCardProfile(ci as u8, pi as u16));
                            }
                        }
                    }
                }
                SetPage::AppVolume => {
                    for app in &self.dash.audio.apps {
                        acts.push(Act::AppVolume(app.id));
                    }
                }
                SetPage::Bluetooth => {
                    acts.push(Act::BtScanNow);
                    for i in 0..self.dash.bt_devices.len() {
                        acts.push(Act::BtDevice(i as u16));
                    }
                }
                SetPage::Keybinds => {
                    acts.push(Act::BindAdd);
                    for i in 0..self.dash.keybinds.len() {
                        acts.push(Act::BindKey(i as u16));
                    }
                }
            }
        } else if !self.dash.set_search.trim().is_empty() {
            for (_, row) in config::search_rows(&self.dash.set_search) {
                if let Some(a) = Self::row_focus_act(row) {
                    acts.push(a);
                }
            }
        } else {
            let cat = self
                .dash
                .set_cat
                .min(config::CATEGORIES.len().saturating_sub(1));
            for row in config::CATEGORIES[cat].rows {
                if let Some(a) = Self::row_focus_act(row) {
                    acts.push(a);
                }
            }
            if config::category_resettable(cat) {
                acts.push(Act::SetAction(config::A_RESET_CATEGORY));
            }
        }
        acts
    }

    fn click(&mut self, x: f64, y: f64) {
        let found = self.hits.iter().find(|h| h.contains(x, y)).copied();
        let act = found.map(|h| h.act);
        if self.island.state == St::Settings
            && self.dash.set_search_edit
            && act != Some(Act::SettingsSearch)
        {
            self.dash.set_search_edit = false;
            self.apply_kb_focus();
        }
        match act {
            Some(Act::BarStart) => {
                if self.island.state == St::AppLauncher {
                    self.go_resting();
                } else {
                    self.go(St::AppLauncher);
                }
            }
            Some(Act::BarWorkspace(id)) => {
                crate::hypr::switch_workspace(id);
            }
            Some(Act::BarMedia) | Some(Act::BarLyrics) => {
                if self.music.is_some() {
                    if self.island.state == St::MusicExpanded {
                        self.go_resting();
                    } else {
                        self.go(St::MusicExpanded);
                    }
                }
            }
            Some(Act::BarCalendar) => {
                if self.island.state == St::OmniCalendar {
                    self.go_resting();
                } else {
                    self.go(St::OmniCalendar);
                }
            }
            Some(Act::BarNotif) => {
                if self.island.state == St::BarNotifs {
                    self.go_resting();
                } else {
                    self.go(St::BarNotifs);
                }
            }
            Some(Act::BarSettings) => {
                if self.island.state == St::Settings {
                    self.go_resting();
                } else {
                    self.go(St::Settings);
                }
            }
            Some(Act::BarVolume) => {
                let already = self.island.state == St::BarVolume
                    && !self.island.bar_controls_from_brightness();
                self.island.set_bar_controls_source(false);
                if already {
                    self.go_resting();
                } else {
                    self.go(St::BarVolume);
                }
            }
            Some(Act::BarBrightness) => {
                let already = self.island.state == St::BarVolume
                    && self.island.bar_controls_from_brightness();
                self.island.set_bar_controls_source(true);
                if already {
                    self.go_resting();
                } else {
                    self.go(St::BarVolume);
                }
            }
            Some(Act::BarBattery) => {
                if self.island.state == St::BarBattery {
                    self.go_resting();
                } else {
                    self.go(St::BarBattery);
                }
            }
            Some(Act::BarMute) => {
                self.muted = !self.muted;
                sys::toggle_mute();
                self.redraw();
            }
            Some(Act::BarUpdates) => {
                if self.dash.update_count > 0 || self.dash.update_running {
                    if self.island.state == St::Updates {
                        self.go_resting();
                    } else {
                        self.go(St::Updates);
                    }
                }
            }
            Some(Act::ToggleCalendar) => self.toggle_calendar(),
            Some(Act::CalPrev) => self.cal_shift_month(-1),
            Some(Act::CalNext) => self.cal_shift_month(1),
            Some(Act::CalToday) => {
                self.cal_close_note();
                let n = self.now;
                self.island.cal_today(&n);
                self.redraw();
            }
            Some(Act::CalClose) => self.toggle_calendar(),
            Some(Act::Noop) => {}
            Some(Act::CalDay(d)) => self.cal_select_day(d as u32),
            Some(Act::CalJump(i)) => {
                if let Some(key) = self.cal.left_keys.get(i as usize).cloned() {
                    let mut it = key.split('-');
                    let y: Option<i32> = it.next().and_then(|v| v.parse().ok());
                    let m: Option<u32> = it.next().and_then(|v| v.parse().ok());
                    let d: Option<u32> = it.next().and_then(|v| v.parse().ok());
                    if let (Some(y), Some(m), Some(d)) = (y, m, d) {
                        self.cal_open_date(y, m.saturating_sub(1), d);
                    }
                }
            }
            Some(Act::CalLeftToggle(k)) => {
                if let Some((key, line)) = self.cal.left_todos().get(k as usize).cloned() {
                    let text = self.cal.notes.note_for(&key);
                    let new = notes::toggle_todo_text(&text, line);
                    self.cal.notes.set_note(&key, &new);
                    if self.cal_key_str().as_deref() == Some(key.as_str()) {
                        self.cal.editor.replace_text(&new);
                    }
                    let n = self.now;
                    self.cal.refresh_left(&n);
                    self.cal_schedule_save();
                    self.redraw();
                }
            }
            Some(Act::CalNoteClose) => self.cal_close_note(),
            Some(Act::CalNoteDelete) => {
                self.cal.editor.clear_all();
                self.cal_commit();
                self.cal.notes.flush();
            }
            Some(Act::CalNoteToggle(i)) => {
                let text = self.cal.editor.text();
                let todos = notes::parse_todos(&text);
                if let Some(t) = todos.get(i as usize) {
                    let new = notes::toggle_todo_text(&text, t.line);
                    self.cal.editor.replace_text(&new);
                    self.cal_commit();
                }
            }
            Some(Act::CalEditor) => {}
            // tray presses are handled in `tray_press` (pointer press), not as clicks
            Some(
                Act::TrayItem(_) | Act::TrayMenuItem(_) | Act::TrayMenuBg | Act::TrayMenuClose,
            ) => {}
            Some(Act::NotifPill) => match self.island.state {
                St::NotificationPill => {
                    self.deadline = None;
                    self.go(St::NotificationExpanded);
                }
                St::NotificationExpanded => self.go_nret(),
                _ => {}
            },
            Some(Act::Dismiss(id)) => {
                self.store.remove(id);
                if self.island.state == St::NotificationExpanded {
                    self.go_nret();
                } else {
                    self.after_remove();
                }
            }
            Some(Act::MediaToggle) => match self.island.state {
                St::Omni => self.go(St::OmniExpanded),
                St::OmniExpanded => self.go(St::Omni),
                St::MusicCompact | St::Lyrics | St::Visualizer => self.go(St::MusicExpanded),
                St::MusicExpanded => self.go_resting(),
                _ => {}
            },
            Some(Act::Like) => {
                self.toggle_like();
            }
            Some(Act::PlayPause) => {
                let _ = self.cmd_tx.send(Cmd::PlayPause);
            }
            Some(Act::Next) => {
                let _ = self.cmd_tx.send(Cmd::Next);
            }
            Some(Act::Prev) => {
                let _ = self.cmd_tx.send(Cmd::Prev);
            }
            Some(Act::SeekBar) => {
                if let Some(h) = found {
                    let frac = ((x as f32 - h.x) / h.w).clamp(0.0, 1.0);
                    self.seek_frac(frac);
                }
            }
            Some(Act::PowerItem(i)) => {
                let i = i as usize;
                if i == self.power_idx {
                    self.power_activate(i);
                } else {
                    self.power_idx = i;
                    self.power_armed = None;
                    self.redraw();
                }
            }
            Some(Act::AppPick(i)) => {
                self.launcher.cur = i as usize;
                if self.launcher.launch_current() {
                    self.go_resting();
                }
            }
            Some(Act::OpenDashboard) => self.go(St::Dashboard),
            Some(Act::OpenUpdates) => {
                if self.dash.update_count > 0 || self.dash.update_running {
                    self.go(St::Updates);
                }
            }
            Some(Act::UpdateRun) => {
                if self.dash.update_auth {
                    self.submit_update_password();
                } else {
                    self.begin_update_prompt();
                }
            }
            Some(Act::UpdateClose) => {
                if self.dash.update_auth {
                    self.cancel_update_prompt();
                } else {
                    self.go_resting();
                }
            }
            Some(Act::DashClose) => self.go_resting(),
            Some(Act::DashBack) => {
                if self.island.state == St::Settings {
                    if self.dash.set_edit.is_some() {
                        self.dash.set_edit = None;
                        self.dash.set_buf.clear();
                        self.dash.set_buf_edit.reset();
                        self.apply_kb_focus();
                        self.redraw();
                    } else if !self.dash.set_search.trim().is_empty() {
                        self.dash.set_search.clear();
                        self.dash.set_search_edit = false;
                        self.dash.set_search_cursor = 0;
                        self.dash.set_search_anchor = None;
                        self.dash.set_focus = None;
                        self.apply_kb_focus();
                        self.redraw();
                    } else if self.dash.set_page.is_some() {
                        self.clear_settings_page();
                        self.island.snap_dash_scroll();
                        self.island.pulse();
                        self.redraw();
                    } else {
                        self.go(St::Dashboard);
                    }
                } else {
                    match self.dash.view {
                        DView::Main => self.go_resting(),
                        DView::Wifi | DView::Bt => {
                            if self.settings_back.is_some() {
                                self.go(St::Settings);
                            } else {
                                self.dash_set_view(DView::Main);
                            }
                        }
                        DView::WifiDetail => self.dash_set_view(DView::Wifi),
                        DView::WifiPassword => {
                            self.dash.password.clear();
                            self.dash.password_edit.reset();
                            self.dash.flow = Flow::Password;
                            self.dash_set_view(DView::Wifi);
                        }
                        DView::BtDetail => self.dash_set_view(DView::Bt),
                    }
                }
            }
            Some(Act::SettingsSearch) => {
                self.dash.set_search_edit = true;
                self.dash.set_search_cursor = self.dash.set_search.chars().count();
                self.dash.set_search_anchor = None;
                self.dash.set_edit = None;
                self.dash.set_page = None;
                self.dash.set_armed = None;
                self.dash.keybind_key = None;
                self.dash.keybind_cmd = None;
                self.dash.keybind_add = None;
                self.dash.set_focus = None;
                self.apply_kb_focus();
                self.redraw();
            }
            Some(Act::SettingsPageBack) => {
                if self.island.state == St::Settings && self.dash.set_page.is_some() {
                    self.clear_settings_page();
                    self.island.snap_dash_scroll();
                    self.island.pulse();
                    self.redraw();
                }
            }
            Some(Act::BindAdd) => {
                self.dash.keybind_cmd = None;
                self.dash.keybind_key = None;
                self.dash.keybind_add = Some(KeybindAdd::Key);
                self.dash.set_focus = Some(0);
                self.apply_kb_focus();
                self.redraw();
            }
            Some(Act::BindKey(i)) => {
                self.dash.keybind_cmd = None;
                self.dash.keybind_key = Some(i as usize);
                self.dash.set_focus = Some(i as usize);
                self.apply_kb_focus();
                self.redraw();
            }
            Some(Act::BindCmd(i)) => {
                let idx = i as usize;
                if let Some(b) = self.dash.keybinds.get(idx) {
                    if let Some(cmd) = b.command.clone() {
                        let mut edit = crate::input::LineEdit::new(1024);
                        edit.to_end(&cmd);
                        self.dash.keybind_key = None;
                        self.dash.keybind_cmd = Some((idx, cmd, edit));
                        self.dash.set_focus = Some(idx);
                        self.apply_kb_focus();
                        self.redraw();
                    }
                }
            }
            Some(Act::DashSettings) => self.go(St::Settings),
            Some(Act::SetCat(i)) => {
                self.dash.set_cat = i as usize;
                self.dash.set_page = None;
                self.dash.set_armed = None;
                self.dash.keybind_key = None;
                self.dash.keybind_cmd = None;
                self.dash.set_search.clear();
                self.dash.set_search_edit = false;
                self.dash.set_search_cursor = 0;
                self.dash.set_search_anchor = None;
                self.dash.set_focus = None;
                self.island.snap_dash_scroll();
                self.island.pulse();
                self.redraw();
            }
            Some(Act::SetToggle(id)) => {
                self.dash.set_armed = None;
                if id == config::T_WIFI {
                    self.dash.wifi_enabled = !self.dash.wifi_enabled;
                    let on = if self.dash.wifi_enabled { "on" } else { "off" };
                    net::wifi_cmd(
                        self.net_tx.clone(),
                        vec!["radio".into(), "wifi".into(), on.into()],
                    );
                    self.redraw();
                } else if id == config::T_BT {
                    self.dash.bt_powered = !self.dash.bt_powered;
                    let on = if self.dash.bt_powered { "on" } else { "off" };
                    net::bt_cmd(self.net_tx.clone(), vec!["power".into(), on.into()]);
                    self.redraw();
                } else if id == config::T_AIRPLANE {
                    let turn_on = !self.dash.wifi_enabled && !self.dash.bt_powered;
                    self.dash.wifi_enabled = turn_on;
                    self.dash.bt_powered = turn_on;
                    let on = if turn_on { "on" } else { "off" };
                    net::wifi_cmd(
                        self.net_tx.clone(),
                        vec!["radio".into(), "wifi".into(), on.into()],
                    );
                    net::bt_cmd(self.net_tx.clone(), vec!["power".into(), on.into()]);
                    self.redraw();
                } else if id == config::T_MUTE {
                    self.muted = !self.muted;
                    sys::toggle_mute();
                    self.redraw();
                } else if id == config::T_MIC_MUTE {
                    self.dash.audio.mic_muted = !self.dash.audio.mic_muted;
                    audio::toggle_mic_mute(self.audio_tx.clone());
                    self.redraw();
                } else if id == config::T_GTK {
                    let next = !self.dash.gtk_dark.unwrap_or(false);
                    self.dash.gtk_dark = Some(next);
                    sys::set_gtk_dark(next);
                    self.redraw();
                } else if id == config::T_ANIM {
                    let next = !self.dash.hypr_anim.unwrap_or(true);
                    self.dash.hypr_anim = Some(next);
                    hypr::set_animations(next);
                    self.redraw();
                } else if id == config::T_BLUR {
                    let next = !self.dash.hypr_blur.unwrap_or(true);
                    self.dash.hypr_blur = Some(next);
                    hypr::set_blur(next);
                    self.redraw();
                } else if id == config::T_NATURAL_SCROLL {
                    let next = !self.dash.hypr_natural_scroll.unwrap_or(false);
                    self.dash.hypr_natural_scroll = Some(next);
                    hypr::set_natural_scroll(next);
                    self.redraw();
                } else if id == config::T_TAP_CLICK {
                    let next = !self.dash.hypr_tap_click.unwrap_or(true);
                    self.dash.hypr_tap_click = Some(next);
                    hypr::set_tap_to_click(next);
                    self.redraw();
                } else if id == config::T_NTP {
                    let next = !self.dash.ntp_enabled;
                    self.dash.ntp_enabled = next;
                    sys::set_ntp(next);
                    self.redraw();
                } else {
                    let mut c = config::get();
                    let v = !config::toggle_value(&c, id);
                    config::toggle_set(&mut c, id, v);
                    config::save(&c);
                    self.cfg_mtime = config::mtime();
                    self.apply_config();
                }
            }
            Some(Act::SetAction(id)) => match id {
                config::A_REBOOT | config::A_POWEROFF => {
                    if self.dash.set_armed == Some(id) {
                        let cmd = if id == config::A_REBOOT {
                            "systemctl reboot"
                        } else {
                            "systemctl poweroff"
                        };
                        self.dash.set_armed = None;
                        sys::run_detached(cmd);
                        self.go_resting();
                    } else {
                        self.dash.set_armed = Some(id);
                        self.redraw();
                    }
                }
                config::A_UPDATE_SYSTEM => {
                    if self.dash.update_running || self.dash.update_count == 0 {
                        self.dash.set_armed = None;
                        self.redraw();
                    } else if self.dash.set_armed == Some(id) {
                        self.dash.set_armed = None;
                        self.begin_update_prompt();
                    } else {
                        self.dash.set_armed = Some(id);
                        self.redraw();
                    }
                }
                config::A_RESET_ALL => {
                    if self.dash.set_armed == Some(id) {
                        let c = config::Config::default();
                        config::save(&c);
                        self.cfg_mtime = config::mtime();
                        self.dash.set_armed = None;
                        self.dash.set_focus = None;
                        self.apply_config();
                    } else {
                        self.dash.set_armed = Some(id);
                        self.redraw();
                    }
                }
                other => {
                    self.dash.set_armed = None;
                    match other {
                        config::A_WIFI => {
                            let cat = config::category_of_row(other).unwrap_or(self.dash.set_cat);
                            self.go(St::Dashboard);
                            self.settings_back = Some(cat);
                            self.dash_set_view(DView::Wifi);
                        }
                        config::A_BT => {
                            if let Some(ci) = config::category_of_row(other) {
                                self.dash.set_cat = ci;
                            }
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            net::bt_poll(self.net_tx.clone());
                            self.dash.set_page = Some(SetPage::Bluetooth);
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        }
                        config::A_WIFI_DISC => {
                            let ssid = self.dash.wifi_ssid.clone();
                            if self.dash.wifi_enabled && !ssid.is_empty() && ssid != "Disconnected"
                            {
                                net::wifi_cmd(
                                    self.net_tx.clone(),
                                    vec!["connection".into(), "down".into(), "id".into(), ssid],
                                );
                            }
                            self.redraw();
                        }
                        config::A_AUDIO_OUT | config::A_AUDIO_IN => {
                            if let Some(ci) = config::category_of_row(other) {
                                self.dash.set_cat = ci;
                            }
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            self.dash.set_page = Some(if other == config::A_AUDIO_OUT {
                                SetPage::AudioOut
                            } else {
                                SetPage::AudioIn
                            });
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        }
                        config::A_CURSOR_THEME => {
                            if let Some(ci) = config::category_of_row(other) {
                                self.dash.set_cat = ci;
                            }
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            self.refresh_cursor_themes();
                            self.dash.set_page = Some(SetPage::CursorTheme);
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        }
                        config::A_ICON_THEME => {
                            if let Some(ci) = config::category_of_row(other) {
                                self.dash.set_cat = ci;
                            }
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            self.refresh_icon_themes();
                            self.dash.set_page = Some(SetPage::IconTheme);
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        }
                        config::A_GTK_THEME => {
                            if let Some(ci) = config::category_of_row(other) {
                                self.dash.set_cat = ci;
                            }
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            self.refresh_gtk_themes();
                            self.dash.set_page = Some(SetPage::GtkTheme);
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        }
                        config::A_DEFAULT_BROWSER
                        | config::A_FILE_MANAGER
                        | config::A_TERMINAL
                        | config::A_IMAGE_VIEWER => {
                            let kind = match other {
                                config::A_DEFAULT_BROWSER => 0,
                                config::A_FILE_MANAGER => 1,
                                config::A_TERMINAL => 2,
                                _ => 3,
                            };
                            if let Some(ci) = config::category_of_row(other) {
                                self.dash.set_cat = ci;
                            }
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            self.refresh_app_choices(kind);
                            self.dash.set_page = Some(SetPage::DefaultApp(kind));
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        }
                        config::A_AUDIO_PROFILE => {
                            if let Some(ci) = config::category_of_row(other) {
                                self.dash.set_cat = ci;
                            }
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            audio::poll(self.audio_tx.clone());
                            self.dash.set_page = Some(SetPage::AudioProfile);
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        }
                        config::A_APP_VOLUME => {
                            if let Some(ci) = config::category_of_row(other) {
                                self.dash.set_cat = ci;
                            }
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            audio::poll(self.audio_tx.clone());
                            self.dash.set_page = Some(SetPage::AppVolume);
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        }
                        config::A_POWER => self.go(St::Power),
                        config::A_LOCK => {
                            sys::run_detached("hyprlock");
                            self.go_resting();
                        }
                        config::A_SUSPEND => {
                            sys::run_detached("systemctl suspend");
                            self.go_resting();
                        }
                        config::A_CLEAR_NOTIF => {
                            self.store.clear();
                            self.redraw();
                        }
                        config::A_OPEN_WALL => self.go(St::Wallpaper),
                        config::A_OPEN_GIF => self.go(St::GifPicker),
                        config::A_EDIT_KEYBINDS => {
                            if let Some(ci) = config::category_of_row(other) {
                                self.dash.set_cat = ci;
                            }
                            self.dash.set_search.clear();
                            self.dash.set_search_cursor = 0;
                            self.dash.set_search_anchor = None;
                            self.dash.set_focus = None;
                            self.dash.keybind_key = None;
                            self.dash.keybind_cmd = None;
                            self.dash.keybind_add = None;
                            self.dash.keybinds = keybinds::load();
                            self.dash.set_page = Some(SetPage::Keybinds);
                            self.island.snap_dash_scroll();
                            self.island.pulse();
                            self.redraw();
                        }
                        config::A_HYPR_RELOAD => {
                            hypr::reload();
                            self.redraw();
                        }
                        config::A_CHECK_UPDATES => {
                            if !self.dash.update_checking && !self.dash.update_running {
                                self.dash.update_checking = true;
                                self.dash.update_status.clear();
                                updates::check(self.update_tx.clone());
                            }
                            self.redraw();
                        }
                        config::A_RESET_CATEGORY => {
                            self.dash.set_focus = None;
                            let cat = self.dash.set_cat;
                            let mut c = config::get();
                            if config::reset_category(&mut c, cat) {
                                config::save(&c);
                                self.cfg_mtime = config::mtime();
                                self.apply_config();
                            }
                            self.redraw();
                        }
                        _ => {}
                    }
                }
            },
            Some(Act::SetBrowser(idx)) => {
                if let Some((_, id)) = self.dash.app_choices.get(idx as usize).cloned() {
                    self.dash.set_armed = None;
                    let kind = self.dash.app_pick_kind;
                    self.dash.default_apps[kind.min(3) as usize] = id.clone();
                    sys::set_default_app(kind, &id);
                    self.refresh_default_app_names();
                    self.redraw();
                }
            }
            Some(Act::SetCardProfile(ci, pi)) => {
                let card = self.dash.audio.cards.get(ci as usize).cloned();
                if let Some(card) = card {
                    if let Some(prof) = card.profiles.get(pi as usize).cloned() {
                        if let Some(c) = self.dash.audio.cards.get_mut(ci as usize) {
                            c.active = prof.name.clone();
                        }
                        audio::set_card_profile(self.audio_tx.clone(), card.name, prof.name);
                        self.redraw();
                    }
                }
            }
            Some(Act::BtDevice(i)) => {
                if let Some(dev) = self.dash.bt_devices.get(i as usize).cloned() {
                    self.bt_toggle_device(dev.mac, dev.connected, dev.paired);
                    self.redraw();
                }
            }
            Some(Act::BtScanNow) => {
                if self.dash.bt_powered {
                    self.dash.bt_scanning = true;
                    net::bt_scan(self.net_tx.clone());
                }
                self.redraw();
            }
            Some(Act::AppVolume(_)) => {}
            Some(Act::SetThemeChoice(kind, idx)) => {
                self.dash.set_armed = None;
                let theme = match kind {
                    0 => self.dash.cursor_themes.get(idx as usize).cloned(),
                    1 => self.dash.icon_themes.get(idx as usize).cloned(),
                    _ => self.dash.gtk_themes.get(idx as usize).cloned(),
                };
                if let Some(theme) = theme {
                    match kind {
                        0 => {
                            self.dash.cursor_theme = theme.clone();
                            let px = (sys::CURSOR_MIN
                                + self.dash.cursor_size * (sys::CURSOR_MAX - sys::CURSOR_MIN))
                                .round() as i32;
                            sys::set_cursor_theme(&theme, px);
                        }
                        1 => {
                            self.dash.icon_theme = theme.clone();
                            sys::set_icon_theme(&theme);
                        }
                        _ => {
                            self.dash.gtk_theme = theme.clone();
                            sys::set_gtk_theme(&theme);
                        }
                    }
                    self.redraw();
                }
            }
            Some(Act::SetAudioDevice(kind, idx)) => {
                let dev = if kind == 0 {
                    self.dash.audio.sinks.get(idx as usize).cloned()
                } else {
                    self.dash.audio.sources.get(idx as usize).cloned()
                };
                if let Some(d) = dev {
                    self.dash.set_armed = None;
                    if kind == 0 {
                        self.dash.audio.default_sink = d.name.clone();
                        audio::set_default_sink(self.audio_tx.clone(), d.name);
                    } else {
                        self.dash.audio.default_source = d.name.clone();
                        audio::set_default_source(self.audio_tx.clone(), d.name);
                    }
                    self.redraw();
                }
            }
            Some(Act::SetChoice(id)) => {
                let mut c = config::get();
                config::choice_cycle(&mut c, id);
                config::save(&c);
                self.cfg_mtime = config::mtime();
                self.apply_config();
            }
            Some(Act::SetText(id)) => {
                self.dash.set_edit = Some(id);
                self.dash.set_buf = config::text_get(&self.cfg, id);
                self.dash.set_buf_edit.to_end(&self.dash.set_buf);
                self.apply_kb_focus();
                self.redraw();
            }
            Some(Act::DashWifi) => self.dash_set_view(DView::Wifi),
            Some(Act::DashBt) => self.dash_set_view(DView::Bt),
            Some(Act::WifiToggle) => {
                self.dash.wifi_enabled = !self.dash.wifi_enabled;
                let on = if self.dash.wifi_enabled { "on" } else { "off" };
                net::wifi_cmd(
                    self.net_tx.clone(),
                    vec!["radio".into(), "wifi".into(), on.into()],
                );
                self.redraw();
            }
            Some(Act::BtToggle) => {
                self.dash.bt_powered = !self.dash.bt_powered;
                let on = if self.dash.bt_powered { "on" } else { "off" };
                net::bt_cmd(self.net_tx.clone(), vec!["power".into(), on.into()]);
                self.redraw();
            }
            Some(Act::WifiRow(i)) => {
                if let Some(n) = self.dash.wifi_list.get(i as usize).cloned() {
                    self.dash.target_ssid = n.ssid.clone();
                    self.dash.target_secured = n.secured;
                    if n.inuse {
                        self.dash_set_view(DView::WifiDetail);
                    } else {
                        self.dash.flow = Flow::Connecting;
                        self.dash.password.clear();
                        self.dash_set_view(DView::WifiPassword);
                        net::wifi_connect(self.net_tx.clone(), n.ssid, None, true);
                    }
                }
            }
            Some(Act::WifiDisconnect) => {
                net::wifi_cmd(
                    self.net_tx.clone(),
                    vec![
                        "connection".into(),
                        "down".into(),
                        self.dash.target_ssid.clone(),
                    ],
                );
            }
            Some(Act::WifiForget) => {
                net::wifi_cmd(
                    self.net_tx.clone(),
                    vec![
                        "connection".into(),
                        "delete".into(),
                        self.dash.target_ssid.clone(),
                    ],
                );
            }
            Some(Act::WifiConnectBtn) => self.wifi_connect_with_password(),
            Some(Act::BtRow(i)) => {
                if let Some(d) = self.dash.bt_devices.get(i as usize).cloned() {
                    self.bt_toggle_device(d.mac, d.connected, d.paired);
                }
            }
            Some(Act::BtInfo(i)) => {
                if let Some(d) = self.dash.bt_devices.get(i as usize) {
                    self.dash.bt_sel = Some(d.mac.clone());
                    self.dash_set_view(DView::BtDetail);
                }
            }
            Some(Act::BtConnToggle) => {
                if let Some(d) = self.dash.bt_selected().cloned() {
                    self.bt_toggle_device(d.mac, d.connected, d.paired);
                }
            }
            Some(Act::BtTrust) => {
                if let Some(d) = self.dash.bt_selected().cloned() {
                    let cmd = if d.trusted { "untrust" } else { "trust" };
                    net::bt_cmd(self.net_tx.clone(), vec![cmd.into(), d.mac]);
                }
            }
            Some(Act::BtForget) => {
                if let Some(d) = self.dash.bt_selected().cloned() {
                    net::bt_cmd(self.net_tx.clone(), vec!["remove".into(), d.mac]);
                    self.dash_set_view(DView::Bt);
                }
            }
            Some(Act::WallCard(d)) => {
                let tx = self.wall_tx.clone();
                let before = (self.wall.view, self.wall.count());
                self.wall.click_offset(d as i64, &tx);
                if (self.wall.view, self.wall.count()) != before {
                    self.island.invalidate_target();
                }
                self.redraw();
            }
            Some(Act::GifCard(d)) => {
                let tx = self.gif_tx.clone();
                if let Some(path) = self.gif.click_offset(d as i64, &tx) {
                    GifPicker::apply(&path);
                }
                self.redraw();
            }
            Some(Act::GifSearch) => {
                self.gif.toggle_search();
                self.redraw();
            }
            Some(Act::WallBack) => {
                let tx = self.wall_tx.clone();
                let before = (self.wall.view, self.wall.count());
                self.wall.back(&tx);
                if (self.wall.view, self.wall.count()) != before {
                    self.island.invalidate_target();
                }
                self.redraw();
            }
            Some(Act::Slider(_)) => {}
            Some(Act::TimerPreset(i)) => {
                let m = self
                    .cfg
                    .timer_presets
                    .get(i as usize)
                    .copied()
                    .or_else(|| self.cfg.timer_presets.last().copied())
                    .unwrap_or(5);
                self.timer.set_preset(m as i64);
                self.redraw();
            }
            Some(Act::TimerFocus(f)) => {
                self.timer.focus = f;
                self.redraw();
            }
            Some(Act::TimerSet) => {
                self.timer.apply_custom();
                self.timer.sync_fields();
                self.timer.focus = 0;
                self.redraw();
            }
            Some(Act::TimerStart) => {
                self.timer.apply_custom_if_focused();
                self.timer.start();
                self.timer_session_changed();
                self.schedule_timer_tick();
                self.go_resting();
            }
            Some(Act::TimerClose) => self.go_resting(),
            Some(Act::TimerExpand) => {
                if self.timer.has_session() {
                    self.go(St::TimerExpanded);
                }
            }
            Some(Act::TimerAddMin) => {
                self.timer.add_minute();
                self.schedule_timer_tick();
                self.redraw();
            }
            Some(Act::TimerPause) => {
                if self.timer.running {
                    self.timer.pause();
                } else {
                    self.timer.resume();
                    self.schedule_timer_tick();
                }
                self.redraw();
            }
            Some(Act::TimerCancel) => {
                self.timer.cancel();
                self.tgen += 1;
                self.timer_session_changed();
            }
            Some(Act::ClearAll) => {
                self.store.clear();
                if self.island.state == St::BarNotifs {
                    self.island.invalidate_target();
                }
                self.redraw();
            }
            None => {}
        }
    }

    fn swipe(&mut self, dx: f64) {
        if !matches!(
            self.island.state,
            St::Idle | St::Omni | St::MusicCompact | St::Visualizer | St::Lyrics | St::TimerCompact
        ) {
            return;
        }
        let now = self.now;
        self.island.cycle(if dx < 0.0 { 1 } else { -1 }, &now);
        self.redraw();
    }

    fn on_workspace_changed(&mut self) {
        // The Top Bar shows workspaces as always-visible pills, so switching workspace updates
        // the active pill in place instead of popping a redundant OSD dropdown under the bar.
        if !self.cfg.appearance.is_bar()
            && matches!(self.island.state, St::Idle | St::Omni | St::WorkspaceOsd)
        {
            let now = self.now;
            self.island.set_state(St::WorkspaceOsd, &now);
            self.set_deadline(500, St::WorkspaceOsd);
        }
        self.redraw();
    }

    fn tick(&mut self) {
        self.ticks += 1;
        if let Some(b) = sys::read_brightness().filter(|_| self.dash.drag.map(|d| d.0) != Some(0)) {
            if self.bright < 0.0 {
                self.bright = b;
            } else if (b - self.bright).abs() > 0.01 {
                self.bright = b;
                if matches!(
                    self.island.state,
                    St::Dashboard | St::Settings | St::BarVolume
                ) {
                    self.redraw();
                } else {
                    self.show_osd(OsdKind::Brightness, b);
                }
            }
        }
        if self.ticks % 2 == 0 {
            let n = timeinfo::now();
            let time_changed = n.year != self.now.year
                || n.mon != self.now.mon
                || n.mday != self.now.mday
                || n.hour != self.now.hour
                || n.min != self.now.min
                || (timeinfo::show_seconds() && n.sec != self.now.sec);
            if time_changed {
                self.now = n;
                if self.cal.open {
                    self.cal.refresh_left(&n);
                }
                self.redraw();
            }
        }
        if self.cal.open && self.ticks % 4 == 0 && self.cal.notes.reload_if_external() {
            let n = self.now;
            self.cal.refresh_left(&n);
            self.redraw();
        }
        if self.ticks % 4 == 0 && self.theme.poll() {
            self.redraw();
        }
        if self.ticks % 4 == 0 {
            let m = config::mtime();
            if m != self.cfg_mtime {
                self.cfg_mtime = m;
                config::load();
                self.apply_config();
            }
        }
        // battery sysfs is three tiny file reads: poll every second so percentage and
        // charging status changes show up immediately
        if self.ticks % 2 == 1 {
            let b = read_battery();
            let changed = match (&b, &self.batt) {
                (Some(a), Some(c)) => a.pct != c.pct || a.charging != c.charging,
                (None, None) => false,
                _ => true,
            };
            self.batt = b;
            if changed {
                self.redraw();
            }
        }
    }

    fn ipc(&mut self, cmd: &str) -> String {
        let now = self.now;
        match cmd.trim() {
            "appearance" | "getAppearance" => return self.cfg.appearance.slug().into(),
            "nextAppearance" | "cycleAppearance" => {
                let next = self.cfg.appearance.next();
                return self.set_appearance_ipc(next);
            }
            other if other.starts_with("setAppearance") => {
                let arg = other.strip_prefix("setAppearance").unwrap_or("").trim();
                match appearance::Appearance::from_name(arg) {
                    Some(preset) => return self.set_appearance_ipc(preset),
                    None => {
                        return format!(
                            "unknown appearance '{arg}' (use: classic, notch, curved-notch, bar)"
                        )
                    }
                }
            }
            "nextIsland" => {
                self.island.cycle(1, &now);
                self.redraw();
            }
            "previousIsland" => {
                self.island.cycle(-1, &now);
                self.redraw();
            }
            "toggleOmniCalendar" => {
                if self.island.state == St::OmniCalendar {
                    self.go(St::Omni)
                } else {
                    self.island.sel = Sel::Omni;
                    self.go(St::OmniCalendar)
                }
            }
            "openOmniCalendar" => {
                self.island.sel = Sel::Omni;
                self.go(St::OmniCalendar)
            }
            "closeOmniCalendar" => {
                if self.island.state == St::OmniCalendar {
                    self.go(St::Omni)
                }
            }
            "close" => self.go_resting(),
            "toggleMusic" => {
                if self.music.is_some() {
                    if self.island.state == St::MusicExpanded {
                        self.go_resting();
                    } else {
                        self.go(St::MusicExpanded);
                    }
                }
            }
            "openMusic" => {
                if self.music.is_some() {
                    self.go(St::MusicExpanded);
                }
            }
            "closeMusic" => {
                if self.music.is_some() {
                    self.go_resting();
                }
            }
            "toggleLike" => {
                return match self.toggle_like() {
                    Some(true) => "liked".into(),
                    Some(false) => "unliked".into(),
                    None => "no-track".into(),
                };
            }
            "isLiked" => {
                return match self.music.as_ref() {
                    Some(_) if self.track_liked() => "liked".into(),
                    Some(_) => "unliked".into(),
                    None => "no-track".into(),
                };
            }
            "openVisualizer" => {
                if self.music.is_some() && config::get().islands.visualizer {
                    self.island.sel = Sel::Visualizer;
                    self.go(St::Visualizer);
                }
            }
            "closeVisualizer" => {
                if self.island.sel == Sel::Visualizer {
                    self.island.sel = Sel::Clock;
                    self.go_resting();
                }
            }
            "toggleVisualizer" => {
                if self.island.sel == Sel::Visualizer {
                    self.island.sel = Sel::Clock;
                    self.go_resting();
                } else if self.music.is_some() && config::get().islands.visualizer {
                    self.island.sel = Sel::Visualizer;
                    self.go(St::Visualizer);
                }
            }
            "openOmniMedia" => {
                if self.music.is_some() {
                    self.go(St::OmniExpanded);
                }
            }
            "closeOmniMedia" => {
                if self.island.state == St::OmniExpanded {
                    self.go(St::Omni);
                }
            }
            "toggleOmniMedia" => {
                if self.island.state == St::OmniExpanded {
                    self.go(St::Omni);
                } else if self.music.is_some() {
                    self.go(St::OmniExpanded);
                }
            }
            "toggleDashboard" => {
                if matches!(self.island.state, St::Dashboard | St::Settings) {
                    self.go_resting();
                } else {
                    self.go(St::Dashboard);
                }
            }
            "openDashboard" => self.go(St::Dashboard),
            "closeDashboard" => {
                if matches!(self.island.state, St::Dashboard | St::Settings) {
                    self.go_resting();
                }
            }
            "openSettings" => self.go(St::Settings),
            "toggleSettings" => {
                if self.island.state == St::Settings {
                    self.go_resting();
                } else {
                    self.go(St::Settings);
                }
            }
            "toggleTimerSetup" => {
                if self.island.state == St::TimerSetup {
                    self.go_resting();
                } else {
                    self.go(St::TimerSetup);
                }
            }
            "openTimerSetup" => self.go(St::TimerSetup),
            "toggleTimer" => {
                if self.timer.has_session() {
                    if self.island.state == St::TimerExpanded {
                        self.go_resting();
                    } else {
                        self.go(St::TimerExpanded);
                    }
                }
            }
            "cancelTimer" => {
                self.timer.cancel();
                self.tgen += 1;
                self.timer_session_changed();
            }
            "togglePower" => {
                if self.island.state == St::Power {
                    self.go_resting();
                } else {
                    self.go(St::Power);
                }
            }
            "openPower" => self.go(St::Power),
            "closePower" => {
                if self.island.state == St::Power {
                    self.go_resting();
                }
            }
            "toggleGifPicker" => {
                if self.island.state == St::GifPicker {
                    self.go_resting();
                } else {
                    self.go(St::GifPicker);
                }
            }
            "openGifPicker" => self.go(St::GifPicker),
            "closeGifPicker" => {
                if self.island.state == St::GifPicker {
                    self.go_resting();
                }
            }
            "toggleWallpaper" => {
                if self.island.state == St::Wallpaper {
                    self.go_resting();
                } else {
                    self.go(St::Wallpaper);
                }
            }
            "openWallpaper" => self.go(St::Wallpaper),
            "closeWallpaper" => {
                if self.island.state == St::Wallpaper {
                    self.go_resting();
                }
            }
            "toggleAppLauncher" => {
                if self.island.state == St::AppLauncher {
                    self.go_resting();
                } else {
                    self.go(St::AppLauncher);
                }
            }
            "openAppLauncher" => self.go(St::AppLauncher),
            "closeAppLauncher" => {
                if self.island.state == St::AppLauncher {
                    self.go_resting();
                }
            }
            "expandNotification" => {
                if self.store.latest.is_some() {
                    if !self.pill_active() {
                        self.show_pill();
                    }
                    self.deadline = None;
                    self.go(St::NotificationExpanded);
                }
            }
            "dismissNotification" => {
                if self.pill_active() {
                    self.go_nret();
                }
            }
            "openNotifications" => self.go(St::Notifications),
            "closeNotifications" => {
                if self.island.state == St::Notifications {
                    self.go_resting();
                }
            }
            "toggleNotifications" => {
                if self.island.state == St::Notifications {
                    self.go_resting();
                } else {
                    self.go(St::Notifications);
                }
            }
            "clearNotifications" => {
                self.store.clear();
                if self.island.state == St::Notifications {
                    self.go_resting();
                } else {
                    self.after_remove();
                }
            }
            "omniDebug" => {
                return format!(
                    "state={} track={} notifs={} ws={} ids={:?} batt={}",
                    self.island.state.name(),
                    self.music.as_ref().map(|m| m.title.as_str()).unwrap_or("-"),
                    self.store.list.len(),
                    self.hypr.active,
                    self.hypr.ids,
                    self.batt.as_ref().map(|b| b.pct as i32).unwrap_or(-1)
                )
            }
            other => return format!("unimplemented (later stage): {other}"),
        }
        "ok".into()
    }
}

// ---------------- sctk handlers ----------------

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

delegate_compositor!(App);
delegate_output!(App);
delegate_shm!(App);
delegate_seat!(App);
delegate_pointer!(App);
delegate_keyboard!(App);
delegate_layer!(App);
delegate_registry!(App);

// ---------------- main ----------------

fn run_cli(args: &[String]) -> ! {
    let cmd = args.join(" ");
    let path = ipc_path();
    match UnixStream::connect(&path) {
        Ok(mut s) => {
            let _ = s.write_all(format!("{cmd}\n").as_bytes());
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
            ipc_log(&format!("ok   cmd={cmd:?} -> {out:?}"));
            println!("{out}");
            std::process::exit(0)
        }
        Err(e) => {
            ipc_log(&format!(
                "FAIL cmd={cmd:?} socket={path} err={e} XDG_RUNTIME_DIR={:?}",
                std::env::var("XDG_RUNTIME_DIR").ok()
            ));
            eprintln!("island-shell not running: {e}");
            std::process::exit(1)
        }
    }
}

fn main() {
    sys::tune_malloc();
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "ipc" {
        run_cli(&args[2..]);
    }

    if let Some(g) = std::env::var("ISLAND_TEXT_GAMMA")
        .ok()
        .and_then(|v| v.parse::<f32>().ok())
    {
        gfx::set_text_gamma(g);
    }
    let fonts = gfx::Fonts::load().unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });

    let conn = Connection::connect_to_env().expect("wayland connect");
    let (globals, event_queue) = registry_queue_init(&conn).expect("registry");
    let qh = event_queue.handle();

    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("zwlr_layer_shell_v1");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let cfg = config::load();

    let surface = compositor.create_surface(&qh);
    // fractional scale + viewport: render at native resolution, display 1:1
    let viewporter: Option<WpViewporter> = globals.bind(&qh, 1..=1, ()).ok();
    let frac_mgr: Option<WpFractionalScaleManagerV1> = globals.bind(&qh, 1..=1, ()).ok();
    let viewport = viewporter
        .as_ref()
        .map(|v| v.get_viewport(&surface, &qh, ()));
    if let Some(vp) = &viewport {
        vp.set_destination(SURF_W as i32, SURF_H as i32);
    }
    let frac = frac_mgr
        .as_ref()
        .map(|m| m.get_fractional_scale(&surface, &qh, ()));
    let layer =
        layer_shell.create_layer_surface(&qh, surface, Layer::Top, Some("custom-island"), None);
    configure_layer(&layer, cfg.appearance, cfg.bar_height);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.commit();

    // Second layer surface for the Top Bar's dropdown panel + tray popups. It sits below the
    // fixed bar strip and stays mapped as a 1 px transparent strip at idle; rendering it on its
    // own surface means opening a panel never resizes (and therefore never flexes) the bar.
    let panel_surface = compositor.create_surface(&qh);
    let panel_viewport = viewporter
        .as_ref()
        .map(|v| v.get_viewport(&panel_surface, &qh, ()));
    if let Some(vp) = &panel_viewport {
        vp.set_destination(SURF_W as i32, 1);
    }
    let panel_frac = frac_mgr
        .as_ref()
        .map(|m| m.get_fractional_scale(&panel_surface, &qh, ()));
    let panel_layer = layer_shell.create_layer_surface(
        &qh,
        panel_surface,
        Layer::Top,
        Some("custom-island"),
        None,
    );
    panel_layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
    panel_layer.set_size(0, 1);
    panel_layer.set_margin(cfg.bar_height.clamp(28.0, 56.0).ceil() as i32, 0, 0, 0);
    // Ignore the bar's exclusive zone: the panel is positioned purely by its top margin.
    panel_layer.set_exclusive_zone(-1);
    panel_layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    if let Ok(region) = Region::new(&compositor) {
        panel_layer
            .wl_surface()
            .set_input_region(Some(region.wl_region()));
    }
    panel_layer.commit();

    let pool = SlotPool::new((SURF_W * SURF_H * 4 * 2) as usize, &shm).expect("shm pool");

    let mut event_loop: EventLoop<'static, App> = EventLoop::try_new().expect("event loop");
    let lh = event_loop.handle();
    let (mtx, mrx) = channel::<MprisMsg>();
    let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Cmd>();

    let (ntx2, nrx2) = channel::<NetMsg>();
    let (aud_tx, aud_rx) = channel::<AudioMsg>();
    let (thtx, thrx) = channel::<ThemeMsg>();
    let (uptx, uprx) = channel::<UpdateMsg>();
    let (wtx, wrx) = channel::<WallMsg>();
    let (ttx, trx) = channel::<TrayMsg>();
    let (tray_cmd_tx, tray_cmd_rx) = std::sync::mpsc::channel::<TrayCmd>();
    let (gtx, grx) = channel::<GifMsg>();
    let (ictx, icrx) = channel::<AppIconMsg>();
    let (il_tx, il_rx) = std::sync::mpsc::channel::<IconReq>();
    std::thread::spawn(move || {
        while let Ok(req) = il_rx.recv() {
            let pixmap = apps::load_icon(&req.icon, &req.theme);
            if ictx
                .send(AppIconMsg {
                    gen: req.gen,
                    icon: req.icon,
                    pixmap,
                })
                .is_err()
            {
                break;
            }
        }
    });
    timeinfo::set_24h(cfg.clock_24h);
    timeinfo::set_seconds(cfg.clock_seconds);
    let mut app = App {
        prof: Prof::new(),
        prev_dmg: None,
        surf_w: SURF_W as f32,
        surf_h: SURF_H as f32,
        gif: GifPicker::new(),
        gif_tx: gtx,
        tray: TrayModel::new(),
        tray_tx: tray_cmd_tx,
        tray_hover: None,
        lyrics: Lyrics::new(),
        lyrics_child: None,
        lyr_gen: 0,
        restore_lyrics: false,
        vis: vis::Vis::new(),
        vis_child: None,
        vis_gen: 0,
        vis_want: false,
        cal: CalModel::new(),
        ptr: (0.0, 0.0),
        hover_act: None,
        edit_drag: false,
        click_n: 0,
        click_t: Instant::now(),
        click_pos: (0.0, 0.0),
        held_key: None,
        rep_gen: 0,
        dash: Dash::new(),
        settings_back: None,
        power_saver_saved: None,
        app_vol_drag: None,
        app_vol_pending: None,
        cfg,
        cfg_mtime: config::mtime(),
        appearance_state: AppearanceState::Idle,
        preset_swap_gen: 0,
        preset_overlay: None,
        config_reapply_pending: false,
        snap_island_on_draw: false,
        frame_panel: false,
        ws_rules: None,
        net_tx: ntx2,
        audio_tx: aud_tx,
        theme_tx: thtx,
        update_tx: uptx,
        update_gen: 0,
        dpgen: 0,
        flow_gen: 0,
        slider_pending: None,
        slider_last: Instant::now(),
        slider_sched: false,
        timer: TimerModel::new(),
        tgen: 0,
        viewport,
        _frac: frac,
        panel_layer,
        panel_viewport,
        _panel_frac: panel_frac,
        panel_configured: false,
        panel_w: 0.0,
        panel_h: 1.0,
        panel_pixmap: None,
        panel_pool: None,
        panel_blank: false,
        mask_size: (SURF_W, SURF_H),
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        shm,
        compositor,
        pool,
        layer,
        qh: qh.clone(),
        conn: conn.clone(),
        pointer: None,
        cursor_icon: CursorIcon::Default,
        configured: false,
        frame_pending: false,
        got_callback: false,
        dirty: true,
        exit: false,
        last_frame: None,
        frame_cb_ms: None,
        cb_dt: None,
        pixmap: tiny_skia::Pixmap::new(SURF_W, SURF_H).expect("pixmap"),
        fonts,
        theme: theme::Theme::new(),
        hypr: hypr::Hypr::new(),
        island: Island::new(),
        now: timeinfo::now(),
        batt: read_battery(),
        hits: Vec::new(),
        press: None,
        keyboard: None,
        mods: Modifiers::default(),
        kb_exclusive: false,
        launcher: Launcher::new(),
        wall: Wallpaper::new(),
        wall_tx: wtx,
        power_idx: 0,
        power_armed: None,
        vol: sys::read_volume().map(|v| v.0).unwrap_or(0.0),
        muted: sys::read_volume().map(|v| v.1).unwrap_or(false),
        bright: sys::read_brightness().unwrap_or(-1.0),
        osd_kind: OsdKind::Volume,
        osd_value: 0.0,
        vgen: 0,
        pactl: None,
        lh: lh.clone(),
        music: None,
        music_stamp: Instant::now(),
        seek_hold: None,
        seek_drag: None,
        seek_gen: 0,
        art: None,
        art_url: String::new(),
        favorites: Favorites::load(),
        cmd_tx,
        art_tx: mtx.clone(),
        start: Instant::now(),
        anim_speed: std::env::var("ISLAND_ANIM_SPEED")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(1.0)
            .clamp(0.05, 4.0),
        restore_music: false,
        hover: false,
        media_hover: false,
        hover_expanded: false,
        hgen: 0,
        dgen: 0,
        vis_scheduled: false,
        deadline: None,
        ticks: 0,
        store: Store::default(),
        nret: St::Idle,
        row_hist: [0; 3],
        _dbus: None,
    };

    WaylandSource::new(conn.clone(), event_queue)
        .insert(lh.clone())
        .expect("wayland source");

    // Launcher icon worker -> calloop (keeps SVG decode and theme lookup off the frame)
    lh.insert_source(icrx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            app.launcher.on_icon(m);
            if app.island.state == St::AppLauncher {
                app.redraw();
            }
        }
    })
    .expect("app icon channel");
    app.launcher.set_icon_req(il_tx);

    // Notifications: D-Bus thread -> calloop channel
    let (ntx, nrx) = channel::<Msg>();
    lh.insert_source(nrx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            app.on_notif(m);
        }
    })
    .expect("notif channel");
    match notif::start_server(ntx) {
        Ok(c) => app._dbus = Some(c),
        Err(e) => eprintln!("notifications disabled (another daemon running?): {e}"),
    }

    // GIF picker (scan, thumbnails, live playback thread) -> calloop
    lh.insert_source(grx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            let tx = app.gif_tx.clone();
            if app.gif.on_msg(m, &tx) {
                app.redraw();
            }
        }
    })
    .expect("gif channel");

    // Wallpaper picker channel
    lh.insert_source(wrx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            let tx = app.wall_tx.clone();
            let before = (app.wall.view, app.wall.count());
            if app.wall.on_msg(m, &tx) {
                app.redraw();
            }
            // categories/wallpaper lists arrive asynchronously, often while the picker is still
            // morphing open: drop the cached destination so the morph retargets to the final width
            if (app.wall.view, app.wall.count()) != before {
                app.island.invalidate_target();
            }
        }
    })
    .expect("wall channel");

    // Volume events: `pactl subscribe` (external process, no PipeWire bindings)
    if let Some((child, out)) = sys::spawn_pactl_subscribe() {
        app.pactl = Some(child);
        let mut carry = String::new();
        lh.insert_source(
            Generic::new(out, Interest::READ, Mode::Level),
            move |_, o, app| {
                // SAFETY: stream is owned by the source and never dropped here.
                let (open, ev) = sys::drain_pactl(unsafe { o.get_mut() }, &mut carry);
                if ev {
                    app.vgen += 1;
                    let g = app.vgen;
                    app.schedule(40, TimerEv::VolPoll(g));
                }
                Ok(if open {
                    PostAction::Continue
                } else {
                    PostAction::Remove
                })
            },
        )
        .expect("pactl source");
    }

    // Wi-Fi / Bluetooth results -> calloop
    lh.insert_source(nrx2, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            app.on_net(m);
        }
    })
    .expect("net channel");

    // PipeWire / PulseAudio device state -> calloop
    lh.insert_source(aud_rx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            app.on_audio(m);
        }
    })
    .expect("audio channel");

    // cursor theme installer results -> calloop
    lh.insert_source(thrx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            app.on_theme(m);
        }
    })
    .expect("theme channel");

    // system update checker/updater results -> calloop
    lh.insert_source(uprx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            app.on_update(m);
        }
    })
    .expect("update channel");

    // system tray: StatusNotifier host/watcher thread -> calloop
    lh.insert_source(trx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            app.on_tray(m);
        }
    })
    .expect("tray channel");
    tray::spawn(ttx, tray_cmd_rx);

    // publish the loaded config (islands, 24h clock, lyrics backend, tray polling)
    app.apply_config();
    if app.cfg.power_saver {
        app.set_power_saver(true);
    }
    if app.cfg.update_bubble {
        app.update_gen += 1;
        let g = app.update_gen;
        app.schedule(3000, TimerEv::UpdatePoll(g));
    }

    // lyrics backend (external lyricsmpris, started only when installed)
    app.start_lyrics();

    // MPRIS thread -> calloop
    lh.insert_source(mrx, |ev, _, app| {
        if let ChanEvent::Msg(m) = ev {
            app.on_mpris(m);
        }
    })
    .expect("mpris channel");
    mpris::spawn(mtx, cmd_rx, app.cmd_tx.clone());

    // 500 ms housekeeping tick (clock, osd timeout, theme, battery)
    lh.insert_source(
        Timer::from_duration(Duration::from_millis(500)),
        |_, _, app| {
            app.tick();
            TimeoutAction::ToDuration(Duration::from_millis(500))
        },
    )
    .expect("timer");

    // Hyprland events
    if let Some(stream) = hypr::open_events() {
        lh.insert_source(
            Generic::new(stream, Interest::READ, Mode::Level),
            |_, s, app| {
                let mut buf = [0u8; 4096];
                let mut any = false;
                let mut active = false;
                loop {
                    // SAFETY: we do not drop or replace the stream.
                    match unsafe { s.get_mut() }.read(&mut buf) {
                        Ok(0) => return Ok(PostAction::Remove),
                        Ok(n) => {
                            let (c, a) = app.hypr.feed(&buf[..n]);
                            any |= c;
                            active |= a;
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(_) => return Ok(PostAction::Remove),
                    }
                }
                if active {
                    app.on_workspace_changed();
                } else if any {
                    app.redraw();
                }
                Ok(PostAction::Continue)
            },
        )
        .expect("hypr source");
    }

    // IPC socket: `island-shell ipc toggleOmniCalendar`
    let path = ipc_path();
    let _ = std::fs::remove_file(&path);
    if let Ok(listener) = UnixListener::bind(&path) {
        ipc_log("BOOT listener");
        listener.set_nonblocking(true).ok();
        lh.insert_source(
            Generic::new(listener, Interest::READ, Mode::Level),
            |_, l, app| {
                // SAFETY: listener is kept alive by the source.
                while let Ok((mut c, _)) = unsafe { l.get_mut() }.accept() {
                    c.set_read_timeout(Some(Duration::from_millis(100))).ok();
                    let mut line = Vec::new();
                    let mut b = [0u8; 256];
                    loop {
                        match c.read(&mut b) {
                            Ok(0) => break,
                            Ok(n) => {
                                line.extend_from_slice(&b[..n]);
                                if line.contains(&b'\n') || line.len() > 4096 {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let cmd = String::from_utf8_lossy(&line).to_string();
                    ipc_log("recv");
                    let resp = app.ipc(&cmd);
                    let _ = c.write_all(resp.as_bytes());
                }
                Ok(PostAction::Continue)
            },
        )
        .expect("ipc source");
    }

    while !app.exit {
        if event_loop.dispatch(None, &mut app).is_err() {
            break;
        }
    }
    if let Some(mut c) = app.pactl.take() {
        let _ = c.kill();
    }
    if let Some(mut c) = app.lyrics_child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    app.stop_vis();
    let _ = std::fs::remove_file(ipc_path());
}

#[cfg(test)]
mod frame_tests {
    use super::{copy_swizzled, frame_ready};

    #[test]
    fn shm_copy_swaps_red_and_blue_only() {
        // tiny-skia RGBA -> wl_shm Argb8888 little endian: bytes B G R A
        let src = [10u8, 20, 30, 255, 1, 2, 3, 4];
        let mut dst = [0u8; 8];
        copy_swizzled(&mut dst, &src);
        assert_eq!(dst, [30, 20, 10, 255, 3, 2, 1, 4]);
    }

    /// One `pump_frame` call: a draw always requests the next frame callback.
    fn pump(got_callback: bool, frame_pending: bool, dirty: bool, busy: bool) -> (bool, bool) {
        if frame_ready(got_callback, frame_pending, dirty, busy) {
            (true, true)
        } else {
            (false, frame_pending)
        }
    }

    #[test]
    fn a_bus_event_cannot_paint_twice_in_one_frame_period() {
        // Callback still outstanding: the request only marks the frame dirty.
        assert!(!frame_ready(true, true, true, false));
        // Callback delivered: the request draws.
        assert!(frame_ready(true, false, true, false));
    }

    #[test]
    fn animations_keep_drawing_without_new_events() {
        assert!(
            frame_ready(true, false, false, true),
            "busy island must draw"
        );
        assert!(
            !frame_ready(true, false, false, false),
            "idle island stays asleep"
        );
    }

    #[test]
    fn startup_draws_before_the_first_callback() {
        assert!(frame_ready(false, true, true, false));
    }

    #[test]
    fn release_first_does_not_stall_the_loop() {
        // Regression: the release used to be the only pump. When it arrived before the frame
        // callback it stood down (callback still pending) and the callback then neither drew nor
        // asked for another one, so every morph froze until an unrelated event woke the app.
        let got = true;
        let (drew, pending) = pump(got, true, true, true); // release, callback outstanding
        assert!(!drew);
        assert!(pending);
        let (drew, _) = pump(got, false, true, true); // frame callback, buffer free
        assert!(drew, "the callback must draw the next frame itself");
    }

    #[test]
    fn callback_first_does_not_draw_twice() {
        let got = true;
        let (drew, pending) = pump(got, false, true, true); // frame callback
        assert!(drew);
        let (drew, _) = pump(got, pending, true, true); // late release in the same period
        assert!(!drew);
    }
    #[test]
    fn keybind_capture_strips_xk_prefix_and_ignores_modifiers() {
        use smithay_client_toolkit::seat::keyboard::{Keysym, Modifiers};
        let mut m = Modifiers::default();
        m.logo = true;
        assert_eq!(
            super::App::combo_for_key(Keysym::e, &m),
            Some("SUPER + E".to_string())
        );
        assert_eq!(super::App::combo_for_key(Keysym::Super_L, &m), None);
        assert_eq!(super::App::combo_for_key(Keysym::Control_L, &m), None);
        assert_eq!(
            super::App::combo_for_key(Keysym::Return, &m),
            Some("SUPER + RETURN".to_string())
        );
    }

    #[test]
    fn overlay_height_covers_snapshot_content_below_the_island() {
        let mut tall = tiny_skia::Pixmap::new(40, 100).unwrap();
        tall.data_mut().fill(0);
        // A bubble/tray popup painted well below the resting pill on the snapshot.
        let i = (78 * 40 * 4) as usize;
        tall.data_mut()[i..i + 4].copy_from_slice(&[10, 20, 30, 255]);
        let mut empty = tiny_skia::Pixmap::new(40, 20).unwrap();
        empty.data_mut().fill(0);
        let h = super::overlay_height(
            (0.0, 5.0, 140.0, 40.0),
            (600.0, 0.0, 140.0, 36.0),
            &tall,
            &empty,
            1.0,
        );
        assert_eq!(h, 79.0, "overlay height must include snapshot content below both shells");
        assert_eq!(super::alpha_bottom(&empty), 0);
        let tiny = tiny_skia::Pixmap::new(4, 4).unwrap();
        assert_eq!(
            super::overlay_height(
                (0.0, 0.0, 10.0, 5.0),
                (0.0, 0.0, 10.0, 6.0),
                &tiny,
                &empty,
                1.0
            ),
            24.0,
            "overlay height keeps its minimum for empty tiny surfaces"
        );
        // Fractional scale: pixel-row content is converted back to logical rows.
        let h = super::overlay_height(
            (0.0, 5.0, 140.0, 25.0),
            (0.0, 0.0, 140.0, 20.0),
            &tall,
            &empty,
            2.0,
        );
        assert_eq!(h, 40.0, "79 px at 2x is 39.5 logical rows, rounded up");
    }

    #[test]
    fn overlay_shell_interpolates_geometry_and_tab_scale() {
        use crate::appearance::{Appearance, ShellShape};
        let floating = ShellShape::floating(1400.0, 36.0, 180.0, 1.0).unwrap();
        let classic = ShellShape::island(Appearance::Classic, (630.0, 5.0, 140.0, 40.0), 20.0);
        let classic_w = classic.right - classic.left;
        let mut prev_w = floating.right - floating.left;
        for step in 1..=20 {
            let q = step as f32 / 20.0;
            let s = super::overlay_shape(floating, classic, q);
            let w = s.right - s.left;
            assert!(w <= prev_w + 0.01, "q={q}: shrinking width must not grow");
            assert!(w >= classic_w - 0.01, "q={q}: narrowed past the target pill");
            assert!((s.center - classic.center).abs() < 0.01);
            prev_w = w;
        }
        // Shrinking away, the tab is gone right after the first frame.
        assert!(super::overlay_shape(floating, classic, 0.0).has_tab());
        assert!(!super::overlay_shape(floating, classic, 0.02).has_tab());

        let mut prev_w = classic.right - classic.left;
        for step in 1..=20 {
            let q = step as f32 / 20.0;
            let s = super::overlay_shape(classic, floating, q);
            let w = s.right - s.left;
            assert!(w >= prev_w - 0.01, "q={q}: growing width must not shrink");
            assert!((s.center - floating.center).abs() < 0.01);
            if q < 0.75 {
                assert!(!s.has_tab(), "q={q}: floating tab appeared before full width");
            }
            prev_w = w;
        }
        assert!(super::overlay_shape(classic, floating, 1.0).has_tab());
        assert_eq!(super::overlay_shape(classic, floating, 0.0).left, classic.left);
        assert_eq!(super::overlay_shape(classic, floating, 1.0).right, floating.right);
    }

    #[test]
    fn overlay_content_alpha_dissolves_old_before_revealing_new() {
        assert_eq!(super::overlay_content_alpha(0.0), (1.0, 0.0));
        let (old, new) = super::overlay_content_alpha(0.20);
        assert_eq!(old, 0.0, "outgoing content is gone by the end of the fast shell start");
        assert!(new > 0.0 && new < 0.1, "incoming content only just starts at q=0.20: {new}");
        let (old, new) = super::overlay_content_alpha(0.70);
        assert_eq!(old, 0.0);
        assert_eq!(new, 1.0, "incoming content is fully opaque once the shell settles");
        assert_eq!(super::overlay_content_alpha(1.0), (0.0, 1.0));
        let mut prev_old = 1.0;
        let mut prev_new = 0.0;
        for step in 0..=100 {
            let q = step as f32 / 100.0;
            let (old, new) = super::overlay_content_alpha(q);
            assert!(old <= prev_old + 1e-6, "old alpha must be monotonic at q={q}");
            assert!(new >= prev_new - 1e-6, "new alpha must be monotonic at q={q}");
            assert!(old + new <= 1.36, "old and new must not overlap in full: q={q}");
            prev_old = old;
            prev_new = new;
        }
    }

    #[test]
    fn panel_configure_lifecycle_never_keeps_a_stale_viewport_destination() {
        // Hidden 1 px configure after a tall overlay: the size changed and the destination moves.
        let (changed, size, dest) = super::panel_size_apply((1536.0, 45.0), 1536.0, 1.0);
        assert!(changed);
        assert_eq!(size, (1536.0, 1.0));
        assert_eq!(dest, (1536, 1));
        // Same-size configure (e.g. the tracked height was already forced to 1): no realloc is
        // needed, but the destination must still be corrected so the next overlay size request
        // differs from the geometry Hyprland derives from a buffer-only commit.
        let (changed, size, dest) = super::panel_size_apply((1536.0, 1.0), 1536.0, 1.0);
        assert!(!changed);
        assert_eq!(size, (1536.0, 1.0));
        assert_eq!(dest, (1536, 1));
        // A matching 45 px overlay configure at 1.25 scale maps to the 57 px overlay canvas;
        // stale 1 px / previous-size configures must be rejected.
        assert_eq!(super::panel_pixel_size(1536, 45, 1.25), (1920, 57));
        assert!(super::overlay_configure_matches(1536, 45, (1920, 57), 1.25));
        assert!(!super::overlay_configure_matches(1536, 1, (1920, 57), 1.25));
        assert!(!super::overlay_configure_matches(1536, 44, (1920, 57), 1.25));
        assert!(!super::overlay_configure_matches(0, 45, (1920, 57), 1.25));
        assert!(!super::overlay_configure_matches(1536, 45, (1920, 57), 1.0));
        assert!(super::overlay_configure_matches(1400, 45, (1400, 45), 1.0));
    }

    #[test]
    fn search_word_jumps_handle_spaces_and_unicode() {
        assert_eq!(super::App::prev_word("hello world", 11), 6);
        assert_eq!(super::App::prev_word("hello   ", 8), 0);
        assert_eq!(super::App::prev_word("", 0), 0);
        assert_eq!(super::App::next_word("hello world", 0), 6);
        assert_eq!(super::App::next_word("hello   world", 5), 13);
        assert_eq!(super::App::prev_word("héllo wörld", 11), 6);
    }
}
