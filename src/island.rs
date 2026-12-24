//! Island state machine, animation, rendering.
//! Stage 1 states: Idle, Omni, OmniCalendar, WorkspaceOsd.
//!
//! The motion mirrors the QML reference in `~/.config/quickshell`:
//! the outline and the content both animate over 400 ms with `OutQuint`, and
//! content fades/scales between 0.45 and 1.0 about the island center.

use crate::appearance;
use crate::apps::{Launcher, MAX_VISIBLE};
use crate::cal::CalModel;
use crate::cal_ui;
use crate::dash::{DView, Dash, Flow};
use crate::gfx::*;
use crate::gif_ui;
use crate::gifpicker::GifPicker;
use crate::lyrics::Lyrics;
use crate::motion::{in_cubic, out_back_045, out_cubic, out_quad, out_quint, Spring, Tween, BASE, FAST, SLOW};
use crate::mpris::PlayerState;
use crate::notif::Notif;
use crate::theme::Theme;
use crate::timeinfo::{self, Now};
use crate::timer::{fmt as fmt_clock, TimerModel};
use crate::tray::TrayModel;
use crate::tray_ui;
use crate::ui;
use tiny_skia::*;

/// Logical size of the layer buffer. It must fit the widest state *plus* everything that draws
/// outside its panel rect: the 1000 px lyric row, the three-card calendar (982 px) plus its
/// Curved Notch shoulders (`CURVED_NOTCH_FLARE_X` = 26 px each side) and the floating timer /
/// update bubble (10 px gap + 32 px). At 1000 the three-card calendar's shoulders ran into the
/// surface edge and were clipped into a hard vertical cut.
pub const SURF_W: u32 = 1100;
pub const SURF_H: u32 = 680;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum St {
    Idle,
    Omni,
    OmniCalendar,
    WorkspaceOsd,
    Notifications,
    NotificationPill,
    NotificationExpanded,
    MusicCompact,
    MusicExpanded,
    Visualizer,
    Lyrics,
    OmniExpanded,
    Osd,
    Power,
    AppLauncher,
    Wallpaper,
    GifPicker,
    TimerSetup,
    TimerCompact,
    TimerExpanded,
    Dashboard,
    Settings,
    Updates,
    /// Top Bar compact popovers (custom Waybar-style components, not the island Dashboard).
    BarVolume,
    BarBattery,
    BarNotifs,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OsdKind {
    Volume,
    Brightness,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sel {
    Clock,
    Omni,
    Music,
    Visualizer,
    Lyrics,
    Timer,
}

impl St {
    pub fn name(self) -> &'static str {
        match self {
            St::Idle => "idle",
            St::Omni => "omni",
            St::OmniCalendar => "omni-calendar",
            St::WorkspaceOsd => "workspace-osd",
            St::Notifications => "notifications",
            St::NotificationPill => "notification-pill",
            St::NotificationExpanded => "notification-expanded",
            St::MusicCompact => "music-compact",
            St::MusicExpanded => "music-expanded",
            St::Visualizer => "visualizer",
            St::Lyrics => "lyrics",
            St::OmniExpanded => "omni-expanded",
            St::Osd => "osd",
            St::Power => "power",
            St::AppLauncher => "app-launcher",
            St::Wallpaper => "wallpaper",
            St::GifPicker => "gif-picker",
            St::TimerSetup => "timer-setup",
            St::TimerCompact => "timer-compact",
            St::TimerExpanded => "timer-expanded",
            St::Dashboard => "dashboard",
            St::Settings => "settings",
            St::Updates => "updates",
            St::BarVolume => "bar-volume",
            St::BarBattery => "bar-battery",
            St::BarNotifs => "bar-notifs",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    ToggleCalendar,
    CalPrev,
    CalNext,
    CalToday,
    NotifPill,
    Dismiss(u32),
    ClearAll,
    MediaToggle,
    PlayPause,
    Next,
    Prev,
    Like,
    SeekBar,
    PowerItem(u8),
    AppPick(u16),
    TimerPreset(u8),
    TimerFocus(u8),
    TimerSet,
    TimerStart,
    TimerClose,
    TimerExpand,
    TimerAddMin,
    TimerPause,
    TimerCancel,
    OpenDashboard,
    DashClose,
    DashBack,
    SettingsPageBack,
    SettingsSearch,
    DashSettings,
    SetCat(u8),
    SetToggle(u8),
    SetChoice(u8),
    SetText(u8),
    SetAction(u8),
    SetAudioDevice(u8, u16),
    SetThemeChoice(u8, u16),
    SetBrowser(u16),
    BtDevice(u16),
    BtScanNow,
    SetCardProfile(u8, u16),
    AppVolume(u32),
    BindKey(u16),
    BindCmd(u16),
    BindAdd,
    OpenUpdates,
    UpdateRun,
    UpdateClose,
    DashWifi,
    DashBt,
    WifiToggle,
    BtToggle,
    Slider(u8),
    WifiRow(u16),
    WifiDisconnect,
    WifiForget,
    WifiConnectBtn,
    BtRow(u16),
    BtInfo(u16),
    BtTrust,
    BtConnToggle,
    BtForget,
    WallCard(i8),
    WallBack,
    GifCard(i8),
    GifSearch,
    Noop,
    CalDay(u8),
    CalJump(u8),
    CalLeftToggle(u16),
    CalNoteClose,
    CalNoteDelete,
    CalNoteToggle(u8),
    CalEditor,
    CalClose,
    TrayItem(u8),
    TrayMenuItem(u8),
    TrayMenuBg,
    TrayMenuClose,
    /// Top bar: start button (toggles the app launcher popup).
    BarStart,
    /// Top bar: click a workspace pill (switches Hyprland workspace).
    BarWorkspace(i32),
    /// Top bar: open / close the media player panel.
    BarMedia,
    /// Top bar: lyrics module (opens the player like the media module).
    BarLyrics,
    /// Top bar: open / close the calendar panel.
    BarCalendar,
    /// Top bar: open / close the notifications panel.
    BarNotif,
    /// Top bar: open / close the Settings window.
    BarSettings,
    /// Top bar: volume module (opens the dashboard sliders).
    BarVolume,
    /// Top bar: battery module (opens the dashboard).
    BarBattery,
    /// Top bar: open / close the updates panel.
    BarUpdates,
    /// Top bar compact popover: mute toggle in the volume popover.
    BarMute,
    /// Top bar: brightness module (opens the volume + brightness popover under it).
    BarBrightness,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub act: Act,
}

impl Hit {
    pub fn contains(&self, px: f64, py: f64) -> bool {
        let (px, py) = (px as f32, py as f32);
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct Batt {
    pub pct: u32,
    pub charging: bool,
    pub mins_left: Option<u32>,
    pub full_wh: f32,
    pub design_wh: f32,
    pub health_pct: u32,
    pub cycles: Option<u32>,
}

pub struct Ctx<'a> {
    pub fonts: &'a Fonts,
    pub theme: &'a Theme,
    pub cfg: &'a crate::config::Config,
    pub ws_ids: &'a [i32],
    pub ws_active: i32,
    pub ws_name: &'a str,
    pub now: Now,
    pub batt: Option<&'a Batt>,
    pub notifs: &'a [Notif],
    pub latest: Option<&'a Notif>,
    pub music: Option<&'a PlayerState>,
    /// current track is in the favorites list
    pub liked: bool,
    pub art: Option<&'a Pixmap>,
    pub pos_s: f64,
    /// 0..1 playhead while the timeline is being scrubbed (QML `progressTrack.dragging`):
    /// the fill follows the finger and a 12 px handle is drawn.
    pub seek_preview: Option<f32>,
    pub vis_phase: f32,
    pub osd_kind: OsdKind,
    pub osd_value: f32,
    pub muted: bool,
    pub power_idx: usize,
    pub power_armed: Option<usize>,
    pub launcher: &'a Launcher,
    pub wall: &'a crate::wallpaper::Wallpaper,
    pub gif: &'a GifPicker,
    pub timer: &'a TimerModel,
    pub timer_rem: i64,
    pub dash: &'a Dash,
    pub bright: f32,
    pub vol: f32,
    pub cal: &'a CalModel,
    pub lyrics: &'a Lyrics,
    /// latest cava bar heights for the visualizer pill
    pub vis: &'a crate::vis::Vis,
    pub tray: &'a TrayModel,
    pub tray_hover: Option<usize>,
    pub hover: Option<Act>,
}

/// Which page is currently shown in the Settings content pane. Used to snapshot the outgoing
/// page for the short cross-fade/slide when the user switches categories or opens a subpage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct SettingsView {
    cat: usize,
    page: Option<crate::dash::SetPage>,
}

#[derive(Clone)]
pub struct Island {
    pub state: St,
    pub sel: Sel,
    pub has_track: bool,
    pub has_lyrics: bool,
    pub has_timer: bool,
    en_omni: bool,
    en_music: bool,
    en_vis: bool,
    en_timer: bool,
    w: Spring,
    h: Spring,
    r: Spring,
    /// Seconds since the last state change. Drives the content cross-fade.
    trans: f32,
    /// The state that is fading out, and where both sides started.
    prev_state: St,
    out_a0: f32,
    out_s0: f32,
    in_a0: f32,
    in_s0: f32,
    /// Last destination size measured by `targets()`, see `targets_cached()`.
    target_cache: Option<(f32, f32, f32)>,
    /// A draw during a morph measured through the cache while the model was still changing (the
    /// wallpaper categories arrive after the picker opened). The destination must be re-measured
    /// once the morph settles, otherwise the island keeps the first (often empty) size.
    remeasure: bool,
    /// Content fade for changes that keep the island shape (dashboard views).
    pulse: Tween,
    /// Left-side update bubble entrance/exit (300 ms OutQuint).
    update_appear: Tween,
    pub update_bubble: Option<(f32, f32, f32, f32)>,
    /// Settings content-pane transition state: current view, outgoing snapshot, direction.
    settings_view: Option<SettingsView>,
    settings_prev: Option<SettingsView>,
    settings_prev_scroll: f32,
    settings_scroll_shown: f32,
    settings_dir: f32,
    /// Animated 0..1 system toggle knobs: wifi, bluetooth, trusted device, airplane mode,
    /// GTK dark style, microphone mute, Hyprland animations, Hyprland blur, natural scrolling,
    /// tap-to-click, NTP.
    toggles: [Tween; 11],
    /// Settings-screen toggle knobs (one per `config::TOGGLES` row).
    knob_set: [Tween; crate::config::TOGGLES],
    /// System settings mute toggle knob.
    knob_mute: Tween,
    /// Animated slider levels, so jumps read as movement instead of a flicker.
    sl_bright: Tween,
    sl_vol: Tween,
    sl_gaps: Tween,
    sl_rounding: Tween,
    sl_mic: Tween,
    sl_cursor: Tween,
    sl_active_opacity: Tween,
    sl_inactive_opacity: Tween,
    sl_border: Tween,
    sl_sensitivity: Tween,
    sl_repeat_rate: Tween,
    sl_repeat_delay: Tween,
    osd: Tween,
    /// 0..1 selection per power item.
    power: [Tween; 4],
    notif_scroll_a: Tween,
    dash_scroll_a: Tween,
    primed: bool,
    /// Value-ish tweens jump instead of easing (used when a panel opens:
    /// a switch should already be where it belongs, not fly into place).
    snap_micro: bool,
    cal_year: i32,
    cal_mon: u32,
    pub notif_scroll: f32,
    pub dash_scroll: f32,
    // calendar cards (QML omni-calendar): calendar x, note reveal, scrolls
    cal_x: Tween,
    note_reveal: Tween,
    note_mounted: bool,
    note_open: bool,
    note_scroll_a: Tween,
    pub left_scroll: f32,
    left_scroll_a: Tween,
    pub left_max: f32,
    pub left_rect: Option<(f32, f32, f32, f32)>,
    pub note_view: Option<(f32, f32, f32, f32)>,
    // lyrics pill: outgoing / incoming line slide (260 ms OutCubic) + fade (220 ms OutCubic)
    lyr_cur: String,
    lyr_prev: String,
    lyr_y: Tween,
    lyr_a: Tween,
    // visualizer playing mix (120 ms in / 260 ms out) and transport press feedback (100 ms)
    vis_mix: Tween,
    ctl_scale: [Tween; 4],
    // gif picker: current card hover (1.03) / pressed (0.95) scale + white wash, 200 ms OutQuint
    gif_scale: Tween,
    gif_hover: Tween,
    gif_pressed: bool,
    // wallpaper picker: same current-card feedback as the gif picker
    wall_scale: Tween,
    wall_hover: Tween,
    wall_pressed: bool,
    // tray: bubble entrance (300 ms OutQuint), tooltip fade (200 ms), menu fade/settle (180 ms)
    tray_appear: Vec<(String, Tween)>,
    tray_tip: Tween,
    tray_tip_idx: usize,
    tray_menu_a: Tween,
    tray_menu_idx: Option<usize>,
    pub tray_bar: Option<(f32, f32, f32, f32)>,
    pub tray_bottom: f32,
    /// Top Bar: local bottom of the tray tooltip/menu on the panel surface (0 when none).
    pub tray_popup_bottom: f32,
    /// Top Bar: tray menu card rect in panel-surface local coords (for its input region).
    pub tray_menu_rect: Option<(f32, f32, f32, f32)>,
    /// Top Bar: x where the tray bubble group ends on the bar strip.
    pub tray_right: f32,
    /// Top Bar: module anchors from the last bar strip render.
    bar_layout: crate::bar_ui::BarLayout,
    /// Top Bar: horizontal anchor for the currently open/held dropdown panel.
    bar_panel_anchor: Option<f32>,
    /// Top Bar: volume+brightness popover was opened from the brightness module.
    bar_controls_brightness: bool,
    /// Top Bar: current transition is a panel closing back into the bar.
    bar_closing: bool,
    /// Top Bar: current transition is a panel -> panel switch (glide + crossfade).
    bar_switching: bool,
    bar_switch_dir: f32,
    /// Animated horizontal anchor (module centre) of the Top Bar dropdown.
    bar_anchor_x: Spring,
    /// Top Bar workspace-switch animation: last active id, outgoing id and slide progress.
    bar_ws_active: i32,
    bar_ws_prev: i32,
    bar_ws_switch: Tween,
    pub timer_bubble: Option<(f32, f32, f32, f32)>,
    /// Logical surface size. Defaults to the fixed Classic buffer; the Top Bar layout resizes
    /// the layer surface to the output's full logical width (`set_surf_size`).
    surf_w: f32,
    surf_h: f32,
    /// Cached from `cx.cfg.appearance.is_bar()` so `rect()` (no cx) knows the layout.
    bar_mode: bool,
    /// Top Bar: the open panel's geometry has been jumped to its target (the dropdown drop-in
    /// starts at full size; only later panel-to-panel size changes tween).
    bar_open_done: bool,
    /// Appearance switch: presentation blend `(classic, curved)` morphing from -> to.
    preset_from: (f32, f32),
    preset_to: (f32, f32),
    preset_t: Tween,
    /// Top Bar style morph: 0 = flat Top Bar strip, 1 = Floating Bar capsule.
    floating_t: Tween,
    /// Render content without the shell background/outline (snapshot frames for the cross-preset
    /// morph overlay).
    snapshot_only: bool,
    /// Entering/leaving the Top Bar reveal (bar strip slides down / island unfolds from the top).
    preset_in: Tween,
    /// Outgoing appearance retracting into the top edge before a Top Bar geometry swap.
    preset_exit: Tween,
    /// Curved Notch <-> Top Bar shell morph on the bar surface: 0 = notch, 1 = full bar.
    notch_t: Tween,
    /// Resting notch `(w, h, r)`, the far end of that morph.
    pub notch_rest: (f32, f32, f32),
    mask: Mask,
}

const OMNI_PAD: f32 = 32.0;
const GAP: f32 = 12.0;
/// Top Bar compact popover sizes.
const BAR_POP_W: f32 = 236.0;
const BAR_VOLUME_H: f32 = 140.0;
const BAR_BATTERY_H: f32 = 108.0;
const BAR_NOTIF_W: f32 = 330.0;
const BAR_NOTIF_HEADER: f32 = 44.0;
const BAR_NOTIF_ROW: f32 = 56.0;

fn bar_notif_height(cx: &Ctx) -> f32 {
    if cx.notifs.is_empty() {
        146.0
    } else {
        BAR_NOTIF_HEADER + cx.notifs.len().min(4) as f32 * BAR_NOTIF_ROW + 8.0
    }
}
/// Matches the QML `Behavior` duration for the island rect and its content.
const MORPH: f32 = SLOW;
/// Spring stiffness for the island's width/height: stiff enough that a retarget from rest still
/// moves >10% on the first frame (OutQuint's immediate start).
const SHELL_SPRING_W: f32 = 40.0;
/// Incoming content waits this long after the shell starts, so the new view appears once the
/// container has already begun opening.
const CONTENT_DELAY: f32 = 0.06;
/// Vertical rise (px) of the incoming content as it fades in.
const CONTENT_RISE: f32 = 6.0;
/// Top Bar dropdown motion: a snappy 220 ms OutCubic drop-in/slide-up (unlike the island's
/// 400 ms OutQuint morph), with content scaling from 0.94 instead of 0.45.
const BAR_MORPH: f32 = BASE;
/// Closing popup collapse: faster than opening so dismissal feels crisp. The curve is
/// `out_quad` (see `morph_ease`): prompt on the first frame, soft landing, no ease-in dead
/// time and no whip at the end.
const BAR_CLOSE: f32 = 0.20;
/// Panel-to-panel switch: the notch glides to the new module while morphing size / content.
const BAR_SWITCH: f32 = 0.30;
/// Appearance switch between the non-bar presets: same 400 ms OutQuint motion as the island.
const PRESET_MORPH: f32 = SLOW;
/// Entering/leaving the Top Bar: the bar drops out of the top edge / the island unfolds down
/// from it after the layer geometry swap.
const PRESET_REVEAL: f32 = 0.26;
/// Before a Top Bar <-> Classic/Notch switch swaps the layer geometry, the outgoing appearance
/// retracts into the top edge (same wipe/feather language, faster and decisive).
pub const PRESET_EXIT: f32 = 0.16;

/// Content scale when a state is inactive (QML: 0.45, omni-expanded 0.92).
fn base_scale(st: St) -> f32 {
    match st {
        St::OmniExpanded => 0.92,
        _ => 0.45,
    }
}

/// Fade the content into the panel colour near a moving panel edge (Top Bar unfold/collapse),
/// so the clip mask never cuts a row of glyphs off at full strength.
fn draw_edge_feather(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32) {
    use crate::appearance::NOTCH_BG;
    let (Some(rect), true) = (Rect::from_xywh(x, y, w, h), w > 0.5 && h > 0.5) else {
        return;
    };
    let stops = vec![
        GradientStop::new(0.0, rgba(NOTCH_BG, 0.0)),
        GradientStop::new(1.0, rgba(NOTCH_BG, 1.0)),
    ];
    let Some(shader) = LinearGradient::new(
        Point::from_xy(x, y),
        Point::from_xy(x, y + h),
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    ) else {
        return;
    };
    let mut paint = Paint::default();
    paint.shader = shader;
    paint.anti_alias = true;
    pm.fill_rect(rect, &paint, tf(), None);
}

/// Reveal the top `cutoff` logical rows and clear everything below, with a soft alpha ramp over
/// `feather` rows at the leading edge (Top Bar -> island appearance transition).
fn reveal_rows_from_top(pm: &mut Pixmap, cutoff: f32, feather: f32) {
    let gs = gscale();
    let w = pm.width() as usize;
    let h = pm.height() as usize;
    if w == 0 || h == 0 {
        return;
    }
    let data = pm.data_mut();
    let cut_f = cutoff * gs;
    if cut_f <= 0.0 {
        data.fill(0);
        return;
    }
    let cut = (cut_f.ceil() as usize).min(h);
    if cut < h {
        data[cut * w * 4..].fill(0);
    }
    let fth = ((feather * gs).round() as usize).max(1);
    let start = cut.saturating_sub(fth);
    for y in start..cut {
        // ramp 1.0 at the top of the feather band -> 0.0 at the cut
        let f = ((cut - y) as f32 / fth as f32).clamp(0.0, 1.0);
        if f >= 0.999 {
            continue;
        }
        let row = &mut data[y * w * 4..(y + 1) * w * 4];
        for px in row.chunks_exact_mut(4) {
            px[0] = (px[0] as f32 * f) as u8;
            px[1] = (px[1] as f32 * f) as u8;
            px[2] = (px[2] as f32 * f) as u8;
            px[3] = (px[3] as f32 * f) as u8;
        }
    }
}

/// QML stacks the state components in a fixed order; during a cross-fade the
/// two visible ones keep that order in both directions.
fn z_rank(st: St) -> u8 {
    match st {
        St::Idle => 0,
        St::Osd => 1,
        St::Dashboard => 2,
        St::WorkspaceOsd => 3,
        St::NotificationPill => 4,
        St::Notifications | St::NotificationExpanded => 5,
        St::MusicCompact | St::MusicExpanded | St::Visualizer => 6,
        St::Lyrics => 7,
        St::Omni | St::OmniCalendar => 8,
        St::OmniExpanded => 9,
        St::Power
        | St::AppLauncher
        | St::Wallpaper
        | St::GifPicker
        | St::TimerSetup
        | St::TimerCompact
        | St::TimerExpanded
        | St::Updates => 10,
        St::Settings => 11,
        St::BarVolume | St::BarBattery | St::BarNotifs => 12,
    }
}

/// True when `st` opens as a dropdown panel below the Top Bar. The resting island states are
/// represented by the bar's own modules instead, so they never draw a panel there.
pub fn bar_panel_state(st: St) -> bool {
    !matches!(
        st,
        St::Idle | St::Omni | St::MusicCompact | St::Lyrics | St::Visualizer | St::TimerCompact
    )
}

/// QML uses `transformOrigin: Item.Center`, except omni-expanded which unfolds
/// from the island's top edge. `h` is the *content* height (logical), so scaling content about
/// its centre keeps it on the panel.
fn content_origin_y(st: St, h: f32) -> f32 {
    match st {
        St::OmniExpanded => 0.0,
        _ => h / 2.0,
    }
}

impl Island {
    pub fn new() -> Self {
        let n = timeinfo::now();
        Island {
            state: St::Idle,
            sel: Sel::Clock,
            has_track: false,
            has_lyrics: false,
            has_timer: false,
            en_omni: true,
            en_music: true,
            en_vis: true,
            en_timer: true,
            w: {
                let mut s = Spring::new(120.0);
                s.w = SHELL_SPRING_W;
                s
            },
            h: {
                let mut s = Spring::new(40.0);
                s.w = SHELL_SPRING_W;
                s
            },
            r: {
                let mut s = Spring::new(20.0);
                s.w = SHELL_SPRING_W;
                s
            },
            trans: MORPH,
            prev_state: St::Idle,
            out_a0: 0.0,
            out_s0: 0.45,
            in_a0: 1.0,
            in_s0: 1.0,
            target_cache: None,
            remeasure: false,
            pulse: Tween::new(1.0, BASE, out_cubic),
            update_appear: Tween::new(0.0, BASE, out_quint),
            update_bubble: None,
            settings_view: None,
            settings_prev: None,
            settings_prev_scroll: 0.0,
            settings_scroll_shown: 0.0,
            settings_dir: 0.0,
            toggles: [Tween::new(0.0, FAST, out_cubic); 11],
            knob_set: [Tween::new(0.0, FAST, out_cubic); crate::config::TOGGLES],
            knob_mute: Tween::new(0.0, FAST, out_cubic),
            sl_bright: Tween::new(0.0, FAST, out_cubic),
            sl_vol: Tween::new(0.0, FAST, out_cubic),
            sl_gaps: Tween::new(0.0, FAST, out_cubic),
            sl_rounding: Tween::new(0.0, FAST, out_cubic),
            sl_mic: Tween::new(0.0, FAST, out_cubic),
            sl_cursor: Tween::new(0.0, FAST, out_cubic),
            sl_active_opacity: Tween::new(1.0, FAST, out_cubic),
            sl_inactive_opacity: Tween::new(0.375, FAST, out_cubic),
            sl_border: Tween::new(0.0, FAST, out_cubic),
            sl_sensitivity: Tween::new(0.5, FAST, out_cubic),
            sl_repeat_rate: Tween::new(0.214, FAST, out_cubic),
            sl_repeat_delay: Tween::new(0.667, FAST, out_cubic),
            osd: Tween::new(0.0, FAST, out_quad),
            power: [Tween::new(0.0, BASE, out_quint); 4],
            notif_scroll_a: Tween::new(0.0, BASE, out_quint),
            dash_scroll_a: Tween::new(0.0, BASE, out_quint),
            primed: false,
            snap_micro: false,
            cal_year: n.year,
            cal_mon: n.mon,
            notif_scroll: 0.0,
            dash_scroll: 0.0,
            cal_x: Tween::new(0.0, MORPH, out_quint),
            note_reveal: Tween::new(0.0, SLOW, out_back_045),
            note_mounted: false,
            note_open: false,
            note_scroll_a: Tween::new(0.0, BASE, out_quint),
            left_scroll: 0.0,
            left_scroll_a: Tween::new(0.0, BASE, out_quint),
            left_max: 0.0,
            left_rect: None,
            note_view: None,
            lyr_cur: String::new(),
            lyr_prev: String::new(),
            lyr_y: Tween::new(1.0, BASE, out_cubic),
            lyr_a: Tween::new(1.0, BASE, out_cubic),
            vis_mix: Tween::new(0.0, BASE, out_cubic),
            ctl_scale: [Tween::new(1.0, FAST, out_cubic); 4],
            gif_scale: Tween::new(1.0, BASE, out_quint),
            gif_hover: Tween::new(0.0, BASE, out_quint),
            gif_pressed: false,
            wall_scale: Tween::new(1.0, BASE, out_quint),
            wall_hover: Tween::new(0.0, BASE, out_quint),
            wall_pressed: false,
            tray_appear: Vec::new(),
            tray_tip: Tween::new(0.0, BASE, out_quint),
            tray_tip_idx: 0,
            tray_menu_a: Tween::new(0.0, BASE, out_quint),
            tray_menu_idx: None,
            timer_bubble: None,
            tray_bar: None,
            tray_bottom: 0.0,
            tray_popup_bottom: 0.0,
            tray_menu_rect: None,
            tray_right: 0.0,
            bar_layout: crate::bar_ui::BarLayout::default(),
            bar_panel_anchor: None,
            bar_controls_brightness: false,
            bar_closing: false,
            bar_switching: false,
            bar_switch_dir: 0.0,
            bar_anchor_x: {
                let mut s = Spring::new(SURF_W as f32 / 2.0);
                s.w = SHELL_SPRING_W * MORPH / BAR_SWITCH;
                s
            },
            bar_ws_active: i32::MIN,
            bar_ws_prev: i32::MIN,
            bar_ws_switch: Tween::new(1.0, BASE, out_quint),
            surf_w: SURF_W as f32,
            surf_h: SURF_H as f32,
            bar_mode: false,
            bar_open_done: false,
            preset_from: appearance::look_weights(appearance::Appearance::Classic),
            preset_to: appearance::look_weights(appearance::Appearance::Classic),
            preset_t: Tween::new(1.0, PRESET_MORPH, out_quint),
            floating_t: Tween::new(0.0, PRESET_MORPH, out_quint),
            snapshot_only: false,
            preset_in: Tween::new(1.0, PRESET_REVEAL, out_cubic),
            preset_exit: Tween::new(0.0, PRESET_EXIT, out_quad),
            notch_t: Tween::new(1.0, PRESET_MORPH, out_cubic),
            notch_rest: (appearance::NOTCH_W, appearance::NOTCH_H, appearance::NOTCH_H / 2.0),
            mask: Mask::new(SURF_W, SURF_H).expect("mask"),
        }
    }

    pub fn resize_mask(&mut self, w: u32, h: u32) {
        if let Some(m) = Mask::new(w, h) {
            self.mask = m;
        }
    }

    /// Tell the island its logical surface size (the Top Bar surface is full output width).
    pub fn set_surf_size(&mut self, w: f32, h: f32) {
        if w > 0.0 && h > 0.0 {
            self.surf_w = w;
            self.surf_h = h;
        }
    }

    /// Bottom edge (logical y) of the current panel's *target* size in Bar mode: the Top Bar
    /// surface grows to fit this when a panel opens, before the 400 ms morph starts.
    pub fn bar_panel_target_bottom(&self) -> f32 {
        crate::appearance::BAR_GAP + self.h.to
    }

    pub fn set_bar_controls_source(&mut self, brightness: bool) {
        self.bar_controls_brightness = brightness;
    }

    pub fn bar_controls_from_brightness(&self) -> bool {
        self.bar_controls_brightness
    }

    fn bar_anchor_for(&self, st: St) -> f32 {
        let l = &self.bar_layout;
        let center = self.surf_w / 2.0;
        match st {
            St::AppLauncher => l.start_x,
            St::Dashboard => l.volume_x,
            St::BarVolume => {
                if self.bar_controls_brightness {
                    l.brightness_x
                } else {
                    l.volume_x
                }
            }
            St::BarBattery => l.battery_x,
            St::BarNotifs => l.notif_x,
            St::OmniCalendar => l.clock_x,
            St::MusicExpanded | St::OmniExpanded | St::Visualizer | St::MusicCompact => l.media_x,
            St::Lyrics => l.lyrics_x,
            St::Settings => l.settings_x,
            St::Notifications | St::NotificationPill | St::NotificationExpanded => l.notif_x,
            St::Updates => l.updates_x,
            St::TimerSetup | St::TimerExpanded | St::TimerCompact => l.timer_x,
            _ => center,
        }
    }

    /// True while a tray tooltip or menu fade is on screen.
    pub fn tray_popup_visible(&self) -> bool {
        self.tray_tip.value() > 0.01 || self.tray_menu_a.value() > 0.01
    }

    /// States that are shown as a dropdown panel below the Top Bar. The resting island states
    /// (clock, omni, compact media, lyrics, visualizer, compact timer) live in the bar modules
    /// instead and draw no panel.
    pub fn bar_panel_visible(&self) -> bool {
        let cur = bar_panel_state(self.state);
        let prev = bar_panel_state(self.prev_state) && self.trans < self.morph_dur();
        cur || prev
    }

    /// Switch the appearance presentation. `animate` morphs the non-bar presets' shell in place
    /// (Classic's rounded floating pill -> attached notch -> flared curved notch); transitions
    /// involving the Top Bar snap the look and use `start_preset_reveal` on the new surface.
    pub fn set_appearance_look(&mut self, preset: appearance::Appearance, animate: bool) {
        let to = appearance::look_weights(preset);
        let floating_to = if preset.is_floating() { 1.0 } else { 0.0 };
        if animate {
            let from = self.preset_look();
            if (from.0 - to.0).abs() > 1e-4 || (from.1 - to.1).abs() > 1e-4 {
                self.preset_from = from;
                self.preset_to = to;
                self.preset_t.dur = PRESET_MORPH;
                self.preset_t.ease = out_quint;
                self.preset_t.restart(0.0, 1.0);
            }
            self.floating_t.dur = PRESET_MORPH;
            self.floating_t.ease = out_quint;
            self.floating_t.set(floating_to);
        } else {
            self.preset_from = to;
            self.preset_to = to;
            self.preset_t.jump(1.0);
            self.floating_t.jump(floating_to);
        }
    }

    /// Current Top Bar style blend: 0 = flat Bar strip, 1 = Floating Bar capsule.
    pub fn bar_floating(&self) -> f32 {
        self.floating_t.value().clamp(0.0, 1.0)
    }

    /// Current island corner radius (logical px).
    pub fn radius(&self) -> f32 {
        self.r.value().max(0.0)
    }

    /// Jump the island to the settled geometry/content of the current state for `cx`. Used when
    /// the cross-preset overlay hands over to the real surface so there is no second 400 ms
    /// rect morph after the overlay's own 400 ms morph ends.
    pub fn snap_to_target(&mut self, cx: &Ctx) {
        self.retarget(cx);
        if let Some((w, h, r)) = self.target_cache {
            self.w.jump(w);
            self.h.jump(h);
            self.r.jump(r);
        }
        self.trans = self.morph_dur();
        self.prev_state = self.state;
        self.pulse.jump(1.0);
    }

    /// Render a settled single-frame snapshot of `state` in `cx.cfg.appearance` into a natural
    /// surface-sized pixmap, returning it with the shell rect in that pixmap's logical coordinates.
    /// Used once per cross-preset transition so the overlay can morph between two frozen frames.
    pub fn snapshot_frame(
        &mut self,
        cx: &Ctx,
        surf_w: f32,
        state: St,
    ) -> Option<(Pixmap, (f32, f32, f32, f32), f32)> {
        let preset = cx.cfg.appearance;
        self.snapshot_only = true;
        self.state = state;
        self.prev_state = state;
        self.trans = 10.0;
        self.target_cache = None;
        self.preset_in.jump(1.0);
        self.preset_exit.jump(0.0);
        self.set_appearance_look(preset, false);
        let gs = crate::gfx::gscale();
        if preset.is_bar() {
            let bar_h = cx.cfg.bar_height.clamp(28.0, 56.0);
            self.set_surf_size(surf_w, bar_h);
            self.retarget(cx);
            let pw = ((surf_w * gs).ceil() as u32).max(1);
            let ph = ((bar_h * gs).ceil() as u32).max(1);
            let mut pm = Pixmap::new(pw, ph)?;
            pm.data_mut().fill(0);
            self.render_bar_strip(&mut pm, cx);
            Some((pm, (0.0, 0.0, surf_w, bar_h), 0.0))
        } else {
            let sw = SURF_W as f32;
            let sh = SURF_H as f32;
            self.set_surf_size(sw, sh);
            self.retarget(cx);
            if let Some((w, h, r)) = self.target_cache {
                self.w.jump(w);
                self.h.jump(h);
                self.r.jump(r);
            }
            let pw = ((sw * gs).ceil() as u32).max(1);
            let ph = ((sh * gs).ceil() as u32).max(1);
            self.resize_mask(pw, ph);
            let mut pm = Pixmap::new(pw, ph)?;
            pm.data_mut().fill(0);
            let _ = self.render(&mut pm, cx);
            Some((pm, self.rect(), self.r.value().max(0.0)))
        }
    }

    /// Begin the enter/leave Top Bar reveal on the incoming surface.
    #[allow(dead_code)]
    pub fn start_preset_reveal(&mut self) {
        self.preset_exit.jump(0.0);
        self.preset_in.dur = PRESET_REVEAL;
        self.preset_in.ease = out_cubic;
        self.preset_in.restart(0.0, 1.0);
    }

    /// Retract the current appearance into the top edge before a Top Bar geometry swap.
    #[allow(dead_code)]
    pub fn start_preset_exit(&mut self) {
        self.preset_exit.dur = PRESET_EXIT;
        self.preset_exit.ease = out_quad;
        self.preset_exit.restart(0.0, 1.0);
    }

    /// Stretch the notch into the bar (`to_bar`) or shrink the bar back into the notch.
    pub fn start_notch_morph(&mut self, to_bar: bool) {
        let (a, b) = if to_bar { (0.0, 1.0) } else { (1.0, 0.0) };
        self.notch_t.restart(a, b);
    }

    pub fn cancel_notch_morph(&mut self) {
        self.notch_t.jump(1.0);
    }

    pub fn notch_morph_value(&self) -> f32 {
        self.notch_t.value()
    }

    /// Nothing is still opening, closing or morphing: safe to start the next stage of a switch.
    pub fn collapsed(&self) -> bool {
        self.trans >= self.morph_dur()
            && self.w.done()
            && self.h.done()
            && self.r.done()
            && self.notch_t.done()
    }

    /// Clip the finished bar strip to the in-between silhouette, blending from notch black.
    fn draw_notch_morph(&self, pm: &mut Pixmap, bar_h: f32) {
        let t = self.notch_t.value().clamp(0.0, 1.0);
        if t >= 0.999 {
            return;
        }
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let (nw, nh, nr) = self.notch_rest;
        let w = mix(nw, self.surf_w);
        let h = mix(nh.min(bar_h), bar_h);
        let Some(mut mask) = Mask::new(pm.width(), pm.height()) else {
            return;
        };
        let x = (self.surf_w - w) / 2.0;
        if let Some(p) =
            appearance::morph_clip_path(x, 0.0, w, h, mix(nr, 0.0), 0.0, 1.0 - t)
        {
            mask.fill_path(&p, FillRule::Winding, true, tf());
        }
        // bar content arrives in the second part of the stretch
        let c = ((t - 0.2) / 0.6).clamp(0.0, 1.0);
        let [br, bg, bb] = appearance::NOTCH_BG;
        let notch = [br, bg, bb, 255];
        for (px, m) in pm.data_mut().chunks_exact_mut(4).zip(mask.data()) {
            let m = *m as f32 / 255.0;
            for i in 0..4 {
                let v = notch[i] as f32 * (1.0 - c) + px[i] as f32 * c;
                px[i] = (v * m).round() as u8;
            }
        }
    }

    /// Abort a pending retract (the appearance switch was redirected or reverted).
    pub fn cancel_preset_exit(&mut self) {
        self.preset_exit.jump(0.0);
    }

    /// True once the outgoing appearance has fully retracted (its last frame is transparent).
    pub fn preset_exit_done(&self) -> bool {
        self.preset_exit.done()
    }

    /// Current `(classic, curved)` presentation blend.
    pub fn preset_look(&self) -> (f32, f32) {
        let t = self.preset_t.value();
        (
            self.preset_from.0 + (self.preset_to.0 - self.preset_from.0) * t,
            self.preset_from.1 + (self.preset_to.1 - self.preset_from.1) * t,
        )
    }

    /// Current top-corner flare (Curved Notch shoulder) for mask/damage/input boxes.
    pub fn appearance_flare(&self, w: f32, h: f32) -> f32 {
        let (_, curved) = self.preset_look();
        crate::appearance::shoulder(w, h).0 * curved.clamp(0.0, 1.0)
    }

    pub fn set_enabled(&mut self, omni: bool, music: bool, visualizer: bool, timer: bool) {
        self.en_omni = omni;
        self.en_music = music;
        self.en_vis = visualizer;
        self.en_timer = timer;
    }

    pub fn resting(&self) -> St {
        match self.sel {
            Sel::Clock => St::Idle,
            Sel::Omni => {
                if self.en_omni {
                    St::Omni
                } else {
                    St::Idle
                }
            }
            Sel::Music => {
                if self.has_track && self.en_music {
                    St::MusicCompact
                } else {
                    St::Idle
                }
            }
            Sel::Lyrics => {
                if self.has_track && self.has_lyrics {
                    St::Lyrics
                } else {
                    St::Idle
                }
            }
            Sel::Visualizer => {
                if self.has_track && self.en_vis {
                    St::Visualizer
                } else {
                    St::Idle
                }
            }
            Sel::Timer => {
                if self.has_timer && self.en_timer {
                    St::TimerCompact
                } else {
                    St::Idle
                }
            }
        }
    }

    pub fn set_state(&mut self, s: St, now: &Now) {
        if self.state == s {
            return;
        }
        // The destination size belongs to the old state. `targets_cached()` keeps its measurement
        // for the whole morph, so without dropping it here the island would keep the old shape
        // until the content cross-fade ends and only *then* start growing (content animates, the
        // pill does not).
        self.invalidate_target();
        if s == St::OmniCalendar {
            self.cal_year = now.year;
            self.cal_mon = now.mon;
        }
        if matches!(s, St::Notifications | St::BarNotifs) {
            self.notif_scroll = 0.0;
            self.notif_scroll_a.jump(0.0);
        }
        if matches!(s, St::Dashboard | St::Settings) {
            self.dash_scroll = 0.0;
            self.dash_scroll_a.jump(0.0);
        }
        // Hand the currently visible content over to the outgoing side, then
        // start a fresh 400 ms cross-fade (QML's Behavior restarts from the
        // value it is currently showing). Reversing mid-flight resumes both
        // sides from their current opacity/scale instead of popping.
        let (a_in, s_in) = self.content_anim();
        let (a_out, s_out) = self.outgoing_anim();
        if self.bar_mode {
            let old_panel = bar_panel_state(self.state);
            let new_panel = bar_panel_state(s);
            self.bar_closing = old_panel && !new_panel;
            self.bar_switching = old_panel && new_panel && self.state != s;
        } else {
            self.bar_closing = false;
            self.bar_switching = false;
        }
        let active = self.trans < self.morph_dur() && self.prev_state != self.state;
        let returning = active && s == self.prev_state;
        self.out_a0 = a_in;
        self.out_s0 = s_in;
        if returning {
            self.in_a0 = a_out;
            self.in_s0 = s_out;
        } else {
            self.in_a0 = 0.0;
            self.in_s0 = self.base_scale_for(s);
        }
        self.prev_state = self.state;
        self.trans = 0.0;
        self.state = s;
        // Panels whose controls mirror external state should appear settled.
        if matches!(s, St::Dashboard | St::Power | St::Settings) {
            self.snap_micro = true;
        }
        self.pulse.jump(1.0);
    }

    /// Fade content in without changing the island shape (dashboard sub-views).
    pub fn pulse(&mut self) {
        self.pulse.restart(0.0, 1.0);
    }

    /// Reset scrolling without animating (used when the content is replaced).
    pub fn snap_dash_scroll(&mut self) {
        self.dash_scroll = 0.0;
        self.dash_scroll_a.jump(0.0);
    }

    pub fn cycle(&mut self, dir: i32, now: &Now) {
        let mut order = vec![Sel::Clock];
        if self.en_omni {
            order.push(Sel::Omni);
        }
        if self.has_track && self.en_music {
            order.push(Sel::Music);
        }
        if self.has_track && self.en_vis {
            order.push(Sel::Visualizer);
        }
        if self.has_track && self.has_lyrics {
            order.push(Sel::Lyrics);
        }
        if self.has_timer && self.en_timer {
            order.push(Sel::Timer);
        }
        let n = order.len() as i32;
        let cur = order.iter().position(|x| *x == self.sel).unwrap_or(0) as i32;
        self.sel = order[(((cur + dir) % n + n) % n) as usize];
        let r = self.resting();
        self.set_state(r, now);
    }

    pub fn cal_shift(&mut self, delta: i32) {
        let m = self.cal_mon as i32 + delta;
        self.cal_year += m.div_euclid(12);
        self.cal_mon = m.rem_euclid(12) as u32;
    }

    pub fn cal_today(&mut self, now: &Now) {
        self.cal_year = now.year;
        self.cal_mon = now.mon;
    }

    pub fn animating(&self) -> bool {
        !(self.w.done()
            && self.h.done()
            && self.r.done()
            && self.trans >= self.morph_dur()
            && self.pulse.done()
            && self.update_appear.done()
            && self.toggles.iter().all(|s| s.done())
            && self.knob_set.iter().all(|s| s.done())
            && self.knob_mute.done()
            && self.sl_bright.done()
            && self.sl_vol.done()
            && self.sl_gaps.done()
            && self.sl_rounding.done()
            && self.sl_mic.done()
            && self.sl_cursor.done()
            && self.sl_active_opacity.done()
            && self.sl_inactive_opacity.done()
            && self.sl_border.done()
            && self.sl_sensitivity.done()
            && self.sl_repeat_rate.done()
            && self.sl_repeat_delay.done()
            && self.osd.done()
            && self.bar_ws_switch.done()
            && self.bar_anchor_x.done()
            && self.power.iter().all(|s| s.done())
            && self.notif_scroll_a.done()
            && self.dash_scroll_a.done()
            && self.cal_x.done()
            && self.note_reveal.done()
            && self.note_scroll_a.done()
            && self.left_scroll_a.done()
            && self.lyr_y.done()
            && self.lyr_a.done()
            && self.vis_mix.done()
            && self.gif_scale.done()
            && self.gif_hover.done()
            && self.wall_scale.done()
            && self.wall_hover.done()
            && self.tray_tip.done()
            && self.tray_menu_a.done()
            && self.tray_appear.iter().all(|(_, t)| t.done())
            && self.ctl_scale.iter().all(|t| t.done())
            && self.preset_t.done()
            && self.floating_t.done()
            && self.preset_in.done()
            && self.preset_exit.done()
            && self.notch_t.done()
            && !self.remeasure)
    }

    /// Only the island outline moving. Text may stay pixel-snapped while
    /// knobs and sliders animate, which keeps glyphs crisp.
    pub fn morphing(&self) -> bool {
        !(self.w.done()
            && self.h.done()
            && self.r.done()
            && self.preset_t.done()
            && self.floating_t.done()
            && self.preset_in.done()
            && self.notch_t.done()
            && (!self.bar_mode || self.bar_anchor_x.done()))
    }

    /// Eased progress of the incoming content. Classic/Notch start slightly after the shell;
    /// Top Bar dropdowns keep their immediate drop-in.
    fn incoming_e(&self) -> f32 {
        let dur = self.morph_dur();
        let delay = if self.bar_mode {
            0.0
        } else {
            CONTENT_DELAY.min(dur * 0.4)
        };
        let p = ((self.trans - delay) / (dur - delay).max(0.001)).clamp(0.0, 1.0);
        self.morph_ease(p)
    }

    /// Incoming content `(alpha, scale)` for the current cross-fade.
    fn content_anim(&self) -> (f32, f32) {
        let e = self.incoming_e();
        (
            self.in_a0 + (1.0 - self.in_a0) * e,
            self.in_s0 + (1.0 - self.in_s0) * e,
        )
    }

    /// Outgoing content `(alpha, scale)` for the current cross-fade.
    fn outgoing_anim(&self) -> (f32, f32) {
        let e = self.morph_ease((self.trans / self.morph_dur()).clamp(0.0, 1.0));
        if self.bar_mode && bar_panel_state(self.prev_state) && !bar_panel_state(self.state) {
            // Top Bar collapse: the shell retracts into the bar (`presence = 1 - e`) while the
            // content dissolves with it and settles slightly toward the bar edge (1.0 -> 0.965,
            // top-origin pivot). Tying the fade to the shell height means the moving bottom
            // edge never slices glyph rows at full opacity, and the handover values keep a
            // re-open mid-close continuous.
            let p = (1.0 - e).clamp(0.0, 1.0);
            return (self.out_a0 * p, 0.965 + (self.out_s0 - 0.965) * p);
        }
        let base = self.base_scale_for(self.prev_state);
        // The outgoing view dissolves quickly so the new content owns the rest of the morph.
        let fade = (self.trans / (self.morph_dur() * 0.4).max(0.001)).clamp(0.0, 1.0);
        (
            self.out_a0 * (1.0 - out_cubic(fade)),
            self.out_s0 + (base - self.out_s0) * e,
        )
    }

    // ---------- layout ----------

    fn media_title(cx: &Ctx) -> Option<String> {
        let m = cx.music?;
        // track name is capped at 180 px and ellipsized
        Some(ui::elide_to(cx.fonts, &ui::TRACK_TITLE, &m.title, 180.0))
    }

    fn omni_parts(cx: &Ctx) -> (String, String, Option<String>, Option<(String, f32)>, f32) {
        let ws = format!("Workspace {}", cx.ws_name);
        let clock = format!("{} • {}", cx.now.date_string(), cx.now.time_string());
        let batt = cx.batt.map(|b| format!("{}%", b.pct));
        // media group: 28 art + 8 + title + 8 + 27 visualizer
        let media = Self::media_title(cx).map(|t| {
            let w = 28.0 + 8.0 + ui::width(cx.fonts, &ui::TRACK_TITLE, &t) + 8.0 + 27.0;
            (t, w)
        });
        // groups are separated by 16 px; 14 px padding on both sides
        let mut groups = vec![ui::width(cx.fonts, &ui::WORKSPACE, &ws)];
        if let Some((_, mw)) = &media {
            groups.push(*mw);
        }
        groups.push(ui::width(cx.fonts, &ui::CLOCK, &clock));
        if let Some(b) = &batt {
            groups.push(20.0 + 5.0 + ui::width(cx.fonts, &ui::TRACK_TITLE, b));
        }
        let content: f32 = groups.iter().sum::<f32>() + 16.0 * (groups.len() as f32 - 1.0);
        (ws, clock, batt, media, (content + 28.0).max(220.0))
    }

    fn ws_osd_width(cx: &Ctx) -> f32 {
        let dots: f32 = cx
            .ws_ids
            .iter()
            .map(|id| if *id == cx.ws_active { 22.0 } else { 8.0 })
            .sum::<f32>()
            + 6.0 * (cx.ws_ids.len().saturating_sub(1)) as f32;
        let label = format!("Workspace {}", cx.ws_name);
        (dots + 14.0 + ui::width(cx.fonts, &ui::WORKSPACE, &label) + 40.0).max(260.0)
    }

    /// Destination of the active state, measured from its Classic geometry and then shaped by
    /// the appearance preset (the Notch hosts Classic's geometry in a black panel).
    fn targets(&self, cx: &Ctx) -> (f32, f32, f32) {
        let (w, h, r) = self.base_targets(cx);
        crate::appearance::metrics(
            cx.cfg.appearance,
            w,
            h,
            r,
            appearance::own_surface(self.state),
        )
    }

    /// Content rect for `st` inside the animating panel rect: Classic lays content out at
    /// anchors.fill, and the Notch insets only states whose layout owns a padded surface. A row can
    /// be taller than the resting notch (the 50 px notification toast, for example) without being
    /// a padded panel.
    fn state_content_rect(
        &self,
        cx: &Ctx,
        st: St,
        ax: f32,
        ay: f32,
        aw: f32,
        ah: f32,
    ) -> (f32, f32, f32, f32) {
        if cx.cfg.appearance.is_bar() || !appearance::own_surface(st) {
            return (ax, ay, aw, ah);
        }
        // Notch/Curved inset own-surface states by PAD; Classic does not. The inset eases with
        // the appearance blend so a preset switch never shifts the content in one frame.
        let classic = self.preset_look().0.clamp(0.0, 1.0);
        let px = appearance::PAD_X * (1.0 - classic);
        let py = appearance::PAD_Y * (1.0 - classic);
        (
            ax + px,
            ay + py,
            (aw - 2.0 * px).max(0.0),
            (ah - 2.0 * py).max(0.0),
        )
    }

    /// Destination `(w, h, r)` of `st`, from the cached one when it is the current state.
    fn panel_targets(&self, cx: &Ctx, st: St) -> (f32, f32, f32) {
        if st == self.state {
            if let Some(t) = self.target_cache {
                return t;
            }
            return self.targets(cx);
        }
        let (w, h, r) = self.base_targets_of(cx, st);
        appearance::metrics(cx.cfg.appearance, w, h, r, appearance::own_surface(st))
    }

    /// Motion duration for the active preset: Classic/Notch keep the 400 ms QML morph, Top Bar
    /// dropdowns use the quicker Waybar-style drop animation.
    fn morph_dur(&self) -> f32 {
        if self.bar_mode {
            if self.bar_closing {
                BAR_CLOSE
            } else if self.bar_switching {
                BAR_SWITCH
            } else {
                BAR_MORPH
            }
        } else {
            MORPH
        }
    }

    fn morph_ease(&self, t: f32) -> f32 {
        if self.bar_mode {
            if self.bar_closing {
                // Collapse: OutQuad moves immediately (no ease-in dead frames) and lands softly
                // (no ease-in-out whip at the end); a touch gentler than the opening's OutCubic.
                out_quad(t)
            } else if self.bar_switching {
                out_quint(t)
            } else {
                out_cubic(t)
            }
        } else {
            out_quint(t)
        }
    }

    /// Panel-to-panel shared-axis slide: `(progress, direction)` while switching panels.
    fn bar_switch_slide(&self) -> Option<(f32, f32)> {
        if self.bar_mode
            && self.bar_switching
            && self.trans < self.morph_dur()
            && self.bar_switch_dir.abs() > 0.5
        {
            let e = self.morph_ease((self.trans / self.morph_dur()).clamp(0.0, 1.0));
            Some((e, self.bar_switch_dir))
        } else {
            None
        }
    }

    fn base_scale_for(&self, st: St) -> f32 {
        if self.bar_mode {
            0.94
        } else {
            base_scale(st)
        }
    }

    fn base_targets(&self, cx: &Ctx) -> (f32, f32, f32) {
        self.base_targets_of(cx, self.state)
    }

    /// Classic geometry of `st`: the island this state has without an appearance preset.
    fn base_targets_of(&self, cx: &Ctx, st: St) -> (f32, f32, f32) {
        match st {
            St::Idle => {
                if cx.cfg.clock_date {
                    let t = idle_clock_text(cx);
                    (
                        (ui::width(cx.fonts, &ui::CLOCK, &t) + 48.0).max(140.0),
                        40.0,
                        20.0,
                    )
                } else {
                    (140.0, 40.0, 20.0)
                }
            }
            St::Omni => (Self::omni_parts(cx).4, 40.0, 20.0),
            // Tide expanded player: 410 x 165, radius 32
            St::OmniExpanded => (410.0, 165.0, 32.0),
            St::MusicExpanded => (410.0, 165.0, 32.0),
            St::Osd => (300.0, 60.0, 30.0),
            St::Dashboard if cx.dash.view == DView::Main => (340.0, 300.0, 22.0),
            St::Dashboard => (380.0, 336.0, 24.0),
            // Full settings window: sidebar + category pane.
            St::Settings => (760.0, 520.0, 28.0),
            St::TimerSetup => (320.0, 254.0, 26.0),
            St::TimerCompact => (150.0, 40.0, 20.0),
            St::TimerExpanded => (380.0, 210.0, 28.0),
            St::Power => (420.0, 140.0, 26.0),
            St::Updates => (420.0, 170.0, 26.0),
            St::AppLauncher => {
                if cx.cfg.appearance.is_bar() {
                    (crate::start_ui::START_W, crate::start_ui::START_H, 20.0)
                } else {
                    let vis = cx.launcher.results.len().clamp(1, MAX_VISIBLE) as f32;
                    (
                        (40.0 + vis * 110.0 + (vis - 1.0) * 12.0).max(400.0),
                        220.0,
                        24.0,
                    )
                }
            }
            St::Wallpaper => (cx.wall.picker_width(), crate::wallpaper_ui::PICKER_H, 28.0),
            St::GifPicker => (crate::gifpicker::PICKER_W, crate::gifpicker::PICKER_H, 28.0),
            St::MusicCompact => {
                // 14 pad + 28 art + 12 + text (<= 180) + 12 + 20 play + 14 pad
                let (t, a) = music_strings(cx);
                let cw = ui::width(cx.fonts, &ui::TRACK_TITLE, &t)
                    .max(ui::width(cx.fonts, &ui::ARTIST, &a))
                    .min(180.0);
                ((100.0 + cw).clamp(220.0, 600.0), 40.0, 20.0)
            }
            St::Lyrics => {
                // 14 pad + 24 art + 16 gap + text + 16 gap + 32 visualizer + 14 pad
                let tw = ui::width(cx.fonts, &ui::LYRIC, &cx.lyrics.line);
                ((116.0 + tw + 8.0).clamp(220.0, 1000.0), 40.0, 20.0)
            }
            St::Visualizer => {
                // 16 pad + 18 bars, 5 px wide with 4 px gaps + 16 pad
                (VIS_PILL_W, 44.0, 22.0)
            }
            St::OmniCalendar => {
                let mut w = 24.0 + cal_ui::CAL_W;
                if cx.cal.has_left {
                    w += cal_ui::SIDE_STEP;
                }
                if self.note_open {
                    w += cal_ui::SIDE_STEP;
                }
                (w, 312.0, 24.0)
            }
            St::WorkspaceOsd => (Self::ws_osd_width(cx), 50.0, 25.0),
            St::Notifications => (CENTER_W, center_total(cx).min(650.0).max(120.0), 28.0),
            St::NotificationPill => (pill_width(cx), 50.0, 38.0),
            St::NotificationExpanded => (
                CENTER_W,
                cx.latest.map(|n| exp_layout(cx, n).h).unwrap_or(50.0),
                28.0,
            ),
            St::BarVolume => (BAR_POP_W, BAR_VOLUME_H, crate::appearance::BAR_PANEL_RADIUS),
            St::BarBattery => (
                BAR_POP_W,
                BAR_BATTERY_H,
                crate::appearance::BAR_PANEL_RADIUS,
            ),
            St::BarNotifs => (
                BAR_NOTIF_W,
                bar_notif_height(cx),
                crate::appearance::BAR_PANEL_RADIUS,
            ),
        }
    }

    /// True when no morph or cross-fade is running: the next frame is a static one.
    pub fn settled(&self) -> bool {
        !self.resizing()
    }

    /// True while a morph or a content cross-fade is still running.
    fn resizing(&self) -> bool {
        !(self.w.done() && self.h.done() && self.trans >= self.morph_dur())
    }

    /// Measure-heavy targets: text widths re-run shaping (and for non-Latin text a HarfBuzz call
    /// per string) and `targets()` runs on every draw, i.e. ~24 times per 400 ms morph. The size
    /// can only change while the shape is still moving, so the destination is measured once and
    /// re-measured on the frame the island settles.
    /// The model behind the current size changed (a list arrived, a filter narrowed the results).
    /// Re-measure on the next draw even if the island is still morphing, so the morph retargets
    /// to the final shape instead of its interim measurement.
    pub fn invalidate_target(&mut self) {
        self.target_cache = None;
        self.remeasure = false;
    }

    fn targets_cached(&mut self, cx: &Ctx) -> (f32, f32, f32) {
        if self.target_cache.is_none() || !self.resizing() {
            self.target_cache = Some(self.targets(cx));
            self.remeasure = false;
        } else {
            // The model may still be filling in (categories scan, a list arriving) while the
            // island morphs. Keep the cheap cached measurement for this frame, but stay
            // animating for one more frame after it settles so the destination is re-measured
            // instead of being frozen at the size measured before the data arrived.
            self.remeasure = true;
        }
        self.target_cache.unwrap()
    }

    pub fn retarget(&mut self, cx: &Ctx) {
        self.bar_mode = cx.cfg.appearance.is_bar();
        // Follow the configured preset unless an appearance morph is already running (the App
        // starts that before the next retarget). This keeps direct Island users/tests in sync.
        if self.preset_t.done() {
            let target = appearance::look_weights(cx.cfg.appearance);
            if (self.preset_to.0 - target.0).abs() > 1e-4
                || (self.preset_to.1 - target.1).abs() > 1e-4
            {
                self.preset_from = target;
                self.preset_to = target;
            }
        }
        if self.floating_t.done() {
            let target = if cx.cfg.appearance.is_floating() {
                1.0
            } else {
                0.0
            };
            if (self.floating_t.to - target).abs() > 1e-4 {
                self.floating_t.jump(target);
            }
        }
        if self.bar_mode {
            if self.bar_ws_active == i32::MIN {
                self.bar_ws_active = cx.ws_active;
                self.bar_ws_prev = cx.ws_active;
            } else if self.bar_ws_active != cx.ws_active {
                self.bar_ws_prev = self.bar_ws_active;
                self.bar_ws_active = cx.ws_active;
                self.bar_ws_switch.dur = 0.26;
                self.bar_ws_switch.ease = out_quint;
                self.bar_ws_switch.restart(0.0, 1.0);
            }
        } else {
            self.bar_ws_active = i32::MIN;
            self.bar_ws_prev = i32::MIN;
        }
        // Settings navigation: snapshot the outgoing page so a category/subpage switch can
        // cross-fade and slide instead of blinking the whole window.
        let cur_settings = if self.state == St::Settings {
            Some(SettingsView {
                cat: cx
                    .dash
                    .set_cat
                    .min(crate::config::CATEGORIES.len().saturating_sub(1)),
                page: cx.dash.set_page,
            })
        } else {
            None
        };
        if cur_settings != self.settings_view {
            if self.state == St::Settings {
                if let (Some(old), Some(new)) = (self.settings_view, cur_settings) {
                    self.settings_prev = Some(old);
                    self.settings_prev_scroll = self.settings_scroll_shown;
                    self.settings_dir = if old.page.is_none() && new.page.is_some() {
                        1.0
                    } else if old.page.is_some() && new.page.is_none() {
                        -1.0
                    } else if new.cat > old.cat {
                        1.0
                    } else if new.cat < old.cat {
                        -1.0
                    } else {
                        0.0
                    };
                    if self.pulse.done() {
                        self.pulse.restart(0.0, 1.0);
                    }
                } else {
                    self.settings_prev = None;
                }
            } else {
                self.settings_prev = None;
            }
            self.settings_view = cur_settings;
        }
        if self.settings_prev.is_some() && self.pulse.done() {
            self.settings_prev = None;
        }

        // ---- calendar cards ----
        // Update the note state before measuring the destination: the island width follows the
        // note as soon as it starts opening or closing, not when its reveal finishes. Waiting for
        // the close reveal left a full note-card-sized empty gap on the panel for 180 ms plus the
        // width morph.
        let in_cal = self.state == St::OmniCalendar;
        let want_open = in_cal && cx.cal.sel_day.is_some();
        if want_open != self.note_open {
            self.note_open = want_open;
            if want_open {
                // 380 ms OutBack(0.45) from the calendar edge
                self.note_mounted = true;
                self.note_reveal.dur = 0.38;
                self.note_reveal.ease = out_back_045;
                self.note_reveal.set(1.0);
            } else {
                // 180 ms InCubic
                self.note_reveal.dur = 0.18;
                self.note_reveal.ease = in_cubic;
                self.note_reveal.set(0.0);
            }
        }
        // The island stays centered, so the whole card row (calendar alone, calendar + one side
        // card, or all three) is centered on the screen. `cal_x` slides the calendar to make room
        // for the left card.
        self.cal_x.set(if cx.cal.has_left {
            cal_ui::SIDE_STEP
        } else {
            0.0
        });
        self.note_scroll_a.set(cx.cal.editor.scroll);
        self.left_scroll = self.left_scroll.clamp(0.0, self.left_max);
        self.left_scroll_a.set(self.left_scroll);
        if in_cal {
            // The calendar width inputs (has_left, note_open) can change mid-morph and its
            // measurement is pure arithmetic, so re-measure every frame instead of keeping a
            // stale cached destination until the morph ends.
            self.target_cache = None;
        }

        let (w, h, r) = self.targets_cached(cx);
        if self.bar_mode {
            if bar_panel_state(self.state) {
                let target = self.bar_anchor_for(self.state);
                if !self.bar_open_done || self.bar_panel_anchor.is_none() {
                    // Waybar-style dropdown drop-in: open at full size immediately under the
                    // clicked module, then unfold/fade in (`render_bar_panel`).
                    self.bar_panel_anchor = Some(target);
                    self.bar_anchor_x.jump(target);
                    self.bar_switch_dir = 0.0;
                    self.w.jump(w);
                    self.h.jump(h);
                    self.r.jump(r);
                    self.bar_open_done = true;
                } else {
                    let cur_anchor = self.bar_anchor_x.value();
                    if (target - cur_anchor).abs() > 1.0 {
                        self.bar_switch_dir = (target - cur_anchor).signum();
                    } else if !self.bar_switching {
                        self.bar_switch_dir = 0.0;
                    }
                    if self
                        .bar_panel_anchor
                        .map(|a| (a - target).abs() > 0.5)
                        .unwrap_or(true)
                    {
                        self.bar_panel_anchor = Some(target);
                        self.bar_anchor_x.w = SHELL_SPRING_W * MORPH / BAR_SWITCH;
                        self.bar_anchor_x.set(target);
                    }
                    let switching = self.bar_switching && self.trans < self.morph_dur();
                    let dur = if switching { BAR_SWITCH } else { BAR_MORPH };
                    self.w.w = SHELL_SPRING_W * MORPH / dur;
                    self.w.set(w);
                    self.h.w = SHELL_SPRING_W * MORPH / dur;
                    self.h.set(h);
                    self.r.w = SHELL_SPRING_W * MORPH / dur;
                    self.r.set(r);
                }
            } else {
                // Closing: hold the last panel geometry while it collapses into the bar.
                self.bar_open_done = false;
            }
        } else {
            // Leaving Top Bar (or Classic/Notch): forget the module anchor and restore the
            // 400 ms OutQuint island motion contract on the shared w/h/r tweens.
            self.bar_open_done = false;
            self.bar_panel_anchor = None;
            self.bar_switch_dir = 0.0;
            self.bar_switching = false;
            self.bar_anchor_x.jump(self.bar_anchor_x.value());
            self.w.w = SHELL_SPRING_W;
            self.w.set(w);
            self.h.w = SHELL_SPRING_W;
            self.h.set(h);
            self.r.w = SHELL_SPRING_W;
            self.r.set(r);
        }

        self.update_appear
            .set(if cx.cfg.update_bubble && cx.dash.update_count > 0 {
                1.0
            } else {
                0.0
            });

        // Micro-interactions follow the model every frame. Targets are cheap to
        // set, so there is no bookkeeping at the call sites.
        let d = cx.dash;
        self.toggles[0].set(if d.wifi_enabled { 1.0 } else { 0.0 });
        self.toggles[1].set(if d.bt_powered { 1.0 } else { 0.0 });
        self.toggles[2].set(if d.bt_selected().map(|x| x.trusted).unwrap_or(false) {
            1.0
        } else {
            0.0
        });
        self.toggles[3].set(if !d.wifi_enabled && !d.bt_powered {
            1.0
        } else {
            0.0
        });
        self.toggles[4].set(if d.gtk_dark.unwrap_or(false) {
            1.0
        } else {
            0.0
        });
        self.toggles[5].set(if d.audio.mic_muted { 1.0 } else { 0.0 });
        self.toggles[6].set(if d.hypr_anim.unwrap_or(true) {
            1.0
        } else {
            0.0
        });
        self.toggles[7].set(if d.hypr_blur.unwrap_or(true) {
            1.0
        } else {
            0.0
        });
        self.toggles[8].set(if d.hypr_natural_scroll.unwrap_or(false) {
            1.0
        } else {
            0.0
        });
        self.toggles[9].set(if d.hypr_tap_click.unwrap_or(true) {
            1.0
        } else {
            0.0
        });
        self.toggles[10].set(if d.ntp_enabled { 1.0 } else { 0.0 });
        for (i, s) in self.knob_set.iter_mut().enumerate() {
            s.set(if crate::config::toggle_value(cx.cfg, i as u8) {
                1.0
            } else {
                0.0
            });
        }
        self.knob_mute.set(if cx.muted { 1.0 } else { 0.0 });
        if let Some((k, _, _, v)) = d.drag {
            // Under the finger the value must be exact, not eased.
            match k {
                0 => self.sl_bright.jump(v),
                1 => self.sl_vol.jump(v),
                2 => self.sl_gaps.jump(v),
                3 => self.sl_rounding.jump(v),
                4 => self.sl_mic.jump(v),
                5 => self.sl_cursor.jump(v),
                6 => self.sl_active_opacity.jump(v),
                7 => self.sl_inactive_opacity.jump(v),
                8 => self.sl_border.jump(v),
                9 => self.sl_sensitivity.jump(v),
                10 => self.sl_repeat_rate.jump(v),
                _ => self.sl_repeat_delay.jump(v),
            }
        } else {
            self.sl_bright.set(cx.bright.max(0.0));
            self.sl_vol.set(cx.vol);
            self.sl_gaps.set(d.gaps);
            self.sl_rounding.set(d.rounding);
            self.sl_mic.set(d.audio.mic_volume);
            self.sl_cursor.set(d.cursor_size);
            self.sl_active_opacity.set(d.active_opacity);
            self.sl_inactive_opacity.set(d.inactive_opacity);
            self.sl_border.set(d.border_size);
            self.sl_sensitivity.set(d.sensitivity);
            self.sl_repeat_rate.set(d.repeat_rate);
            self.sl_repeat_delay.set(d.repeat_delay);
        }
        self.osd.set(cx.osd_value);
        for (i, s) in self.power.iter_mut().enumerate() {
            s.set(if self.state == St::Power && cx.power_idx == i {
                1.0
            } else {
                0.0
            });
        }

        if !self.primed || self.snap_micro {
            self.primed = true;
            self.snap_micro = false;
            for s in self
                .toggles
                .iter_mut()
                .chain(self.knob_set.iter_mut())
                .chain(self.power.iter_mut())
                .chain(std::iter::once(&mut self.knob_mute))
            {
                let t = s.to;
                s.jump(t);
            }
            for s in [
                &mut self.sl_bright,
                &mut self.sl_vol,
                &mut self.sl_gaps,
                &mut self.sl_rounding,
                &mut self.sl_mic,
                &mut self.sl_cursor,
                &mut self.sl_active_opacity,
                &mut self.sl_inactive_opacity,
                &mut self.sl_border,
                &mut self.sl_sensitivity,
                &mut self.sl_repeat_rate,
                &mut self.sl_repeat_delay,
                &mut self.osd,
            ] {
                let t = s.to;
                s.jump(t);
            }
        }

        // ---- lyrics pill: a new line slides in from below while the old one slides up ----
        let want = if cx.lyrics.has {
            cx.lyrics.line.as_str()
        } else {
            ""
        };
        if want != self.lyr_cur {
            if want.is_empty() {
                // lyrics went away: instant clear
                self.lyr_cur.clear();
                self.lyr_prev.clear();
                self.lyr_y.jump(1.0);
                self.lyr_a.jump(1.0);
            } else {
                self.lyr_prev = std::mem::replace(&mut self.lyr_cur, want.to_string());
                self.lyr_y.jump(0.0);
                self.lyr_y.set(1.0);
                self.lyr_a.jump(0.0);
                self.lyr_a.set(1.0);
            }
        }
        let playing = cx.music.map(|m| m.playing).unwrap_or(false);
        // visualizer: bars wake up in ~120 ms, settle to the paused pattern in ~260 ms
        let want = if playing { 1.0 } else { 0.0 };
        if (self.vis_mix.to - want).abs() > 0.5 {
            self.vis_mix.dur = if playing { 0.12 } else { 0.26 };
            self.vis_mix.set(want);
        }
        self.tray_retarget(cx);
        // gif picker current card: hover grows to 1.03, press shrinks to 0.95
        let hov = cx.hover == Some(Act::GifCard(0));
        self.gif_hover.set(if hov { 1.0 } else { 0.0 });
        self.gif_scale.set(if self.gif_pressed && hov {
            0.95
        } else if hov {
            1.03
        } else {
            1.0
        });
        // wallpaper picker current card: identical feedback
        let whov = cx.hover == Some(Act::WallCard(0));
        self.wall_hover.set(if whov { 1.0 } else { 0.0 });
        self.wall_scale.set(if self.wall_pressed && whov {
            0.95
        } else if whov {
            1.03
        } else {
            1.0
        });
    }

    pub fn set_gif_press(&mut self, pressed: bool) {
        self.gif_pressed = pressed;
    }

    pub fn set_wall_press(&mut self, pressed: bool) {
        self.wall_pressed = pressed;
    }

    /// Menu (or its fade-out) is on screen: the surface must catch clicks everywhere.
    pub fn tray_menu_visible(&self) -> bool {
        self.tray_menu_idx.is_some()
    }

    fn tray_retarget(&mut self, cx: &Ctx) {
        // new bubbles fade + grow in
        self.tray_appear
            .retain(|(s, _)| cx.tray.items.iter().any(|e| &e.service == s));
        for e in &cx.tray.items {
            if !self.tray_appear.iter().any(|(s, _)| *s == e.service) {
                let mut t = Tween::new(0.0, BASE, out_quint);
                t.set(1.0);
                self.tray_appear.push((e.service.clone(), t));
            }
        }
        match cx.tray_hover {
            Some(i) => {
                self.tray_tip_idx = i;
                self.tray_tip.set(1.0);
            }
            None => self.tray_tip.set(0.0),
        }
        match cx.tray.menu_for {
            Some(i) => {
                self.tray_menu_idx = Some(i);
                self.tray_menu_a.set(1.0);
            }
            None => self.tray_menu_a.set(0.0),
        }
        if cx.tray.menu_for.is_none() && self.tray_menu_a.done() {
            self.tray_menu_idx = None;
        }
    }

    /// Transport button press feedback: scale 1.0 -> 0.8 (100 ms) while held, then back.
    pub fn set_press(&mut self, idx: Option<u8>) {
        for i in 0..4u8 {
            self.ctl_scale[i as usize].set(if idx == Some(i) { 0.97 } else { 1.0 });
        }
    }

    /// Bottom edge of the tray bar in logical layout coordinates (the screen projection is
    /// applied by the caller, which needs it in screen rows for the damage band).
    pub fn tray_bottom_rect(&self) -> (f32, f32, f32, f32) {
        match self.tray_bar {
            Some((x, _, w, _)) => (x, 0.0, w, self.tray_bottom),
            None => (0.0, 0.0, 0.0, 0.0),
        }
    }

    pub fn cal_ym(&self) -> (i32, u32) {
        (self.cal_year, self.cal_mon)
    }

    pub fn set_cal_ym(&mut self, y: i32, m: u32) {
        self.cal_year = y;
        self.cal_mon = m;
    }

    /// Displayed (animated) editor scroll, for mouse hit-testing.
    pub fn note_scroll_value(&self) -> f32 {
        self.note_scroll_a.value()
    }

    pub fn jump_note_scroll(&mut self) {
        self.note_scroll_a.jump(0.0);
    }

    pub fn snap_note_scroll(&mut self) {
        self.note_scroll_a.jump(0.0);
        self.left_scroll = 0.0;
        self.left_scroll_a.jump(0.0);
    }

    pub fn step(&mut self, dt: f32) {
        self.trans = (self.trans + dt).min(MORPH);
        self.w.step(dt);
        self.h.step(dt);
        self.r.step(dt);
        self.pulse.step(dt);
        self.update_appear.step(dt);
        for s in self
            .toggles
            .iter_mut()
            .chain(self.knob_set.iter_mut())
            .chain(self.power.iter_mut())
            .chain(std::iter::once(&mut self.knob_mute))
        {
            s.step(dt);
        }
        self.sl_bright.step(dt);
        self.sl_vol.step(dt);
        self.sl_gaps.step(dt);
        self.sl_rounding.step(dt);
        self.sl_mic.step(dt);
        self.sl_cursor.step(dt);
        self.sl_active_opacity.step(dt);
        self.sl_inactive_opacity.step(dt);
        self.sl_border.step(dt);
        self.sl_sensitivity.step(dt);
        self.sl_repeat_rate.step(dt);
        self.sl_repeat_delay.step(dt);
        self.osd.step(dt);
        self.bar_ws_switch.step(dt);
        self.bar_anchor_x.step(dt);
        self.preset_t.step(dt);
        self.floating_t.step(dt);
        self.preset_in.step(dt);
        self.preset_exit.step(dt);
        self.notch_t.step(dt);
        self.notif_scroll_a.step(dt);
        self.dash_scroll_a.step(dt);
        self.cal_x.step(dt);
        self.note_reveal.step(dt);
        self.note_scroll_a.step(dt);
        self.left_scroll_a.step(dt);
        self.lyr_y.step(dt);
        self.lyr_a.step(dt);
        self.vis_mix.step(dt);
        self.gif_scale.step(dt);
        self.gif_hover.step(dt);
        self.wall_scale.step(dt);
        self.wall_hover.step(dt);
        self.tray_tip.step(dt);
        self.tray_menu_a.step(dt);
        for (_, t) in self.tray_appear.iter_mut() {
            t.step(dt);
        }
        for t in self.ctl_scale.iter_mut() {
            t.step(dt);
        }
        // QML unmounts the note card ~190 ms after the close animation
        if !self.note_open && self.note_reveal.done() {
            self.note_mounted = false;
        }
    }

    /// Current island / dropdown panel rect. In the Top Bar layout the panel lives on the
    /// separate panel surface whose local y=0 is the bar's bottom edge, so its local rect starts
    /// at `BAR_GAP` and is centred on `surf_w` (the panel surface's full output width).
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        self.bar_panel_rect_for(self.surf_w)
    }

    /// True while the Top Bar dropdown is the Start menu (open, or collapsing while closing):
    /// its panel is docked flush to the screen's left edge with no left shoulder/bottom curve.
    pub fn bar_panel_left_flush(&self) -> bool {
        self.bar_mode
            && (self.state == St::AppLauncher
                || (self.bar_closing && self.prev_state == St::AppLauncher))
    }

    /// True while the Top Bar dropdown is Settings (open, or collapsing while closing): its
    /// panel is docked flush to the screen's right edge with no right shoulder/bottom curve.
    pub fn bar_panel_right_flush(&self) -> bool {
        self.bar_mode
            && (self.state == St::Settings || (self.bar_closing && self.prev_state == St::Settings))
    }

    pub fn bar_panel_rect_for(&self, surf_w: f32) -> (f32, f32, f32, f32) {
        let w = self.w.value().max(0.0);
        let (x, y) = if self.bar_mode {
            if self.bar_panel_left_flush() {
                // Start menu: completely flush against the left screen edge.
                (0.0, crate::appearance::BAR_GAP)
            } else if self.bar_panel_right_flush() {
                // Settings: completely flush against the right screen edge.
                ((surf_w - w).max(0.0), crate::appearance::BAR_GAP)
            } else {
                let hcur = self.h.value().max(0.0);
                let fx = crate::appearance::bar_shoulder(w, hcur).0;
                let room = ((surf_w - w) / 2.0).max(0.0);
                let margin = (8.0 + fx).min(room).max(0.0);
                let x = match self.bar_panel_anchor {
                    Some(_) => (self.bar_anchor_x.value() - w / 2.0)
                        .clamp(margin, (surf_w - w - margin).max(margin)),
                    None => (surf_w - w) / 2.0,
                };
                (x, crate::appearance::BAR_GAP)
            }
        } else {
            // Classic / Notch: always centred, never anchored to a Top Bar module. Classic's
            // 5 px float lives here (not in the layer margin) and eases out during the morph.
            let classic = self.preset_look().0.clamp(0.0, 1.0);
            (
                (surf_w - w) / 2.0,
                appearance::Appearance::Classic.top_offset() * classic,
            )
        };
        // whole-pixel edges (no blurry border) once the animation settles
        if self.morphing() || (self.bar_mode && !self.bar_anchor_x.done()) {
            (x, y, w, self.h.value().max(0.0))
        } else {
            let (w, h) = (w.round(), self.h.value().max(0.0).round());
            let x = if self.bar_mode { x.round() } else { x.round() };
            (x, y.round(), w, h)
        }
    }

    // ---------- render ----------

    pub fn render(&mut self, pm: &mut Pixmap, cx: &Ctx) -> Vec<Hit> {
        let (ax, ay, aw, ah) = self.rect();

        // Content is laid out in the *animating* panel rect and scales about that content rect's
        // centre, so positions follow the morph.
        let r = self.r.value().max(0.0);
        let th = cx.theme;
        // The appearance projection (Notch: 1:1 about the top centre) is one scene transform:
        // layout keeps its logical coordinates and the renderer draws the panel, its content,
        // bubbles and tray through it.
        let preset = cx.cfg.appearance;
        set_scene_scale(crate::appearance::scale(preset), self.surf_w / 2.0, 0.0);
        let (classic, curved) = self.preset_look();
        let classic = classic.clamp(0.0, 1.0);
        let curved = curved.clamp(0.0, 1.0);
        // Weight of the attached black panel (Notch / Curved Notch); Classic has none.
        let notch_panel = (1.0 - classic).clamp(0.0, 1.0);

        // QML: the island is transparent in calendar mode (the cards draw their own surfaces).
        // The Notch keeps its shared black panel in every state, including the calendar; the
        // panel fades in/out across the Classic <-> Notch morph.
        if !self.snapshot_only && (self.state != St::OmniCalendar || notch_panel > 0.002) {
            let alpha = if self.state == St::OmniCalendar {
                notch_panel
            } else {
                1.0
            };
            crate::appearance::draw_morph_surface(
                pm, ax, ay, aw, ah, r, classic, curved, th.c[0], alpha,
            );
        }

        self.timer_bubble = None;
        self.update_bubble = None;

        let out_first = z_rank(self.prev_state) < z_rank(self.state);
        let mut hits = self.draw_content_pair(pm, cx, ax, ay, aw, ah, out_first);

        // clip everything to the island shape (the notch panel is top-attached with rounded
        // bottom corners only)
        self.mask.clear();
        if let Some(p) = crate::appearance::morph_clip_path(ax, ay, aw, ah, r, classic, curved) {
            self.mask.fill_path(&p, FillRule::Winding, true, tf());
        }
        // only the island's bbox needs the mask multiply: nothing is drawn outside it before
        // this point (the bubbles and tray are drawn after, unclipped). The mask is rendered
        // through the same projection as the tint, and both helpers work in pixmap (device)
        // pixels, so the projected rect goes through gscale(). A Curved Notch panel flares
        // outside its rect at the top edge, so the box grows by the flare on each side.
        let flare = crate::appearance::shoulder(aw, ah).0 * curved;
        let (sx, sy, sw, sh) =
            crate::appearance::to_screen_rect(preset, (ax, ay, aw, ah), self.surf_w);
        let gs = gscale();
        apply_mask_rect(
            pm,
            &self.mask,
            (sx - flare) * gs,
            sy * gs,
            (sx + sw + flare) * gs,
            (sy + sh) * gs,
        );
        // the mask used to cover the whole surface and wipe anything drawn outside the island
        // (an outgoing tall panel keeps drawing at its own y offsets while the pill collapses)
        clear_outside_rect(
            pm,
            (sx - flare) * gs,
            sy * gs,
            (sx + sw + flare) * gs,
            (sy + sh) * gs,
        );

        // Left-side update bubble: drawn unclipped after the mask so it floats outside the
        // island; the tray bar shifts left to make room.
        let u_appear = self.update_appear.value();
        if u_appear > 0.002 {
            let (bx, by) = (ax - 10.0 - 32.0, ay + ah / 2.0 - 16.0);
            draw_update_bubble(pm, cx, bx, by, u_appear, &mut hits);
            self.update_bubble = Some((bx, by, 32.0, 32.0));
        }

        let notch_w = notch_panel;
        let in_notch = notch_w > 0.5;

        // Keep a timer inside a tall Notch panel; on a resting pill it floats outside like it does
        // in Classic.
        if cx.timer.has_session()
            && !matches!(
                self.state,
                St::TimerSetup | St::TimerCompact | St::TimerExpanded
            )
        {
            // Inside position (tall notch panel / resting notch) and floating position (Classic),
            // blended by the appearance look so the bubble slides in/out during the morph.
            let notch_pos = if ah <= crate::appearance::NOTCH_H + 1e-3 {
                (ax + aw + 10.0, ay + ah / 2.0 - appearance::BUBBLE / 2.0)
            } else {
                crate::appearance::timer_pos(ax, ay, aw, ah)
            };
            let classic_pos = (ax + aw + 10.0, ay + ah / 2.0 - appearance::BUBBLE / 2.0);
            let (bx, by) = (
                classic_pos.0 + (notch_pos.0 - classic_pos.0) * notch_w,
                classic_pos.1 + (notch_pos.1 - classic_pos.1) * notch_w,
            );
            draw_timer_bubble(pm, cx, bx, by);
            self.timer_bubble = Some((bx, by, appearance::BUBBLE, appearance::BUBBLE));
            let hit = Hit {
                x: bx,
                y: by,
                w: appearance::BUBBLE,
                h: appearance::BUBBLE,
                act: Act::TimerExpand,
            };
            if in_notch {
                // It is drawn in the panel's content area; let its click win over a panel-wide hit.
                hits.insert(0, hit);
            } else {
                hits.push(hit);
            }
        }

        // system tray: bubbles pinned to the island's left edge (follows the animating island)
        self.tray_bar = None;
        self.tray_bottom = 0.0;
        if !cx.tray.items.is_empty() {
            let appear: Vec<f32> = cx
                .tray
                .items
                .iter()
                .map(|e| {
                    self.tray_appear
                        .iter()
                        .find(|(s, _)| *s == e.service)
                        .map(|(_, t)| t.value())
                        .unwrap_or(1.0)
                })
                .collect();
            // Both presets hang the bar 10 px off the island's left edge. The resting notch is
            // the same height as Classic's pill, so the same gap centres a 32 px bubble in it.
            let hug = if self.update_bubble.is_some() {
                10.0 + appearance::BUBBLE + 8.0
            } else {
                10.0
            };
            let p = tray_ui::TrayParams {
                right: ax - hug,
                cy: ay + ah / 2.0,
                appear: &appear,
                tip_a: self.tray_tip.value(),
                tip_idx: self.tray_tip_idx,
                menu_a: self.tray_menu_a.value(),
                menu_idx: self.tray_menu_idx,
                surf_w: self.surf_w,
                bar_attached: false,
            };
            let out = tray_ui::draw(pm, cx, &p, &mut hits);
            self.tray_bar = out.bar;
            self.tray_bottom = out.bottom;
        }
        if self.tray_menu_idx.is_some() {
            // click anywhere else closes the menu
            hits.push(Hit {
                x: 0.0,
                y: 0.0,
                w: self.surf_w,
                h: self.surf_h,
                act: Act::TrayMenuClose,
            });
        }
        // Appearance transition wipes: before a Top Bar swap the outgoing island retracts into
        // the top edge; after it the incoming island unfolds back down from that edge with a
        // soft leading edge (no hard-cut glyphs, one continuous gesture at the top edge).
        let reveal = self.preset_in.value();
        let exit = self.preset_exit.value();
        if reveal < 0.999 || exit > 0.001 {
            let bottom = (ay + ah)
                .max(self.timer_bubble.map(|b| b.1 + b.3).unwrap_or(0.0))
                .max(self.update_bubble.map(|b| b.1 + b.3).unwrap_or(0.0))
                .max(self.tray_bottom)
                .max(0.0)
                + 4.0;
            if exit > 0.001 {
                reveal_rows_from_top(pm, bottom * (1.0 - exit).max(0.0), 14.0);
            }
            if reveal < 0.999 {
                reveal_rows_from_top(pm, bottom * reveal, 16.0);
            }
        }
        reset_scene_scale();
        hits
    }

    /// Top Bar bar surface: the persistent full-width strip, its modules and tray bubbles.
    /// Hits are in bar-surface coordinates (x = screen x, y = screen y from 0 to BAR_H).
    pub fn render_bar_strip(&mut self, pm: &mut Pixmap, cx: &Ctx) -> Vec<Hit> {
        let bar_h = cx.cfg.bar_height.clamp(28.0, 56.0);
        let mut hits = Vec::new();
        let lyrics_anim = (
            self.lyr_y.value(),
            self.lyr_a.value(),
            self.lyr_prev.as_str(),
        );
        let ws_anim = (
            self.bar_ws_prev,
            self.bar_ws_active,
            self.bar_ws_switch.value(),
        );
        // A collapsing dropdown is still on screen, so keep its module lit until the shell has
        // finished retracting; flipping the active highlight off on frame 0 makes the close read
        // as two separate events.
        let bar_state = if self.bar_mode
            && !bar_panel_state(self.state)
            && bar_panel_state(self.prev_state)
            && self.trans < self.morph_dur()
        {
            self.prev_state
        } else {
            self.state
        };
        let layout = crate::bar_ui::draw_bar(
            pm,
            cx,
            self.surf_w,
            bar_state,
            self.bar_controls_brightness,
            self.bar_floating(),
            !self.snapshot_only,
            lyrics_anim,
            ws_anim,
            &mut hits,
        );
        self.bar_layout = layout;
        self.tray_right = layout.tray_right;
        self.tray_bar = None;
        self.tray_bottom = 0.0;
        if !cx.tray.items.is_empty() {
            let appear: Vec<f32> = cx
                .tray
                .items
                .iter()
                .map(|e| {
                    self.tray_appear
                        .iter()
                        .find(|(s, _)| *s == e.service)
                        .map(|(_, t)| t.value())
                        .unwrap_or(1.0)
                })
                .collect();
            let p = tray_ui::TrayParams {
                right: layout.tray_right,
                cy: bar_h / 2.0,
                appear: &appear,
                tip_a: self.tray_tip.value(),
                tip_idx: self.tray_tip_idx,
                menu_a: self.tray_menu_a.value(),
                menu_idx: self.tray_menu_idx,
                surf_w: self.surf_w,
                bar_attached: false,
            };
            let out = tray_ui::draw_bubbles(pm, cx, &p, &mut hits);
            self.tray_bar = out.bar;
            self.tray_bottom = out.bottom;
        }
        // Top Bar appearance transition wipes: the outgoing strip retracts into the top edge,
        // the incoming one unfolds downward from it (top rows first, soft bottom edge).
        let exit = self.preset_exit.value();
        let reveal = self.preset_in.value();
        if exit > 0.001 || reveal < 0.999 {
            let h = bar_h + 2.0;
            if exit > 0.001 {
                reveal_rows_from_top(pm, h * (1.0 - exit).max(0.0), 10.0);
            }
            if reveal < 0.999 {
                reveal_rows_from_top(pm, h * reveal, 10.0);
            }
        }
        self.draw_notch_morph(pm, bar_h);
        hits
    }

    /// Top Bar panel surface: the dropdown panel (400 ms OutQuint morph + content cross-fade)
    /// and the tray tooltip/menu, all in panel-surface local coordinates (y=0 is the bar bottom).
    pub fn render_bar_panel(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        surf_w: f32,
        _surf_h: f32,
    ) -> Vec<Hit> {
        use crate::appearance::{BAR_PANEL_RADIUS, NOTCH_BG};
        let mut hits = Vec::new();
        let (ax, ay, aw, ah) = self.bar_panel_rect_for(surf_w);
        let r = self.r.value().max(0.0).min(BAR_PANEL_RADIUS);

        let cur_panel = bar_panel_state(self.state);
        let prev_panel = bar_panel_state(self.prev_state) && self.trans < self.morph_dur();
        let closing = !cur_panel && prev_panel;
        let presence = if cur_panel {
            if prev_panel {
                1.0
            } else {
                self.content_anim().0
            }
        } else if prev_panel {
            // Exactly the alpha the collapsing content is drawn with (1 for a settled panel, the
            // in-flight value when a close interrupts an open/switch), so shell and content move
            // as one and a reversal keeps the current height.
            self.outgoing_anim().0
        } else {
            0.0
        };
        // Notch unfold/collapse: the attached tab grows downward from the bar edge to reveal
        // the content and retracts back up into the bar on close. The shell stays opaque on
        // close while the content dissolves and settles toward the bar edge with it.
        let presence = presence.clamp(0.0, 1.0);
        let bg_a = if closing { 1.0 } else { presence };
        let reveal_h = ah * presence;
        if presence > 0.002 && reveal_h > 0.5 {
            let flush_left = self.bar_panel_left_flush();
            let flush_right = self.bar_panel_right_flush();
            let shape = if flush_left {
                crate::appearance::bar_popup_path_left_flush(ax, ay, aw, reveal_h, r)
            } else if flush_right {
                crate::appearance::bar_popup_path_right_flush(ax, ay, aw, reveal_h, r)
            } else {
                crate::appearance::bar_popup_path(ax, ay, aw, reveal_h, r)
            };
            let flare = crate::appearance::bar_shoulder(aw, ah).0;
            let (bx0, bx1) = if flush_left {
                (ax, ax + aw + flare)
            } else if flush_right {
                (ax - flare, ax + aw)
            } else {
                (ax - flare, ax + aw + flare)
            };
            if let Some(p) = &shape {
                let mut paint = Paint::default();
                paint.set_color(rgba(NOTCH_BG, bg_a));
                paint.anti_alias = true;
                pm.fill_path(p, &paint, FillRule::Winding, tf(), None);
            }
            let out_first = z_rank(self.prev_state) < z_rank(self.state);
            let phits = self.draw_content_pair(pm, cx, ax, ay, aw, ah, out_first);
            hits.extend(phits);
            // While the shell is still unfolding or retracting, dissolve the content into the
            // panel colour along the moving bottom edge so the clip mask never guillotines a
            // row of glyphs at full opacity.
            if reveal_h < ah - 0.5 {
                let feather = 20.0_f32.min(reveal_h * 0.45);
                if feather > 0.5 {
                    draw_edge_feather(pm, ax, ay + reveal_h - feather, aw, feather);
                }
            }
            self.mask.clear();
            if let Some(p) = &shape {
                self.mask.fill_path(p, FillRule::Winding, true, tf());
            }
            let gs = gscale();
            apply_mask_rect(pm, &self.mask, bx0 * gs, ay * gs, bx1 * gs, (ay + ah) * gs);
            clear_outside_rect(pm, bx0 * gs, ay * gs, bx1 * gs, (ay + ah) * gs);
        }

        // Tray tooltip/menu: draw with `cy` shifted so their screen coordinates map into this
        // surface's local space (screen y = BAR_H + local y).
        self.tray_popup_bottom = 0.0;
        self.tray_menu_rect = None;
        if !cx.tray.items.is_empty()
            && (self.tray_tip.value() > 0.01 || self.tray_menu_a.value() > 0.01)
        {
            let p = tray_ui::TrayParams {
                right: self.tray_right,
                cy: -18.0,
                appear: &[],
                tip_a: self.tray_tip.value(),
                tip_idx: self.tray_tip_idx,
                menu_a: self.tray_menu_a.value(),
                menu_idx: self.tray_menu_idx,
                surf_w,
                bar_attached: true,
            };
            let out = tray_ui::draw_popups(pm, cx, &p, &mut hits);
            self.tray_popup_bottom = out.bottom;
            self.tray_menu_rect = out.menu;
        }
        // Leaving the Top Bar with a panel/popup open: retract them upward with the bar.
        let exit = self.preset_exit.value();
        if exit > 0.001 {
            let bottom = (ay + ah).max(self.tray_popup_bottom) + 4.0;
            reveal_rows_from_top(pm, bottom * (1.0 - exit).max(0.0), 10.0);
        }
        hits
    }

    fn draw_content_pair(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ax: f32,
        ay: f32,
        aw: f32,
        ah: f32,
        out_first: bool,
    ) -> Vec<Hit> {
        let mut hits = Vec::new();
        if out_first {
            self.draw_outgoing(pm, cx, ax, ay, aw, ah);
            self.draw_incoming(pm, cx, ax, ay, aw, ah, &mut hits);
        } else {
            self.draw_incoming(pm, cx, ax, ay, aw, ah, &mut hits);
            self.draw_outgoing(pm, cx, ax, ay, aw, ah);
        }
        hits
    }

    /// The state that is leaving: same 400 ms OutQuint fade, shrinking back
    /// toward its inactive scale while the incoming content grows out of it.
    fn draw_outgoing(&mut self, pm: &mut Pixmap, cx: &Ctx, ax: f32, ay: f32, aw: f32, ah: f32) {
        if self.trans >= self.morph_dur() || self.prev_state == self.state {
            return;
        }
        let st = self.prev_state;
        // The Top Bar draws resting states in its modules, never inside the dropdown panel.
        if cx.cfg.appearance.is_bar() && !bar_panel_state(st) {
            return;
        }
        // Top Bar collapse is driven by `outgoing_anim()`: the shell retracts into the bar
        // and the content dissolves/settles toward the bar edge with it.
        let (a_out, s_out) = self.outgoing_anim();
        if a_out <= 0.002 {
            return;
        }
        let (mut x, y, w, h) = self.state_content_rect(cx, st, ax, ay, aw, ah);
        if let Some((e, dir)) = self.bar_switch_slide() {
            x -= dir * 12.0 * e;
        }
        let oy = if cx.cfg.appearance.is_bar() && bar_panel_state(st) {
            // Attached dropdowns scale from the bar join, so content recedes up into the bar.
            ay
        } else {
            y + content_origin_y(st, h)
        };
        set_content_scale(s_out, x + w / 2.0, oy);
        let mut discard = Vec::new();
        let cur = self.state;
        self.state = st;
        self.draw_state(pm, cx, ax, ay, aw, ah, x, y, w, h, a_out, &mut discard);
        self.state = cur;
        reset_content_scale();
    }

    fn draw_incoming(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ax: f32,
        ay: f32,
        aw: f32,
        ah: f32,
        hits: &mut Vec<Hit>,
    ) {
        let (a_in, s_in) = self.content_anim();
        if cx.cfg.appearance.is_bar() && !bar_panel_state(self.state) {
            return;
        }
        let (mut x, y, w, h) = self.state_content_rect(cx, self.state, ax, ay, aw, ah);
        // Incoming content rises a few pixels into place; a mid-flight reversal keeps the
        // currently visible content continuous (no pop when the rise restarts).
        let rise = CONTENT_RISE * (1.0 - self.incoming_e()) * (1.0 - self.in_a0);
        let y = y + rise;
        if let Some((e, dir)) = self.bar_switch_slide() {
            x += dir * 18.0 * (1.0 - e);
        }
        let oy = if cx.cfg.appearance.is_bar() && bar_panel_state(self.state) {
            ay
        } else {
            y + content_origin_y(self.state, h)
        };
        set_content_scale(s_in, x + w / 2.0, oy);
        self.draw_state(pm, cx, ax, ay, aw, ah, x, y, w, h, a_in, hits);
        reset_content_scale();
    }

    /// `ax, ay, aw, ah` is the panel (animating) and `x, y, w, h` the content box inside it. They
    /// differ in the Notch, where an expanded panel is padded: a pill that is *not* a padded card
    /// (the visualizer) is as tall as its own layout and must not be squeezed into that inset,
    /// which at the pill's own height leaves no room at all.
    #[allow(clippy::too_many_arguments)]
    fn draw_state(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ax: f32,
        ay: f32,
        aw: f32,
        ah: f32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        match self.state {
            St::Idle => {
                let t = idle_clock_text(cx);
                // The notch is the clock pill: the same time, in the same style, side by side.
                ui::centered(
                    pm,
                    cx.fonts,
                    &ui::CLOCK,
                    x + w / 2.0,
                    y + h / 2.0,
                    cx.theme.c[15],
                    a,
                    &t,
                );
                hits.push(Hit {
                    x,
                    y,
                    w,
                    h,
                    act: Act::OpenDashboard,
                });
            }
            St::Omni => {
                self.draw_omni(pm, cx, x, y, w, a, hits);
                hits.push(Hit {
                    x,
                    y,
                    w,
                    h,
                    act: Act::OpenDashboard,
                });
            }
            St::WorkspaceOsd => self.draw_ws_osd(pm, cx, x, y, w, h, a),
            St::OmniCalendar => {
                let p = cal_ui::CalParams {
                    ix: x,
                    iy: y,
                    iw: w,
                    ih: h,
                    a,
                    year: self.cal_year,
                    mon: self.cal_mon,
                    cal_x: self.cal_x.value(),
                    reveal: self.note_reveal.value(),
                    note_mounted: self.note_mounted,
                    note_scroll: self.note_scroll_a.value(),
                    left_scroll: self.left_scroll_a.value(),
                };
                let out = cal_ui::draw(pm, cx, &p, hits);
                self.left_max = out.left_max;
                self.left_rect = out.left_rect;
                self.note_view = out.note_view;
            }
            St::NotificationPill => self.draw_pill(pm, cx, x, y, w, a, hits),
            St::NotificationExpanded => self.draw_expanded(pm, cx, x, y, a, hits),
            St::OmniExpanded | St::MusicExpanded => self.draw_player(pm, cx, x, y, w, a, hits),
            St::Osd => self.draw_osd(pm, cx, x, y, w, h, a),
            St::Dashboard => self.draw_dashboard(pm, cx, x, y, w, a, hits),
            St::Settings => self.draw_settings(pm, cx, x, y, w, h, a, hits),
            St::TimerSetup => self.draw_timer_setup(pm, cx, x, y, w, a, hits),
            St::TimerCompact => self.draw_timer_compact(pm, cx, x, y, w, a, hits),
            St::TimerExpanded => self.draw_timer_expanded(pm, cx, x, y, w, a, hits),
            St::Power => self.draw_power(pm, cx, x, y, w, a, hits),
            St::Updates => self.draw_updates(pm, cx, x, y, w, a, hits),
            St::AppLauncher => {
                if cx.cfg.appearance.is_bar() {
                    crate::start_ui::draw(pm, cx, x, y, w, h, a, hits);
                } else {
                    self.draw_launcher(pm, cx, x, y, w, a, hits);
                }
            }
            St::Wallpaper => crate::wallpaper_ui::draw(
                pm,
                cx,
                x,
                y,
                w,
                h,
                a,
                self.wall_scale.value(),
                self.wall_hover.value(),
                hits,
            ),
            St::GifPicker => gif_ui::draw(
                pm,
                cx,
                x,
                y,
                w,
                h,
                a,
                self.gif_scale.value(),
                self.gif_hover.value(),
                hits,
            ),
            St::MusicCompact => self.draw_music_compact(pm, cx, x, y, w, a, hits),
            St::Visualizer => self.draw_visualizer_pill(pm, cx, ax, ay, aw, ah, a, hits),
            St::Lyrics => self.draw_lyrics(pm, cx, x, y, w, h, a, hits),
            St::Notifications => self.draw_center(pm, cx, x, y, h, a, hits),
            St::BarVolume => self.draw_bar_volume(pm, cx, x, y, w, h, a, hits),
            St::BarBattery => self.draw_bar_battery(pm, cx, x, y, w, h, a),
            St::BarNotifs => self.draw_bar_notifs(pm, cx, x, y, w, h, a, hits),
        }
    }

    fn bold(
        pm: &mut Pixmap,
        cx: &Ctx,
        px: f32,
        x: f32,
        cy: f32,
        col: [u8; 3],
        a: f32,
        s: &str,
    ) -> f32 {
        let w = draw_text(pm, &cx.fonts.bold, px, x, cy, col, a, s);
        if cx.fonts.fake_bold {
            draw_text(pm, &cx.fonts.bold, px, x + 0.4, cy, col, a, s);
        }
        w
    }

    fn draw_omni(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let (ws, clock, batt, media, _total) = Self::omni_parts(cx);
        let cy = iy + 20.0;
        // measured content row (groups 16 px apart), centered in the pill
        let mut g = vec![ui::width(cx.fonts, &ui::WORKSPACE, &ws)];
        if let Some((_, mw)) = &media {
            g.push(*mw);
        }
        g.push(ui::width(cx.fonts, &ui::CLOCK, &clock));
        if let Some(b) = &batt {
            g.push(20.0 + 5.0 + ui::width(cx.fonts, &ui::TRACK_TITLE, b));
        }
        let content = g.iter().sum::<f32>() + 16.0 * (g.len() as f32 - 1.0);
        let mut x = ix + (iw - content) / 2.0;

        x += ui::draw(pm, cx.fonts, &ui::WORKSPACE, x, cy, th.c[15], a, &ws);
        x += 16.0;

        if let (Some((title, mw)), Some(_)) = (media, cx.music) {
            draw_art(pm, cx.art, x, cy - 14.0, 28.0, 7.0, a, th.c[8]);
            let tw = ui::draw(
                pm,
                cx.fonts,
                &ui::TRACK_TITLE,
                x + 28.0 + 8.0,
                cy,
                th.c[15],
                a,
                &title,
            );
            let vx = x + 28.0 + 8.0 + tw + 8.0 + 13.5;
            draw_visualizer(
                pm,
                vx,
                cy,
                cx.vis_phase,
                self.vis_mix.value(),
                true,
                a,
                th.c[5],
                th.c[8],
                32.0,
            );
            hits.push(Hit {
                x: x - 6.0,
                y: iy,
                w: mw + 12.0,
                h: 40.0,
                act: Act::MediaToggle,
            });
            x += mw + 16.0;
        }

        let cw = ui::draw(pm, cx.fonts, &ui::CLOCK, x, cy, th.c[15], a, &clock);
        hits.push(Hit {
            x: x - 6.0,
            y: iy,
            w: cw + 12.0,
            h: 40.0,
            act: Act::ToggleCalendar,
        });
        x += cw;

        if let (Some(b), Some(txt)) = (cx.batt, batt) {
            x += 16.0;
            let low = b.pct <= 20 && !b.charging;
            let col = if low { th.c[1] } else { th.c[15] };
            draw_battery(pm, x, cy, b.pct, b.charging, col, a);
            x += 20.0 + 5.0;
            ui::draw(pm, cx.fonts, &ui::TRACK_TITLE, x, cy, col, a, &txt);
        }
    }

    fn draw_lyrics(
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

    fn draw_music_compact(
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
    fn draw_visualizer_pill(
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

    fn draw_player(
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

    fn draw_ws_osd(&self, pm: &mut Pixmap, cx: &Ctx, ix: f32, iy: f32, iw: f32, ih: f32, a: f32) {
        let th = cx.theme;
        let label = format!("Workspace {}", cx.ws_name);
        let dots: f32 = cx
            .ws_ids
            .iter()
            .map(|id| if *id == cx.ws_active { 22.0 } else { 8.0 })
            .sum::<f32>()
            + 6.0 * (cx.ws_ids.len().saturating_sub(1)) as f32;
        let lw = ui::width(cx.fonts, &ui::WORKSPACE, &label);
        let total = dots + 14.0 + lw;
        let mut x = ix + (iw - total) / 2.0;
        let cy = iy + ih / 2.0;
        for id in cx.ws_ids {
            let active = *id == cx.ws_active;
            let dw = if active { 22.0 } else { 8.0 };
            let col = if active { th.c[15] } else { th.c[8] };
            fill_rrect(pm, x, cy - 4.0, dw, 8.0, 4.0, rgba(col, a));
            x += dw + 6.0;
        }
        x += 14.0 - 6.0;
        ui::draw(pm, cx.fonts, &ui::WORKSPACE, x, cy, th.c[15], a, &label);
    }

    fn draw_pill(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let Some(n) = cx.latest else { return };
        let th = cx.theme;
        let row_w = pill_width(cx) - 36.0;
        let left = ix + (iw - row_w) / 2.0;
        let cy = iy + 25.0;
        fill_circle(pm, left + 15.0, cy, 15.0, rgba(th.c[4], 0.18 * a));
        bell(pm, left + 15.0, cy - 1.0, 1.0, rgba(th.c[4], a));
        let tx = left + 42.0;
        let tw = row_w - 42.0;
        let app = if n.app.is_empty() {
            "Notification"
        } else {
            n.app.as_str()
        };
        let app = elide(&cx.fonts.bold, 11.0, app, tw);
        let prim = elide(&cx.fonts.bold, 14.0, primary_text(n), tw);
        Self::bold(pm, cx, 11.0, tx, cy - 9.0, th.c[8], a, &app);
        Self::bold(pm, cx, 14.0, tx, cy + 8.0, th.c[15], a, &prim);
        hits.push(Hit {
            x: ix,
            y: iy,
            w: iw,
            h: 50.0,
            act: Act::NotifPill,
        });
    }

    fn draw_expanded(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let Some(n) = cx.latest else { return };
        let th = cx.theme;
        let lay = exp_layout(cx, n);
        let x0 = ix + 22.0;
        let inner_w = CENTER_W - 44.0;
        let cy = iy + 22.0 + 15.0;
        fill_circle(pm, x0 + 15.0, cy, 15.0, rgba(th.c[4], 0.18 * a));
        bell(pm, x0 + 15.0, cy - 1.0, 1.0, rgba(th.c[4], a));
        let app = if n.app.is_empty() {
            "Notification"
        } else {
            n.app.as_str()
        };
        let app = elide(&cx.fonts.bold, 12.0, app, inner_w - 80.0);
        Self::bold(pm, cx, 12.0, x0 + 40.0, cy, th.c[8], a, &app);
        // close button
        let bx = x0 + inner_w - 13.0;
        draw_x(pm, bx, cy, 4.0, rgba(th.c[8], a));
        hits.push(Hit {
            x: bx - 15.0,
            y: cy - 15.0,
            w: 30.0,
            h: 30.0,
            act: Act::Dismiss(n.id),
        });

        let mut y = iy + 22.0 + 30.0 + 10.0 + 10.0;
        for l in &lay.title {
            Self::bold(pm, cx, 16.0, x0, y, th.c[15], a, l);
            y += 20.0;
        }
        if !lay.body.is_empty() {
            y += 10.0 - 4.0;
            for l in &lay.body {
                draw_text(pm, &cx.fonts.regular, 13.0, x0, y, th.c[15], a * 0.78, l);
                y += 17.0;
            }
        }
        hits.push(Hit {
            x: ix,
            y: iy,
            w: CENTER_W,
            h: lay.h,
            act: Act::NotifPill,
        });
    }

    fn draw_center(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        ih: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let n = cx.notifs.len();
        let list_top = iy + HEADER_H;
        let view_h = (ih - HEADER_H - 16.0).max(0.0);
        let content_h = list_height(cx);
        let max_scroll = (content_h - view_h).max(0.0);
        self.notif_scroll = self.notif_scroll.clamp(0.0, max_scroll);
        self.notif_scroll_a.set(self.notif_scroll);
        let scroll = self.notif_scroll_a.value().clamp(0.0, max_scroll);

        if n == 0 {
            let mx = ix + CENTER_W / 2.0;
            let my = iy + HEADER_H + (ih - HEADER_H) / 2.0;
            bell(pm, mx, my - 30.0, 2.4, rgba(th.c[8], 0.75 * a));
            text_centered(
                pm,
                &cx.fonts.bold,
                16.0,
                mx,
                my + 18.0,
                th.c[15],
                a,
                "No notifications",
            );
            text_centered(
                pm,
                &cx.fonts.regular,
                12.0,
                mx,
                my + 40.0,
                th.c[8],
                a,
                "You're all caught up!",
            );
        } else {
            let card_x = ix + 16.0;
            let card_w = CENTER_W - 32.0;
            let mut y = list_top - scroll;
            // newest first would differ from original (oldest first); keep original order
            for note in cx.notifs {
                let ch = card_height(cx, note);
                if y + ch > iy && y < iy + ih {
                    draw_card(pm, cx, note, card_x, y, card_w, a);
                    if y > iy + HEADER_H - 20.0 && y + ch < iy + ih {
                        let bx = card_x + card_w - 14.0 - 13.0;
                        let by = y + 14.0 + 16.0;
                        hits.push(Hit {
                            x: bx - 13.0,
                            y: by - 13.0,
                            w: 26.0,
                            h: 26.0,
                            act: Act::Dismiss(note.id),
                        });
                    }
                }
                y += ch + 10.0;
            }
        }

        // header drawn last so scrolled cards slide under it
        // cover for scrolled cards: must fade with the content (alpha `a`), else it stays opaque
        // over the incoming state and pops off when the outgoing content ends
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, ix, iy, CENTER_W, HEADER_H, rgba(cover, a));
        let title = if n > 0 {
            format!("Notifications ({n})")
        } else {
            "Notifications".to_string()
        };
        Self::bold(
            pm,
            cx,
            18.0,
            ix + 16.0,
            iy + 16.0 + 12.0,
            th.c[15],
            a,
            &title,
        );
        if n > 0 {
            let lbl = "Clear All";
            let lw = text_width(&cx.fonts.regular, 12.0, lbl);
            let lx = ix + CENTER_W - 16.0 - lw;
            draw_text(
                pm,
                &cx.fonts.regular,
                12.0,
                lx,
                iy + 16.0 + 12.0,
                th.c[15],
                a,
                lbl,
            );
            hits.push(Hit {
                x: lx - 8.0,
                y: iy + 10.0,
                w: lw + 16.0,
                h: 36.0,
                act: Act::ClearAll,
            });
        }
        fill_rect(
            pm,
            ix + 16.0,
            iy + 16.0 + 24.0 + 14.0,
            CENTER_W - 32.0,
            1.0,
            rgba([255, 255, 255], 0.12 * a),
        );
    }

    /// Top Bar compact volume + brightness popover: speaker/mute button, volume percentage and
    /// horizontal slider, followed by a sun icon and the brightness slider.
    #[allow(clippy::too_many_arguments)]
    fn draw_bar_volume(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        _ih: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let pad = 16.0;
        let v = cx.vol.clamp(0.0, 1.0);
        let muted = cx.muted;
        let icon_x = ix + pad + 11.0;
        let label_x = ix + pad + 32.0;
        let sx = ix + pad + 2.0;
        let sw = (iw - 2.0 * (pad + 2.0)).max(20.0);

        // ---- volume row ----
        let cy1 = iy + 26.0;
        if cx.hover == Some(Act::BarMute) {
            fill_circle(pm, icon_x, cy1, 15.0, rgba([255, 255, 255], 0.09 * a));
        }
        let ic = if muted { th.c[1] } else { th.c[15] };
        draw_speaker(pm, icon_x, cy1, v, muted, rgba(ic, a));
        hits.push(Hit {
            x: ix + pad - 4.0,
            y: iy + 8.0,
            w: 32.0,
            h: 36.0,
            act: Act::BarMute,
        });
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            label_x,
            cy1,
            th.c[15],
            a,
            "Volume",
        );
        let txt = if muted {
            "Muted".to_string()
        } else {
            format!("{}%", (v * 100.0).round() as i32)
        };
        let tw = ui::width(cx.fonts, &ui::ARTIST, &txt);
        ui::draw(
            pm,
            cx.fonts,
            &ui::ARTIST,
            ix + iw - pad - tw,
            cy1,
            if muted { th.c[1] } else { th.c[8] },
            a,
            &txt,
        );
        let sy1 = iy + 50.0;
        fill_rrect(pm, sx, sy1 - 4.0, sw, 8.0, 4.0, rgba(th.c[8], 0.35 * a));
        let fw = sw * v;
        if fw > 0.0 {
            fill_rrect(
                pm,
                sx,
                sy1 - 4.0,
                fw.max(8.0),
                8.0,
                4.0,
                rgba(if muted { th.c[1] } else { th.c[5] }, a),
            );
        }
        fill_circle(pm, sx + fw, sy1, 6.5, rgba([255, 255, 255], a));
        hits.push(Hit {
            x: sx - 4.0,
            y: sy1 - 14.0,
            w: sw + 8.0,
            h: 28.0,
            act: Act::Slider(1),
        });

        // ---- brightness row ----
        let cy2 = iy + 88.0;
        let bright = cx.bright;
        let enabled = bright >= 0.0;
        let bv = if enabled { bright.clamp(0.0, 1.0) } else { 0.0 };
        let sun_col = if enabled { th.c[3] } else { th.c[8] };
        draw_sun(pm, icon_x, cy2, bv, rgba(sun_col, a));
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            label_x,
            cy2,
            if enabled { th.c[15] } else { th.c[8] },
            a,
            "Brightness",
        );
        let btxt = if enabled {
            format!("{}%", (bv * 100.0).round() as i32)
        } else {
            "N/A".to_string()
        };
        let btw = ui::width(cx.fonts, &ui::ARTIST, &btxt);
        ui::draw(
            pm,
            cx.fonts,
            &ui::ARTIST,
            ix + iw - pad - btw,
            cy2,
            th.c[8],
            a,
            &btxt,
        );
        let sy2 = iy + 112.0;
        fill_rrect(pm, sx, sy2 - 4.0, sw, 8.0, 4.0, rgba(th.c[8], 0.35 * a));
        if enabled {
            let bfw = sw * bv;
            if bfw > 0.0 {
                fill_rrect(pm, sx, sy2 - 4.0, bfw.max(8.0), 8.0, 4.0, rgba(th.c[3], a));
            }
            fill_circle(pm, sx + bfw, sy2, 6.5, rgba([255, 255, 255], a));
            hits.push(Hit {
                x: sx - 4.0,
                y: sy2 - 14.0,
                w: sw + 8.0,
                h: 28.0,
                act: Act::Slider(0),
            });
        }
    }

    /// Top Bar compact battery popover: level, charge state/time and pack health.
    fn draw_bar_battery(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        ih: f32,
        a: f32,
    ) {
        let th = cx.theme;
        let pad = 16.0;
        let Some(b) = cx.batt else {
            ui::centered(
                pm,
                cx.fonts,
                &ui::TRACK_TITLE,
                ix + iw / 2.0,
                iy + ih / 2.0 - 6.0,
                th.c[15],
                a,
                "No battery",
            );
            return;
        };
        let cy = iy + 26.0;
        crate::bar_ui::battery_icon(pm, ix + pad + 10.0, cy, b.pct, b.charging, th);
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            ix + pad + 30.0,
            cy,
            th.c[15],
            a,
            "Battery",
        );
        let pct = format!("{}%", b.pct);
        let tw = ui::width(cx.fonts, &ui::ARTIST, &pct);
        let pcol = if b.charging { th.c[2] } else { th.c[15] };
        ui::draw(
            pm,
            cx.fonts,
            &ui::ARTIST,
            ix + iw - pad - tw,
            cy,
            pcol,
            a,
            &pct,
        );
        // level track
        let sx = ix + pad + 2.0;
        let sw = (iw - 2.0 * (pad + 2.0)).max(20.0);
        let sy = iy + 52.0;
        fill_rrect(pm, sx, sy - 3.0, sw, 6.0, 3.0, rgba(th.c[8], 0.35 * a));
        let fw = sw * (b.pct.min(100) as f32 / 100.0);
        if fw > 0.0 {
            fill_rrect(
                pm,
                sx,
                sy - 3.0,
                fw.max(6.0),
                6.0,
                3.0,
                rgba(if b.charging { th.c[2] } else { th.c[5] }, a),
            );
        }
        let line1 = if b.charging {
            "Charging".to_string()
        } else if b.pct >= 100 {
            "Full".to_string()
        } else if let Some(mins) = b.mins_left {
            let h = mins / 60;
            let m = mins % 60;
            if h > 0 {
                format!("~{h}h {m:02}m remaining")
            } else {
                format!("~{m}m remaining")
            }
        } else {
            "On battery".to_string()
        };
        ui::draw(
            pm,
            cx.fonts,
            &ui::BAR_SUMMARY,
            ix + pad,
            iy + 72.0,
            th.c[15],
            a,
            &line1,
        );
        let mut line2 = String::new();
        if b.design_wh > 0.0 && b.full_wh > 0.0 {
            let health = ((b.full_wh / b.design_wh) * 100.0).round() as i32;
            line2 = format!("Health {health}%");
        } else if b.health_pct > 0 {
            line2 = format!("Health {}%", b.health_pct);
        }
        if let Some(cycles) = b.cycles {
            if !line2.is_empty() {
                line2.push_str("  ·  ");
            }
            line2.push_str(&format!("{cycles} cycles"));
        }
        if line2.is_empty() {
            line2 = "Battery details".to_string();
        }
        ui::draw(
            pm,
            cx.fonts,
            &ui::BAR_BODY,
            ix + pad,
            iy + 90.0,
            th.c[8],
            a,
            &line2,
        );
    }

    /// Top Bar compact notifications list: newest first, up to four visible rows with wheel
    /// scrolling, per-row dismiss and Clear all in the header.
    #[allow(clippy::too_many_arguments)]
    fn draw_bar_notifs(
        &mut self,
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
        let n = cx.notifs.len();
        let view_top = iy + BAR_NOTIF_HEADER;
        let view_h = (ih - BAR_NOTIF_HEADER - 8.0).max(0.0);
        let content_h = n as f32 * BAR_NOTIF_ROW;
        let max_scroll = (content_h - view_h).max(0.0);
        self.notif_scroll = self.notif_scroll.clamp(0.0, max_scroll);
        self.notif_scroll_a.set(self.notif_scroll);
        let scroll = self.notif_scroll_a.value().clamp(0.0, max_scroll);

        if n == 0 {
            bell(
                pm,
                ix + iw / 2.0,
                iy + BAR_NOTIF_HEADER + 26.0,
                1.8,
                rgba(th.c[8], 0.8 * a),
            );
            ui::centered(
                pm,
                cx.fonts,
                &ui::TRACK_TITLE,
                ix + iw / 2.0,
                iy + BAR_NOTIF_HEADER + 58.0,
                th.c[15],
                a,
                "No notifications",
            );
            ui::centered(
                pm,
                cx.fonts,
                &ui::ARTIST,
                ix + iw / 2.0,
                iy + BAR_NOTIF_HEADER + 78.0,
                th.c[8],
                a,
                "You're all caught up",
            );
        } else {
            let card_x = ix + 14.0;
            let card_w = iw - 28.0;
            for (idx, note) in cx.notifs.iter().rev().enumerate() {
                let y = view_top - scroll + idx as f32 * BAR_NOTIF_ROW;
                if y < view_top - 0.5 || y + 50.0 > iy + ih - 6.0 {
                    continue;
                }
                fill_rrect(
                    pm,
                    card_x,
                    y,
                    card_w,
                    50.0,
                    12.0,
                    rgba([255, 255, 255], 0.05 * a),
                );
                let app = if note.app.is_empty() {
                    "Notification"
                } else {
                    note.app.as_str()
                };
                let app = ui::elide_to(cx.fonts, &ui::BAR_APP, app, card_w - 48.0);
                ui::draw(
                    pm,
                    cx.fonts,
                    &ui::BAR_APP,
                    card_x + 12.0,
                    y + 12.0,
                    th.c[8],
                    a,
                    &app,
                );
                let prim = primary_text(note);
                let title = ui::elide_to(cx.fonts, &ui::BAR_SUMMARY, prim, card_w - 48.0);
                ui::draw(
                    pm,
                    cx.fonts,
                    &ui::BAR_SUMMARY,
                    card_x + 12.0,
                    y + 27.0,
                    th.c[15],
                    a,
                    &title,
                );
                if !note.body.is_empty() && note.body != prim {
                    let body = ui::elide_to(cx.fonts, &ui::BAR_BODY, &note.body, card_w - 24.0);
                    ui::draw(
                        pm,
                        cx.fonts,
                        &ui::BAR_BODY,
                        card_x + 12.0,
                        y + 41.0,
                        th.c[8],
                        a,
                        &body,
                    );
                }
                // dismiss button
                let dx = card_x + card_w - 14.0;
                let dy = y + 14.0;
                draw_x(pm, dx, dy, 4.0, rgba(th.c[8], 0.9 * a));
                hits.push(Hit {
                    x: dx - 13.0,
                    y: dy - 13.0,
                    w: 26.0,
                    h: 26.0,
                    act: Act::Dismiss(note.id),
                });
            }
        }

        // header cover (alpha follows content)
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, ix, iy, iw, BAR_NOTIF_HEADER, rgba(cover, a));
        let title = if n > 0 {
            format!("Notifications ({n})")
        } else {
            "Notifications".to_string()
        };
        ui::draw(
            pm,
            cx.fonts,
            &ui::TRACK_TITLE,
            ix + 14.0,
            iy + 22.0,
            th.c[15],
            a,
            &title,
        );
        if n > 0 {
            let label = "Clear";
            let cw = ui::width(cx.fonts, &ui::ARTIST, label);
            let x = ix + iw - 14.0 - cw;
            ui::draw(pm, cx.fonts, &ui::ARTIST, x, iy + 22.0, th.c[8], a, label);
            hits.push(Hit {
                x: x - 6.0,
                y: iy + 8.0,
                w: cw + 12.0,
                h: 28.0,
                act: Act::ClearAll,
            });
        }
    }

    /// Volume / brightness OSD: the icon, the value and one fill bar, vertically centred in the
    /// pill. Only the bar carries the level (the icon is a plain glyph: scalloped speaker waves
    /// read as noise at 20 px), and the fill is the tweened `osd` value, 150 ms OutQuad, so the
    /// bar follows a key repeat instead of jumping.
    fn draw_osd(&self, pm: &mut Pixmap, cx: &Ctx, ix: f32, iy: f32, iw: f32, ih: f32, a: f32) {
        let th = cx.theme;
        let v = self.osd.value().clamp(0.0, 1.0);
        let cy = iy + ih / 2.0;
        // One 16 px inset on each side (the Notch already has outer padding; Classic has the
        // pill's own 20 px), so the bar gets the width the value no longer needs.
        let pad = crate::appearance::OSD_PAD;
        let icon_x = ix + pad + 10.0;
        let muted = cx.osd_kind == OsdKind::Volume && cx.muted;
        match cx.osd_kind {
            OsdKind::Volume => draw_speaker(pm, icon_x, cy, v, muted, rgba(th.c[15], a)),
            OsdKind::Brightness => draw_sun(pm, icon_x, cy, v, rgba(th.c[15], a)),
        }
        let txt = format!("{}%", (v * 100.0).round() as i32);
        // the label keeps the width of its widest reading, so the bar never shifts as digits change
        let tw = ui::width(cx.fonts, &ui::OSD_VALUE, "100%");
        let vw = ui::width(cx.fonts, &ui::OSD_VALUE, &txt);
        let bx = ix + pad + 20.0 + 12.0;
        // the label is reserved in its widest reading and drawn right-aligned inside that box
        let bw = (ix + iw - pad - tw - bx).max(10.0);
        fill_rrect(pm, bx, cy - 4.0, bw, 8.0, 4.0, rgba(th.c[8], a));
        // a muted sink still shows the level it would play at, in the muted accent
        let fill_col = if muted { th.c[1] } else { th.c[5] };
        if v > 0.0 {
            fill_rrect(
                pm,
                bx,
                cy - 4.0,
                (bw * v).max(8.0),
                8.0,
                4.0,
                rgba(fill_col, a),
            );
        }
        ui::draw(
            pm,
            cx.fonts,
            &ui::OSD_VALUE,
            ix + iw - pad - tw + (tw - vw) / 2.0,
            cy,
            th.c[15],
            a,
            &txt,
        );
    }

    fn draw_power(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        text_centered(
            pm,
            &cx.fonts.bold,
            14.0,
            ix + iw / 2.0,
            iy + 23.0,
            th.c[15],
            a,
            "Power",
        );
        let labels = ["Lock", "Sleep", "Restart", "Shut Down"];
        let danger = [false, false, true, true];
        let cy = iy + 84.0;
        for i in 0..4usize {
            let x = ix + iw / 2.0 + (i as f32 - 1.5) * 88.0;
            let p = self.power[i].value().clamp(0.0, 1.0);
            let armed = cx.power_armed == Some(i);
            let scale = 0.8 + 0.35 * p;
            let al = a * (0.6 + 0.4 * p);
            let r = 26.0 * scale;
            let fill = if armed {
                rgba(th.c[1], 0.22 * al)
            } else {
                rgba([255, 255, 255], 0.05 * al)
            };
            fill_circle(pm, x, cy, r, fill);
            if p > 0.002 {
                let bc = if armed {
                    rgba(th.c[1], al)
                } else {
                    rgba([255, 255, 255], 0.1 * p * a)
                };
                stroke_rrect(
                    pm,
                    x - r + 1.0,
                    cy - r + 1.0,
                    2.0 * r - 2.0,
                    2.0 * r - 2.0,
                    r - 1.0,
                    2.0,
                    bc,
                );
            }
            let bg = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
            power_icon(pm, i, x, cy, scale, rgba(th.c[15], al), rgba(bg, al));
            let (lbl, col) = if armed {
                ("Confirm?", th.c[1])
            } else {
                (labels[i], mix_rgb(th.c[8], th.c[15], p))
            };
            text_centered(pm, &cx.fonts.regular, 12.0, x, cy + r + 12.0, col, al, lbl);
            let _ = danger[i];
            hits.push(Hit {
                x: x - 30.0,
                y: cy - 30.0,
                w: 60.0,
                h: 60.0,
                act: Act::PowerItem(i as u8),
            });
        }
    }

    fn draw_launcher(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let l = cx.launcher;
        // search pill
        let sx = ix + (iw - 360.0) / 2.0;
        let sy = iy + 20.0;
        let cy = sy + 20.0;
        fill_rrect(
            pm,
            sx,
            sy,
            360.0,
            40.0,
            20.0,
            rgba([255, 255, 255], 0.08 * a),
        );
        stroke_rrect(
            pm,
            sx + 0.5,
            sy + 0.5,
            359.0,
            39.0,
            20.0,
            1.0,
            rgba([255, 255, 255], 0.04 * a),
        );
        stroke_rrect(
            pm,
            sx + 16.0,
            cy - 6.0,
            10.0,
            10.0,
            5.0,
            1.5,
            rgba(th.c[8], a),
        );
        line(
            pm,
            sx + 25.0,
            cy + 3.0,
            sx + 29.0,
            cy + 7.0,
            1.5,
            rgba(th.c[8], a),
        );
        let tx = sx + 16.0 + 14.0 + 10.0;
        let max_w = 360.0 - 16.0 - 14.0 - 10.0 - 16.0;
        if l.query.is_empty() {
            draw_text(
                pm,
                &cx.fonts.regular,
                14.0,
                tx,
                cy,
                th.c[8],
                a,
                "Search apps...",
            );
            line(
                pm,
                tx - 1.0,
                cy - 8.0,
                tx - 1.0,
                cy + 8.0,
                1.2,
                rgba(th.c[15], a * 0.8),
            );
        } else {
            let chars: Vec<char> = l.query.chars().collect();
            let cursor = l.edit.cursor.min(chars.len());
            let (start, end) =
                crate::input::visible_range(&chars, cursor, &cx.fonts.regular, 14.0, max_w);
            if let Some((sa, sb)) = l.edit.selection(&l.query) {
                let va = sa.max(start);
                let vb = sb.min(end);
                if vb > va {
                    let sx =
                        tx + crate::input::width_range(&chars, start, va, &cx.fonts.regular, 14.0);
                    let sw = crate::input::width_range(&chars, va, vb, &cx.fonts.regular, 14.0);
                    fill_rect(pm, sx, cy - 8.0, sw, 16.0, rgba(th.c[4], 0.32 * a));
                }
            }
            let shown: String = chars[start..end].iter().collect();
            draw_text(pm, &cx.fonts.regular, 14.0, tx, cy, th.c[15], a, &shown);
            let cx_caret =
                tx + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 14.0);
            line(
                pm,
                cx_caret + 0.5,
                cy - 8.0,
                cx_caret + 0.5,
                cy + 8.0,
                1.2,
                rgba(th.c[15], a * 0.8),
            );
        }

        // carousel
        let n = l.results.len();
        let top = iy + 84.0;
        if n == 0 {
            let msg = if l.query.is_empty() {
                "Type to search • Ctrl+F stars an app"
            } else {
                "No apps found"
            };
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                ix + iw / 2.0,
                top + 40.0,
                th.c[8],
                a,
                msg,
            );
            return;
        }
        let vis = n.min(MAX_VISIBLE);
        let first = l.first_visible();
        let row_w = vis as f32 * 110.0 + (vis as f32 - 1.0) * 12.0;
        let start_x = if l.query.trim().is_empty() {
            ix + 20.0
        } else {
            ix + (iw - row_w) / 2.0
        };
        for k in 0..vis {
            let idx = first + k;
            let app = &l.results[idx];
            let x = start_x + k as f32 * 122.0;
            let cur = idx == l.cur;
            let tile_x = x + 23.0;
            let tile_y = top + 8.0;
            fill_rrect(
                pm,
                tile_x,
                tile_y,
                64.0,
                64.0,
                16.0,
                rgba([255, 255, 255], 0.05 * a),
            );
            match l.icon_for(&app.icon) {
                Some(ic) => draw_art(
                    pm,
                    Some(ic),
                    tile_x + 8.0,
                    tile_y + 8.0,
                    48.0,
                    10.0,
                    a,
                    th.c[8],
                ),
                None => {
                    let letter: String = app
                        .name
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_default();
                    text_centered(
                        pm,
                        &cx.fonts.bold,
                        26.0,
                        tile_x + 32.0,
                        tile_y + 32.0,
                        th.c[8],
                        a,
                        &letter,
                    );
                }
            }
            if cur {
                stroke_rrect(
                    pm,
                    tile_x + 1.0,
                    tile_y + 1.0,
                    62.0,
                    62.0,
                    15.0,
                    2.0,
                    rgba(th.c[4], a),
                );
            }
            if l.is_fav(&app.name) {
                star(pm, tile_x + 54.0, tile_y + 10.0, 5.0, rgba(th.c[3], a));
            }
            let name = elide(&cx.fonts.regular, 12.0, &app.name, 104.0);
            text_centered(
                pm,
                &cx.fonts.regular,
                12.0,
                x + 55.0,
                tile_y + 64.0 + 16.0,
                if cur { th.c[15] } else { th.c[8] },
                a,
                &name,
            );
            hits.push(Hit {
                x,
                y: top,
                w: 110.0,
                h: 116.0,
                act: Act::AppPick(idx as u16),
            });
        }
    }

    fn draw_timer_compact(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let t = cx.timer;
        let txt = if t.finished {
            "Time's up".to_string()
        } else {
            fmt_clock(cx.timer_rem)
        };
        let tw = ui::width(cx.fonts, &ui::CLOCK, &txt);
        let total = 14.0 + 8.0 + tw;
        let x0 = ix + (iw - total) / 2.0;
        let cy = iy + 20.0;
        let col = if t.finished { th.c[1] } else { th.c[4] };
        clock_icon(pm, x0 + 7.0, cy, 6.0, rgba(col, a));
        ui::draw(pm, cx.fonts, &ui::CLOCK, x0 + 22.0, cy, th.c[15], a, &txt);
        hits.push(Hit {
            x: ix,
            y: iy,
            w: iw,
            h: 40.0,
            act: Act::TimerExpand,
        });
    }

    fn draw_timer_expanded(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let t = cx.timer;
        let x0 = ix + 18.0;
        let w = iw - 36.0;
        let red = th.c[1];
        // header
        let hy = iy + 26.0;
        let (title, tcol) = if t.finished {
            ("Time's up", red)
        } else {
            ("Timer", th.c[8])
        };
        draw_text(pm, &cx.fonts.regular, 13.0, x0, hy, tcol, a, title);
        draw_x(pm, x0 + w - 7.0, hy, 4.5, rgba(th.c[8], a));
        hits.push(Hit {
            x: x0 + w - 22.0,
            y: hy - 15.0,
            w: 30.0,
            h: 30.0,
            act: Act::TimerClose,
        });
        // big time
        let big = fmt_clock(cx.timer_rem);
        text_centered(
            pm,
            &cx.fonts.bold,
            40.0,
            ix + iw / 2.0,
            iy + 78.0,
            th.c[15],
            a,
            &big,
        );
        text_centered(
            pm,
            &cx.fonts.bold,
            40.0,
            ix + iw / 2.0 + 0.4,
            iy + 78.0,
            th.c[15],
            if cx.fonts.fake_bold { a } else { 0.0 },
            &big,
        );
        // progress
        let by = iy + 118.0;
        fill_rrect(pm, x0, by, w, 4.0, 2.0, rgba([255, 255, 255], 0.05 * a));
        if t.total > 0 {
            let f = (cx.timer_rem as f32 / t.total as f32).clamp(0.0, 1.0);
            if f > 0.0 {
                fill_rrect(pm, x0, by, (w * f).max(4.0), 4.0, 2.0, rgba(th.c[4], a));
            }
        }
        // buttons
        let bw = (w - 16.0) / 3.0;
        let y = iy + 156.0;
        fill_rrect(pm, x0, y, bw, 36.0, 10.0, rgba([255, 255, 255], 0.05 * a));
        text_centered(
            pm,
            &cx.fonts.regular,
            12.0,
            x0 + bw / 2.0,
            y + 18.0,
            th.c[15],
            a,
            "+1m",
        );
        hits.push(Hit {
            x: x0,
            y,
            w: bw,
            h: 36.0,
            act: Act::TimerAddMin,
        });
        let x1 = x0 + bw + 8.0;
        fill_rrect(pm, x1, y, bw, 36.0, 10.0, rgba(th.c[4], a));
        let lbl = if t.running { "Pause" } else { "Resume" };
        Self::bold(
            pm,
            cx,
            12.0,
            x1 + bw / 2.0 - text_width(&cx.fonts.bold, 12.0, lbl) / 2.0,
            y + 18.0,
            [0, 0, 0],
            a,
            lbl,
        );
        hits.push(Hit {
            x: x1,
            y,
            w: bw,
            h: 36.0,
            act: Act::TimerPause,
        });
        let x2 = x1 + bw + 8.0;
        fill_rrect(pm, x2, y, bw, 36.0, 10.0, rgba(red, 0.15 * a));
        text_centered(
            pm,
            &cx.fonts.regular,
            12.0,
            x2 + bw / 2.0,
            y + 18.0,
            red,
            a,
            "Cancel",
        );
        hits.push(Hit {
            x: x2,
            y,
            w: bw,
            h: 36.0,
            act: Act::TimerCancel,
        });
    }

    fn draw_timer_setup(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let t = cx.timer;
        let x0 = ix + 16.0;
        let w = iw - 32.0;
        // title + close
        let ty = iy + 16.0 + 10.0;
        Self::bold(pm, cx, 16.0, x0, ty, th.c[15], a, "Set Timer");
        draw_x(pm, x0 + w - 7.0, ty, 4.5, rgba(th.c[8], a));
        hits.push(Hit {
            x: x0 + w - 22.0,
            y: ty - 15.0,
            w: 30.0,
            h: 30.0,
            act: Act::TimerClose,
        });
        // presets (configurable, 1..6 entries)
        let presets = &cx.cfg.timer_presets;
        let n = presets.len().max(1) as f32;
        let pw = (w - 8.0 * (n - 1.0)) / n;
        let py = iy + 50.0;
        for (i, m) in presets.iter().enumerate() {
            let x = x0 + i as f32 * (pw + 8.0);
            let sel = t.total == *m as i64 * 60;
            fill_rrect(
                pm,
                x,
                py,
                pw,
                34.0,
                10.0,
                if sel {
                    rgba(th.c[4], a)
                } else {
                    rgba([255, 255, 255], 0.05 * a)
                },
            );
            let lbl = format!("{m}m");
            let col = if sel { [0, 0, 0] } else { th.c[15] };
            text_centered(
                pm,
                &cx.fonts.regular,
                12.0,
                x + pw / 2.0,
                py + 17.0,
                col,
                a,
                &lbl,
            );
            hits.push(Hit {
                x,
                y: py,
                w: pw,
                h: 34.0,
                act: Act::TimerPreset(i as u8),
            });
        }
        // custom row
        let ry = iy + 98.0;
        draw_text(
            pm,
            &cx.fonts.regular,
            12.0,
            x0,
            ry + 17.0,
            th.c[8],
            a,
            "Custom",
        );
        let set_x = x0 + w - 46.0;
        let min_x = set_x - 8.0 - 54.0;
        let hr_x = min_x - 8.0 - 54.0;
        for (bx, field, unit, which) in [(hr_x, &t.h, "h", 1u8), (min_x, &t.m, "m", 2u8)] {
            fill_rrect(
                pm,
                bx,
                ry,
                54.0,
                34.0,
                10.0,
                rgba([255, 255, 255], 0.05 * a),
            );
            let focused = t.focus == which;
            if focused {
                stroke_rrect(
                    pm,
                    bx + 0.5,
                    ry + 0.5,
                    53.0,
                    33.0,
                    10.0,
                    1.0,
                    rgba(th.c[4], a),
                );
            }
            let uw = text_width(&cx.fonts.regular, 11.0, unit);
            let content = 16.0 + 3.0 + uw;
            let sx = bx + (54.0 - content) / 2.0;
            let dw = text_width(&cx.fonts.regular, 13.0, field);
            draw_text(
                pm,
                &cx.fonts.regular,
                13.0,
                sx + 16.0 - dw,
                ry + 17.0,
                th.c[15],
                a,
                field,
            );
            if focused {
                line(
                    pm,
                    sx + 17.0,
                    ry + 9.0,
                    sx + 17.0,
                    ry + 25.0,
                    1.2,
                    rgba(th.c[15], a * 0.8),
                );
            }
            draw_text(
                pm,
                &cx.fonts.regular,
                11.0,
                sx + 19.0,
                ry + 17.0,
                th.c[8],
                a,
                unit,
            );
            hits.push(Hit {
                x: bx,
                y: ry,
                w: 54.0,
                h: 34.0,
                act: Act::TimerFocus(which),
            });
        }
        fill_rrect(pm, set_x, ry, 46.0, 34.0, 10.0, rgba(th.c[4], a));
        let sw = text_width(&cx.fonts.bold, 12.0, "Set");
        Self::bold(
            pm,
            cx,
            12.0,
            set_x + 23.0 - sw / 2.0,
            ry + 17.0,
            [0, 0, 0],
            a,
            "Set",
        );
        hits.push(Hit {
            x: set_x,
            y: ry,
            w: 46.0,
            h: 34.0,
            act: Act::TimerSet,
        });
        // start
        let sy = iy + 254.0 - 16.0 - 40.0;
        fill_rrect(pm, x0, sy, w, 40.0, 12.0, rgba(th.c[4], a));
        let lbl = format!("Start {}", fmt_clock(t.total));
        let lw = text_width(&cx.fonts.bold, 14.0, &lbl);
        Self::bold(
            pm,
            cx,
            14.0,
            ix + iw / 2.0 - lw / 2.0,
            sy + 20.0,
            [0, 0, 0],
            a,
            &lbl,
        );
        hits.push(Hit {
            x: x0,
            y: sy,
            w,
            h: 40.0,
            act: Act::TimerStart,
        });
    }

    // ======================= DASHBOARD =======================

    fn draw_dashboard(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let a = a * self.pulse.value();
        match cx.dash.view {
            DView::Main => self.dash_main(pm, cx, ix, iy, iw, a, hits),
            DView::Wifi => self.dash_wifi(pm, cx, ix, iy, iw, a, hits),
            DView::WifiDetail => self.dash_wifi_detail(pm, cx, ix, iy, iw, a, hits),
            DView::WifiPassword => self.dash_wifi_password(pm, cx, ix, iy, iw, a, hits),
            DView::Bt => self.dash_bt(pm, cx, ix, iy, iw, a, hits),
            DView::BtDetail => self.dash_bt_detail(pm, cx, ix, iy, iw, a, hits),
        }
    }

    fn dash_header(
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        title: &str,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        fill_circle(
            pm,
            ix + 32.0,
            iy + 32.0,
            16.0,
            rgba([255, 255, 255], 0.1 * a),
        );
        chevron(pm, ix + 32.0, iy + 32.0, 5.0, true, rgba(th.c[15], a));
        Self::bold(
            pm,
            cx,
            16.0,
            ix + 16.0 + 32.0 + 8.0,
            iy + 32.0,
            th.c[15],
            a,
            title,
        );
        hits.push(Hit {
            x: ix + 12.0,
            y: iy + 12.0,
            w: 40.0,
            h: 40.0,
            act: Act::DashBack,
        });
    }

    fn dash_main(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let blue = th.c[4];
        let green = th.c[2];

        // time + date + battery + gear
        let tcy = iy + 14.0 + 12.0;
        let time = cx.now.dash_time();
        let tw = Self::bold(pm, cx, 20.0, ix + 14.0, tcy, th.c[15], a, &time);
        let date = format!(
            "{}, {} {}",
            crate::timeinfo::WEEKDAYS_SHORT[(cx.now.wday % 7) as usize],
            crate::timeinfo::MONTHS_SHORT[cx.now.mon as usize],
            cx.now.mday
        );
        draw_text(
            pm,
            &cx.fonts.regular,
            12.0,
            ix + 14.0 + tw + 7.0,
            tcy + 3.0,
            th.c[8],
            a,
            &date,
        );
        let gear_left = ix + iw - 14.0 - 26.0;
        if let Some(b) = cx.batt {
            let txt = format!("{}%", b.pct);
            let w2 = text_width(&cx.fonts.bold, 12.0, &txt);
            let rx = gear_left - 10.0;
            let col = if b.pct <= 20 && !b.charging {
                th.c[1]
            } else {
                th.c[15]
            };
            Self::bold(pm, cx, 12.0, rx - w2, tcy, col, a, &txt);
            draw_battery(pm, rx - w2 - 6.0 - 20.0, tcy, b.pct, b.charging, col, a);
        }
        // settings gear (28 px button)
        let (gcx, gcy) = (ix + iw - 14.0 - 13.0, tcy);
        fill_circle(pm, gcx, gcy, 13.0, rgba([255, 255, 255], 0.08 * a));
        let ic = rgba(th.c[15], a);
        for i in 0..8 {
            let (sn, cs) = (i as f32 * 45.0_f32).to_radians().sin_cos();
            line(
                pm,
                gcx + 6.0 * cs,
                gcy + 6.0 * sn,
                gcx + 8.6 * cs,
                gcy + 8.6 * sn,
                2.4,
                ic,
            );
        }
        fill_circle(pm, gcx, gcy, 6.2, ic);
        let bg = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_circle(pm, gcx, gcy, 2.4, rgba(bg, a));
        hits.push(Hit {
            x: gcx - 16.0,
            y: gcy - 16.0,
            w: 32.0,
            h: 32.0,
            act: Act::DashSettings,
        });

        // cards
        let cy0 = iy + 46.0;
        let cw = (iw - 32.0 - 16.0) / 2.0;
        for (i, (title, on, sub)) in [
            (
                "Wi-Fi",
                d.wifi_enabled,
                if d.wifi_enabled {
                    d.wifi_ssid.clone()
                } else {
                    "Off".to_string()
                },
            ),
            (
                "Bluetooth",
                d.bt_powered,
                if d.bt_powered {
                    d.bt_summary()
                } else {
                    "Off".to_string()
                },
            ),
        ]
        .iter()
        .enumerate()
        {
            let x = ix + 16.0 + i as f32 * (cw + 16.0);
            fill_rrect(pm, x, cy0, cw, 82.0, 16.0, rgba([255, 255, 255], 0.08 * a));
            let ic = if *on {
                rgba(blue, a)
            } else {
                rgba([255, 255, 255], 0.2 * a)
            };
            fill_circle(pm, x + 25.0, cy0 + 24.0, 12.0, ic);
            let white = rgba([255, 255, 255], a);
            if i == 0 {
                wifi_icon(pm, x + 25.0, cy0 + 24.0, 11.0, white);
            } else {
                bt_icon(pm, x + 25.0, cy0 + 24.0, 12.0, white);
            }
            // toggle
            let tx = x + cw - 12.0 - 38.0;
            draw_toggle(pm, tx, cy0 + 14.0, self.toggles[i].value(), green, a);
            hits.push(Hit {
                x: tx - 5.0,
                y: cy0 + 9.0,
                w: 46.0,
                h: 32.0,
                act: if i == 0 {
                    Act::WifiToggle
                } else {
                    Act::BtToggle
                },
            });
            // labels
            Self::bold(pm, cx, 12.0, x + 12.0, cy0 + 50.0, th.c[15], a, title);
            let sub = elide(&cx.fonts.regular, 10.0, sub, cw - 12.0 - 12.0 - 14.0);
            draw_text(
                pm,
                &cx.fonts.regular,
                10.0,
                x + 12.0,
                cy0 + 65.0,
                th.c[8],
                a,
                &sub,
            );
            chevron(pm, x + cw - 16.0, cy0 + 59.0, 3.5, false, rgba(th.c[8], a));
            hits.push(Hit {
                x,
                y: cy0,
                w: cw,
                h: 82.0,
                act: if i == 0 { Act::DashWifi } else { Act::DashBt },
            });
        }

        // handle
        fill_rrect(
            pm,
            ix + iw / 2.0 - 14.0,
            iy + 138.0,
            28.0,
            4.0,
            2.0,
            rgba([255, 255, 255], 0.2 * a),
        );

        // sliders
        let sy1 = iy + 154.0;
        let sy2 = iy + 222.0;
        slider(
            pm,
            cx,
            ix + 16.0,
            sy1,
            iw - 32.0,
            self.sl_bright.value(),
            0,
            a,
            hits,
        );
        slider(
            pm,
            cx,
            ix + 16.0,
            sy2,
            iw - 32.0,
            self.sl_vol.value(),
            1,
            a,
            hits,
        );
        // background click closes
        hits.push(Hit {
            x: ix,
            y: iy,
            w: iw,
            h: 300.0,
            act: Act::DashClose,
        });
    }

    fn dash_wifi(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let blue = th.c[4];
        let top = iy + 64.0;
        let view_h = 336.0 - 64.0 - 16.0;
        let n = d.wifi_list.len();

        if !d.wifi_enabled || n == 0 {
            let mx = ix + iw / 2.0;
            let my = iy + 64.0 + view_h / 2.0;
            wifi_icon(
                pm,
                mx,
                my - 18.0,
                30.0,
                rgba(th.c[8], a * if d.wifi_enabled { 0.35 } else { 1.0 }),
            );
            let msg = if !d.wifi_enabled {
                "Wi-Fi is Off"
            } else {
                "No Networks Found"
            };
            text_centered(pm, &cx.fonts.regular, 13.0, mx, my + 22.0, th.c[8], a, msg);
        } else {
            let content = n as f32 * 44.0 + (n as f32 - 1.0) * 8.0;
            let max_scroll = (content - view_h).max(0.0);
            self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
            self.dash_scroll_a.set(self.dash_scroll);
            let mut y = top - self.dash_scroll_a.value().clamp(0.0, max_scroll);
            for (i, net) in d.wifi_list.iter().enumerate() {
                if y + 44.0 > top - 4.0 && y < top + view_h {
                    let bg = if net.inuse {
                        rgba(th.c[4], 0.2 * a)
                    } else {
                        rgba([255, 255, 255], 0.05 * a)
                    };
                    fill_rrect(pm, ix + 16.0, y, iw - 32.0, 44.0, 12.0, bg);
                    let col = if net.inuse { blue } else { th.c[15] };
                    let sig_a = if net.signal >= 80 {
                        1.0
                    } else if net.signal >= 55 {
                        0.75
                    } else if net.signal >= 30 {
                        0.5
                    } else {
                        0.3
                    };
                    wifi_icon(
                        pm,
                        ix + 16.0 + 12.0 + 8.0,
                        y + 22.0,
                        15.0,
                        rgba(col, a * sig_a),
                    );
                    let name = elide(
                        &cx.fonts.bold,
                        13.0,
                        &net.ssid,
                        iw - 32.0 - 12.0 - 26.0 - 10.0 - 50.0,
                    );
                    Self::bold(
                        pm,
                        cx,
                        13.0,
                        ix + 16.0 + 12.0 + 26.0 + 4.0,
                        y + 22.0,
                        col,
                        a,
                        &name,
                    );
                    let rx = ix + iw - 16.0 - 12.0;
                    if net.inuse {
                        line(
                            pm,
                            rx - 12.0,
                            y + 22.0,
                            rx - 8.0,
                            y + 26.0,
                            2.0,
                            rgba(blue, a),
                        );
                        line(pm, rx - 8.0, y + 26.0, rx, y + 17.0, 2.0, rgba(blue, a));
                    } else {
                        chevron(pm, rx - 4.0, y + 22.0, 4.0, false, rgba(th.c[8], a));
                        if net.secured {
                            lock_icon(pm, rx - 22.0, y + 22.0, rgba(th.c[8], a));
                        }
                    }
                    if y > top - 20.0 {
                        hits.push(Hit {
                            x: ix + 16.0,
                            y,
                            w: iw - 32.0,
                            h: 44.0,
                            act: Act::WifiRow(i as u16),
                        });
                    }
                }
                y += 52.0;
            }
        }
        // header covers scrolled rows
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, ix, iy, iw, 64.0, rgba(cover, a));
        Self::dash_header(pm, cx, ix, iy, "Wi-Fi Networks", a, hits);
        if d.wifi_scanning {
            arc_stroke(
                pm,
                ix + iw - 16.0 - 7.0,
                iy + 32.0,
                6.0,
                cx.vis_phase * 160.0,
                cx.vis_phase * 160.0 + 270.0,
                2.0,
                rgba(th.c[8], a),
            );
        }
    }

    fn dash_wifi_detail(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        Self::dash_header(pm, cx, ix, iy, "Network Info", a, hits);
        let mx = ix + iw / 2.0;
        wifi_icon(pm, mx, iy + 90.0, 26.0, rgba(th.c[4], a));
        text_centered(
            pm,
            &cx.fonts.bold,
            16.0,
            mx,
            iy + 128.0,
            th.c[15],
            a,
            &elide(&cx.fonts.bold, 16.0, &d.target_ssid, iw - 48.0),
        );
        text_centered(
            pm,
            &cx.fonts.regular,
            12.0,
            mx,
            iy + 148.0,
            th.c[8],
            a,
            "Connected",
        );
        // network details card: IP / gateway / DNS
        let bw = iw - 32.0;
        let cx0 = ix + 16.0;
        let cy0 = iy + 160.0;
        fill_rrect(
            pm,
            cx0,
            cy0,
            bw,
            64.0,
            12.0,
            rgba([255, 255, 255], 0.05 * a),
        );
        let rows = [
            ("IP address", d.wifi_ip.as_str()),
            ("Gateway", d.wifi_gateway.as_str()),
            ("DNS", d.wifi_dns.as_str()),
        ];
        for (i, (label, val)) in rows.iter().enumerate() {
            let ry = cy0 + 18.0 + i as f32 * 18.0;
            draw_text(
                pm,
                &cx.fonts.regular,
                11.0,
                cx0 + 12.0,
                ry,
                th.c[8],
                a,
                label,
            );
            let lw = text_width(&cx.fonts.regular, 11.0, label);
            let max_w = (bw - 24.0 - lw - 12.0).max(30.0);
            let shown = elide(&cx.fonts.regular, 11.0, val, max_w);
            let vw = text_width(&cx.fonts.regular, 11.0, &shown);
            draw_text(
                pm,
                &cx.fonts.regular,
                11.0,
                cx0 + bw - 12.0 - vw,
                ry,
                th.c[15],
                a,
                &shown,
            );
        }
        let y1 = iy + 236.0;
        fill_rrect(pm, cx0, y1, bw, 36.0, 10.0, rgba([255, 255, 255], 0.08 * a));
        text_centered(
            pm,
            &cx.fonts.regular,
            13.0,
            mx,
            y1 + 18.0,
            th.c[15],
            a,
            "Disconnect",
        );
        hits.push(Hit {
            x: cx0,
            y: y1,
            w: bw,
            h: 36.0,
            act: Act::WifiDisconnect,
        });
        let y2 = iy + 280.0;
        fill_rrect(pm, cx0, y2, bw, 36.0, 10.0, rgba(th.c[1], 0.15 * a));
        text_centered(
            pm,
            &cx.fonts.regular,
            13.0,
            mx,
            y2 + 18.0,
            th.c[1],
            a,
            "Forget This Network",
        );
        hits.push(Hit {
            x: cx0,
            y: y2,
            w: bw,
            h: 36.0,
            act: Act::WifiForget,
        });
    }

    fn dash_wifi_password(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let mx = ix + iw / 2.0;
        match d.flow {
            Flow::Password => {
                Self::dash_header(pm, cx, ix, iy, "Enter Password", a, hits);
                let net = format!("Network: {}", d.target_ssid);
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    ix + 20.0,
                    iy + 78.0,
                    th.c[8],
                    a,
                    &elide(&cx.fonts.regular, 13.0, &net, iw - 40.0),
                );
                let fy = iy + 96.0;
                fill_rrect(
                    pm,
                    ix + 20.0,
                    fy,
                    iw - 40.0,
                    44.0,
                    12.0,
                    rgba([255, 255, 255], 0.08 * a),
                );
                stroke_rrect(
                    pm,
                    ix + 20.5,
                    fy + 0.5,
                    iw - 41.0,
                    43.0,
                    12.0,
                    1.0,
                    rgba([255, 255, 255], 0.2 * a),
                );
                if d.password.is_empty() {
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        14.0,
                        ix + 32.0,
                        fy + 22.0,
                        th.c[8],
                        a,
                        "Enter network password...",
                    );
                    line(
                        pm,
                        ix + 32.0,
                        fy + 13.0,
                        ix + 32.0,
                        fy + 31.0,
                        1.2,
                        rgba(th.c[15], a * 0.8),
                    );
                } else {
                    let chars: Vec<char> = std::iter::repeat('•')
                        .take(d.password.chars().count())
                        .collect();
                    let cursor = d.password_edit.cursor.min(chars.len());
                    let max_w = iw - 40.0 - 24.0;
                    let (start, end) =
                        crate::input::visible_range(&chars, cursor, &cx.fonts.regular, 14.0, max_w);
                    if let Some((sa, sb)) = d.password_edit.selection(&d.password) {
                        let va = sa.max(start);
                        let vb = sb.min(end);
                        if vb > va {
                            let sx = ix
                                + 32.0
                                + crate::input::width_range(
                                    &chars,
                                    start,
                                    va,
                                    &cx.fonts.regular,
                                    14.0,
                                );
                            let sw =
                                crate::input::width_range(&chars, va, vb, &cx.fonts.regular, 14.0);
                            fill_rect(pm, sx, fy + 13.0, sw, 18.0, rgba(th.c[4], 0.32 * a));
                        }
                    }
                    let shown: String = chars[start..end].iter().collect();
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        14.0,
                        ix + 32.0,
                        fy + 22.0,
                        th.c[15],
                        a,
                        &shown,
                    );
                    let cxp = ix
                        + 32.0
                        + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 14.0);
                    line(
                        pm,
                        cxp + 0.5,
                        fy + 13.0,
                        cxp + 0.5,
                        fy + 31.0,
                        1.2,
                        rgba(th.c[15], a * 0.8),
                    );
                }
                let by = iy + 336.0 - 20.0 - 44.0;
                fill_rrect(pm, ix + 20.0, by, iw - 40.0, 44.0, 12.0, rgba(th.c[4], a));
                let lw = text_width(&cx.fonts.bold, 14.0, "Connect");
                Self::bold(
                    pm,
                    cx,
                    14.0,
                    mx - lw / 2.0,
                    by + 22.0,
                    [255, 255, 255],
                    a,
                    "Connect",
                );
                hits.push(Hit {
                    x: ix + 20.0,
                    y: by,
                    w: iw - 40.0,
                    h: 44.0,
                    act: Act::WifiConnectBtn,
                });
            }
            _ => {
                let cy = iy + 336.0 / 2.0 - 12.0;
                match d.flow {
                    Flow::Connecting => {
                        arc_stroke(
                            pm,
                            mx,
                            cy,
                            13.0,
                            cx.vis_phase * 200.0,
                            cx.vis_phase * 200.0 + 270.0,
                            3.0,
                            rgba(th.c[4], a),
                        );
                    }
                    Flow::Success => {
                        line(pm, mx - 9.0, cy, mx - 3.0, cy + 7.0, 3.0, rgba(th.c[2], a));
                        line(
                            pm,
                            mx - 3.0,
                            cy + 7.0,
                            mx + 10.0,
                            cy - 8.0,
                            3.0,
                            rgba(th.c[2], a),
                        );
                    }
                    _ => {
                        line(pm, mx, cy - 10.0, mx, cy + 2.0, 3.0, rgba(th.c[1], a));
                        fill_circle(pm, mx, cy + 9.0, 2.0, rgba(th.c[1], a));
                    }
                }
                let msg = match d.flow {
                    Flow::Connecting => "Connecting...",
                    Flow::Success => "Connected",
                    _ => "Connection Failed",
                };
                text_centered(pm, &cx.fonts.bold, 14.0, mx, cy + 36.0, th.c[15], a, msg);
                if d.flow == Flow::Error {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        mx,
                        cy + 58.0,
                        th.c[8],
                        a,
                        "Tap back to try again",
                    );
                    fill_circle(
                        pm,
                        ix + 32.0,
                        iy + 32.0,
                        16.0,
                        rgba([255, 255, 255], 0.1 * a),
                    );
                    chevron(pm, ix + 32.0, iy + 32.0, 5.0, true, rgba(th.c[15], a));
                    hits.push(Hit {
                        x: ix + 12.0,
                        y: iy + 12.0,
                        w: 40.0,
                        h: 40.0,
                        act: Act::DashBack,
                    });
                }
            }
        }
    }

    fn dash_bt(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let top = iy + 64.0;
        let view_h = 336.0 - 64.0 - 16.0;

        if !d.bt_available || !d.bt_powered || d.bt_devices.is_empty() {
            let mx = ix + iw / 2.0;
            let my = iy + 64.0 + view_h / 2.0;
            bt_icon(
                pm,
                mx,
                my - 18.0,
                30.0,
                rgba(
                    th.c[8],
                    a * if d.bt_available && d.bt_powered {
                        0.35
                    } else {
                        1.0
                    },
                ),
            );
            let msg = if !d.bt_available {
                "Bluetooth Unavailable"
            } else if !d.bt_powered {
                "Bluetooth is Off"
            } else if d.bt_scanning {
                "Searching..."
            } else {
                "No Devices Found"
            };
            text_centered(pm, &cx.fonts.regular, 13.0, mx, my + 22.0, th.c[8], a, msg);
        } else {
            // layout: section labels + 48px rows
            let mut items: Vec<(Option<usize>, &str)> = Vec::new();
            let mut last_rank = 9;
            for (i, dev) in d.bt_devices.iter().enumerate() {
                let rank = if dev.connected {
                    0
                } else if dev.paired {
                    1
                } else {
                    2
                };
                if rank != last_rank {
                    last_rank = rank;
                    items.push((None, ["CONNECTED", "MY DEVICES", "OTHER DEVICES"][rank]));
                }
                items.push((Some(i), ""));
            }
            let content: f32 = items
                .iter()
                .map(|(i, _)| if i.is_some() { 48.0 } else { 14.0 })
                .sum::<f32>()
                + 8.0 * (items.len() as f32 - 1.0);
            self.dash_scroll = self.dash_scroll.clamp(0.0, (content - view_h).max(0.0));
            self.dash_scroll_a.set(self.dash_scroll);
            let mut y = top
                - self
                    .dash_scroll_a
                    .value()
                    .clamp(0.0, (content - view_h).max(0.0));
            for (idx, label) in &items {
                match idx {
                    None => {
                        if y + 14.0 > top - 4.0 && y < top + view_h {
                            Self::bold(pm, cx, 10.0, ix + 20.0, y + 7.0, th.c[8], a, label);
                        }
                        y += 14.0 + 8.0;
                    }
                    Some(i) => {
                        if y + 48.0 > top - 4.0 && y < top + view_h {
                            let dev = &d.bt_devices[*i];
                            let bg = if dev.connected {
                                rgba(th.c[4], 0.2 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, ix + 16.0, y, iw - 32.0, 48.0, 12.0, bg);
                            let col = if dev.connected { th.c[4] } else { th.c[15] };
                            bt_icon(pm, ix + 16.0 + 20.0, y + 24.0, 15.0, rgba(col, a));
                            let nm = elide(
                                &cx.fonts.bold,
                                13.0,
                                &dev.name,
                                iw - 32.0 - 36.0 - 12.0 - 40.0,
                            );
                            Self::bold(pm, cx, 13.0, ix + 16.0 + 36.0, y + 17.0, col, a, &nm);
                            let status = if dev.connected {
                                "Connected"
                            } else if dev.paired {
                                "Paired"
                            } else {
                                "Not Paired"
                            };
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                ix + 16.0 + 36.0,
                                y + 33.0,
                                th.c[8],
                                a,
                                status,
                            );
                            let bx = ix + iw - 16.0 - 12.0 - 14.0;
                            fill_circle(pm, bx, y + 24.0, 14.0, rgba([255, 255, 255], 0.08 * a));
                            chevron(pm, bx + 1.0, y + 24.0, 4.0, false, rgba(th.c[15], a));
                            if y > top - 24.0 {
                                hits.push(Hit {
                                    x: bx - 14.0,
                                    y: y + 10.0,
                                    w: 28.0,
                                    h: 28.0,
                                    act: Act::BtInfo(*i as u16),
                                });
                                hits.push(Hit {
                                    x: ix + 16.0,
                                    y,
                                    w: iw - 32.0,
                                    h: 48.0,
                                    act: Act::BtRow(*i as u16),
                                });
                            }
                        }
                        y += 48.0 + 8.0;
                    }
                }
            }
        }
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, ix, iy, iw, 64.0, rgba(cover, a));
        Self::dash_header(pm, cx, ix, iy, "Bluetooth", a, hits);
        if d.bt_scanning {
            arc_stroke(
                pm,
                ix + iw - 16.0 - 7.0,
                iy + 32.0,
                6.0,
                cx.vis_phase * 160.0,
                cx.vis_phase * 160.0 + 270.0,
                2.0,
                rgba(th.c[8], a),
            );
        }
    }

    fn dash_bt_detail(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        Self::dash_header(pm, cx, ix, iy, "Device Info", a, hits);
        let Some(dev) = cx.dash.bt_selected() else {
            return;
        };
        let mx = ix + iw / 2.0;
        bt_icon(pm, mx - 0.0, iy + 78.0, 20.0, rgba(th.c[4], a));
        text_centered(
            pm,
            &cx.fonts.bold,
            15.0,
            mx,
            iy + 104.0,
            th.c[15],
            a,
            &elide(&cx.fonts.bold, 15.0, &dev.name, iw - 48.0),
        );
        let status = if dev.connected {
            "Connected"
        } else if dev.paired {
            "Paired"
        } else {
            "Not Paired"
        };
        text_centered(
            pm,
            &cx.fonts.regular,
            12.0,
            mx,
            iy + 124.0,
            th.c[8],
            a,
            status,
        );

        let mut y = iy + 142.0;
        if let Some(b) = dev.battery {
            fill_rrect(
                pm,
                ix + 16.0,
                y,
                iw - 32.0,
                44.0,
                14.0,
                rgba([255, 255, 255], 0.06 * a),
            );
            Self::bold(pm, cx, 13.0, ix + 32.0, y + 22.0, th.c[15], a, "Battery");
            let t = format!("{b}%");
            let tw = text_width(&cx.fonts.bold, 13.0, &t);
            Self::bold(pm, cx, 13.0, ix + iw - 32.0 - tw, y + 22.0, th.c[4], a, &t);
            y += 50.0;
        }
        if dev.paired {
            fill_rrect(
                pm,
                ix + 16.0,
                y,
                iw - 32.0,
                44.0,
                14.0,
                rgba([255, 255, 255], 0.06 * a),
            );
            Self::bold(pm, cx, 13.0, ix + 32.0, y + 22.0, th.c[15], a, "Trusted");
            let tx = ix + iw - 32.0 - 38.0;
            draw_toggle(pm, tx, y + 11.0, self.toggles[2].value(), th.c[2], a);
            hits.push(Hit {
                x: tx - 6.0,
                y: y + 2.0,
                w: 50.0,
                h: 40.0,
                act: Act::BtTrust,
            });
        }
        let bw = iw - 32.0;
        let yb = iy + 336.0 - 16.0 - 44.0;
        let (conn_y, forget) = if dev.paired {
            (yb - 8.0 - 44.0, true)
        } else {
            (yb, false)
        };
        fill_rrect(
            pm,
            ix + 16.0,
            conn_y,
            bw,
            44.0,
            12.0,
            rgba([255, 255, 255], 0.08 * a),
        );
        let lbl = if dev.connected {
            "Disconnect"
        } else if dev.paired {
            "Connect"
        } else {
            "Pair"
        };
        text_centered(
            pm,
            &cx.fonts.regular,
            14.0,
            mx,
            conn_y + 22.0,
            th.c[15],
            a,
            lbl,
        );
        hits.push(Hit {
            x: ix + 16.0,
            y: conn_y,
            w: bw,
            h: 44.0,
            act: Act::BtConnToggle,
        });
        if forget {
            fill_rrect(pm, ix + 16.0, yb, bw, 44.0, 12.0, rgba(th.c[1], 0.15 * a));
            text_centered(
                pm,
                &cx.fonts.regular,
                14.0,
                mx,
                yb + 22.0,
                th.c[1],
                a,
                "Forget This Device",
            );
            hits.push(Hit {
                x: ix + 16.0,
                y: yb,
                w: bw,
                h: 44.0,
                act: Act::BtForget,
            });
        }
    }

    fn draw_updates(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let mx = ix + iw / 2.0;
        Self::bold(
            pm,
            cx,
            15.0,
            mx - 48.0,
            iy + 28.0,
            th.c[15],
            a,
            "System updates",
        );
        if d.update_auth {
            let err = !d.update_auth_error.is_empty();
            let status = if err {
                d.update_auth_error.clone()
            } else {
                "Enter your password to update".to_string()
            };
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                mx,
                iy + 52.0,
                if err { th.c[1] } else { th.c[15] },
                a,
                &status,
            );
            let fx = ix + 16.0;
            let fy = iy + 64.0;
            let fw = iw - 32.0;
            fill_rrect(pm, fx, fy, fw, 34.0, 10.0, rgba([255, 255, 255], 0.07 * a));
            stroke_rrect(
                pm,
                fx + 0.5,
                fy + 0.5,
                fw - 1.0,
                33.0,
                10.0,
                1.0,
                rgba(th.c[4], a * 0.8),
            );
            let n = d.update_password.chars().count();
            if n == 0 {
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    12.0,
                    fx + 12.0,
                    fy + 21.0,
                    th.c[8],
                    a * 0.8,
                    "Password",
                );
                line(
                    pm,
                    fx + 12.0,
                    fy + 8.0,
                    fx + 12.0,
                    fy + 26.0,
                    1.2,
                    rgba(th.c[15], a * 0.8),
                );
            } else {
                let chars: Vec<char> = std::iter::repeat('•').take(n).collect();
                let cursor = d.update_password_edit.cursor.min(n);
                let max_w = fw - 24.0;
                let (start, end) =
                    crate::input::visible_range(&chars, cursor, &cx.fonts.regular, 13.0, max_w);
                let shown: String = chars[start..end].iter().collect();
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    fx + 12.0,
                    fy + 21.0,
                    th.c[15],
                    a,
                    &shown,
                );
                let cxp = fx
                    + 12.0
                    + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 13.0);
                line(
                    pm,
                    cxp + 0.5,
                    fy + 8.0,
                    cxp + 0.5,
                    fy + 26.0,
                    1.2,
                    rgba(th.c[15], a * 0.8),
                );
            }
            text_centered(
                pm,
                &cx.fonts.regular,
                10.5,
                mx,
                iy + 112.0,
                th.c[8],
                a * 0.9,
                "Sent to sudo over stdin; never stored",
            );
            let bw = (iw - 32.0 - 12.0) / 2.0;
            let by = iy + 124.0;
            let bh = 36.0;
            let x1 = ix + 16.0;
            fill_rrect(pm, x1, by, bw, bh, 11.0, rgba(th.c[2], a));
            let lbl = "Start update";
            let lw = text_width(&cx.fonts.bold, 12.0, lbl);
            Self::bold(
                pm,
                cx,
                12.0,
                x1 + bw / 2.0 - lw / 2.0,
                by + 18.0,
                [0, 0, 0],
                a,
                lbl,
            );
            hits.push(Hit {
                x: x1,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateRun,
            });
            let x2 = x1 + bw + 12.0;
            fill_rrect(pm, x2, by, bw, bh, 11.0, rgba([255, 255, 255], 0.08 * a));
            text_centered(
                pm,
                &cx.fonts.regular,
                12.0,
                x2 + bw / 2.0,
                by + 18.0,
                th.c[15],
                a,
                "Cancel",
            );
            hits.push(Hit {
                x: x2,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateClose,
            });
            return;
        }
        let status = if d.update_running {
            "Updating system…".to_string()
        } else if d.update_checking {
            "Checking for updates…".to_string()
        } else if !d.update_status.is_empty() {
            d.update_status.clone()
        } else if d.update_count > 0 {
            format!(
                "{} package{} available",
                d.update_count,
                if d.update_count == 1 { "" } else { "s" }
            )
        } else {
            "System is up to date".to_string()
        };
        let status_bad = d.update_status.starts_with("Update failed")
            || d.update_status.starts_with("Check failed");
        let shown_status = elide(&cx.fonts.regular, 13.0, &status, iw - 32.0);
        text_centered(
            pm,
            &cx.fonts.regular,
            13.0,
            mx,
            iy + 52.0,
            if status_bad { th.c[1] } else { th.c[15] },
            a,
            &shown_status,
        );
        let detail = if d.update_running {
            if d.update_progress.is_empty() {
                "Starting pacman -Syu…".to_string()
            } else {
                d.update_progress.clone()
            }
        } else if d.update_count > 0 && !d.update_packages.is_empty() {
            let preview: Vec<&str> = d
                .update_packages
                .iter()
                .take(3)
                .map(|s| s.as_str())
                .collect();
            let mut s = preview.join(", ");
            if d.update_count > preview.len() {
                s.push_str(&format!(" +{} more", d.update_count - preview.len()));
            }
            s
        } else {
            String::new()
        };
        if !detail.is_empty() {
            let shown = elide(&cx.fonts.regular, 11.0, &detail, iw - 32.0);
            text_centered(
                pm,
                &cx.fonts.regular,
                11.0,
                mx,
                iy + 76.0,
                th.c[8],
                a,
                &shown,
            );
        }
        let by = iy + 112.0;
        let bh = 38.0;
        let can_run = d.update_count > 0 && !d.update_running && !d.update_checking;
        if can_run {
            let bw = (iw - 32.0 - 12.0) / 2.0;
            let x1 = ix + 16.0;
            fill_rrect(pm, x1, by, bw, bh, 12.0, rgba(th.c[4], a));
            let lbl = "Update now";
            let lw = text_width(&cx.fonts.bold, 13.0, lbl);
            Self::bold(
                pm,
                cx,
                13.0,
                x1 + bw / 2.0 - lw / 2.0,
                by + 19.0,
                [0, 0, 0],
                a,
                lbl,
            );
            hits.push(Hit {
                x: x1,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateRun,
            });
            let x2 = x1 + bw + 12.0;
            fill_rrect(pm, x2, by, bw, bh, 12.0, rgba([255, 255, 255], 0.08 * a));
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                x2 + bw / 2.0,
                by + 19.0,
                th.c[15],
                a,
                "Later",
            );
            hits.push(Hit {
                x: x2,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateClose,
            });
        } else {
            let x1 = ix + 16.0;
            let bw = iw - 32.0;
            fill_rrect(pm, x1, by, bw, bh, 12.0, rgba([255, 255, 255], 0.08 * a));
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                mx,
                by + 19.0,
                th.c[15],
                a,
                "Close",
            );
            hits.push(Hit {
                x: x1,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateClose,
            });
        }
    }

    /// Full settings window: a sidebar of categories on the left and the selected category's
    /// rows in a scrolling pane on the right. Drawn in the animating content rect like every
    /// other state, so the 400 ms morph and content cross-fade stay untouched.
    #[allow(clippy::too_many_arguments)]
    fn draw_settings(
        &mut self,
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
        let accent = th.c[5];
        const SIDEBAR_W: f32 = 200.0;

        // Sidebar. Classic keeps the flat full-height column with a hairline divider. Both Notch
        // presets inset a floating rounded rail inside the black panel instead: the rail sits
        // 15 px from the panel edge (10 px inside the padded content rect) parallel to the
        // bottom corner curve, so the sidebar reads as part of the notch design instead of a
        // square strip clipped by the silhouette.
        let notch = cx.cfg.appearance.is_notch();
        let (sb_x, sb_y, sb_w, sb_h, sb_r) = if notch {
            (ix + 10.0, iy + 10.0, 186.0, ih - 20.0, 22.0)
        } else {
            (ix, iy, SIDEBAR_W, ih, 0.0)
        };
        if notch {
            fill_rrect(
                pm,
                sb_x,
                sb_y,
                sb_w,
                sb_h,
                sb_r,
                rgba([255, 255, 255], 0.045 * a),
            );
            stroke_rrect(
                pm,
                sb_x + 0.5,
                sb_y + 0.5,
                sb_w - 1.0,
                sb_h - 1.0,
                sb_r,
                1.0,
                rgba([255, 255, 255], 0.07 * a),
            );
        } else {
            fill_rect(pm, sb_x, sb_y, sb_w, sb_h, rgba([255, 255, 255], 0.035 * a));
            line(
                pm,
                ix + SIDEBAR_W,
                iy + 12.0,
                ix + SIDEBAR_W,
                iy + ih - 12.0,
                1.0,
                rgba([255, 255, 255], 0.06 * a),
            );
        }

        // sidebar header: back button + window title
        let (hdr_cx, hdr_cy, title_x) = if notch {
            (sb_x + 28.0, sb_y + 30.0, sb_x + 52.0)
        } else {
            (ix + 32.0, iy + 32.0, ix + 58.0)
        };
        fill_circle(pm, hdr_cx, hdr_cy, 16.0, rgba([255, 255, 255], 0.1 * a));
        chevron(pm, hdr_cx, hdr_cy, 5.0, true, rgba(th.c[15], a));
        Self::bold(pm, cx, 17.0, title_x, hdr_cy, th.c[15], a, "Settings");
        hits.push(Hit {
            x: hdr_cx - 20.0,
            y: hdr_cy - 20.0,
            w: 40.0,
            h: 40.0,
            act: Act::DashBack,
        });

        // category list, grouped into ISLAND and SYSTEM headings
        let cats = &crate::config::CATEGORIES;
        let sel = cx.dash.set_cat.min(cats.len().saturating_sub(1));
        let mut cy = if notch { sb_y + 54.0 } else { iy + 60.0 };
        let group_x = if notch { sb_x + 14.0 } else { ix + 18.0 };
        let row_x = if notch { sb_x + 8.0 } else { ix + 12.0 };
        let row_w = if notch { sb_w - 16.0 } else { SIDEBAR_W - 24.0 };
        let icon_dx = if notch { 20.0 } else { 22.0 };
        let text_dx = if notch { 40.0 } else { 42.0 };
        let mut group = "";
        for (i, cat) in cats.iter().enumerate() {
            if cat.group != group {
                if !group.is_empty() {
                    cy += 6.0;
                }
                Self::bold(
                    pm,
                    cx,
                    10.0,
                    group_x,
                    cy + 9.5,
                    th.c[8],
                    a * 0.75,
                    cat.group,
                );
                cy += 18.0;
                group = cat.group;
            }
            let x = row_x;
            let w = row_w;
            let row_h = 29.0;
            let on = i == sel;
            let hov = cx.hover == Some(Act::SetCat(i as u8));
            if on {
                fill_rrect(pm, x, cy, w, row_h, 9.0, rgba([255, 255, 255], 0.10 * a));
            } else if hov {
                fill_rrect(pm, x, cy, w, row_h, 9.0, rgba([255, 255, 255], 0.05 * a));
            }
            let col = if on { th.c[15] } else { th.c[8] };
            cat_icon(
                pm,
                cat.icon,
                x + icon_dx,
                cy + row_h / 2.0,
                16.0,
                rgba(if on { accent } else { col }, a),
            );
            Self::bold(
                pm,
                cx,
                13.0,
                x + text_dx,
                cy + row_h / 2.0,
                col,
                a,
                cat.name,
            );
            hits.push(Hit {
                x,
                y: cy,
                w,
                h: row_h,
                act: Act::SetCat(i as u8),
            });
            cy += 30.0;
        }

        // sidebar footer: config file location
        let path = "~/.config/island-shell/config.json";
        let (footer_x, footer_y, footer_w) = if notch {
            (sb_x + 18.0, sb_y + sb_h - 18.0, sb_w - 32.0)
        } else {
            (ix + 16.0, iy + ih - 22.0, SIDEBAR_W - 32.0)
        };
        let shown = elide_start(&cx.fonts.regular, 10.0, path, footer_w);
        draw_text(
            pm,
            &cx.fonts.regular,
            10.0,
            footer_x,
            footer_y,
            th.c[8],
            a * 0.8,
            &shown,
        );

        // content pane geometry
        let px0 = ix + SIDEBAR_W + 28.0;
        let pw = (iw - SIDEBAR_W - 56.0).max(40.0);
        let pane_x = ix + SIDEBAR_W + 1.0;
        let pane_w = iw - SIDEBAR_W - 1.0;
        let t = self.pulse.value().clamp(0.0, 1.0);
        let cur = SettingsView {
            cat: sel,
            page: cx.dash.set_page,
        };
        let prev = self.settings_prev;
        let animating = prev.is_some() && t < 1.0;
        let dir = self.settings_dir;
        // The outgoing page clears out very quickly, then the incoming page glides in: a full
        // crossfade ghosted two different row layouts over each other at the same positions.
        let out_p = if animating { (t * 4.0).min(1.0) } else { 1.0 };
        let in_p = if animating {
            ((t - 0.12) / 0.88).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let old_a = a * (1.0 - out_p);
        let old_dx = -dir * 10.0 * out_p;
        let in_a = a * in_p;
        let in_dx = dir * 14.0 * (1.0 - in_p);

        // Global search: replaces the normal category pane with grouped matching rows.
        let query = cx.dash.set_search.trim();
        if !query.is_empty() {
            self.draw_settings_search_pane(pm, cx, ix, iy, iw, ih, a, query, hits);
            let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
            fill_rect(pm, pane_x, iy, pane_w, 88.0, rgba(cover, a));
            let n = crate::config::search_rows(query).len();
            Self::bold(pm, cx, 20.0, px0, iy + 34.0, th.c[15], a, "Search");
            let desc = format!(
                "{} {} for \"{}\"",
                n,
                if n == 1 { "match" } else { "matches" },
                query
            );
            draw_text(
                pm,
                &cx.fonts.regular,
                12.0,
                px0,
                iy + 58.0,
                th.c[8],
                a,
                &desc,
            );
            line(
                pm,
                px0,
                iy + 76.0,
                px0 + pw,
                iy + 76.0,
                1.0,
                rgba([255, 255, 255], 0.06 * a),
            );
            self.draw_settings_search_box(pm, cx, px0, iy, pw, a, hits);
            return;
        }

        // outgoing pane first (leaves quickly), then the incoming active pane
        if animating && old_a > 0.001 {
            if let Some(old) = prev {
                let old_scroll = self.settings_prev_scroll;
                let mut discard = Vec::new();
                self.draw_settings_pane(
                    pm,
                    cx,
                    ix,
                    iy,
                    iw,
                    ih,
                    old_a,
                    old,
                    old_scroll,
                    old_dx,
                    false,
                    &mut discard,
                );
            }
        }
        self.draw_settings_pane(pm, cx, ix, iy, iw, ih, in_a, cur, 0.0, in_dx, true, hits);

        // solid header background hides scrolled rows; headers fade/slide over it
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, pane_x, iy, pane_w, 88.0, rgba(cover, a));
        if animating && old_a > 0.001 {
            if let Some(old) = prev {
                self.draw_settings_header(pm, cx, px0, iy, pw, old_a, old, old_dx);
            }
        }
        self.draw_settings_header(pm, cx, px0, iy, pw, in_a, cur, in_dx);
        if cur.page.is_some() {
            hits.push(Hit {
                x: px0 - 2.0,
                y: iy + 15.0,
                w: 36.0,
                h: 36.0,
                act: Act::SettingsPageBack,
            });
        }
        self.draw_settings_search_box(pm, cx, px0, iy, pw, a, hits);
    }

    /// Draw the rows (or audio device list) of one Settings view. `interactive` updates the
    /// shared scroll state and pushes hits; the outgoing pane during a transition passes false.
    #[allow(clippy::too_many_arguments)]
    fn draw_settings_pane(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        ih: f32,
        a: f32,
        view: SettingsView,
        scroll_in: f32,
        dx: f32,
        interactive: bool,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let accent = th.c[5];
        const SIDEBAR_W: f32 = 200.0;
        let cat_idx = view
            .cat
            .min(crate::config::CATEGORIES.len().saturating_sub(1));
        let px = ix + SIDEBAR_W + 28.0 + dx;
        let pw = (iw - SIDEBAR_W - 56.0).max(40.0);
        let top = iy + 88.0;
        let view_h = (ih - 88.0 - 20.0).max(0.0);

        // in-Settings picker subpages (audio output/input devices, cursor theme)
        if let Some(page) = view.page {
            use crate::dash::SetPage;
            if let SetPage::DefaultApp(app_kind) = page {
                let browsers = &cx.dash.app_choices;
                let n = browsers.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No applications found",
                    );
                } else {
                    let content = n as f32 * 56.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, (name, id)) in browsers.iter().enumerate() {
                        let h = 56.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let sel = *id == cx.dash.default_apps[app_kind.min(3) as usize];
                            let hov = cx.hover == Some(Act::SetBrowser(i as u16));
                            let bg = if sel {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let room = if sel { pw - 32.0 - 36.0 } else { pw - 32.0 };
                            let label = elide(&cx.fonts.regular, 13.0, name, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &label,
                            );
                            let sub = elide(&cx.fonts.regular, 11.0, id, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 39.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                            if sel {
                                let kx = px + pw - 24.0;
                                let ky = y + 28.0;
                                fill_circle(pm, kx, ky, 9.0, rgba(accent, a));
                                line(pm, kx - 3.5, ky, kx - 1.0, ky + 2.5, 1.8, rgba(th.c[0], a));
                                line(
                                    pm,
                                    kx - 1.0,
                                    ky + 2.5,
                                    kx + 4.0,
                                    ky - 3.0,
                                    1.8,
                                    rgba(th.c[0], a),
                                );
                            }
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::SetBrowser(i as u16),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }
            let theme_page = match page {
                SetPage::CursorTheme => Some((
                    0u8,
                    &cx.dash.cursor_themes,
                    &cx.dash.cursor_theme,
                    "No cursor themes found",
                )),
                SetPage::IconTheme => Some((
                    1u8,
                    &cx.dash.icon_themes,
                    &cx.dash.icon_theme,
                    "No icon themes found",
                )),
                SetPage::GtkTheme => Some((
                    2u8,
                    &cx.dash.gtk_themes,
                    &cx.dash.gtk_theme,
                    "No GTK themes found",
                )),
                _ => None,
            };
            if let Some((kind, themes, current, empty_msg)) = theme_page {
                let n = themes.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        empty_msg,
                    );
                } else {
                    let content = n as f32 * 48.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, theme) in themes.iter().enumerate() {
                        let h = 48.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let sel = *theme == *current;
                            let hov = cx.hover == Some(Act::SetThemeChoice(kind, i as u16));
                            let bg = if sel {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let room = if sel { pw - 32.0 - 36.0 } else { pw - 32.0 };
                            let label = elide(&cx.fonts.regular, 13.0, theme, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 28.0,
                                th.c[15],
                                a,
                                &label,
                            );
                            if sel {
                                let kx = px + pw - 24.0;
                                let ky = y + 24.0;
                                fill_circle(pm, kx, ky, 9.0, rgba(accent, a));
                                line(pm, kx - 3.5, ky, kx - 1.0, ky + 2.5, 1.8, rgba(th.c[0], a));
                                line(
                                    pm,
                                    kx - 1.0,
                                    ky + 2.5,
                                    kx + 4.0,
                                    ky - 3.0,
                                    1.8,
                                    rgba(th.c[0], a),
                                );
                            }
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::SetThemeChoice(kind, i as u16),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }
            if matches!(page, SetPage::AudioOut | SetPage::AudioIn) {
                let (kind, devices, current) = match page {
                    SetPage::AudioOut => (0u8, &cx.dash.audio.sinks, &cx.dash.audio.default_sink),
                    SetPage::AudioIn => {
                        (1u8, &cx.dash.audio.sources, &cx.dash.audio.default_source)
                    }
                    SetPage::CursorTheme
                    | SetPage::IconTheme
                    | SetPage::GtkTheme
                    | SetPage::DefaultApp(_)
                    | SetPage::AudioProfile
                    | SetPage::AppVolume
                    | SetPage::Bluetooth
                    | SetPage::Keybinds => unreachable!(),
                };
                let n = devices.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No audio devices found",
                    );
                } else {
                    let content = n as f32 * 56.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, dev) in devices.iter().enumerate() {
                        let h = 56.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let sel = !current.is_empty() && dev.name == *current;
                            let hov = cx.hover == Some(Act::SetAudioDevice(kind, i as u16));
                            let bg = if sel {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let label = if dev.desc.is_empty() {
                                dev.name.as_str()
                            } else {
                                dev.desc.as_str()
                            };
                            let room = if sel { pw - 32.0 - 36.0 } else { pw - 32.0 };
                            let shown = elide(&cx.fonts.regular, 13.0, label, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &shown,
                            );
                            let sub = elide(&cx.fonts.regular, 11.0, &dev.name, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 39.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                            if sel {
                                let kx = px + pw - 24.0;
                                let ky = y + 28.0;
                                fill_circle(pm, kx, ky, 9.0, rgba(accent, a));
                                line(pm, kx - 3.5, ky, kx - 1.0, ky + 2.5, 1.8, rgba(th.c[0], a));
                                line(
                                    pm,
                                    kx - 1.0,
                                    ky + 2.5,
                                    kx + 4.0,
                                    ky - 3.0,
                                    1.8,
                                    rgba(th.c[0], a),
                                );
                            }
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::SetAudioDevice(kind, i as u16),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }

            if page == SetPage::AudioProfile {
                let mut items: Vec<(
                    u8,
                    u16,
                    &crate::audio::AudioCard,
                    &crate::audio::AudioProfile,
                )> = Vec::new();
                for (ci, card) in cx.dash.audio.cards.iter().enumerate() {
                    for (pi, p) in card.profiles.iter().enumerate() {
                        if p.available || p.name == card.active {
                            items.push((ci as u8, pi as u16, card, p));
                        }
                    }
                }
                let n = items.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No audio profiles found",
                    );
                } else {
                    let content = n as f32 * 56.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, (ci, pi, card, prof)) in items.iter().enumerate() {
                        let h = 56.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let sel = prof.name == card.active;
                            let hov = cx.hover == Some(Act::SetCardProfile(*ci, *pi));
                            let bg = if sel {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let label = if prof.desc.is_empty() {
                                prof.name.as_str()
                            } else {
                                prof.desc.as_str()
                            };
                            let room = if sel { pw - 32.0 - 36.0 } else { pw - 32.0 };
                            let shown = elide(&cx.fonts.regular, 13.0, label, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &shown,
                            );
                            let card_label = if card.desc.is_empty() {
                                card.name.as_str()
                            } else {
                                card.desc.as_str()
                            };
                            let sub = format!("{card_label} · {}", prof.name);
                            let sub = elide(&cx.fonts.regular, 11.0, &sub, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 39.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                            if sel {
                                let kx = px + pw - 24.0;
                                let ky = y + 28.0;
                                fill_circle(pm, kx, ky, 9.0, rgba(accent, a));
                                line(pm, kx - 3.5, ky, kx - 1.0, ky + 2.5, 1.8, rgba(th.c[0], a));
                                line(
                                    pm,
                                    kx - 1.0,
                                    ky + 2.5,
                                    kx + 4.0,
                                    ky - 3.0,
                                    1.8,
                                    rgba(th.c[0], a),
                                );
                            }
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::SetCardProfile(*ci, *pi),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }

            if page == SetPage::AppVolume {
                let apps = &cx.dash.audio.apps;
                let n = apps.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No apps are playing audio",
                    );
                } else {
                    let content = n as f32 * 64.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, app) in apps.iter().enumerate() {
                        let h = 64.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let hov = cx.hover == Some(Act::AppVolume(app.id));
                            let bg = if hov {
                                rgba([255, 255, 255], 0.08 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let label = elide(&cx.fonts.regular, 13.0, &app.name, pw - 32.0 - 70.0);
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &label,
                            );
                            let val = if app.muted {
                                "Muted".to_string()
                            } else {
                                format!("{}%", (app.volume * 100.0).round() as i32)
                            };
                            let vw = text_width(&cx.fonts.bold, 12.0, &val);
                            Self::bold(
                                pm,
                                cx,
                                12.0,
                                px + pw - 16.0 - vw,
                                y + 21.0,
                                th.c[15],
                                a,
                                &val,
                            );
                            let tx = px + 16.0;
                            let tw = (pw - 32.0).max(10.0);
                            let ty = y + 38.0;
                            fill_rrect(pm, tx, ty, tw, 8.0, 4.0, rgba([255, 255, 255], 0.12 * a));
                            let level = app.volume.clamp(0.0, 1.0);
                            if level > 0.0 {
                                fill_rrect(
                                    pm,
                                    tx,
                                    ty,
                                    (tw * level).max(8.0),
                                    8.0,
                                    4.0,
                                    rgba(if app.muted { th.c[8] } else { th.c[2] }, a),
                                );
                            }
                            let kx = (tx + tw * level).clamp(tx + 4.0, tx + tw - 4.0);
                            fill_circle(pm, kx, ty + 4.0, 6.0, rgba([255, 255, 255], a));
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::AppVolume(app.id),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }

            if page == SetPage::Bluetooth {
                let scanning = cx.dash.bt_scanning;
                let devices = &cx.dash.bt_devices;
                let n = devices.len();
                let device_content = if n > 0 {
                    n as f32 * 56.0 + (n.saturating_sub(1) as f32) * 8.0
                } else {
                    24.0
                };
                let content = 44.0 + 8.0 + device_content;
                let max_scroll = (content - view_h).max(0.0);
                let shown = if interactive {
                    self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                    self.dash_scroll_a.set(self.dash_scroll);
                    self.settings_scroll_shown = self.dash_scroll_a.value().clamp(0.0, max_scroll);
                    self.settings_scroll_shown
                } else {
                    scroll_in.clamp(0.0, max_scroll)
                };
                let mut y = top - shown;
                let scan_hov = cx.hover == Some(Act::BtScanNow);
                if y + 44.0 > top - 4.0 && y < top + view_h {
                    let hy = y.max(top);
                    let hb = (y + 44.0).min(top + view_h);
                    fill_rrect(
                        pm,
                        px,
                        y,
                        pw,
                        44.0,
                        12.0,
                        rgba([255, 255, 255], if scan_hov { 0.09 } else { 0.06 } * a),
                    );
                    if interactive && cx.dash.set_focus == Some(0) {
                        stroke_rrect(
                            pm,
                            px + 0.5,
                            y + 0.5,
                            pw - 1.0,
                            43.0,
                            12.0,
                            1.5,
                            rgba(accent, a * 0.9),
                        );
                    }
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + 16.0,
                        y + 22.0,
                        th.c[15],
                        a,
                        if scanning {
                            "Scanning…"
                        } else {
                            "Scan for devices"
                        },
                    );
                    if hb > hy {
                        hits.push(Hit {
                            x: px,
                            y: hy,
                            w: pw,
                            h: hb - hy,
                            act: Act::BtScanNow,
                        });
                    }
                }
                y += 44.0 + 8.0;
                if n == 0 {
                    if y + 24.0 > top - 4.0 && y < top + view_h {
                        text_centered(
                            pm,
                            &cx.fonts.regular,
                            12.0,
                            px + pw / 2.0,
                            y + 12.0,
                            th.c[8],
                            a,
                            if scanning {
                                "Searching for Bluetooth devices…"
                            } else {
                                "No Bluetooth devices found"
                            },
                        );
                    }
                } else {
                    for (i, dev) in devices.iter().enumerate() {
                        let h = 56.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let hov = cx.hover == Some(Act::BtDevice(i as u16));
                            let bg = if dev.connected {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(1 + i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let label = elide(&cx.fonts.regular, 13.0, &dev.name, pw - 32.0 - 80.0);
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &label,
                            );
                            let mut sub = if dev.connected {
                                "Connected".to_string()
                            } else if dev.paired {
                                "Paired".to_string()
                            } else {
                                "Available".to_string()
                            };
                            if let Some(b) = dev.battery {
                                sub.push_str(&format!(" · {b}%"));
                            }
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 39.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                            let val = if dev.connected {
                                "Disconnect"
                            } else if dev.paired {
                                "Connect"
                            } else {
                                "Pair"
                            };
                            let vw = text_width(&cx.fonts.regular, 11.0, val);
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + pw - 16.0 - vw,
                                y + 21.0,
                                if dev.connected { th.c[2] } else { th.c[8] },
                                a,
                                val,
                            );
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::BtDevice(i as u16),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }

            if page == SetPage::Keybinds {
                let binds = &cx.dash.keybinds;
                let n = binds.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No keybinds found in keybinds.lua",
                    );
                    return;
                }
                let add_h = match cx.dash.keybind_add {
                    Some(crate::dash::KeybindAdd::Cmd { .. }) => 58.0,
                    _ => 44.0,
                };
                let content = add_h + 8.0 + n as f32 * 58.0 + (n.saturating_sub(1) as f32) * 8.0;
                let max_scroll = (content - view_h).max(0.0);
                let shown = if interactive {
                    self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                    self.dash_scroll_a.set(self.dash_scroll);
                    self.settings_scroll_shown = self.dash_scroll_a.value().clamp(0.0, max_scroll);
                    self.settings_scroll_shown
                } else {
                    scroll_in.clamp(0.0, max_scroll)
                };
                let mut y = top - shown;
                if y + add_h > top - 4.0 && y < top + view_h {
                    let hy = y.max(top);
                    let hb = (y + add_h).min(top + view_h);
                    let hov = cx.hover == Some(Act::BindAdd);
                    let active = cx.dash.keybind_add.is_some();
                    let bg = if active {
                        rgba(accent, 0.16 * a)
                    } else if hov {
                        rgba([255, 255, 255], 0.09 * a)
                    } else {
                        rgba([255, 255, 255], 0.06 * a)
                    };
                    fill_rrect(pm, px, y, pw, add_h, 12.0, bg);
                    if interactive && cx.dash.set_focus == Some(0) {
                        stroke_rrect(
                            pm,
                            px + 0.5,
                            y + 0.5,
                            pw - 1.0,
                            add_h - 1.0,
                            12.0,
                            1.5,
                            rgba(accent, a * 0.9),
                        );
                    }
                    match &cx.dash.keybind_add {
                        None => {
                            Self::bold(
                                pm,
                                cx,
                                13.0,
                                px + 16.0,
                                y + 26.0,
                                accent,
                                a,
                                "+ Add keybind",
                            );
                        }
                        Some(crate::dash::KeybindAdd::Key) => {
                            Self::bold(
                                pm,
                                cx,
                                13.0,
                                px + 16.0,
                                y + 26.0,
                                accent,
                                a,
                                "Press shortcut… (Esc to cancel)",
                            );
                        }
                        Some(crate::dash::KeybindAdd::Cmd { key, buf, edit }) => {
                            let k = elide(&cx.fonts.bold, 12.0, key, pw - 32.0);
                            Self::bold(pm, cx, 12.0, px + 16.0, y + 20.0, th.c[15], a, &k);
                            if buf.is_empty() {
                                draw_text(
                                    pm,
                                    &cx.fonts.regular,
                                    11.5,
                                    px + 16.0,
                                    y + 44.0,
                                    th.c[8],
                                    a * 0.9,
                                    "Command to run… (Enter saves, Esc cancels)",
                                );
                                line(
                                    pm,
                                    px + 15.5,
                                    y + 33.0,
                                    px + 15.5,
                                    y + 47.0,
                                    1.2,
                                    rgba(th.c[15], a * 0.8),
                                );
                            } else {
                                let chars: Vec<char> = buf.chars().collect();
                                let cursor = edit.cursor.min(chars.len());
                                let max_w = pw - 32.0;
                                let (start, end) = crate::input::visible_range(
                                    &chars,
                                    cursor,
                                    &cx.fonts.regular,
                                    11.5,
                                    max_w,
                                );
                                if let Some((sa, sb)) = edit.selection(buf) {
                                    let va = sa.max(start);
                                    let vb = sb.min(end);
                                    if vb > va {
                                        let sx = px
                                            + 16.0
                                            + crate::input::width_range(
                                                &chars,
                                                start,
                                                va,
                                                &cx.fonts.regular,
                                                11.5,
                                            );
                                        let sw = crate::input::width_range(
                                            &chars,
                                            va,
                                            vb,
                                            &cx.fonts.regular,
                                            11.5,
                                        );
                                        fill_rect(
                                            pm,
                                            sx,
                                            y + 32.0,
                                            sw,
                                            15.0,
                                            rgba(th.c[4], 0.32 * a),
                                        );
                                    }
                                }
                                let shown: String = chars[start..end].iter().collect();
                                draw_text(
                                    pm,
                                    &cx.fonts.regular,
                                    11.5,
                                    px + 16.0,
                                    y + 44.0,
                                    th.c[15],
                                    a,
                                    &shown,
                                );
                                let cxp = px
                                    + 16.0
                                    + crate::input::width_range(
                                        &chars,
                                        start,
                                        cursor,
                                        &cx.fonts.regular,
                                        11.5,
                                    );
                                line(
                                    pm,
                                    cxp + 0.5,
                                    y + 33.0,
                                    cxp + 0.5,
                                    y + 47.0,
                                    1.2,
                                    rgba(th.c[15], a * 0.8),
                                );
                            }
                        }
                    }
                    if interactive && !active && hb > hy {
                        hits.push(Hit {
                            x: px,
                            y: hy,
                            w: pw,
                            h: hb - hy,
                            act: Act::BindAdd,
                        });
                    }
                }
                y += add_h + 8.0;
                let capturing = cx.dash.keybind_key;
                let cmd_editing = cx.dash.keybind_cmd.as_ref().map(|(i, _, _)| *i);
                for (i, b) in binds.iter().enumerate() {
                    let h = 58.0;
                    if y + h > top - 4.0 && y < top + view_h {
                        let hy = y.max(top);
                        let hb = (y + h).min(top + view_h);
                        let hov = cx.hover == Some(Act::BindKey(i as u16))
                            || cx.hover == Some(Act::BindCmd(i as u16));
                        let armed = capturing == Some(i);
                        let editing = cmd_editing == Some(i) && b.command.is_some();
                        let bg = if armed || editing {
                            rgba(accent, 0.16 * a)
                        } else if hov {
                            rgba([255, 255, 255], 0.09 * a)
                        } else {
                            rgba([255, 255, 255], 0.05 * a)
                        };
                        fill_rrect(pm, px, y, pw, h, 12.0, bg);
                        if interactive && cx.dash.set_focus == Some(1 + i) {
                            stroke_rrect(
                                pm,
                                px + 0.5,
                                y + 0.5,
                                pw - 1.0,
                                h - 1.0,
                                12.0,
                                1.5,
                                rgba(accent, a * 0.9),
                            );
                        }
                        if armed {
                            Self::bold(
                                pm,
                                cx,
                                12.0,
                                px + 16.0,
                                y + 20.0,
                                accent,
                                a,
                                "Press keys… (Esc to cancel)",
                            );
                        } else {
                            let key = elide(&cx.fonts.bold, 12.0, &b.key, pw - 32.0);
                            Self::bold(pm, cx, 12.0, px + 16.0, y + 20.0, th.c[15], a, &key);
                        }
                        if editing {
                            if let Some((_, buf, edit)) = &cx.dash.keybind_cmd {
                                let chars: Vec<char> = buf.chars().collect();
                                let cursor = edit.cursor.min(chars.len());
                                let max_w = pw - 32.0;
                                let (start, end) = crate::input::visible_range(
                                    &chars,
                                    cursor,
                                    &cx.fonts.regular,
                                    11.5,
                                    max_w,
                                );
                                if let Some((sa, sb)) = edit.selection(buf) {
                                    let va = sa.max(start);
                                    let vb = sb.min(end);
                                    if vb > va {
                                        let sx = px
                                            + 16.0
                                            + crate::input::width_range(
                                                &chars,
                                                start,
                                                va,
                                                &cx.fonts.regular,
                                                11.5,
                                            );
                                        let sw = crate::input::width_range(
                                            &chars,
                                            va,
                                            vb,
                                            &cx.fonts.regular,
                                            11.5,
                                        );
                                        fill_rect(
                                            pm,
                                            sx,
                                            y + 32.0,
                                            sw,
                                            15.0,
                                            rgba(th.c[4], 0.32 * a),
                                        );
                                    }
                                }
                                let shown: String = chars[start..end].iter().collect();
                                draw_text(
                                    pm,
                                    &cx.fonts.regular,
                                    11.5,
                                    px + 16.0,
                                    y + 44.0,
                                    th.c[15],
                                    a,
                                    &shown,
                                );
                                let cxp = px
                                    + 16.0
                                    + crate::input::width_range(
                                        &chars,
                                        start,
                                        cursor,
                                        &cx.fonts.regular,
                                        11.5,
                                    );
                                line(
                                    pm,
                                    cxp + 0.5,
                                    y + 33.0,
                                    cxp + 0.5,
                                    y + 47.0,
                                    1.2,
                                    rgba(th.c[15], a * 0.8),
                                );
                            }
                        } else {
                            let sub = elide(&cx.fonts.regular, 11.0, &b.action, pw - 32.0);
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 42.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                        }
                        if interactive && hb > hy {
                            let mid = y + h / 2.0;
                            let top_end = mid.min(hb);
                            if top_end > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: top_end - hy,
                                    act: Act::BindKey(i as u16),
                                });
                            }
                            if b.command.is_some() {
                                let bot_start = mid.max(hy);
                                if hb > bot_start {
                                    hits.push(Hit {
                                        x: px,
                                        y: bot_start,
                                        w: pw,
                                        h: hb - bot_start,
                                        act: Act::BindCmd(i as u16),
                                    });
                                }
                            }
                        }
                    }
                    y += h + 8.0;
                }
                return;
            }
        }

        // rows (drawn before the header cover so scrolled rows slide under it)
        let rows = crate::config::CATEGORIES[cat_idx].rows;
        let mut all_rows: Vec<&crate::config::Row> = rows.iter().collect();
        let reset_row = crate::config::Row {
            kind: crate::config::RowKind::Action,
            label: "Reset this category",
            id: crate::config::A_RESET_CATEGORY,
            hint: "Restore the default values for this page",
        };
        if crate::config::category_resettable(cat_idx) {
            all_rows.push(&reset_row);
        }
        let content: f32 = all_rows
            .iter()
            .map(|r| crate::config::row_height(r))
            .sum::<f32>()
            + 8.0 * (all_rows.len().saturating_sub(1)) as f32;
        let max_scroll = (content - view_h).max(0.0);
        let shown = if interactive {
            self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
            self.dash_scroll_a.set(self.dash_scroll);
            self.settings_scroll_shown = self.dash_scroll_a.value().clamp(0.0, max_scroll);
            self.settings_scroll_shown
        } else {
            scroll_in.clamp(0.0, max_scroll)
        };
        let mut y = top - shown;

        let mut focus_i = 0usize;
        for row in all_rows {
            let h = crate::config::row_height(row);
            let focusable = !matches!(
                row.kind,
                crate::config::RowKind::Section | crate::config::RowKind::Info
            );
            let focused = interactive && focusable && cx.dash.set_focus == Some(focus_i);
            if focusable {
                focus_i += 1;
            }
            let visible = y + h > top - 4.0 && y < top + view_h;
            if visible {
                let hy = y.max(top);
                let hb = (y + h).min(top + view_h);
                self.draw_settings_row(pm, cx, px, pw, y, h, hy, hb, a, row, hits);
                if focused {
                    stroke_rrect(
                        pm,
                        px + 0.5,
                        y + 0.5,
                        pw - 1.0,
                        h - 1.0,
                        12.0,
                        1.5,
                        rgba(accent, a * 0.9),
                    );
                }
            }
            y += h + 8.0;
        }
    }

    /// Search input drawn at the right of the Settings content header.
    fn draw_settings_search_box(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        px0: f32,
        iy: f32,
        pw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let w = 190.0;
        let h = 30.0;
        let x = px0 + pw - w;
        let y = iy + 17.0;
        let editing = cx.dash.set_search_edit;
        let hov = cx.hover == Some(Act::SettingsSearch);
        let bg = if editing {
            0.10
        } else if hov {
            0.08
        } else {
            0.06
        };
        fill_rrect(pm, x, y, w, h, 10.0, rgba([255, 255, 255], bg * a));
        let (bc, ba) = if editing {
            (th.c[4], a * 0.85)
        } else {
            ([255, 255, 255], a * 0.12)
        };
        stroke_rrect(
            pm,
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            10.0,
            1.0,
            rgba(bc, ba),
        );
        let ic = rgba(th.c[8], a);
        arc_stroke(pm, x + 16.0, y + 14.0, 4.0, 0.0, 360.0, 1.5, ic);
        line(pm, x + 19.0, y + 17.0, x + 22.0, y + 20.0, 1.5, ic);
        let tx = x + 32.0;
        let max_w = w - 44.0;
        if cx.dash.set_search.is_empty() {
            draw_text(
                pm,
                &cx.fonts.regular,
                12.0,
                tx,
                y + 15.5,
                th.c[8],
                a * 0.8,
                "Search settings",
            );
            if editing {
                line(pm, tx, y + 8.0, tx, y + 22.0, 1.2, rgba(th.c[15], a * 0.8));
            }
        } else {
            let chars: Vec<char> = cx.dash.set_search.chars().collect();
            let len = chars.len();
            let cursor = cx.dash.set_search_cursor.min(len);
            let sel = cx
                .dash
                .set_search_anchor
                .map(|a| a.min(len))
                .filter(|a| *a != cursor)
                .map(|a| (a.min(cursor), a.max(cursor)));
            let width_range = |a: usize, b: usize| -> f32 {
                if a >= b {
                    0.0
                } else {
                    let sub: String = chars[a..b].iter().collect();
                    text_width(&cx.fonts.regular, 12.0, &sub)
                }
            };
            let mut start = 0usize;
            while start < cursor && width_range(start, cursor) > max_w - 2.0 {
                start += 1;
            }
            let mut end = cursor.max(start);
            while end < len && width_range(start, end + 1) <= max_w {
                end += 1;
            }
            if end <= start && start < len {
                end = start + 1;
            }
            if let Some((sa, sb)) = sel {
                let va = sa.max(start);
                let vb = sb.min(end);
                if vb > va {
                    let sx = tx + width_range(start, va);
                    let sw = width_range(va, vb);
                    fill_rect(pm, sx, y + 5.5, sw, 19.0, rgba(th.c[4], 0.32 * a));
                }
            }
            let shown: String = chars[start..end].iter().collect();
            draw_text(
                pm,
                &cx.fonts.regular,
                12.0,
                tx,
                y + 15.5,
                th.c[15],
                a,
                &shown,
            );
            if editing {
                let cx_pos = tx + width_range(start, cursor);
                line(
                    pm,
                    cx_pos,
                    y + 8.0,
                    cx_pos,
                    y + 22.0,
                    1.2,
                    rgba(th.c[15], a * 0.8),
                );
            }
        }
        hits.push(Hit {
            x,
            y,
            w,
            h,
            act: Act::SettingsSearch,
        });
    }

    /// Draw the grouped global-search result list.
    #[allow(clippy::too_many_arguments)]
    fn draw_settings_search_pane(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        ih: f32,
        a: f32,
        query: &str,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let accent = th.c[5];
        const SIDEBAR_W: f32 = 200.0;
        let px = ix + SIDEBAR_W + 28.0;
        let pw = (iw - SIDEBAR_W - 56.0).max(40.0);
        let top = iy + 88.0;
        let view_h = (ih - 88.0 - 20.0).max(0.0);
        let matches = crate::config::search_rows(query);
        if matches.is_empty() {
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                px + pw / 2.0,
                top + view_h / 2.0,
                th.c[8],
                a,
                "No settings found",
            );
            self.settings_scroll_shown = 0.0;
            return;
        }
        let mut content = 0.0;
        let mut prev = false;
        let mut last_ci = usize::MAX;
        for (ci, row) in &matches {
            if *ci != last_ci {
                if prev {
                    content += 8.0;
                }
                content += 22.0;
                prev = true;
                last_ci = *ci;
            }
            if prev {
                content += 8.0;
            }
            content += crate::config::row_height(row);
            prev = true;
        }
        let max_scroll = (content - view_h).max(0.0);
        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
        self.dash_scroll_a.set(self.dash_scroll);
        self.settings_scroll_shown = self.dash_scroll_a.value().clamp(0.0, max_scroll);
        let mut y = top - self.settings_scroll_shown;
        let mut prev = false;
        let mut last_ci = usize::MAX;
        let mut focus_i = 0usize;
        for (ci, row) in &matches {
            if *ci != last_ci {
                if prev {
                    y += 8.0;
                }
                let h = 22.0;
                if y + h > top - 4.0 && y < top + view_h {
                    let group = crate::config::CATEGORIES[*ci].name.to_uppercase();
                    Self::bold(pm, cx, 10.0, px + 2.0, y + 8.0, th.c[8], a, &group);
                }
                y += h;
                prev = true;
                last_ci = *ci;
            }
            if prev {
                y += 8.0;
            }
            let h = crate::config::row_height(row);
            let focusable = !matches!(
                row.kind,
                crate::config::RowKind::Section | crate::config::RowKind::Info
            );
            let focused = focusable && cx.dash.set_focus == Some(focus_i);
            if focusable {
                focus_i += 1;
            }
            if y + h > top - 4.0 && y < top + view_h {
                let hy = y.max(top);
                let hb = (y + h).min(top + view_h);
                self.draw_settings_row(pm, cx, px, pw, y, h, hy, hb, a, row, hits);
                if focused {
                    stroke_rrect(
                        pm,
                        px + 0.5,
                        y + 0.5,
                        pw - 1.0,
                        h - 1.0,
                        12.0,
                        1.5,
                        rgba(accent, a * 0.9),
                    );
                }
            }
            y += h;
            prev = true;
        }
    }

    /// Draw one settings row card at `(px, y)` with width `pw`/height `h`. Used by both the
    /// category pane and the global search results list.
    #[allow(clippy::too_many_arguments)]
    fn draw_settings_row(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        px: f32,
        pw: f32,
        y: f32,
        h: f32,
        hy: f32,
        hb: f32,
        a: f32,
        row: &crate::config::Row,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let green = th.c[2];
        let hint = row.hint;
        match row.kind {
            crate::config::RowKind::Section => {
                Self::bold(pm, cx, 10.0, px + 2.0, y + 8.0, th.c[8], a, row.label);
            }
            crate::config::RowKind::Toggle => {
                let hov = cx.hover == Some(Act::SetToggle(row.id));
                let bg = if hov { 0.09 } else { 0.05 };
                fill_rrect(pm, px, y, pw, h, 12.0, rgba([255, 255, 255], bg * a));
                let ty = if hint.is_empty() {
                    y + h / 2.0
                } else {
                    y + 20.0
                };
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    ty,
                    th.c[15],
                    a,
                    row.label,
                );
                if !hint.is_empty() {
                    let max_w = (pw - 16.0 - 16.0 - 58.0).max(20.0);
                    let shown = elide(&cx.fonts.regular, 11.0, hint, max_w);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        11.0,
                        px + 16.0,
                        y + 38.0,
                        th.c[8],
                        a * 0.95,
                        &shown,
                    );
                }
                let knob = match row.id {
                    crate::config::T_WIFI => self.toggles[0].value(),
                    crate::config::T_BT => self.toggles[1].value(),
                    crate::config::T_AIRPLANE => self.toggles[3].value(),
                    crate::config::T_GTK => self.toggles[4].value(),
                    crate::config::T_MIC_MUTE => self.toggles[5].value(),
                    crate::config::T_ANIM => self.toggles[6].value(),
                    crate::config::T_BLUR => self.toggles[7].value(),
                    crate::config::T_NATURAL_SCROLL => self.toggles[8].value(),
                    crate::config::T_TAP_CLICK => self.toggles[9].value(),
                    crate::config::T_NTP => self.toggles[10].value(),
                    crate::config::T_MUTE => self.knob_mute.value(),
                    id => self
                        .knob_set
                        .get(id as usize)
                        .map(|t| t.value())
                        .unwrap_or(0.0),
                };
                draw_toggle(
                    pm,
                    px + pw - 16.0 - 38.0,
                    y + (h - 22.0) / 2.0,
                    knob,
                    green,
                    a,
                );
                if hb > hy {
                    hits.push(Hit {
                        x: px,
                        y: hy,
                        w: pw,
                        h: hb - hy,
                        act: Act::SetToggle(row.id),
                    });
                }
            }
            crate::config::RowKind::Choice => {
                let hov = cx.hover == Some(Act::SetChoice(row.id));
                let bg = if hov { 0.09 } else { 0.05 };
                fill_rrect(pm, px, y, pw, h, 12.0, rgba([255, 255, 255], bg * a));
                let ty = if hint.is_empty() {
                    y + h / 2.0
                } else {
                    y + 20.0
                };
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    ty,
                    th.c[15],
                    a,
                    row.label,
                );
                if !hint.is_empty() {
                    let max_w = (pw - 16.0 - 16.0 - 150.0).max(20.0);
                    let shown = elide(&cx.fonts.regular, 11.0, hint, max_w);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        11.0,
                        px + 16.0,
                        y + 38.0,
                        th.c[8],
                        a * 0.95,
                        &shown,
                    );
                }
                let val = crate::config::choice_get(cx.cfg, row.id);
                let vw = text_width(&cx.fonts.bold, 12.0, &val);
                let bw = vw + 28.0;
                let bx = px + pw - 16.0 - bw;
                let by = y + (h - 24.0) / 2.0;
                fill_rrect(pm, bx, by, bw, 24.0, 12.0, rgba([255, 255, 255], 0.08 * a));
                stroke_rrect(
                    pm,
                    bx + 0.5,
                    by + 0.5,
                    bw - 1.0,
                    23.0,
                    12.0,
                    1.0,
                    rgba([255, 255, 255], 0.12 * a),
                );
                Self::bold(pm, cx, 12.0, bx + 10.0, by + 12.0, th.c[15], a, &val);
                chevron(pm, bx + bw - 9.0, by + 12.0, 3.0, false, rgba(th.c[8], a));
                if hb > hy {
                    hits.push(Hit {
                        x: px,
                        y: hy,
                        w: pw,
                        h: hb - hy,
                        act: Act::SetChoice(row.id),
                    });
                }
            }
            crate::config::RowKind::Text => {
                let hov = cx.hover == Some(Act::SetText(row.id));
                let bg = if hov { 0.09 } else { 0.05 };
                fill_rrect(pm, px, y, pw, 58.0, 12.0, rgba([255, 255, 255], bg * a));
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    11.0,
                    px + 16.0,
                    y + 12.0,
                    th.c[8],
                    a,
                    row.label,
                );
                let bx = px + 16.0;
                let bw = pw - 32.0;
                let by = y + 22.0;
                fill_rrect(pm, bx, by, bw, 28.0, 8.0, rgba([255, 255, 255], 0.08 * a));
                let editing = cx.dash.set_edit == Some(row.id);
                let border = if editing { th.c[4] } else { [255, 255, 255] };
                let ba = if editing { a } else { 0.12 * a };
                stroke_rrect(
                    pm,
                    bx + 0.5,
                    by + 0.5,
                    bw - 1.0,
                    27.0,
                    8.0,
                    1.0,
                    rgba(border, ba),
                );
                let tx = bx + 10.0;
                let max_w = bw - 20.0;
                if editing {
                    let chars: Vec<char> = cx.dash.set_buf.chars().collect();
                    let cursor = cx.dash.set_buf_edit.cursor.min(chars.len());
                    let (start, end) =
                        crate::input::visible_range(&chars, cursor, &cx.fonts.regular, 12.0, max_w);
                    if let Some((sa, sb)) = cx.dash.set_buf_edit.selection(&cx.dash.set_buf) {
                        let va = sa.max(start);
                        let vb = sb.min(end);
                        if vb > va {
                            let sx = tx
                                + crate::input::width_range(
                                    &chars,
                                    start,
                                    va,
                                    &cx.fonts.regular,
                                    12.0,
                                );
                            let sw =
                                crate::input::width_range(&chars, va, vb, &cx.fonts.regular, 12.0);
                            fill_rect(pm, sx, by + 7.0, sw, 14.0, rgba(th.c[4], 0.32 * a));
                        }
                    }
                    let shown: String = chars[start..end].iter().collect();
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        tx,
                        by + 14.0,
                        th.c[15],
                        a,
                        &shown,
                    );
                    let cxp = tx
                        + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 12.0);
                    line(
                        pm,
                        cxp + 0.5,
                        by + 7.0,
                        cxp + 0.5,
                        by + 21.0,
                        1.2,
                        rgba(th.c[15], a * 0.8),
                    );
                } else if row.id == crate::config::X_THEME_INSTALL {
                    let (text, col) = if cx.dash.theme_install_busy {
                        ("Installing…".to_string(), th.c[4])
                    } else if !cx.dash.theme_install_status.is_empty() {
                        let col = if cx.dash.theme_install_status.starts_with("Failed") {
                            th.c[1]
                        } else if cx.dash.theme_install_status.starts_with("Installed") {
                            th.c[2]
                        } else {
                            th.c[8]
                        };
                        (cx.dash.theme_install_status.clone(), col)
                    } else {
                        (
                            "Path or URL to a theme archive (.zip / .tar.gz)".to_string(),
                            th.c[8],
                        )
                    };
                    let shown = elide(&cx.fonts.regular, 12.0, &text, max_w);
                    draw_text(pm, &cx.fonts.regular, 12.0, tx, by + 14.0, col, a, &shown);
                } else {
                    let val = crate::config::text_get(cx.cfg, row.id);
                    let shown = elide_start(&cx.fonts.regular, 12.0, &val, max_w);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        tx,
                        by + 14.0,
                        th.c[15],
                        a,
                        &shown,
                    );
                }
                if hb > hy {
                    hits.push(Hit {
                        x: px,
                        y: hy,
                        w: pw,
                        h: hb - hy,
                        act: Act::SetText(row.id),
                    });
                }
            }
            crate::config::RowKind::Slider => {
                let (kind, dmin, dmax, unit) = match row.id {
                    crate::config::S_BRIGHT => (0u8, 0.0, 100.0, "%"),
                    crate::config::S_VOLUME => (1u8, 0.0, 100.0, "%"),
                    crate::config::S_GAPS => (2u8, 0.0, crate::hypr::GAPS_MAX, " px"),
                    crate::config::S_ROUNDING => (3u8, 0.0, crate::hypr::ROUNDING_MAX, " px"),
                    crate::config::S_MIC_VOLUME => (4u8, 0.0, 100.0, "%"),
                    crate::config::S_CURSOR => {
                        (5u8, crate::sys::CURSOR_MIN, crate::sys::CURSOR_MAX, " px")
                    }
                    crate::config::S_ACTIVE_OPACITY => (6u8, 50.0, 100.0, "%"),
                    crate::config::S_INACTIVE_OPACITY => (7u8, 20.0, 100.0, "%"),
                    crate::config::S_BORDER => (8u8, 0.0, crate::hypr::BORDER_MAX, " px"),
                    crate::config::S_POINTER_SENS => (
                        9u8,
                        crate::hypr::SENSITIVITY_MIN,
                        crate::hypr::SENSITIVITY_MAX,
                        "",
                    ),
                    crate::config::S_REPEAT_RATE => (
                        10u8,
                        crate::hypr::REPEAT_RATE_MIN,
                        crate::hypr::REPEAT_RATE_MAX,
                        " Hz",
                    ),
                    crate::config::S_REPEAT_DELAY => (
                        11u8,
                        crate::hypr::REPEAT_DELAY_MIN,
                        crate::hypr::REPEAT_DELAY_MAX,
                        " ms",
                    ),
                    _ => (1u8, 0.0, 100.0, "%"),
                };
                let hov = cx.hover == Some(Act::Slider(kind));
                let bg = if hov { 0.09 } else { 0.05 };
                fill_rrect(pm, px, y, pw, h, 12.0, rgba([255, 255, 255], bg * a));
                let level = match kind {
                    0 => self.sl_bright.value(),
                    1 => self.sl_vol.value(),
                    2 => self.sl_gaps.value(),
                    3 => self.sl_rounding.value(),
                    4 => self.sl_mic.value(),
                    5 => self.sl_cursor.value(),
                    6 => self.sl_active_opacity.value(),
                    7 => self.sl_inactive_opacity.value(),
                    8 => self.sl_border.value(),
                    9 => self.sl_sensitivity.value(),
                    10 => self.sl_repeat_rate.value(),
                    _ => self.sl_repeat_delay.value(),
                };
                let level = level.clamp(0.0, 1.0);
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    y + 20.0,
                    th.c[15],
                    a,
                    row.label,
                );
                let muted_here = (kind == 1 && cx.muted) || (kind == 4 && cx.dash.audio.mic_muted);
                let val = if muted_here {
                    "Muted".to_string()
                } else if kind == 9 {
                    format!("{:+.2}", dmin + level * (dmax - dmin))
                } else {
                    format!("{}{}", (dmin + level * (dmax - dmin)).round() as i32, unit)
                };
                let vw = text_width(&cx.fonts.bold, 12.0, &val);
                Self::bold(
                    pm,
                    cx,
                    12.0,
                    px + pw - 16.0 - vw,
                    y + 20.0,
                    th.c[15],
                    a,
                    &val,
                );
                let tx = px + 16.0;
                let tw = (pw - 32.0).max(10.0);
                let ty = y + 36.0;
                let bar_h = 8.0;
                fill_rrect(
                    pm,
                    tx,
                    ty,
                    tw,
                    bar_h,
                    bar_h / 2.0,
                    rgba([255, 255, 255], 0.12 * a),
                );
                if level > 0.0 {
                    let fill = (tw * level).max(bar_h);
                    let fill_col = if muted_here { th.c[8] } else { th.c[2] };
                    fill_rrect(pm, tx, ty, fill, bar_h, bar_h / 2.0, rgba(fill_col, a));
                }
                let kx = (tx + tw * level).clamp(tx + 4.0, tx + tw - 4.0);
                fill_circle(pm, kx, ty + bar_h / 2.0, 6.0, rgba([255, 255, 255], a));
                if hb > hy {
                    hits.push(Hit {
                        x: tx - 4.0,
                        y: hy,
                        w: tw + 8.0,
                        h: hb - hy,
                        act: Act::Slider(kind),
                    });
                }
            }
            crate::config::RowKind::Action => {
                let hov = cx.hover == Some(Act::SetAction(row.id));
                let armed = cx.dash.set_armed == Some(row.id);
                let bg = if armed {
                    rgba(th.c[1], 0.14 * a)
                } else {
                    rgba([255, 255, 255], if hov { 0.09 } else { 0.05 } * a)
                };
                fill_rrect(pm, px, y, pw, h, 12.0, bg);
                let ty = if hint.is_empty() {
                    y + h / 2.0
                } else {
                    y + 20.0
                };
                // The right-side value + chevron are single-line controls: centre them
                // against the full row even when the left side has title + hint.
                let ry = y + h / 2.0;
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    ty,
                    th.c[15],
                    a,
                    row.label,
                );
                let mut val = match row.id {
                    crate::config::A_WIFI => {
                        if cx.dash.wifi_enabled {
                            cx.dash.wifi_ssid.clone()
                        } else {
                            "Off".to_string()
                        }
                    }
                    crate::config::A_BT => {
                        if cx.dash.bt_powered {
                            cx.dash.bt_summary()
                        } else {
                            "Off".to_string()
                        }
                    }
                    crate::config::A_WIFI_DISC => {
                        if cx.dash.wifi_enabled
                            && !cx.dash.wifi_ssid.is_empty()
                            && cx.dash.wifi_ssid != "Disconnected"
                        {
                            cx.dash.wifi_ssid.clone()
                        } else {
                            "Not connected".to_string()
                        }
                    }
                    crate::config::A_AUDIO_OUT => cx.dash.audio.default_sink_desc(),
                    crate::config::A_AUDIO_IN => cx.dash.audio.default_source_desc(),
                    crate::config::A_CURSOR_THEME => cx.dash.cursor_theme.clone(),
                    crate::config::A_ICON_THEME => cx.dash.icon_theme.clone(),
                    crate::config::A_GTK_THEME => cx.dash.gtk_theme.clone(),
                    crate::config::A_DEFAULT_BROWSER => default_app_label(cx, 0),
                    crate::config::A_FILE_MANAGER => default_app_label(cx, 1),
                    crate::config::A_TERMINAL => default_app_label(cx, 2),
                    crate::config::A_IMAGE_VIEWER => default_app_label(cx, 3),
                    crate::config::A_AUDIO_PROFILE => cx.dash.audio.active_profile_desc(),
                    crate::config::A_CHECK_UPDATES => {
                        if cx.dash.update_checking {
                            "Checking…".to_string()
                        } else {
                            String::new()
                        }
                    }
                    crate::config::A_UPDATE_SYSTEM => {
                        if cx.dash.update_running {
                            "Running…".to_string()
                        } else if cx.dash.update_auth {
                            "Password needed".to_string()
                        } else if cx.dash.update_status.starts_with("Update failed") {
                            "Failed".to_string()
                        } else {
                            String::new()
                        }
                    }
                    crate::config::A_APP_VOLUME => {
                        let n = cx.dash.audio.apps.len();
                        if n == 0 {
                            "None".to_string()
                        } else if n == 1 {
                            "1 app".to_string()
                        } else {
                            format!("{n} apps")
                        }
                    }
                    crate::config::A_CLEAR_NOTIF => {
                        if cx.notifs.is_empty() {
                            String::new()
                        } else {
                            format!("{} stored", cx.notifs.len())
                        }
                    }
                    _ => String::new(),
                };
                if armed {
                    val = "Click again to confirm".to_string();
                }
                let chev_x = px + pw - 16.0;
                let mut right_edge = chev_x - 8.0;
                if !val.is_empty() {
                    let shown = elide(&cx.fonts.regular, 12.0, &val, 190.0);
                    let vw = text_width(&cx.fonts.regular, 12.0, &shown);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        chev_x - 12.0 - vw,
                        ry,
                        if armed { th.c[1] } else { th.c[8] },
                        a,
                        &shown,
                    );
                    right_edge = (chev_x - 12.0 - vw - 12.0).max(px + 16.0);
                }
                chevron(pm, chev_x, ry, 3.5, false, rgba(th.c[8], a));
                if !hint.is_empty() {
                    let max_w = (right_edge - (px + 16.0)).max(20.0);
                    let shown = elide(&cx.fonts.regular, 11.0, hint, max_w);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        11.0,
                        px + 16.0,
                        y + 38.0,
                        th.c[8],
                        a * 0.95,
                        &shown,
                    );
                }
                if hb > hy {
                    hits.push(Hit {
                        x: px,
                        y: hy,
                        w: pw,
                        h: hb - hy,
                        act: Act::SetAction(row.id),
                    });
                }
            }
            crate::config::RowKind::Info => {
                fill_rrect(pm, px, y, pw, h, 12.0, rgba([255, 255, 255], 0.05 * a));
                let ty = y + h / 2.0;
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    ty,
                    th.c[15],
                    a,
                    row.label,
                );
                let (val, vcol) = match row.id {
                    crate::config::I_BATTERY => match cx.batt {
                        Some(b) => {
                            let v = if let Some(m) = b.mins_left {
                                format!("{}% / {}h {:02}m left", b.pct, m / 60, m % 60)
                            } else if b.charging {
                                format!("{}% / Charging", b.pct)
                            } else {
                                format!("{}%", b.pct)
                            };
                            (v, th.c[8])
                        }
                        None => ("No battery".to_string(), th.c[8]),
                    },
                    crate::config::I_BATTERY_HEALTH => match cx.batt {
                        Some(b) if b.design_wh > 0.0 => (
                            format!(
                                "{}% · {:.1} / {:.1} Wh",
                                b.health_pct, b.full_wh, b.design_wh
                            ),
                            th.c[8],
                        ),
                        _ => ("No battery".to_string(), th.c[8]),
                    },
                    crate::config::I_BATTERY_CYCLES => match cx.batt.and_then(|b| b.cycles) {
                        Some(c) => (c.to_string(), th.c[8]),
                        None => ("N/A".to_string(), th.c[8]),
                    },
                    crate::config::I_NETWORK => (cx.dash.net_summary.clone(), th.c[8]),
                    crate::config::I_HOST => (cx.dash.sys_info.host.clone(), th.c[8]),
                    crate::config::I_KERNEL => (cx.dash.sys_info.kernel.clone(), th.c[8]),
                    crate::config::I_HYPR => (cx.dash.sys_info.hyprland.clone(), th.c[8]),
                    crate::config::I_IP => (cx.dash.sys_info.ips.clone(), th.c[8]),
                    crate::config::I_UPTIME => (cx.dash.sys_info.uptime.clone(), th.c[8]),
                    crate::config::I_TIMEZONE => (cx.dash.timezone.clone(), th.c[8]),
                    crate::config::I_UPDATES => {
                        let d = cx.dash;
                        if d.update_auth {
                            ("Password needed".to_string(), th.c[4])
                        } else if d.update_running {
                            let v = if d.update_progress.is_empty() {
                                "Updating…".to_string()
                            } else {
                                d.update_progress.clone()
                            };
                            (v, th.c[4])
                        } else if d.update_checking {
                            ("Checking…".to_string(), th.c[8])
                        } else if !d.update_status.is_empty() {
                            let col = if d.update_status.starts_with("Update failed")
                                || d.update_status.starts_with("Check failed")
                            {
                                th.c[1]
                            } else {
                                th.c[8]
                            };
                            (d.update_status.clone(), col)
                        } else if d.update_count > 0 {
                            (format!("{} available", d.update_count), th.c[4])
                        } else {
                            ("Up to date".to_string(), th.c[2])
                        }
                    }
                    id if id >= crate::config::I_DEP_BASE => {
                        let idx = (id - crate::config::I_DEP_BASE) as usize;
                        match cx.dash.sys_info.deps.get(idx) {
                            Some((_, true)) => ("available".to_string(), th.c[2]),
                            Some((_, false)) => ("missing".to_string(), th.c[1]),
                            None => (String::new(), th.c[8]),
                        }
                    }
                    _ => (String::new(), th.c[8]),
                };
                if !val.is_empty() {
                    let label_w = text_width(&cx.fonts.regular, 13.0, row.label);
                    let max_w = (pw - 16.0 - 16.0 - label_w - 20.0).max(40.0);
                    let shown = elide(&cx.fonts.regular, 12.0, &val, max_w);
                    let vw = text_width(&cx.fonts.regular, 12.0, &shown);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        px + pw - 16.0 - vw,
                        ty,
                        vcol,
                        a,
                        &shown,
                    );
                }
            }
        }
    }

    /// Draw the solid header cover plus the view title/subtitle for one pane.
    #[allow(clippy::too_many_arguments)]
    fn draw_settings_header(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        px0: f32,
        iy: f32,
        pw: f32,
        a: f32,
        view: SettingsView,
        dx: f32,
    ) {
        let th = cx.theme;
        let px = px0 + dx;
        let (title, desc) = settings_view_text(view);
        let has_back = view.page.is_some();
        let text_x = if has_back { px + 34.0 } else { px };
        if has_back {
            let bx = px + 15.0;
            let by = iy + 32.0;
            let hov = cx.hover == Some(Act::SettingsPageBack);
            fill_circle(
                pm,
                bx,
                by,
                15.0,
                rgba([255, 255, 255], if hov { 0.16 } else { 0.09 } * a),
            );
            chevron(pm, bx, by, 4.5, true, rgba(th.c[15], a));
        }
        Self::bold(pm, cx, 20.0, text_x, iy + 34.0, th.c[15], a, title);
        draw_text(
            pm,
            &cx.fonts.regular,
            12.0,
            text_x,
            iy + 58.0,
            th.c[8],
            a,
            desc,
        );
        line(
            pm,
            text_x,
            iy + 76.0,
            px + pw,
            iy + 76.0,
            1.0,
            rgba([255, 255, 255], 0.06 * a),
        );
    }
}

fn default_app_label(cx: &Ctx, kind: usize) -> String {
    let id = &cx.dash.default_apps[kind];
    if id.is_empty() {
        return "None".to_string();
    }
    let name = &cx.dash.default_app_names[kind];
    if name.is_empty() {
        id.clone()
    } else {
        name.clone()
    }
}

fn idle_clock_text(cx: &Ctx) -> String {
    if cx.cfg.clock_date {
        format!("{} • {}", cx.now.date_string(), cx.now.time_string())
    } else {
        cx.now.time_string()
    }
}

fn settings_view_text(view: SettingsView) -> (&'static str, &'static str) {
    if let Some(page) = view.page {
        use crate::dash::SetPage;
        match page {
            SetPage::AudioOut => ("Output device", "Choose the default speaker or headphones."),
            SetPage::AudioIn => (
                "Input device",
                "Choose the default microphone or capture source.",
            ),
            SetPage::CursorTheme => ("Cursor theme", "Choose the pointer theme for the desktop."),
            SetPage::IconTheme => ("Icon theme", "Choose the icon theme for applications."),
            SetPage::GtkTheme => ("GTK theme", "Choose the GTK theme for applications."),
            SetPage::DefaultApp(kind) => match kind {
                0 => (
                    "Default browser",
                    "Choose the application used to open web links.",
                ),
                1 => (
                    "File manager",
                    "Choose the application used to open folders.",
                ),
                2 => ("Terminal", "Choose the application used to open terminals."),
                _ => (
                    "Image viewer",
                    "Choose the application used to open images.",
                ),
            },
            SetPage::AudioProfile => (
                "Audio profile",
                "Choose the active profile for an audio card.",
            ),
            SetPage::AppVolume => (
                "App volumes",
                "Per-application volume for active audio streams.",
            ),
            SetPage::Bluetooth => (
                "Bluetooth devices",
                "Pair, connect and manage Bluetooth devices.",
            ),
            SetPage::Keybinds => (
                "Keybinds",
                "Click a shortcut to rebind it, or a command to edit it. Esc cancels.",
            ),
        }
    } else {
        let cat = &crate::config::CATEGORIES[view
            .cat
            .min(crate::config::CATEGORIES.len().saturating_sub(1))];
        (cat.name, cat.desc)
    }
}

fn draw_update_bubble(pm: &mut Pixmap, cx: &Ctx, x: f32, y: f32, t: f32, hits: &mut Vec<Hit>) {
    let th = cx.theme;
    let a = t.clamp(0.0, 1.0);
    let (mx, my) = (x + 16.0, y + 16.0);
    set_local_transform(0.5 + 0.5 * a, mx, my, 0.0);
    let bg = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
    fill_circle(pm, mx, my, 16.0, rgba(bg, a));
    let ring = if cx.dash.update_running {
        th.c[6]
    } else {
        th.c[4]
    };
    stroke_rrect(
        pm,
        x + 1.25,
        y + 1.25,
        29.5,
        29.5,
        14.75,
        2.5,
        rgba(ring, a * 0.9),
    );
    let ic = rgba(th.c[15], a);
    // download arrow into a tray
    line(pm, mx, y + 7.0, mx, y + 17.0, 2.0, ic);
    line(pm, mx - 4.5, y + 12.5, mx, y + 17.0, 2.0, ic);
    line(pm, mx + 4.5, y + 12.5, mx, y + 17.0, 2.0, ic);
    line(pm, mx - 5.5, y + 21.0, mx + 5.5, y + 21.0, 1.8, ic);
    reset_local_transform();
    if a > 0.2 {
        hits.push(Hit {
            x,
            y,
            w: 32.0,
            h: 32.0,
            act: Act::OpenUpdates,
        });
    }
}

fn draw_battery(pm: &mut Pixmap, x: f32, cy: f32, pct: u32, charging: bool, col: [u8; 3], a: f32) {
    let (w, h) = (17.0, 9.0);
    let top = cy - h / 2.0;
    stroke_rrect(
        pm,
        x + 0.5,
        top + 0.5,
        w - 1.0,
        h - 1.0,
        2.0,
        1.0,
        rgba(col, a),
    );
    fill_rrect(pm, x + w + 0.5, cy - 2.0, 2.0, 4.0, 1.0, rgba(col, a));
    let fw = ((w - 4.0) * (pct.min(100) as f32 / 100.0)).max(1.0);
    fill_rrect(pm, x + 2.0, top + 2.0, fw, h - 4.0, 1.0, rgba(col, a));
    if charging {
        line(
            pm,
            x + 9.0,
            top + 1.0,
            x + 6.0,
            cy + 0.5,
            1.5,
            rgba([0, 0, 0], a),
        );
        line(
            pm,
            x + 6.0,
            cy + 0.5,
            x + 11.0,
            cy - 0.5,
            1.5,
            rgba([0, 0, 0], a),
        );
        line(
            pm,
            x + 11.0,
            cy - 0.5,
            x + 8.0,
            top + h - 1.0,
            1.5,
            rgba([0, 0, 0], a),
        );
    }
}

// ---------- notification layout helpers ----------

const CENTER_W: f32 = 430.0;
/// 16 top margin + 24 title row + 14 gap + 1 divider + 14 gap
const HEADER_H: f32 = 69.0;

fn primary_text(n: &Notif) -> &str {
    if !n.summary.is_empty() {
        &n.summary
    } else if !n.body.is_empty() {
        &n.body
    } else {
        "New notification"
    }
}

fn pill_width(cx: &Ctx) -> f32 {
    let Some(n) = cx.latest else { return 180.0 };
    let app = if n.app.is_empty() {
        "Notification"
    } else {
        n.app.as_str()
    };
    let cw = text_width(&cx.fonts.bold, 11.0, app).max(text_width(
        &cx.fonts.bold,
        14.0,
        primary_text(n),
    ));
    (36.0 + 30.0 + 12.0 + cw).clamp(180.0, 400.0)
}

struct ExpLayout {
    title: Vec<String>,
    body: Vec<String>,
    h: f32,
}

fn exp_layout(cx: &Ctx, n: &Notif) -> ExpLayout {
    let w = CENTER_W - 44.0;
    let prim = primary_text(n);
    let title = wrap(&cx.fonts.bold, 16.0, prim, w, 2);
    let body = if !n.body.is_empty() && n.body != prim {
        wrap(&cx.fonts.regular, 13.0, &n.body, w, 4)
    } else {
        vec![]
    };
    let mut h = 22.0 + 30.0 + 10.0 + title.len() as f32 * 20.0 + 22.0 + 10.0;
    if !body.is_empty() {
        h += 6.0 + body.len() as f32 * 17.0;
    }
    ExpLayout { title, body, h }
}

fn card_lines(cx: &Ctx, n: &Notif) -> (Vec<String>, Vec<String>) {
    let w = CENTER_W - 32.0 - 28.0;
    let title = wrap(&cx.fonts.bold, 14.0, primary_text(n), w, 2);
    let body = if !n.body.is_empty() && n.body != primary_text(n) {
        wrap(&cx.fonts.regular, 12.0, &n.body, w, 3)
    } else {
        vec![]
    };
    (title, body)
}

fn card_height(cx: &Ctx, n: &Notif) -> f32 {
    let (t, b) = card_lines(cx, n);
    let mut h = 14.0 + 32.0 + 8.0 + t.len() as f32 * 19.0 + 14.0;
    if !b.is_empty() {
        h += 4.0 + b.len() as f32 * 16.0;
    }
    h
}

fn list_height(cx: &Ctx) -> f32 {
    if cx.notifs.is_empty() {
        return 0.0;
    }
    cx.notifs.iter().map(|n| card_height(cx, n)).sum::<f32>() + 10.0 * (cx.notifs.len() - 1) as f32
}

fn center_total(cx: &Ctx) -> f32 {
    if cx.notifs.is_empty() {
        196.0
    } else {
        HEADER_H + list_height(cx) + 16.0
    }
}

fn draw_x(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Color) {
    line(pm, cx - r, cy - r, cx + r, cy + r, 1.6, color);
    line(pm, cx - r, cy + r, cx + r, cy - r, 1.6, color);
}

fn draw_card(pm: &mut Pixmap, cx: &Ctx, n: &Notif, x: f32, y: f32, w: f32, a: f32) {
    let th = cx.theme;
    let h = card_height(cx, n);
    let base = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
    let card = mix_rgb(base, [255, 255, 255], 0.04);
    let tile = mix_rgb(base, [255, 255, 255], 0.08);
    fill_rrect(pm, x, y, w, h, 16.0, rgba(card, a));
    stroke_rrect(
        pm,
        x + 0.5,
        y + 0.5,
        w - 1.0,
        h - 1.0,
        16.0,
        1.0,
        rgba([255, 255, 255], 0.12 * a),
    );
    // icon tile
    fill_rrect(pm, x + 14.0, y + 14.0, 32.0, 32.0, 8.0, rgba(tile, a));
    bell(pm, x + 30.0, y + 29.0, 1.0, rgba(th.c[15], a));
    let app = if n.app.is_empty() {
        "Application"
    } else {
        n.app.as_str()
    };
    let app = elide(
        &cx.fonts.bold,
        13.0,
        app,
        w - 14.0 - 32.0 - 10.0 - 26.0 - 14.0 - 10.0,
    );
    draw_text(
        pm,
        &cx.fonts.bold,
        13.0,
        x + 14.0 + 32.0 + 10.0,
        y + 30.0,
        th.c[15],
        a,
        &app,
    );
    if cx.fonts.fake_bold {
        draw_text(
            pm,
            &cx.fonts.bold,
            13.0,
            x + 14.0 + 32.0 + 10.4,
            y + 30.0,
            th.c[15],
            a,
            &app,
        );
    }
    draw_x(pm, x + w - 14.0 - 13.0, y + 30.0, 3.5, rgba(th.c[8], a));

    let (t, b) = card_lines(cx, n);
    let mut ly = y + 14.0 + 32.0 + 8.0 + 9.5;
    for l in &t {
        draw_text(pm, &cx.fonts.bold, 14.0, x + 14.0, ly, th.c[15], a, l);
        ly += 19.0;
    }
    if !b.is_empty() {
        ly += 4.0 - 1.5;
        for l in &b {
            draw_text(pm, &cx.fonts.regular, 12.0, x + 14.0, ly, th.c[8], a, l);
            ly += 16.0;
        }
    }
}

// ---------- media helpers ----------

fn music_strings(cx: &Ctx) -> (String, String) {
    match cx.music {
        Some(m) => (
            m.title.clone(),
            if m.artist.trim().is_empty() {
                "Unknown Artist".to_string()
            } else {
                m.artist.clone()
            },
        ),
        None => ("Unknown Track".into(), "Unknown Artist".into()),
    }
}

fn fmt_time(secs: f64) -> String {
    let t = secs.max(0.0) as u64;
    format!("{}:{:02}", t / 60, t % 60)
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Pause,
    Next,
    Prev,
}

fn poly(pm: &mut Pixmap, pts: &[(f32, f32)], color: Color) {
    let mut pb = PathBuilder::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        if i == 0 {
            pb.move_to(*x, *y);
        } else {
            pb.line_to(*x, *y);
        }
    }
    pb.close();
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pm.fill_path(&p, &paint, FillRule::Winding, tf(), None);
    }
}

fn icon(pm: &mut Pixmap, kind: Icon, cx: f32, cy: f32, s: f32, c: Color) {
    let h = s * 0.5;
    match kind {
        Icon::Play => poly(
            pm,
            &[
                (cx - h * 0.55 + 1.0, cy - h * 0.8),
                (cx - h * 0.55 + 1.0, cy + h * 0.8),
                (cx + h * 0.75 + 1.0, cy),
            ],
            c,
        ),
        Icon::Pause => {
            fill_rrect(pm, cx - h * 0.6, cy - h * 0.7, h * 0.4, h * 1.4, h * 0.1, c);
            fill_rrect(pm, cx + h * 0.2, cy - h * 0.7, h * 0.4, h * 1.4, h * 0.1, c);
        }
        Icon::Next => {
            poly(
                pm,
                &[
                    (cx - h * 0.6, cy - h * 0.6),
                    (cx - h * 0.6, cy + h * 0.6),
                    (cx + h * 0.35, cy),
                ],
                c,
            );
            fill_rrect(
                pm,
                cx + h * 0.45,
                cy - h * 0.6,
                h * 0.2,
                h * 1.2,
                h * 0.05,
                c,
            );
        }
        Icon::Prev => {
            poly(
                pm,
                &[
                    (cx + h * 0.6, cy - h * 0.6),
                    (cx + h * 0.6, cy + h * 0.6),
                    (cx - h * 0.35, cy),
                ],
                c,
            );
            fill_rrect(
                pm,
                cx - h * 0.65,
                cy - h * 0.6,
                h * 0.2,
                h * 1.2,
                h * 0.05,
                c,
            );
        }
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

/// Visualizer pill spectrum: `crate::vis::BARS` bars, 5 px wide with 4 px gaps, 16 px side padding.
const VIS_BAR_W: f32 = 5.0;
const VIS_BAR_GAP: f32 = 4.0;
const VIS_PAD: f32 = 16.0;
const VIS_PILL_W: f32 = 2.0 * VIS_PAD
    + crate::vis::BARS as f32 * VIS_BAR_W
    + (crate::vis::BARS - 1) as f32 * VIS_BAR_GAP;

#[derive(Clone, Copy)]
enum Ctl {
    Prev,
    Play,
    Pause,
    Next,
}

fn poly_round(pm: &mut Pixmap, pts: &[(f32, f32)], c: Color) {
    poly(pm, pts, c);
    let mut pb = PathBuilder::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        if i == 0 {
            pb.move_to(*x, *y);
        } else {
            pb.line_to(*x, *y);
        }
    }
    pb.close();
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(c);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: 2.0,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&p, &paint, &stroke, tf(), None);
    }
}

/// Heart icon for the favorite/like toggle: filled when the current track is liked, outlined
/// otherwise. `size` is the full icon box (scaled by the transport press feedback).
fn heart(pm: &mut Pixmap, cx: f32, cy: f32, size: f32, filled: bool, color: Color) {
    let k = size * 0.46;
    let px = |x: f32| cx + x * k;
    let py = |y: f32| cy + (y + 0.125) * k;
    let mut pb = PathBuilder::new();
    pb.move_to(px(0.0), py(0.75));
    pb.cubic_to(
        px(-0.55),
        py(0.35),
        px(-1.0),
        py(-0.05),
        px(-1.0),
        py(-0.45),
    );
    pb.cubic_to(
        px(-1.0),
        py(-0.85),
        px(-0.55),
        py(-1.0),
        px(-0.25),
        py(-1.0),
    );
    pb.cubic_to(px(-0.1), py(-1.0), px(0.0), py(-0.9), px(0.0), py(-0.7));
    pb.cubic_to(px(0.0), py(-0.9), px(0.1), py(-1.0), px(0.25), py(-1.0));
    pb.cubic_to(px(0.55), py(-1.0), px(1.0), py(-0.85), px(1.0), py(-0.45));
    pb.cubic_to(px(1.0), py(-0.05), px(0.55), py(0.35), px(0.0), py(0.75));
    pb.close();
    let Some(path) = pb.finish() else { return };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    if filled {
        pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
    } else {
        let stroke = Stroke {
            width: 1.8,
            line_join: LineJoin::Round,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, tf(), None);
    }
}

/// Tide transport icons (filled, rounded): double-triangle rewind / forward, play, pause.
/// `sc` is the press-feedback scale about the icon center.
fn ctl_icon(pm: &mut Pixmap, kind: Ctl, cx: f32, cy: f32, sc: f32, c: Color) {
    let p = |dx: f32, dy: f32| (cx + dx * sc, cy + dy * sc);
    match kind {
        Ctl::Play => poly_round(pm, &[p(-6.5, -9.0), p(-6.5, 9.0), p(8.0, 0.0)], c),
        Ctl::Pause => {
            let (bw, bh) = (5.0 * sc, 18.0 * sc);
            fill_rrect(pm, cx - 3.0 * sc - bw, cy - bh / 2.0, bw, bh, 2.0 * sc, c);
            fill_rrect(pm, cx + 3.0 * sc, cy - bh / 2.0, bw, bh, 2.0 * sc, c);
        }
        Ctl::Prev => {
            poly_round(pm, &[p(-12.0, 0.0), p(-1.0, -8.0), p(-1.0, 8.0)], c);
            poly_round(pm, &[p(-1.0, 0.0), p(10.0, -8.0), p(10.0, 8.0)], c);
        }
        Ctl::Next => {
            poly_round(pm, &[p(12.0, 0.0), p(1.0, -8.0), p(1.0, 8.0)], c);
            poly_round(pm, &[p(1.0, 0.0), p(-10.0, -8.0), p(-10.0, 8.0)], c);
        }
    }
}

/// Opaque pattern fill for the album art: the fade lives in the pixmap's alpha
/// (see `draw_art`), never in `Pattern`'s opacity.
fn art_paint<'a>(src: PixmapRef<'a>, x: f32, y: f32, s: f32) -> Paint<'a> {
    let mut paint = Paint::default();
    paint.shader = Pattern::new(
        src,
        SpreadMode::Pad,
        FilterQuality::Bilinear,
        1.0,
        Transform::from_translate(x, y).pre_scale(s, s),
    );
    paint.anti_alias = true;
    paint
}

thread_local! {
    /// Reused buffer for the faded album art (one per thread, never two arts at once).
    static FADED_ART: std::cell::RefCell<Option<Pixmap>> = const { std::cell::RefCell::new(None) };
}

/// tiny-skia applies a `Pattern`'s opacity to fully covered pixels only: the
/// anti-aliased edge of the shape is painted as if it were opaque, so fading the
/// album art with pattern opacity left a bright 1 px outline of the thumbnail
/// (most visible while the expanded player collapses). Fading the pixmap's own
/// premultiplied pixels and drawing the pattern at full opacity has no such edge.
pub(crate) fn draw_art(
    pm: &mut Pixmap,
    art: Option<&Pixmap>,
    x: f32,
    y: f32,
    size: f32,
    radius: f32,
    a: f32,
    subtle: [u8; 3],
) {
    if let (Some(art), Some(path)) = (art, rrect_path(x, y, size, size, radius)) {
        let s = size / art.width() as f32;
        if a >= 0.999 {
            let paint = art_paint(art.as_ref(), x, y, s);
            pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
        } else {
            FADED_ART.with(|cell| {
                let mut slot = cell.borrow_mut();
                let fits = slot
                    .as_ref()
                    .is_some_and(|p| p.width() == art.width() && p.height() == art.height());
                if !fits {
                    *slot = Pixmap::new(art.width(), art.height());
                }
                let Some(faded) = slot.as_mut() else { return };
                let k = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                if k == 0 {
                    return; // fully transparent: drawing it would only hurt (the AA edge bug)
                }
                for (dst, src) in faded
                    .data_mut()
                    .chunks_exact_mut(4)
                    .zip(art.data().chunks_exact(4))
                {
                    for c in 0..4 {
                        dst[c] = ((src[c] as u32 * k + 127) / 255) as u8;
                    }
                }
                let paint = art_paint(faded.as_ref(), x, y, s);
                pm.fill_path(&path, &paint, FillRule::Winding, tf(), None);
            });
        }
        return;
    }
    fill_rrect(
        pm,
        x,
        y,
        size,
        size,
        radius.max(size * 0.2),
        rgba([255, 255, 255], 0.06 * a),
    );
    // music note
    let (cx, cy) = (x + size / 2.0, y + size / 2.0);
    let u = size / 26.0;
    let col = rgba(subtle, a);
    fill_circle(pm, cx - 2.0 * u, cy + 4.0 * u, 2.6 * u, col);
    line(
        pm,
        cx + 0.2 * u,
        cy + 3.5 * u,
        cx + 0.2 * u,
        cy - 6.0 * u,
        1.4 * u,
        col,
    );
    line(
        pm,
        cx + 0.2 * u,
        cy - 6.0 * u,
        cx + 4.0 * u,
        cy - 3.5 * u,
        1.4 * u,
        col,
    );
}

// ---------- OSD / power / launcher icon helpers ----------

pub(crate) fn arc_stroke(
    pm: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    a0: f32,
    a1: f32,
    w: f32,
    color: Color,
) {
    let steps = (((a1 - a0).abs() / 8.0).ceil() as i32).max(2);
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let t = a0 + (a1 - a0) * i as f32 / steps as f32;
        let (sn, cs) = t.to_radians().sin_cos();
        let (x, y) = (cx + r * cs, cy + r * sn);
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: w,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&p, &paint, &stroke, tf(), None);
    }
}

pub(crate) fn draw_speaker(pm: &mut Pixmap, cx: f32, cy: f32, level: f32, muted: bool, c: Color) {
    fill_rrect(pm, cx - 9.0, cy - 3.0, 5.0, 6.0, 1.0, c);
    poly(
        pm,
        &[
            (cx - 4.5, cy - 3.0),
            (cx + 1.0, cy - 8.0),
            (cx + 1.0, cy + 8.0),
            (cx - 4.5, cy + 3.0),
        ],
        c,
    );
    if muted || level <= 0.0 {
        line(pm, cx + 4.0, cy - 4.0, cx + 10.0, cy + 4.0, 1.8, c);
        line(pm, cx + 4.0, cy + 4.0, cx + 10.0, cy - 4.0, 1.8, c);
    } else {
        arc_stroke(pm, cx + 1.0, cy, 5.0, -50.0, 50.0, 1.8, c);
        if level >= 0.5 {
            arc_stroke(pm, cx + 1.0, cy, 9.0, -50.0, 50.0, 1.8, c);
        }
    }
}

pub(crate) fn draw_sun(pm: &mut Pixmap, cx: f32, cy: f32, level: f32, c: Color) {
    fill_circle(pm, cx, cy, 3.8, c);
    let (r0, r1) = if level < 0.5 { (6.0, 8.0) } else { (6.0, 9.5) };
    for i in 0..8 {
        let (sn, cs) = (i as f32 * 45.0_f32).to_radians().sin_cos();
        line(
            pm,
            cx + r0 * cs,
            cy + r0 * sn,
            cx + r1 * cs,
            cy + r1 * sn,
            1.6,
            c,
        );
    }
}

fn star(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, c: Color) {
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let rad = if i % 2 == 0 { r } else { r * 0.45 };
        let (sn, cs) = (-90.0_f32 + 36.0 * i as f32).to_radians().sin_cos();
        pts.push((cx + rad * cs, cy + rad * sn));
    }
    poly(pm, &pts, c);
}

fn power_icon(pm: &mut Pixmap, which: usize, x: f32, cy: f32, s: f32, c: Color, cut: Color) {
    match which {
        0 => {
            fill_rrect(pm, x - 6.0 * s, cy - 1.0 * s, 12.0 * s, 9.0 * s, 2.0 * s, c);
            arc_stroke(pm, x, cy - 3.5 * s, 3.5 * s, 180.0, 360.0, 1.8 * s, c);
            line(
                pm,
                x - 3.5 * s,
                cy - 3.5 * s,
                x - 3.5 * s,
                cy - 0.5 * s,
                1.8 * s,
                c,
            );
            line(
                pm,
                x + 3.5 * s,
                cy - 3.5 * s,
                x + 3.5 * s,
                cy - 0.5 * s,
                1.8 * s,
                c,
            );
        }
        1 => {
            fill_circle(pm, x, cy, 7.5 * s, c);
            fill_circle(pm, x + 4.0 * s, cy - 3.0 * s, 6.5 * s, cut);
        }
        2 => {
            arc_stroke(pm, x, cy, 7.0 * s, -50.0, 230.0, 2.0 * s, c);
            // arrow head at the start of the arc (top right)
            let (sn, cs) = (-50.0_f32).to_radians().sin_cos();
            let (ax, ay) = (x + 7.0 * s * cs, cy + 7.0 * s * sn);
            poly(
                pm,
                &[
                    (ax - 1.0 * s, ay - 5.0 * s),
                    (ax + 5.0 * s, ay - 1.5 * s),
                    (ax - 2.0 * s, ay + 2.0 * s),
                ],
                c,
            );
        }
        _ => {
            arc_stroke(pm, x, cy + 1.0 * s, 7.0 * s, -60.0, 240.0, 2.0 * s, c);
            line(pm, x, cy - 8.5 * s, x, cy - 1.0 * s, 2.0 * s, c);
        }
    }
}

// ---------- timer helpers ----------

fn clock_icon(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, c: Color) {
    stroke_rrect(pm, cx - r, cy - r, r * 2.0, r * 2.0, r, 1.4, c);
    line(pm, cx, cy, cx, cy - r * 0.6, 1.4, c);
    line(pm, cx, cy, cx + r * 0.45, cy, 1.4, c);
}

fn draw_timer_bubble(pm: &mut Pixmap, cx: &Ctx, x: f32, y: f32) {
    let th = cx.theme;
    let t = cx.timer;
    let (mx, my) = (x + 16.0, y + 16.0);
    let bg = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
    fill_circle(pm, mx, my, 16.0, rgba(bg, 1.0));
    stroke_rrect(
        pm,
        x + 0.5,
        y + 0.5,
        31.0,
        31.0,
        15.5,
        1.0,
        rgba([255, 255, 255], 0.08),
    );
    let r = 13.0 - 1.25;
    arc_stroke(pm, mx, my, r, 0.0, 360.0, 2.5, rgba([255, 255, 255], 0.12));
    let prog = if t.total > 0 {
        (cx.timer_rem as f32 / t.total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if prog > 0.0 {
        let col = if t.running { th.c[3] } else { th.c[8] };
        arc_stroke(
            pm,
            mx,
            my,
            r,
            -90.0,
            -90.0 + 360.0 * prog,
            2.5,
            rgba(col, 1.0),
        );
    }
    let fr = r * 0.42;
    clock_icon(pm, mx, my, fr, rgba(th.c[15], 1.0));
}

// ---------- dashboard helpers ----------

fn chevron(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, left: bool, c: Color) {
    if left {
        line(pm, cx + r * 0.5, cy - r, cx - r * 0.5, cy, 1.8, c);
        line(pm, cx - r * 0.5, cy, cx + r * 0.5, cy + r, 1.8, c);
    } else {
        line(pm, cx - r * 0.5, cy - r, cx + r * 0.5, cy, 1.8, c);
        line(pm, cx + r * 0.5, cy, cx - r * 0.5, cy + r, 1.8, c);
    }
}

fn wifi_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, c: Color) {
    let oy = cy + s * 0.32;
    fill_circle(pm, cx, oy, (s * 0.07).max(1.2), c);
    for k in 1..=3 {
        arc_stroke(
            pm,
            cx,
            oy,
            s * 0.22 * k as f32,
            -135.0,
            -45.0,
            (s * 0.1).max(1.4),
            c,
        );
    }
}

fn bt_icon(pm: &mut Pixmap, cx: f32, cy: f32, h: f32, c: Color) {
    let (w, hh) = (h * 0.3, h * 0.5);
    let pts = [
        (cx - w, cy - hh * 0.5),
        (cx + w, cy + hh * 0.5),
        (cx, cy + hh),
        (cx, cy - hh),
        (cx + w, cy - hh * 0.5),
        (cx - w, cy + hh * 0.5),
    ];
    for i in 0..pts.len() - 1 {
        line(
            pm,
            pts[i].0,
            pts[i].1,
            pts[i + 1].0,
            pts[i + 1].1,
            (h * 0.1).max(1.4),
            c,
        );
    }
}

fn lock_icon(pm: &mut Pixmap, cx: f32, cy: f32, c: Color) {
    fill_rrect(pm, cx - 4.0, cy - 1.0, 8.0, 6.0, 1.5, c);
    arc_stroke(pm, cx, cy - 1.5, 2.6, 180.0, 360.0, 1.4, c);
}

fn cat_icon(pm: &mut Pixmap, kind: crate::config::CatIcon, cx: f32, cy: f32, s: f32, c: Color) {
    use crate::config::CatIcon;
    let h = s * 0.5;
    match kind {
        CatIcon::Islands => {
            stroke_rrect(pm, cx - h, cy - h * 0.9, s, h * 0.75, h * 0.38, 1.6, c);
            stroke_rrect(pm, cx - h, cy + h * 0.15, s, h * 0.75, h * 0.38, 1.6, c);
        }
        CatIcon::Bell => {
            arc_stroke(pm, cx, cy - 1.0, h * 0.8, 180.0, 360.0, 1.6, c);
            line(pm, cx - h * 0.8, cy - 1.0, cx - h, cy + h * 0.75, 1.6, c);
            line(pm, cx + h * 0.8, cy - 1.0, cx + h, cy + h * 0.75, 1.6, c);
            line(
                pm,
                cx - h * 1.2,
                cy + h * 0.75,
                cx + h * 1.2,
                cy + h * 0.75,
                1.6,
                c,
            );
            fill_circle(pm, cx, cy + h * 1.05, h * 0.18, c);
        }
        CatIcon::Appearance => {
            stroke_rrect(pm, cx - h, cy - h, s, s, h * 0.5, 1.6, c);
            fill_circle(pm, cx, cy, h * 0.35, c);
        }
        CatIcon::Time => {
            arc_stroke(pm, cx, cy, h * 0.9, 0.0, 360.0, 1.6, c);
            line(pm, cx, cy, cx, cy - h * 0.55, 1.6, c);
            line(pm, cx, cy, cx + h * 0.45, cy + h * 0.15, 1.6, c);
        }
        CatIcon::Tray => {
            stroke_rrect(pm, cx - h, cy - h * 0.7, s, h * 1.4, h * 0.35, 1.6, c);
            fill_circle(pm, cx - h * 0.4, cy, h * 0.2, c);
            fill_circle(pm, cx + h * 0.4, cy, h * 0.2, c);
        }
        CatIcon::Folders => {
            fill_rrect(pm, cx - h, cy - h * 0.55, s, h * 1.2, h * 0.25, c);
            fill_rrect(pm, cx - h, cy - h * 0.85, h * 0.9, h * 0.45, h * 0.15, c);
        }
        CatIcon::Network => {
            wifi_icon(pm, cx, cy, s * 1.15, c);
        }
        CatIcon::Sound => {
            draw_speaker(pm, cx, cy, 0.6, false, c);
        }
        CatIcon::Desktop => {
            stroke_rrect(
                pm,
                cx - h * 1.05,
                cy - h * 0.8,
                s * 1.05,
                h * 1.1,
                h * 0.2,
                1.6,
                c,
            );
            line(pm, cx, cy + h * 0.3, cx, cy + h * 0.85, 1.6, c);
            line(
                pm,
                cx - h * 0.55,
                cy + h * 0.85,
                cx + h * 0.55,
                cy + h * 0.85,
                1.6,
                c,
            );
        }
        CatIcon::System => {
            arc_stroke(pm, cx, cy + 1.0, h * 0.8, -55.0, 235.0, 1.6, c);
            line(pm, cx, cy - h * 0.95, cx, cy - h * 0.05, 1.6, c);
        }
        CatIcon::Info => {
            arc_stroke(pm, cx, cy, h * 0.95, 0.0, 360.0, 1.5, c);
            fill_circle(pm, cx, cy - h * 0.42, h * 0.12, c);
            line(pm, cx, cy - h * 0.1, cx, cy + h * 0.5, 1.6, c);
        }
    }
}

fn draw_toggle(pm: &mut Pixmap, x: f32, y: f32, t: f32, green: [u8; 3], a: f32) {
    let t = t.clamp(0.0, 1.0);
    fill_rrect(pm, x, y, 38.0, 22.0, 11.0, rgba([255, 255, 255], 0.2 * a));
    if t > 0.0 {
        fill_rrect(pm, x, y, 38.0, 22.0, 11.0, rgba(green, t * a));
    }
    let kx = x + 2.0 + 16.0 * t;
    fill_circle(pm, kx + 9.0, y + 11.0, 9.0, rgba([255, 255, 255], a));
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

fn slider(
    pm: &mut Pixmap,
    cx: &Ctx,
    x: f32,
    y: f32,
    w: f32,
    value: f32,
    kind: u8,
    a: f32,
    hits: &mut Vec<Hit>,
) {
    let th = cx.theme;
    fill_rrect(pm, x, y, w, 60.0, 16.0, rgba([255, 255, 255], 0.08 * a));
    let (tx, ty, tw, tH) = (x + 4.0, y + 4.0, w - 8.0, 52.0);
    let fw = (tw * value.clamp(0.0, 1.0)).max(tH);
    fill_rrect(pm, tx, ty, fw, tH, 12.0, rgba(th.c[2], a));
    let bg = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
    let ic = rgba(bg, a);
    if kind == 0 {
        draw_sun(pm, tx + 26.0, ty + 26.0, value, ic);
    } else {
        draw_speaker(pm, tx + 26.0, ty + 26.0, value, cx.muted, ic);
    }
    hits.push(Hit {
        x,
        y,
        w,
        h: 60.0,
        act: Act::Slider(kind),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shared non-island models for tests that need a real `Ctx` (fonts, theme, a playing track).
    struct Fx {
        fonts: crate::gfx::Fonts,
        theme: Theme,
        cfg: crate::config::Config,
        launcher: crate::apps::Launcher,
        wall: crate::wallpaper::Wallpaper,
        gif: crate::gifpicker::GifPicker,
        timer: crate::timer::TimerModel,
        dash: crate::dash::Dash,
        cal: crate::cal::CalModel,
        lyrics: crate::lyrics::Lyrics,
        tray: crate::tray::TrayModel,
        vis: crate::vis::Vis,
        music: PlayerState,
        now: crate::timeinfo::Now,
    }

    impl Fx {
        fn new(appearance: crate::appearance::Appearance) -> Self {
            let mut cfg = crate::config::get();
            cfg.appearance = appearance;
            Fx {
                fonts: crate::gfx::Fonts::load().expect("fonts"),
                theme: Theme::new(),
                cfg,
                launcher: crate::apps::Launcher::new(),
                wall: crate::wallpaper::Wallpaper::new(),
                gif: crate::gifpicker::GifPicker::new(),
                timer: crate::timer::TimerModel::new(),
                dash: crate::dash::Dash::new(),
                cal: crate::cal::CalModel::new(),
                lyrics: crate::lyrics::Lyrics::new(),
                tray: crate::tray::TrayModel::new(),
                vis: crate::vis::Vis::new(),
                music: PlayerState {
                    bus: "org.mpris.MediaPlayer2.test".into(),
                    playing: true,
                    title: "Midnight City".into(),
                    artist: "M83".into(),
                    art_url: String::new(),
                    track_id: "/org/mpris/MediaPlayer2/test/Track1".into(),
                    length_us: 240_000_000,
                    position_us: 60_000_000,
                    can_seek: true,
                    can_prev: true,
                    can_next: true,
                    can_control: true,
                },
                now: crate::timeinfo::now(),
            }
        }

        fn ctx(&self) -> Ctx<'_> {
            Ctx {
                fonts: &self.fonts,
                theme: &self.theme,
                cfg: &self.cfg,
                ws_ids: &[1, 2, 3],
                ws_active: 1,
                ws_name: "2",
                now: self.now,
                batt: None,
                notifs: &[],
                latest: None,
                music: Some(&self.music),
                liked: false,
                art: None,
                pos_s: 60.0,
                seek_preview: None,
                vis_phase: 3.7,
                vis: &self.vis,
                osd_kind: OsdKind::Volume,
                osd_value: 0.5,
                muted: false,
                power_idx: 0,
                power_armed: None,
                launcher: &self.launcher,
                wall: &self.wall,
                gif: &self.gif,
                timer: &self.timer,
                timer_rem: 0,
                dash: &self.dash,
                bright: 0.5,
                vol: 0.5,
                cal: &self.cal,
                lyrics: &self.lyrics,
                tray: &self.tray,
                tray_hover: None,
                hover: None,
            }
        }
    }

    #[test]
    fn state_change_invalidates_the_cached_destination() {
        // Regression: the size cache is kept for the whole morph, so a state change has to drop
        // it. Otherwise the island keeps the previous state's rect until the cross-fade ends and
        // the content visibly resizes inside a stale pill.
        let mut isl = Island::new();
        isl.target_cache = Some((140.0, 40.0, 20.0));
        let n = timeinfo::now();
        isl.set_state(St::Dashboard, &n);
        assert!(
            isl.target_cache.is_none(),
            "a new state must re-measure its destination"
        );
    }

    #[test]
    fn a_stale_destination_keeps_the_loop_alive_until_it_is_re_measured() {
        // A model that fills in while the island morphs (wallpaper categories arriving during the
        // opening animation) gets its size cached mid-morph. The next frame after the tween ends
        // must still be drawn so `targets_cached()` can re-measure instead of freezing the pill.
        let mut isl = Island::new();
        assert!(!isl.animating());
        isl.remeasure = true;
        assert!(
            isl.animating(),
            "the settle frame must re-measure the destination"
        );
        // a model change mid-morph drops the cached destination and re-measures immediately
        isl.target_cache = Some((420.0, 280.0, 28.0));
        isl.invalidate_target();
        assert!(isl.target_cache.is_none());
    }

    #[test]
    fn cycle_skips_disabled_islands() {
        let n = timeinfo::now();
        let mut isl = Island::new();
        isl.has_track = true;
        isl.has_timer = true;
        isl.set_enabled(false, true, true, false);
        isl.sel = Sel::Clock;
        let mut seen = Vec::new();
        for _ in 0..8 {
            isl.cycle(1, &n);
            seen.push(isl.sel);
        }
        assert!(!seen.contains(&Sel::Omni));
        assert!(!seen.contains(&Sel::Timer));
        assert!(seen.contains(&Sel::Music));

        // a disabled selected island is skipped, not stuck
        isl.sel = Sel::Omni;
        isl.cycle(1, &n);
        assert_eq!(isl.sel, Sel::Music);
        assert_eq!(isl.resting(), St::MusicCompact);
    }

    #[test]
    fn visualizer_island_is_optional_and_needs_a_track() {
        let n = timeinfo::now();
        let mut isl = Island::new();
        isl.has_track = true;
        let mut seen = Vec::new();
        for _ in 0..8 {
            isl.cycle(1, &n);
            seen.push(isl.sel);
        }
        assert!(seen.contains(&Sel::Visualizer));
        isl.sel = Sel::Visualizer;
        assert_eq!(isl.resting(), St::Visualizer);

        // the settings toggle removes it from the rotation and it never rests on the pill
        isl.set_enabled(true, true, false, true);
        isl.cycle(1, &n);
        assert_ne!(isl.sel, Sel::Visualizer);
        isl.sel = Sel::Visualizer;
        assert_eq!(isl.resting(), St::Idle);

        // re-enabled but without a track it still cannot be shown
        isl.set_enabled(true, true, true, true);
        isl.has_track = false;
        isl.sel = Sel::Visualizer;
        assert_eq!(isl.resting(), St::Idle);
    }

    /// The pill is laid out in the animating island rect, so during the 400 ms morph it is only a
    /// few px wide. Every size on the way up must draw without panicking (the text is elided
    /// against whatever space the right-anchored spectrum leaves).
    #[test]
    fn visualizer_pill_draws_while_the_island_morphs() {
        // renders: text measurement uses process-wide globals shared with the gfx tests
        let _g = crate::gfx::lock_render();
        let fonts = crate::gfx::Fonts::load().expect("fonts");
        let theme = Theme::new();
        let cfg = crate::config::get();
        let launcher = crate::apps::Launcher::new();
        let wall = crate::wallpaper::Wallpaper::new();
        let gif = crate::gifpicker::GifPicker::new();
        let timer = crate::timer::TimerModel::new();
        let dash = crate::dash::Dash::new();
        let cal = crate::cal::CalModel::new();
        let lyrics = crate::lyrics::Lyrics::new();
        let tray = crate::tray::TrayModel::new();
        let now = crate::timeinfo::now();
        let ws_ids: Vec<i32> = Vec::new();
        let vis = crate::vis::Vis::new();
        let music = PlayerState {
            bus: "org.mpris.MediaPlayer2.test".into(),
            playing: true,
            title: "Midnight City".into(),
            artist: "M83".into(),
            art_url: String::new(),
            track_id: "/org/mpris/MediaPlayer2/test/Track1".into(),
            length_us: 240_000_000,
            position_us: 60_000_000,
            can_seek: true,
            can_prev: true,
            can_next: true,
            can_control: true,
        };
        let cx = Ctx {
            fonts: &fonts,
            theme: &theme,
            cfg: &cfg,
            ws_ids: &ws_ids,
            ws_active: 0,
            ws_name: "1",
            now,
            batt: None,
            notifs: &[],
            latest: None,
            music: Some(&music),
            liked: false,
            art: None,
            pos_s: 60.0,
            seek_preview: None,
            vis_phase: 3.7,
            vis: &vis,
            osd_kind: OsdKind::Volume,
            osd_value: 0.5,
            muted: false,
            power_idx: 0,
            power_armed: None,
            launcher: &launcher,
            wall: &wall,
            gif: &gif,
            timer: &timer,
            timer_rem: 0,
            dash: &dash,
            bright: 0.5,
            vol: 0.5,
            cal: &cal,
            lyrics: &lyrics,
            tray: &tray,
            tray_hover: None,
            hover: None,
        };
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        let mut isl = Island::new();
        isl.has_track = true;
        isl.sel = Sel::Visualizer;
        isl.state = St::Visualizer;
        isl.prev_state = St::Visualizer;
        isl.trans = MORPH;
        isl.vis_mix.jump(1.0);
        for w in [20.0, 60.0, 95.0, 140.0, 200.0, 260.0, 320.0, 353.0] {
            for h in [4.0, 20.0, 40.0, 44.0] {
                isl.w.jump(w);
                isl.h.jump(h);
                isl.r.jump((h / 2.0).min(22.0));
                let hits = isl.render(&mut pm, &cx);
                assert!(hits.iter().any(|x| x.act == Act::MediaToggle));
            }
        }
    }

    /// The pill is drawn in the animating rect and the renderer clips only to that rect, so a bar
    /// taller or wider than the pill at that frame would be committed. This mirrors the geometry
    /// of `draw_visualizer_pill` across the whole 400 ms morph (44 px settles the layout): every
    /// bar must sit inside the 8 px band, and a pill too small for one must draw none.
    #[test]
    fn visualizer_bars_stay_inside_the_pill() {
        let bar_span = (crate::vis::BARS - 1) as f32 * (VIS_BAR_W + VIS_BAR_GAP) + VIS_BAR_W;
        let mut drew = 0;
        let mut heights = Vec::new();
        // 4 px is the smallest the island gets; 44 px is its settled pill height
        for ih in [
            4.0, 6.0, 10.0, 13.0, 16.0, 19.0, 20.0, 24.0, 30.0, 36.0, 40.0, 44.0,
        ] {
            for iw in [
                VIS_PILL_W,
                VIS_PILL_W + 10.0,
                VIS_PILL_W + 60.0,
                VIS_PILL_W + 180.0,
            ] {
                let band = ih - 16.0;
                // same gate as the draw code
                if band < 4.0 || VIS_PAD + bar_span > iw {
                    continue;
                }
                drew += 1;
                let cy = ih / 2.0;
                for v in [0u8, 1, crate::vis::MAX] {
                    let f = v as f32 / crate::vis::MAX as f32;
                    let bhh = 3.0 + (band - 3.0) * f;
                    assert!(bhh <= band, "h={ih}: bar {bhh} taller than the band {band}");
                    assert!(
                        cy - bhh / 2.0 >= 8.0 - 1e-6 && cy + bhh / 2.0 <= ih - 8.0 + 1e-6,
                        "h={ih} v={v}: bar leaves the 8 px margin"
                    );
                    heights.push(bhh);
                }
                // the last bar's right edge stays inside the pill
                let right =
                    VIS_PAD + (crate::vis::BARS - 1) as f32 * (VIS_BAR_W + VIS_BAR_GAP) + VIS_BAR_W;
                assert!(right <= iw, "w={iw}: bars run {right} px wide");
            }
        }
        assert!(drew > 0 && !heights.is_empty());
    }

    /// The timeline maps a press/drag x to a fraction of the track. The press captures the bar's
    /// `(x, w)` and the release reuses it, so the bar's geometry must not move while scrubbing:
    /// a label that changed width mid-drag would shift every later update of the same drag.
    #[test]
    #[test]
    fn expanded_player_has_a_like_button_in_both_presets() {
        let _g = crate::gfx::lock_render();
        for preset in [
            crate::appearance::Appearance::Classic,
            crate::appearance::Appearance::Notch,
        ] {
            let fx = Fx::new(preset);
            for st in [St::MusicExpanded, St::OmniExpanded] {
                let mut isl = Island::new();
                isl.has_track = true;
                isl.state = st;
                isl.prev_state = st;
                isl.trans = MORPH;
                isl.retarget(&fx.ctx());
                let (w, h, r) = isl.target_cache.unwrap();
                isl.w.jump(w);
                isl.h.jump(h);
                isl.r.jump(r);
                let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
                let hits = isl.render(&mut pm, &fx.ctx());
                let hit = hits
                    .iter()
                    .find(|h| h.act == Act::Like)
                    .copied()
                    .expect("like hit");
                assert!(hit.w > 20.0 && hit.h > 20.0);

                // liked vs unliked must paint the heart differently
                let ctx_liked = Ctx {
                    liked: true,
                    ..fx.ctx()
                };
                let mut pm_liked = Pixmap::new(SURF_W, SURF_H).unwrap();
                isl.render(&mut pm_liked, &ctx_liked);
                assert!(
                    pm.data() != pm_liked.data(),
                    "{preset:?}/{st:?}: heart did not change"
                );
            }
        }
    }

    fn timeline_scrub_keeps_the_bar_geometry() {
        // rasterizes Latin text at 1:1, like every other renderer: serialize with the gfx tests
        let _g = crate::gfx::lock_render();

        struct Fixture {
            fonts: crate::gfx::Fonts,
            theme: Theme,
            cfg: crate::config::Config,
            launcher: crate::apps::Launcher,
            wall: crate::wallpaper::Wallpaper,
            gif: crate::gifpicker::GifPicker,
            timer: crate::timer::TimerModel,
            dash: crate::dash::Dash,
            cal: crate::cal::CalModel,
            lyrics: crate::lyrics::Lyrics,
            tray: crate::tray::TrayModel,
            vis: crate::vis::Vis,
            music: PlayerState,
            ws_ids: Vec<i32>,
            now: Now,
        }
        impl Fixture {
            fn new() -> Self {
                Fixture {
                    fonts: crate::gfx::Fonts::load().expect("fonts"),
                    theme: Theme::new(),
                    cfg: crate::config::get(),
                    launcher: crate::apps::Launcher::new(),
                    wall: crate::wallpaper::Wallpaper::new(),
                    gif: crate::gifpicker::GifPicker::new(),
                    timer: crate::timer::TimerModel::new(),
                    dash: crate::dash::Dash::new(),
                    cal: crate::cal::CalModel::new(),
                    lyrics: crate::lyrics::Lyrics::new(),
                    tray: crate::tray::TrayModel::new(),
                    vis: crate::vis::Vis::new(),
                    music: PlayerState {
                        bus: "org.mpris.MediaPlayer2.test".into(),
                        playing: true,
                        title: "Midnight City".into(),
                        artist: "M83".into(),
                        art_url: String::new(),
                        track_id: "/org/mpris/MediaPlayer2/test/Track1".into(),
                        length_us: 240_000_000,
                        position_us: 60_000_000,
                        can_seek: true,
                        can_prev: true,
                        can_next: true,
                        can_control: true,
                    },
                    ws_ids: Vec::new(),
                    now: crate::timeinfo::now(),
                }
            }

            fn ctx(&self, pos_s: f64, seek_preview: Option<f32>) -> Ctx<'_> {
                Ctx {
                    fonts: &self.fonts,
                    theme: &self.theme,
                    cfg: &self.cfg,
                    ws_ids: &self.ws_ids,
                    ws_active: 0,
                    ws_name: "1",
                    now: self.now,
                    batt: None,
                    notifs: &[],
                    latest: None,
                    music: Some(&self.music),
                    liked: false,
                    art: None,
                    pos_s,
                    seek_preview,
                    vis_phase: 3.7,
                    vis: &self.vis,
                    osd_kind: OsdKind::Volume,
                    osd_value: 0.5,
                    muted: false,
                    power_idx: 0,
                    power_armed: None,
                    launcher: &self.launcher,
                    wall: &self.wall,
                    gif: &self.gif,
                    timer: &self.timer,
                    timer_rem: 0,
                    dash: &self.dash,
                    bright: 0.5,
                    vol: 0.5,
                    cal: &self.cal,
                    lyrics: &self.lyrics,
                    tray: &self.tray,
                    tray_hover: None,
                    hover: None,
                }
            }
        }

        let fx = Fixture::new();
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        let mut isl = Island::new();
        isl.has_track = true;
        isl.state = St::MusicExpanded;
        isl.prev_state = St::MusicExpanded;
        isl.trans = MORPH;
        isl.w.jump(410.0);
        isl.h.jump(165.0);
        isl.r.jump(32.0);

        let (ix, iy, iw, ih) = isl.rect();
        let settled = isl.render(&mut pm, &fx.ctx(60.0, None));
        let bar = settled
            .iter()
            .find(|h| h.act == Act::SeekBar)
            .copied()
            .expect("seekable track must expose the timeline hit");
        assert!(bar.w > 20.0 && bar.h >= 20.0, "{bar:?}");
        // the hit sits inside the island so the press can reach it at all
        assert!(
            bar.x >= ix && bar.x + bar.w <= ix + iw,
            "hit {bar:?} outside the island"
        );
        assert!(
            bar.y >= iy && bar.y + bar.h <= iy + ih,
            "hit {bar:?} outside the island"
        );

        // scrubbing draws the fill at the finger and the handle on it, never past the bar's ends
        for frac in [0.0f32, 0.005, 0.25, 0.5, 0.75, 0.995, 1.0] {
            let hits = isl.render(&mut pm, &fx.ctx(60.0, Some(frac)));
            let again = hits
                .iter()
                .find(|h| h.act == Act::SeekBar)
                .copied()
                .unwrap();
            assert_eq!(
                (again.x, again.w),
                (bar.x, bar.w),
                "bar moved while scrubbing to {frac}"
            );
            // the 12 px handle straddles the fill end; both stay inside the island's content box
            let hx = bar.x + bar.w * frac;
            assert!(
                hx - 6.0 >= ix && hx + 6.0 <= ix + iw,
                "handle leaves the island at {frac}"
            );
        }

        // a track that cannot be seeked exposes no hit at all
        let mut fx = Fixture::new();
        fx.music.can_seek = false;
        let hits = isl.render(&mut pm, &fx.ctx(60.0, None));
        assert!(!hits.iter().any(|h| h.act == Act::SeekBar));
    }

    #[test]
    fn fading_album_art_has_no_opaque_outline() {
        // tiny-skia paints the anti-aliased edge of a shader fill as if the pattern were
        // opaque, so fading the art with `Pattern` opacity left a bright 1 px outline of the
        // thumbnail during a collapse. The fade must live in the pixmap's alpha.
        let mut art = Pixmap::new(8, 8).unwrap();
        for px in art.data_mut().chunks_exact_mut(4) {
            px.copy_from_slice(&[255, 0, 255, 255]);
        }
        let mut pm = Pixmap::new(120, 120).unwrap();
        draw_art(
            &mut pm,
            Some(&art),
            20.0,
            20.0,
            60.0,
            10.0,
            0.05,
            [255, 255, 255],
        );
        let max = pm.data().chunks_exact(4).map(|p| p[0]).max().unwrap_or(0);
        assert!(max <= 16, "faded art still has an opaque edge: {max}");
    }

    #[test]
    fn the_resting_notch_stays_inside_classics_pill_height() {
        let _g = crate::gfx::lock_render();
        let fx = Fx::new(crate::appearance::Appearance::Notch);
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        let mut isl = Island::new();
        isl.state = St::Idle;
        isl.prev_state = St::Idle;
        isl.retarget(&fx.ctx());
        let (w, h, r) = isl.target_cache.unwrap_or((140.0, 40.0, 20.0));
        isl.w.jump(w);
        isl.h.jump(h);
        isl.r.jump(r);
        isl.trans = MORPH;
        isl.render(&mut pm, &fx.ctx());
        let zone = (crate::appearance::NOTCH_ZONE * gscale()).ceil() as u32;
        let data = pm.data();
        for y in zone..SURF_H {
            for x in 0..SURF_W {
                let i = ((y * SURF_W + x) * 4 + 3) as usize;
                assert_eq!(
                    data[i], 0,
                    "resting notch paints at ({x}, {y}) below the {zone} px zone"
                );
            }
        }
        let mid = (((zone / 4) * SURF_W + SURF_W / 2) * 4 + 3) as usize;
        assert_eq!(data[mid], 255, "the resting notch must paint its panel");
    }

    #[test]
    fn the_curved_notch_shoulders_survive_the_clip_and_damage_boxes() {
        // The Curved Notch flares outside the panel rect at the top edge. The mask and the
        // clear-outside pass run over the island bbox, so that box has to be grown by the flare;
        // otherwise the shoulders are wiped the moment they are drawn.
        let _g = crate::gfx::lock_render();
        use crate::appearance::{flare, shoulder, Appearance};
        let fx = Fx::new(Appearance::CurvedNotch);
        let mut isl = Island::new();
        isl.state = St::Idle;
        isl.prev_state = St::Idle;
        isl.retarget(&fx.ctx());
        let (w, h, r) = isl.target_cache.unwrap();
        isl.w.jump(w);
        isl.h.jump(h);
        isl.r.jump(r);
        isl.trans = MORPH;
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        isl.render(&mut pm, &fx.ctx());

        let (ax, _ay, aw, ah) = isl.rect();
        let f = flare(Appearance::CurvedNotch, aw, ah);
        let (sfx, sfy) = shoulder(aw, ah);
        assert!(f > 0.0, "the curved notch must flare");
        let y = (sfy * 0.5) as u32;
        // halfway down the shoulder the panel still reaches outside the rect
        let inside = (ax - f * 0.05) as u32;
        let outside = (ax - f * 0.9) as u32;
        assert!(
            pm.pixel(inside, y).unwrap().alpha() > 200,
            "flare was wiped"
        );
        assert_eq!(pm.pixel(outside, y).unwrap().alpha(), 0);
        // and the body is untouched
        assert_eq!(pm.pixel(ax as u32 + 2, y).unwrap().alpha(), 255);
        // sanity: the shoulder half-axis is what the path used
        assert!(sfx > 0.0 && sfy > 0.0);
    }

    #[test]
    fn the_timer_stays_inside_the_right_edge_of_tall_notch_panels() {
        use crate::appearance::{timer_pos, BUBBLE, EDGE_INSET};
        for (w, h) in [(356.0, 348.0), (426.0, 213.0), (396.0, 384.0)] {
            let (ax, ay) = (300.0, 0.0);
            let (tx, ty) = timer_pos(ax, ay, w, h);
            assert!(tx >= ax && tx + BUBBLE <= ax + w - EDGE_INSET + 1e-4);
            assert!(ty >= ay && ty + BUBBLE <= ay + h + 1e-4);
            assert!((ty + BUBBLE / 2.0 - h / 2.0).abs() < 1e-4);
        }
    }

    fn the_lyric_line_starts_after_the_artwork() {
        let _g = crate::gfx::lock_render();
        for preset in [
            crate::appearance::Appearance::Classic,
            crate::appearance::Appearance::Notch,
        ] {
            let fx = Fx::new(preset);
            let mut isl = Island::new();
            let text = "and we'll keep on fighting till the end";
            let mut lyr = crate::lyrics::Lyrics::new();
            lyr.has = true;
            lyr.line = text.into();
            let ctx = Ctx {
                lyrics: &lyr,
                ..fx.ctx()
            };
            isl.sel = Sel::Lyrics;
            isl.has_track = true;
            isl.has_lyrics = true;
            isl.set_state(St::Lyrics, &ctx.now);
            for _ in 0..3 {
                isl.retarget(&ctx);
                isl.step(1.0 / 60.0);
            }
            let (w, h, r) = isl.target_cache.unwrap();
            isl.w.jump(w);
            isl.h.jump(h);
            isl.r.jump(r);
            isl.trans = MORPH;
            isl.lyr_cur = text.into();
            isl.lyr_y.jump(1.0);
            isl.lyr_a.jump(1.0);
            // the text starts `art + gap` right of the pill's left edge, whatever the row width
            let sx = 14.0 + 24.0 + 16.0;
            let final_iw = crate::appearance::content_width(preset, w);
            let room = final_iw - sx - (16.0 + 32.0 + 14.0);
            let drawn = ui::elide_to(&fx.fonts, &ui::LYRIC, text, room);
            // a centred line would start under the art: `sx + width` must still fit the room
            assert!(
                ui::width(&fx.fonts, &ui::LYRIC, &drawn) <= room + 0.5,
                "{preset:?}: {drawn:?}"
            );
            assert!(
                sx + ui::width(&fx.fonts, &ui::LYRIC, &drawn)
                    <= final_iw - (16.0 + 32.0 + 14.0) + 0.5
            );
        }
    }

    /// The visualizer pill: the Notch pads an expanded panel, and the pill is exactly as tall as
    /// its own layout, so a padded content box squeezed the bars to a zero-height band and the
    /// pill came out empty. The bars are drawn across the pill itself, whatever the preset.
    #[test]
    fn the_visualizer_bars_are_drawn_in_both_presets() {
        let _g = crate::gfx::lock_render();
        for preset in [
            crate::appearance::Appearance::Classic,
            crate::appearance::Appearance::Notch,
        ] {
            let fx = Fx::new(preset);
            let mut vis = crate::vis::Vis::new();
            vis.bars = [crate::vis::MAX; crate::vis::BARS];
            let ctx = Ctx {
                vis: &vis,
                ..fx.ctx()
            };
            let mut isl = Island::new();
            isl.sel = Sel::Visualizer;
            isl.has_track = true;
            isl.set_state(St::Visualizer, &ctx.now);
            for _ in 0..3 {
                isl.retarget(&ctx);
                isl.step(1.0 / 60.0);
            }
            let (w, h, r) = isl.target_cache.unwrap();
            isl.w.jump(w);
            isl.h.jump(h);
            isl.r.jump(r);
            isl.trans = MORPH;
            isl.vis_mix.jump(1.0);
            let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
            isl.render(&mut pm, &ctx);
            // the pill is centred; count rows inside it that carry bar colour (lighter than the
            // near-black panel)
            let (px, py, pw, _ph) = crate::appearance::to_screen_rect(
                preset,
                ((SURF_W as f32 - w) / 2.0, 0.0, w, h),
                SURF_W as f32,
            );
            let gs = gscale();
            let mut rows = std::collections::BTreeSet::new();
            for y in 0..((py + 40.0) * gs) as i32 {
                for x in ((px + 20.0) * gs) as i32..((px + pw - 40.0) * gs) as i32 {
                    let p = pm.pixel(x as u32, y as u32).unwrap();
                    if p.alpha() > 0 && p.red() as u32 + p.green() as u32 + p.blue() as u32 > 60 {
                        rows.insert(y);
                    }
                }
            }
            assert!(
                rows.len() > 6,
                "{preset:?}: the pill drew {} bright rows",
                rows.len()
            );
        }
    }

    /// The calendar row is laid out left-aligned inside the island, so the island itself must
    /// stay centered: with one or two side cards the whole row (not the calendar card) is what
    /// sits on the screen center.
    #[test]
    fn calendar_cards_are_centered_as_a_group_in_every_arrangement() {
        let _g = crate::gfx::lock_render();
        for preset in [
            crate::appearance::Appearance::Classic,
            crate::appearance::Appearance::Notch,
            crate::appearance::Appearance::CurvedNotch,
        ] {
            for (has_left, note_open) in
                [(false, false), (true, false), (false, true), (true, true)]
            {
                let mut fx = Fx::new(preset);
                fx.cal.has_left = has_left;
                fx.cal.left_today = has_left;
                if has_left {
                    fx.cal.left_keys = vec!["2026-12-18".into()];
                }
                if note_open {
                    fx.cal.sel_day = Some(18);
                }
                let mut isl = Island::new();
                {
                    let ctx = fx.ctx();
                    isl.set_state(St::OmniCalendar, &ctx.now);
                    for _ in 0..45 {
                        isl.retarget(&ctx);
                        isl.step(1.0 / 60.0);
                    }
                    let (ax, ay, aw, ah) = isl.rect();
                    assert!(
                        (ax + aw / 2.0 - SURF_W as f32 / 2.0).abs() < 0.51,
                        "{preset:?} left={has_left} note={note_open}: island center {}",
                        ax + aw / 2.0
                    );
                    let (ix, _, iw, _) =
                        crate::appearance::content_rect(preset, ax, ay, aw, ah, true);
                    let cal_x = isl.cal_x.value();
                    let cal_left = ix + 12.0 + cal_x;
                    let cal_right = cal_left + cal_ui::CAL_W;
                    let leftmost = if has_left { ix + 12.0 } else { cal_left };
                    let rightmost = if note_open {
                        assert!(isl.note_mounted, "note card mounted after opening");
                        cal_right + cal_ui::GAP + cal_ui::CARD_W
                    } else {
                        cal_right
                    };
                    let center = (leftmost + rightmost) / 2.0;
                    assert!(
                        (center - SURF_W as f32 / 2.0).abs() < 0.51,
                        "{preset:?} left={has_left} note={note_open}: row center {center}"
                    );
                    assert!(
                        ((leftmost - ix) - 12.0).abs() < 0.01
                            && ((ix + iw - rightmost) - 12.0).abs() < 0.01,
                        "{preset:?} left={has_left} note={note_open}: margins {:.2}/{:.2} for width {iw}",
                        leftmost - ix,
                        ix + iw - rightmost
                    );
                }
            }
        }
    }

    /// Closing the note must collapse the island width right away. Waiting for the 180 ms close
    /// reveal before dropping the width left a note-card-sized empty strip on the panel.
    #[test]
    fn closing_the_note_collapses_the_width_immediately() {
        let _g = crate::gfx::lock_render();
        for preset in [
            crate::appearance::Appearance::Classic,
            crate::appearance::Appearance::Notch,
        ] {
            let pad = if preset == crate::appearance::Appearance::Classic {
                0.0
            } else {
                2.0 * crate::appearance::PAD_X
            };
            let open_w = 660.0 + pad;
            let closed_w = 348.0 + pad;
            let mut fx = Fx::new(preset);
            fx.cal.sel_day = Some(18);
            let mut isl = Island::new();
            // Opening: the first retarget already targets the note-open width.
            {
                let ctx = fx.ctx();
                isl.set_state(St::OmniCalendar, &ctx.now);
                isl.retarget(&ctx);
                assert!(
                    (isl.w.to - open_w).abs() < 0.01,
                    "{preset:?}: opening target {} instead of {open_w}",
                    isl.w.to
                );
                for _ in 0..45 {
                    isl.retarget(&ctx);
                    isl.step(1.0 / 60.0);
                }
            }
            let wide = isl.w.value();
            assert!(isl.w.done() && (wide - open_w).abs() < 0.01);

            // Close: the very next retarget drops the destination to the calendar-only width.
            fx.cal.sel_day = None;
            {
                let ctx = fx.ctx();
                isl.retarget(&ctx);
                isl.step(1.0 / 60.0);
                assert!(
                    (isl.w.to - closed_w).abs() < 0.01,
                    "{preset:?}: width target {} did not drop to {closed_w}",
                    isl.w.to
                );
                assert!(
                    isl.w.value() < wide - 40.0,
                    "{preset:?}: width only moved from {wide} to {} in the first frame",
                    isl.w.value()
                );
                // By the end of the 180 ms note fade the width is essentially settled (OutQuint),
                // not only just starting to shrink.
                for _ in 0..10 {
                    isl.retarget(&ctx);
                    isl.step(1.0 / 60.0);
                }
                assert!(
                    isl.w.value() < closed_w + 30.0,
                    "{preset:?}: width still {} after 180 ms",
                    isl.w.value()
                );
            }

            // Closing mid-open must retarget immediately too, instead of keeping the cached
            // open width until the opening morph settles.
            fx.cal.sel_day = Some(18);
            {
                let ctx = fx.ctx();
                for _ in 0..3 {
                    isl.retarget(&ctx);
                    isl.step(1.0 / 60.0);
                }
            }
            fx.cal.sel_day = None;
            {
                let ctx = fx.ctx();
                isl.retarget(&ctx);
                assert!(
                    (isl.w.to - closed_w).abs() < 0.01,
                    "{preset:?}: mid-morph close kept target {}",
                    isl.w.to
                );
            }
        }
    }

    /// The Curved Notch shoulders flare 26 px outside the panel rect. The widest calendar state
    /// (all three cards, 982 px) plus that flare has to stay inside the layer buffer; at 1000 px
    /// the shoulders hit the surface edge and came out as a straight vertical cut.
    #[test]
    fn curved_notch_shoulders_fit_the_layer_in_the_three_card_calendar() {
        let _g = crate::gfx::lock_render();
        let preset = crate::appearance::Appearance::CurvedNotch;
        let mut fx = Fx::new(preset);
        fx.cal.has_left = true;
        fx.cal.left_keys = vec!["2026-12-20".into()];
        fx.cal.sel_day = Some(20);
        let mut isl = Island::new();
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        let ctx = fx.ctx();
        isl.set_state(St::OmniCalendar, &ctx.now);
        for _ in 0..45 {
            isl.retarget(&ctx);
            isl.step(1.0 / 60.0);
            let _ = isl.render(&mut pm, &ctx);
        }
        let (ax, ay, aw, ah) = isl.rect();
        let flare = crate::appearance::flare(preset, aw, ah);
        assert!(
            ax - flare > 4.0,
            "left shoulder reaches the buffer edge: ax={ax} flare={flare}"
        );
        assert!(
            ax + aw + flare < SURF_W as f32 - 4.0,
            "right shoulder reaches the buffer edge: right={} flare={flare}",
            ax + aw
        );
        // The shoulders are painted all the way out to their tips, with transparent buffer
        // beyond them (at 1000 the top row was opaque across the whole surface).
        let gs = gscale();
        let alpha = |x: f32, y: f32| pm.pixel((x * gs) as u32, (y * gs) as u32).unwrap().alpha();
        assert_eq!(alpha(ax - flare - 2.0, 0.0), 0, "left shoulder tip clipped");
        assert_eq!(alpha(0.0, 0.0), 0, "top row fills the whole surface");
        assert!(
            alpha(ax - flare * 0.5, 0.0) > 128,
            "left shoulder tip not painted"
        );
        assert!(
            alpha(ax + aw + flare * 0.5, 0.0) > 128,
            "right shoulder tip not painted"
        );
        assert_eq!(
            alpha(SURF_W as f32 - 1.0, 0.0),
            0,
            "top row fills the whole surface"
        );
        // Below the shoulder the side is the panel edge, so just outside it is transparent.
        let below = (crate::appearance::CURVED_NOTCH_FLARE_Y + 20.0).min(ah - 1.0);
        assert!(
            alpha(ax - 2.0, below) < 50,
            "left side still flared below the shoulder"
        );
        assert!(alpha(ax + 2.0, below) > 128, "left panel side not painted");
        assert!(
            alpha(ax + aw + 2.0, below) < 50,
            "right side still flared below the shoulder"
        );
        assert!(
            alpha(ax + aw - 2.0, below) > 128,
            "right panel side not painted"
        );
        // Surface constants hold the widest non-calendar row plus the flare as well.
        let lyric_max = 1000.0_f32;
        assert!(lyric_max + 2.0 * crate::appearance::CURVED_NOTCH_FLARE_X < SURF_W as f32);
    }

    #[test]
    fn settings_navigation_transitions_the_content_pane_not_the_window() {
        let _g = crate::gfx::lock_render();
        let mut fx = Fx::new(crate::appearance::Appearance::Classic);
        let mut isl = Island::new();
        isl.set_state(St::Settings, &fx.now);
        fx.dash.set_cat = 0;
        {
            let cx = fx.ctx();
            for _ in 0..35 {
                isl.retarget(&cx);
                isl.step(1.0 / 60.0);
            }
        }
        assert!(isl.settings_view.is_some());
        // switching category snapshots the outgoing page and starts the 230 ms OutCubic fade
        fx.dash.set_cat = 7;
        isl.snap_dash_scroll();
        isl.pulse();
        {
            let cx = fx.ctx();
            isl.retarget(&cx);
        }
        assert!(isl.settings_prev.is_some());
        assert_eq!(isl.settings_dir, 1.0);
        assert!(
            isl.animating(),
            "the pane transition must keep drawing frames"
        );
        {
            let cx = fx.ctx();
            for _ in 0..25 {
                isl.retarget(&cx);
                isl.step(1.0 / 60.0);
            }
            isl.retarget(&cx);
        }
        assert!(
            isl.settings_prev.is_none(),
            "the outgoing pane is dropped when done"
        );
        // drill-in / back directions
        fx.dash.set_cat = 8;
        fx.dash.set_page = Some(crate::dash::SetPage::AudioOut);
        isl.pulse();
        {
            let cx = fx.ctx();
            isl.retarget(&cx);
        }
        assert_eq!(isl.settings_dir, 1.0);
        fx.dash.set_page = None;
        isl.pulse();
        {
            let cx = fx.ctx();
            isl.retarget(&cx);
        }
        assert_eq!(isl.settings_dir, -1.0);
    }

    #[test]
    fn keybinds_page_renders_bind_hits() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Classic);
        fx.dash.set_cat = crate::config::CATEGORIES
            .iter()
            .position(|c| c.name == "Desktop")
            .unwrap();
        fx.dash.keybinds = crate::keybinds::load();
        fx.dash.set_page = Some(crate::dash::SetPage::Keybinds);
        let mut isl = Island::new();
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        isl.set_state(St::Settings, &fx.now);
        let cx = fx.ctx();
        let mut hits = Vec::new();
        for _ in 0..35 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            hits = isl.render(&mut pm, &cx);
        }
        assert!(
            hits.iter().any(|h| matches!(h.act, Act::BindKey(_))),
            "no keybind hits"
        );
        assert!(
            hits.iter().any(|h| matches!(h.act, Act::BindCmd(_))),
            "no command hits"
        );
        assert!(
            hits.iter().any(|h| matches!(h.act, Act::BindAdd)),
            "no add-keybind hit"
        );
        assert!(!fx.dash.keybinds.is_empty());
    }

    #[test]
    fn settings_sidebar_is_an_inset_rail_in_notch_presets() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Notch);
        fx.dash.set_cat = 2;
        let mut isl = Island::new();
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        isl.set_state(St::Settings, &fx.now);
        let cx = fx.ctx();
        for _ in 0..35 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            let _ = isl.render(&mut pm, &cx);
        }
        let (ax, ay, _aw, ah) = isl.rect();
        // The inset rounded rail carries the lighter tint ...
        let rail = pm
            .pixel((ax + 100.0) as u32, (ay + ah - 20.0) as u32)
            .unwrap();
        assert!(rail.red() > 10, "sidebar rail tint missing: {rail:?}");
        // ... while the panel margin below/left of the rail stays the plain panel black.
        let below = pm
            .pixel((ax + 100.0) as u32, (ay + ah - 5.0) as u32)
            .unwrap();
        let left = pm.pixel((ax + 5.0) as u32, (ay + ah / 2.0) as u32).unwrap();
        assert!(
            below.red() < 10,
            "rail should not touch the panel bottom: {below:?}"
        );
        assert!(
            left.red() < 10,
            "rail should stay inset from the panel left: {left:?}"
        );
    }

    #[test]
    fn settings_subpages_have_an_in_header_back_button() {
        let _g = crate::gfx::lock_render();
        let mut fx = Fx::new(crate::appearance::Appearance::Classic);
        fx.dash.set_cat = 9;
        fx.dash.set_page = Some(crate::dash::SetPage::CursorTheme);
        let mut isl = Island::new();
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        isl.set_state(St::Settings, &fx.now);
        let cx = fx.ctx();
        let mut hits = Vec::new();
        for _ in 0..35 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            hits = isl.render(&mut pm, &cx);
        }
        assert!(
            hits.iter().any(|h| h.act == Act::SettingsPageBack),
            "a Settings subpage must expose a header back control"
        );
    }

    #[test]
    fn every_settings_page_and_subpage_renders_without_panicking() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Classic);
        fx.dash.audio = crate::audio::AudioState {
            sinks: vec![crate::audio::AudioDevice {
                name: "sink".into(),
                desc: "Speakers".into(),
            }],
            sources: vec![crate::audio::AudioDevice {
                name: "mic".into(),
                desc: "Microphone".into(),
            }],
            cards: vec![crate::audio::AudioCard {
                name: "card".into(),
                desc: "Built-in Audio".into(),
                active: "output:analog-stereo".into(),
                profiles: vec![
                    crate::audio::AudioProfile {
                        name: "off".into(),
                        desc: "Off".into(),
                        available: true,
                    },
                    crate::audio::AudioProfile {
                        name: "output:analog-stereo".into(),
                        desc: "Analog Stereo Output".into(),
                        available: true,
                    },
                    crate::audio::AudioProfile {
                        name: "output:hdmi".into(),
                        desc: "HDMI".into(),
                        available: false,
                    },
                ],
            }],
            apps: vec![crate::audio::AudioApp {
                id: 55,
                name: "foot".into(),
                volume: 0.5,
                muted: false,
            }],
            default_sink: "sink".into(),
            default_source: "mic".into(),
            mic_muted: false,
            mic_volume: 0.5,
            available: true,
        };
        fx.dash.bt_devices = vec![crate::net::BtDevice {
            mac: "AA:BB".into(),
            name: "Headphones".into(),
            connected: true,
            paired: true,
            trusted: true,
            battery: Some(80),
        }];
        fx.dash.bt_powered = true;
        fx.dash.cursor_themes = vec!["Bibata".into(), "default".into()];
        fx.dash.icon_themes = vec!["Adwaita".into(), "Papirus".into()];
        fx.dash.gtk_themes = vec!["Adwaita".into(), "Graphite".into()];
        fx.dash.app_choices = vec![("Brave".into(), "brave.desktop".into())];
        fx.dash.cursor_theme = "Bibata".into();
        fx.dash.icon_theme = "Adwaita".into();
        fx.dash.gtk_theme = "Adwaita".into();
        fx.dash.default_apps[0] = "brave.desktop".into();
        fx.dash.default_app_names[0] = "Brave".into();
        fx.dash.sys_info = crate::sys::SysInfo {
            host: "host".into(),
            kernel: "6.12".into(),
            hyprland: "Hyprland 0.57.2".into(),
            ips: "192.168.1.2".into(),
            uptime: "1h 2m".into(),
            deps: crate::config::DEP_TOOLS
                .iter()
                .map(|t| (t.to_string(), true))
                .collect(),
        };
        let mut isl = Island::new();
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        isl.set_state(St::Settings, &fx.now);
        let mut render = |fx: &Fx, isl: &mut Island, pm: &mut Pixmap| -> Vec<Hit> {
            let cx = fx.ctx();
            let mut hits = Vec::new();
            for _ in 0..8 {
                isl.retarget(&cx);
                isl.step(1.0 / 60.0);
                hits = isl.render(pm, &cx);
            }
            hits
        };
        // every sidebar category
        for cat in 0..crate::config::CATEGORIES.len() {
            fx.dash.set_cat = cat;
            fx.dash.set_page = None;
            fx.dash.set_search.clear();
            fx.dash.set_search_edit = false;
            let hits = render(&fx, &mut isl, &mut pm);
            assert!(!hits.is_empty(), "category {cat} produced no hits");
        }
        // every picker subpage, populated and empty
        let subpages = [
            crate::dash::SetPage::AudioOut,
            crate::dash::SetPage::AudioIn,
            crate::dash::SetPage::CursorTheme,
            crate::dash::SetPage::IconTheme,
            crate::dash::SetPage::GtkTheme,
            crate::dash::SetPage::DefaultApp(0),
            crate::dash::SetPage::DefaultApp(1),
            crate::dash::SetPage::DefaultApp(2),
            crate::dash::SetPage::DefaultApp(3),
            crate::dash::SetPage::AudioProfile,
            crate::dash::SetPage::AppVolume,
            crate::dash::SetPage::Bluetooth,
            crate::dash::SetPage::Keybinds,
        ];
        for page in subpages {
            fx.dash.set_page = Some(page);
            let hits = render(&fx, &mut isl, &mut pm);
            assert!(
                hits.iter().any(|h| h.act == Act::SettingsPageBack),
                "subpage {page:?} has no back button"
            );
        }
        // search view
        fx.dash.set_page = None;
        fx.dash.set_search = "volume".into();
        fx.dash.set_focus = Some(0);
        let hits = render(&fx, &mut isl, &mut pm);
        assert!(!hits.is_empty());
        // empty states for the dynamic lists
        fx.dash.set_search.clear();
        fx.dash.audio.cards.clear();
        fx.dash.audio.apps.clear();
        fx.dash.bt_devices.clear();
        for page in [
            crate::dash::SetPage::AudioProfile,
            crate::dash::SetPage::AppVolume,
            crate::dash::SetPage::Bluetooth,
            crate::dash::SetPage::Keybinds,
        ] {
            fx.dash.set_page = Some(page);
            let _ = render(&fx, &mut isl, &mut pm);
        }
        // updates: System page, left wake bubble, and the update prompt panel
        fx.dash.update_count = 741;
        fx.dash.update_packages = vec!["linux".into(), "foot".into(), "git".into()];
        fx.dash.set_page = None;
        fx.dash.set_cat = 11;
        let hits = render(&fx, &mut isl, &mut pm);
        assert!(
            hits.iter().any(|h| h.act == Act::OpenUpdates),
            "update bubble hit missing"
        );
        assert!(isl.update_bubble.is_some());
        isl.set_state(St::Updates, &fx.now);
        let hits = render(&fx, &mut isl, &mut pm);
        assert!(hits.iter().any(|h| h.act == Act::UpdateRun));
        assert!(hits.iter().any(|h| h.act == Act::UpdateClose));
    }

    fn bar_frames(
        island: &mut Island,
        fx: &Fx,
        w: f32,
        panel_h: f32,
        frames: usize,
    ) -> (Vec<Hit>, Pixmap, Pixmap) {
        let mut bar_pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
        let mut panel_pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
        let mut hits = Vec::new();
        for _ in 0..frames {
            let cx = fx.ctx();
            island.retarget(&cx);
            island.step(1.0 / 60.0);
            bar_pm.data_mut().fill(0);
            let bar_hits = island.render_bar_strip(&mut bar_pm, &cx);
            island.resize_mask(w as u32, panel_h as u32);
            panel_pm.data_mut().fill(0);
            let mut ph = island.render_bar_panel(&mut panel_pm, &cx, w, panel_h);
            let off = crate::appearance::BAR_H;
            for h in &mut ph {
                h.y += off;
            }
            ph.extend(bar_hits);
            hits = ph;
        }
        (hits, bar_pm, panel_pm)
    }

    fn px(pm: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * pm.width() + x) * 4) as usize;
        let d = pm.data();
        [d[i], d[i + 1], d[i + 2], d[i + 3]]
    }

    fn alpha_bbox(pm: &Pixmap) -> Option<(u32, u32, u32, u32)> {
        let (w, h) = (pm.width(), pm.height());
        let d = pm.data();
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for y in 0..h {
            for x in 0..w {
                if d[((y * w + x) * 4) as usize + 3] != 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        if x1 == 0 {
            None
        } else {
            Some((x0, y0, x1, y1))
        }
    }

    fn assert_shell_close(
        a: &crate::appearance::ShellShape,
        b: &crate::appearance::ShellShape,
        ctx: &str,
    ) {
        for (name, x, y) in [
            ("left", a.left, b.left),
            ("right", a.right, b.right),
            ("top", a.top, b.top),
            ("bottom", a.bottom, b.bottom),
            ("r_tl", a.r_tl, b.r_tl),
            ("r_tr", a.r_tr, b.r_tr),
            ("r_bl", a.r_bl, b.r_bl),
            ("r_br", a.r_br, b.r_br),
            ("center", a.center, b.center),
            ("tab_top", a.tab_top, b.tab_top),
            ("tab_bottom", a.tab_bottom, b.tab_bottom),
            ("tab_top_half", a.tab_top_half, b.tab_top_half),
            ("tab_bottom_half", a.tab_bottom_half, b.tab_bottom_half),
            ("tab_step", a.tab_step, b.tab_step),
            ("tab_curve", a.tab_curve, b.tab_curve),
        ] {
            assert!(
                (x - y).abs() < 1e-3,
                "{ctx}: {name} differs: {x} vs {y} ({a:?} vs {b:?})"
            );
        }
    }

    /// Snapshot an appearance/state pair through the same `snapshot_frame` path the overlay uses,
    /// returning the snapshot, its natural shell rect/radius, and the bar clock width.
    fn overlay_snapshot(
        preset: crate::appearance::Appearance,
        overlay_w: f32,
    ) -> (Pixmap, (f32, f32, f32, f32), f32, f32) {
        let mut fx = Fx::new(preset);
        fx.cfg.appearance = preset;
        fx.cfg.clock_date = false;
        let clock_w = crate::ui::width(&fx.fonts, &crate::ui::BAR_CLOCK, &fx.now.time_string());
        let cx = fx.ctx();
        let mut isl = Island::new();
        isl.set_state(St::Idle, &fx.now);
        let (pm, rect, r) = isl
            .snapshot_frame(&cx, overlay_w, St::Idle)
            .expect("snapshot frame");
        (pm, rect, r, clock_w)
    }

    #[test]
    fn top_bar_draws_a_full_width_strip_and_modules() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let (hits, bar_pm, panel_pm) = bar_frames(&mut isl, &fx, w, 300.0, 40);
        // The strip surface is only BAR_H tall and opaque edge to edge.
        assert_eq!(bar_pm.height(), crate::appearance::BAR_H as u32);
        for x in [1, 10, 700, 1200, 1398] {
            assert_eq!(
                px(&bar_pm, x, 10)[3],
                255,
                "bar background missing at x={x}"
            );
        }
        // No white bottom hairline: the last bar row is the same near-black as the strip.
        assert_eq!(&px(&bar_pm, 700, 35)[..3], &[6, 6, 8]);
        // Resting states live in the modules: the panel surface stays fully transparent.
        assert_eq!(px(&panel_pm, 700, 6)[3], 0);
        assert_eq!(px(&panel_pm, 700, 100)[3], 0);
        // Modules are interactive.
        for want in [
            Act::BarWorkspace(1),
            Act::BarMedia,
            Act::BarCalendar,
            Act::BarNotif,
            Act::BarSettings,
        ] {
            assert!(
                hits.iter().any(|h| h.act == want),
                "missing top bar hit {want:?}"
            );
        }
        assert!(hits
            .iter()
            .find(|h| h.act == Act::BarCalendar)
            .is_some_and(|h| h.x >= 0.0 && h.x + h.w <= w && h.y < crate::appearance::BAR_H));
    }

    #[test]
    fn snapshot_frames_render_for_every_appearance() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        for preset in [
            crate::appearance::Appearance::Classic,
            crate::appearance::Appearance::Notch,
            crate::appearance::Appearance::CurvedNotch,
            crate::appearance::Appearance::Bar,
            crate::appearance::Appearance::Floating,
        ] {
            let mut fx = Fx::new(preset);
            fx.cfg.appearance = preset;
            let mut isl = Island::new();
            isl.set_state(St::Idle, &fx.now);
            let mut ti = isl.clone();
            let cx = fx.ctx();
            let (pm, rect, _r) = ti
                .snapshot_frame(&cx, 1400.0, St::Idle)
                .expect("snapshot frame");
            assert!(pm.width() > 0 && pm.height() > 0, "{preset:?}");
            assert!(rect.2 > 0.0 && rect.3 > 0.0, "{preset:?}");
        }
    }

    #[test]
    fn snapshot_alpha_bounds_stay_within_each_forms_strip() {
        let _g = crate::gfx::lock_render();
        let gs = 1.25f32;
        crate::gfx::set_gscale(gs);
        let overlay_w = 1400.0f32;
        for preset in [
            crate::appearance::Appearance::Classic,
            crate::appearance::Appearance::Notch,
            crate::appearance::Appearance::CurvedNotch,
            crate::appearance::Appearance::Bar,
            crate::appearance::Appearance::Floating,
        ] {
            let (pm, rect, _r, _cw) = overlay_snapshot(preset, overlay_w);
            let (x0, y0, x1, y1) = alpha_bbox(&pm).expect("snapshot has content");
            assert!(x0 < x1 && y0 < y1, "{preset:?}");
            if preset.is_bar() {
                let bar_limit = ((crate::appearance::BAR_H + 2.0) * gs).ceil() as u32;
                assert_eq!(pm.width(), ((overlay_w * gs).ceil() as u32).max(1));
                assert_eq!(
                    pm.height(),
                    ((crate::appearance::BAR_H * gs).ceil() as u32).max(1)
                );
                assert!(
                    y1 <= bar_limit,
                    "{preset:?} snapshot paints below the bar strip: bottom row {y1} > {bar_limit}"
                );
                assert!(x1 <= pm.width());
            } else {
                assert_eq!(pm.width(), ((SURF_W as f32 * gs).ceil() as u32).max(1));
                assert_eq!(pm.height(), ((SURF_H as f32 * gs).ceil() as u32).max(1));
                // Resting Classic/Notch content is the clock inside the pill; no leftover
                // surface or ghost content may survive below it.
                let pill_bottom = ((rect.1 + rect.3) * gs).ceil() as u32 + 1;
                assert!(
                    y1 <= pill_bottom,
                    "{preset:?} snapshot content reaches y={y1} below resting pill {rect:?}"
                );
                assert!(rect.0 >= 0.0 && rect.0 + rect.2 <= SURF_W as f32 + 0.01);
            }
        }
        crate::gfx::set_gscale(1.0);
    }

    #[test]
    fn cross_bar_overlay_frames_morph_cleanly_in_both_directions() {
        let _g = crate::gfx::lock_render();
        let overlay_w = 1400.0f32;
        use crate::appearance::{Appearance, ShellShape};
        for gs in [1.0f32, 1.25] {
            crate::gfx::set_gscale(gs);
            for (from, to) in [
                (Appearance::Floating, Appearance::Classic),
                (Appearance::Bar, Appearance::Classic),
                (Appearance::Classic, Appearance::Floating),
                (Appearance::Classic, Appearance::Bar),
            ] {
                let (old_pm, old_nat, old_r, old_clock) = overlay_snapshot(from, overlay_w);
                let (new_pm, new_nat, new_r, new_clock) = overlay_snapshot(to, overlay_w);
                let old_bar = from.is_bar();
                let new_bar = to.is_bar();
                let old_rect = crate::overlay_rect(old_bar, old_nat, overlay_w);
                let new_rect = crate::overlay_rect(new_bar, new_nat, overlay_w);
                let old_fmix = if from.is_floating() { 1.0 } else { 0.0 };
                let new_fmix = if to.is_floating() { 1.0 } else { 0.0 };
                let old_shape = if old_bar {
                    crate::bar_shell_shape(from, overlay_w, old_rect.3, old_fmix, old_clock)
                } else {
                    ShellShape::island(from, old_rect, old_r)
                };
                let new_shape = if new_bar {
                    crate::bar_shell_shape(to, overlay_w, new_rect.3, new_fmix, new_clock)
                } else {
                    ShellShape::island(to, new_rect, new_r)
                };
                let old_fill = crate::appearance_fill(from, old_fmix);
                let new_fill = crate::appearance_fill(to, new_fmix);
                let overlay_h = crate::overlay_height(old_rect, new_rect, &old_pm, &new_pm, gs);
                assert!(overlay_h >= old_rect.1 + old_rect.3 - 0.01);
                assert!(overlay_h >= new_rect.1 + new_rect.3 - 0.01);
                let ow_px = ((overlay_w * gs).ceil() as u32).max(1);
                let oh_px = ((overlay_h * gs).ceil() as u32).max(1);
                let mut old_canvas = Pixmap::new(ow_px, oh_px).unwrap();
                let mut new_canvas = Pixmap::new(ow_px, oh_px).unwrap();
                old_canvas.data_mut().fill(0);
                new_canvas.data_mut().fill(0);
                let img_paint = tiny_skia::PixmapPaint::default();
                let old_x = crate::overlay_canvas_offset(old_bar, overlay_w, gs);
                let new_x = crate::overlay_canvas_offset(new_bar, overlay_w, gs);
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
                    new_pm.as_ref(),
                    &img_paint,
                    tiny_skia::Transform::identity(),
                    None,
                );
                let old_bbox = alpha_bbox(&old_canvas).expect("old canvas content");
                let new_bbox = alpha_bbox(&new_canvas).expect("new canvas content");
                let bar_limit = ((crate::appearance::BAR_H + 2.0) * gs).ceil() as u32;
                if old_bar {
                    assert!(
                        old_bbox.3 <= bar_limit,
                        "{from:?} old snapshot paints below its strip: {old_bbox:?}"
                    );
                }
                if new_bar {
                    assert!(
                        new_bbox.3 <= bar_limit,
                        "{to:?} new snapshot paints below its strip: {new_bbox:?}"
                    );
                }
                assert!(old_bbox.3 <= oh_px && new_bbox.3 <= oh_px);

                for &q in &[0.0f32, 0.05, 0.10, 0.18, 0.25, 0.5, 0.75, 0.9, 1.0] {
                    let mut frame = Pixmap::new(ow_px, oh_px).unwrap();
                    frame.data_mut().fill(0);
                    let mut mask = tiny_skia::Mask::new(ow_px, oh_px).unwrap();
                    let used = crate::draw_overlay_frame(
                        &mut frame,
                        &mut mask,
                        old_canvas.as_ref(),
                        new_canvas.as_ref(),
                        old_shape,
                        new_shape,
                        old_fill,
                        new_fill,
                        q,
                    );
                    assert_eq!(
                        (mask.width(), mask.height()),
                        (frame.width(), frame.height()),
                        "{from:?}->{to:?} q={q}: mask dimensions must match the frame"
                    );
                    let expected_shell = crate::overlay_shape(old_shape, new_shape, q);
                    assert_shell_close(&used, &expected_shell, &format!("{from:?}->{to:?} q={q}"));
                    let path = expected_shell.path().expect("shell path");
                    let mut expected_mask = tiny_skia::Mask::new(ow_px, oh_px).unwrap();
                    expected_mask.fill_path(
                        &path,
                        tiny_skia::FillRule::Winding,
                        true,
                        crate::gfx::tf(),
                    );
                    assert_eq!(
                        mask.data(),
                        expected_mask.data(),
                        "{from:?}->{to:?} q={q}: clip mask must match the drawn shell (same tab scale)"
                    );
                    let mut visible = 0usize;
                    for (i, p) in frame.data().chunks_exact(4).enumerate() {
                        if expected_mask.data()[i] == 0 {
                            assert_eq!(
                                p[3], 0,
                                "{from:?}->{to:?} q={q}: alpha {} outside shell at pixel {i}",
                                p[3]
                            );
                        } else if p[3] != 0 {
                            visible += 1;
                        }
                    }
                    assert!(visible > 0, "{from:?}->{to:?} q={q}: frame is empty");
                    if q == 0.0 {
                        assert_shell_close(&used, &old_shape, &format!("{from:?}->{to:?} q=0"));
                    }
                    if q == 1.0 {
                        assert_shell_close(&used, &new_shape, &format!("{from:?}->{to:?} q=1"));
                        let bbox = alpha_bbox(&frame).expect("final overlay frame");
                        let bottom = used.bottom * gs;
                        assert!(
                            (bbox.3 as f32 - bottom).abs() <= 2.5,
                            "{from:?}->{to:?}: final frame bottom {:?} != target shell bottom {bottom}",
                            bbox
                        );
                    }
                }
            }
        }
        crate::gfx::set_gscale(1.0);
    }

    #[test]
    fn overlay_handoff_renders_the_settled_target_appearance() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        // Classic target: snap the real island like the overlay handoff does and verify the
        // settled pill geometry and opaque surface with nothing below it.
        {
            let fx = Fx::new(crate::appearance::Appearance::Classic);
            let cx = fx.ctx();
            let mut isl = Island::new();
            isl.set_state(St::Idle, &fx.now);
            isl.snap_to_target(&cx);
            let (ax, ay, aw, ah) = isl.rect();
            assert!((aw - 140.0).abs() < 0.6, "classic width {aw}");
            assert!((ah - 40.0).abs() < 0.6, "classic height {ah}");
            assert!((ay - 5.0).abs() < 0.01);
            let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
            pm.data_mut().fill(0);
            let mut snap = isl.clone();
            snap.set_surf_size(SURF_W as f32, SURF_H as f32);
            snap.resize_mask(SURF_W, SURF_H);
            let _ = snap.render(&mut pm, &cx);
            assert_eq!(
                px(&pm, (ax + aw / 2.0) as u32, (ay + ah / 2.0) as u32)[3],
                255
            );
            let bbox = alpha_bbox(&pm).expect("classic content");
            assert!(
                bbox.3 <= (ay + ah + 2.0) as u32,
                "classic handoff leaves content below the pill: {bbox:?}"
            );
        }
        // Floating target: the settled target strip is confined to the bar rows and keeps the
        // rounded side margins transparent; no Classic-geometry ghost below it.
        {
            let mut fx = Fx::new(crate::appearance::Appearance::Floating);
            fx.cfg.appearance = crate::appearance::Appearance::Floating;
            let cx = fx.ctx();
            let mut isl = Island::new();
            isl.set_state(St::Idle, &fx.now);
            isl.set_surf_size(1400.0, crate::appearance::BAR_H);
            isl.snap_to_target(&cx);
            let mut pm = Pixmap::new(1400, crate::appearance::BAR_H as u32).unwrap();
            pm.data_mut().fill(0);
            let _ = isl.render_bar_strip(&mut pm, &cx);
            assert_eq!(px(&pm, 2, 10)[3], 0, "floating side margin must be clear");
            assert!(px(&pm, 700, 18)[3] > 0, "floating bar body missing");
            let bbox = alpha_bbox(&pm).expect("floating bar content");
            assert!(bbox.3 as f32 <= (crate::appearance::BAR_H + 2.0).ceil());
        }
        // The reverse target (Classic) and forward target (Floating) share the same endpoints
        // as the overlay shapes; a settled target rect matches the last overlay frame.
        let floating = crate::appearance::ShellShape::floating(
            1400.0,
            crate::appearance::BAR_H,
            180.0,
            1.0,
        )
        .unwrap();
        let classic = crate::appearance::ShellShape::island(
            crate::appearance::Appearance::Classic,
            (630.0, 5.0, 140.0, 40.0),
            20.0,
        );
        assert_shell_close(
            &crate::overlay_shape(floating, classic, 1.0),
            &classic,
            "floating->classic final",
        );
        assert_shell_close(
            &crate::overlay_shape(classic, floating, 1.0),
            &floating,
            "classic->floating final",
        );
    }

    #[test]
    fn floating_bar_draws_rounded_sides_clock_tab_and_outline() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Floating);
        let w = 1400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let (hits, bar_pm, panel_pm) = bar_frames(&mut isl, &fx, w, 300.0, 40);
        assert_eq!(bar_pm.height(), crate::appearance::BAR_H as u32);
        // Transparent rounded side margins; dark translucent fill inside the capsule.
        for x in [1u32, (w as u32) - 2] {
            assert_eq!(
                px(&bar_pm, x, 10)[3],
                0,
                "side margin should be transparent at x={x}"
            );
        }
        for x in [60u32, 400, 700, 1100, 1340] {
            let p = px(&bar_pm, x, 6);
            assert!(p[3] >= 210, "floating background missing at x={x}: {p:?}");
            assert!(
                p[0] < 40 && p[1] < 40 && p[2] < 60,
                "floating fill should be dark at x={x}: {p:?}"
            );
        }
        // Raised center clock tab: its bottom edge is higher than the side pills.
        assert_eq!(
            px(&bar_pm, 700, 33)[3],
            0,
            "center tab lifts the bottom edge"
        );
        assert!(
            px(&bar_pm, 200, 33)[3] > 0,
            "side pill extends lower than the center tab"
        );
        // Light outline on the lower edge of the side pill.
        let edge = px(&bar_pm, 200, 34);
        assert!(
            edge[3] > 80 && edge[2] > edge[0],
            "outline missing: {edge:?}"
        );
        // Resting states stay in the bar modules; panel surface is empty.
        assert_eq!(px(&panel_pm, 700, 6)[3], 0);
        assert_eq!(px(&panel_pm, 700, 100)[3], 0);
        for want in [
            Act::BarWorkspace(1),
            Act::BarMedia,
            Act::BarCalendar,
            Act::BarNotif,
            Act::BarSettings,
        ] {
            assert!(
                hits.iter().any(|h| h.act == want),
                "missing floating bar hit {want:?}"
            );
        }
    }

    #[test]
    fn top_bar_panels_open_centered_below_the_bar_and_close_cleanly() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let panel_h = 400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);

        // Capture the volume module's anchor while the bar is rendered, then open the Dashboard:
        // it should anchor under that module (clamped to the screen), not in the middle.
        let (idle_hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 1);
        let vol_cx = idle_hits
            .iter()
            .find(|h| h.act == Act::BarVolume)
            .map(|h| h.x + h.w / 2.0)
            .expect("volume module hit");
        isl.set_state(St::Dashboard, &fx.now);
        let (hits, bar_pm, pm) = bar_frames(&mut isl, &fx, w, panel_h, 40);
        let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
        assert!((ry - crate::appearance::BAR_GAP).abs() < 0.01);
        let sh_fx = crate::appearance::bar_shoulder(rw, rh).0;
        let room = ((w - rw) / 2.0).max(0.0);
        let margin = (8.0 + sh_fx).min(room).max(0.0);
        let want_x = (vol_cx - rw / 2.0).clamp(margin, (w - rw - margin).max(margin));
        assert!(
            (rx - want_x.round()).abs() < 0.6,
            "dashboard should open under volume module: x={rx}, want={want_x}, vol={vol_cx}"
        );
        // Panel content hits are in screen coords after the +BAR_H translation.
        assert!(hits
            .iter()
            .any(|h| (h.act == Act::OpenDashboard || h.act == Act::DashClose)
                && h.y >= crate::appearance::BAR_H));
        // Panel body opaque inside its local rect, transparent just outside; bar strip intact.
        assert_eq!(px(&bar_pm, 700, 9)[3], 255);
        assert_eq!(px(&pm, (rx + 4.0) as u32, (ry + rh / 2.0) as u32)[3], 255);
        assert_eq!(
            px(&pm, (rx - 4.0).max(1.0) as u32, (ry + rh / 2.0) as u32)[3],
            0
        );
        // Curved-notch attached popup: the top flares out past the panel rect through concave
        // shoulders, while the body side below the shoulder and the bottom corner stay rounded.
        assert_eq!(
            px(&pm, rx as u32, ry as u32)[3],
            255,
            "top edge should be attached to the bar"
        );
        assert_eq!(
            px(&pm, (rx - 6.0) as u32, ry as u32)[3],
            255,
            "curved shoulder should flare past the panel side at the bar edge"
        );
        assert_eq!(
            px(&pm, (rx - 6.0) as u32, (ry + 60.0) as u32)[3],
            0,
            "below the shoulder the side should be straight"
        );
        assert_eq!(
            px(&pm, rx as u32, (ry + rh - 1.0) as u32)[3],
            0,
            "bottom corner should be rounded"
        );
        // Notifications anchor under the bell icon, not the screen centre.
        isl.set_state(St::Notifications, &fx.now);
        let (nhits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
        let bell_cx = nhits
            .iter()
            .find(|h| h.act == Act::BarNotif)
            .map(|h| h.x + h.w / 2.0)
            .expect("bell hit");
        let (nrx, _, nrw, nrh) = isl.bar_panel_rect_for(w);
        let n_sh_fx = crate::appearance::bar_shoulder(nrw, nrh).0;
        let nroom = ((w - nrw) / 2.0).max(0.0);
        let nmargin = (8.0 + n_sh_fx).min(nroom).max(0.0);
        let want_nx = (bell_cx - nrw / 2.0).clamp(nmargin, (w - nrw - nmargin).max(nmargin));
        assert!(
            (nrx - want_nx.round()).abs() < 0.6,
            "notifications should open under bell: x={nrx}, want={want_nx}, bell={bell_cx}"
        );
        // Close: after the 400 ms fade the panel surface is completely transparent (no ghost).
        isl.set_state(St::Idle, &fx.now);
        let (_, bar_pm, pm) = bar_frames(&mut isl, &fx, w, panel_h, 45);
        for y in [2u32, 20, 100, 300] {
            for x in [20u32, 700, 1380] {
                assert_eq!(px(&pm, x, y)[3], 0, "stale panel pixel at ({x},{y})");
            }
        }
        assert_eq!(px(&bar_pm, 700, 9)[3], 255, "bar must remain after close");
    }

    #[test]
    fn top_bar_modules_show_battery_volume_timer_and_update_hits() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Bar);
        fx.cfg.update_bubble = true;
        fx.dash.update_count = 3;
        fx.timer.started = true;
        fx.timer.total = 300;
        fx.timer.remaining = 120;
        let batt = Batt {
            pct: 80,
            charging: false,
            mins_left: Some(120),
            full_wh: 50.0,
            design_wh: 50.0,
            health_pct: 96,
            cycles: Some(10),
        };
        let c = fx.ctx();
        let cx = Ctx {
            batt: Some(&batt),
            ..c
        };
        let w = 1500.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
        let mut hits = Vec::new();
        for _ in 0..40 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            pm.data_mut().fill(0);
            hits = isl.render_bar_strip(&mut pm, &cx);
        }
        for want in [
            Act::BarBattery,
            Act::BarBrightness,
            Act::BarVolume,
            Act::BarUpdates,
            Act::TimerExpand,
        ] {
            assert!(
                hits.iter().any(|h| h.act == want),
                "missing top bar hit {want:?}"
            );
        }
    }

    #[test]
    fn top_bar_uses_its_own_drop_in_motion() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let panel_h = 400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
        assert!(isl.bar_mode);
        assert!((isl.morph_dur() - BAR_MORPH).abs() < 1e-6);
        assert!((isl.base_scale_for(St::Dashboard) - 0.94).abs() < 1e-6);

        // Opening a panel jumps straight to the full dropdown size (no grow-from-a-pill), then
        // slides/fades in over ~220 ms OutCubic.
        isl.set_state(St::Dashboard, &fx.now);
        let cx = fx.ctx();
        isl.retarget(&cx);
        assert!(
            isl.w.done() && isl.h.done(),
            "bar panel should open at full size"
        );
        let target_h = isl.h.to;
        isl.step(1.0 / 60.0);
        let early = isl.content_anim().0;
        assert!(
            early > 0.0 && early < 0.5,
            "panel should still be fading in: {early}"
        );
        // Bar motion is much quicker than the 400 ms island morph: settled well before 0.4 s.
        for _ in 0..16 {
            isl.step(1.0 / 60.0);
        }
        assert!(!isl.animating(), "bar drop-in should finish within ~250 ms");
        assert!(isl.bar_panel_visible());

        // Closing holds the panel geometry while it collapses/fades up instead of shrinking into
        // a small pill, and finishes faster than the opening.
        isl.set_state(St::Idle, &fx.now);
        assert!(isl.bar_closing);
        assert!(isl.morph_dur() < BAR_MORPH);
        let cx = fx.ctx();
        isl.retarget(&cx);
        assert!(
            (isl.h.to - target_h).abs() < 0.01,
            "closing must hold panel size"
        );
        for _ in 0..14 {
            isl.step(1.0 / 60.0);
        }
        assert!(
            !isl.bar_panel_visible(),
            "bar panel should be gone after ~180 ms"
        );
    }

    #[test]
    fn top_bar_persistent_workspaces_fill_pills_and_keep_the_clock_centred() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Bar);
        fx.lyrics.has = true;
        fx.lyrics.line = "A fairly long current lyric line".into();
        let w = 1400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);

        // Three real workspaces (<= 5): the media pill and lyrics stay together on the left
        // after the workspace pills, before the centred clock.
        let (hits, _, _) = bar_frames(&mut isl, &fx, w, 300.0, 40);
        let clock = hits
            .iter()
            .find(|h| h.act == Act::BarCalendar)
            .expect("bar clock hit")
            .clone();
        assert!(
            (clock.x + clock.w / 2.0 - w / 2.0).abs() < 1.0,
            "clock stays centred: {:?}",
            clock
        );
        let media = hits
            .iter()
            .find(|h| h.act == Act::BarMedia)
            .expect("media pill hit")
            .clone();
        let lyrics = hits
            .iter()
            .find(|h| h.act == Act::BarLyrics)
            .expect("lyrics pill hit")
            .clone();
        assert!(media.x + media.w <= lyrics.x + 0.01, "lyrics follows media");
        assert!(
            lyrics.x + lyrics.w <= clock.x + 0.01,
            "media+lyrics stay left of the clock: lyr right={} clock x={}",
            lyrics.x + lyrics.w,
            clock.x
        );

        // Ten persistent workspaces: pills fill 1..=10 without overlapping, the clock stays
        // centred and the lyric pill moves to the free span right of the clock while the media
        // pill keeps the left span.
        fx.cfg.bar_ws_persistent = true;
        fx.cfg.bar_ws_count = 10;
        let (hits, _, _) = bar_frames(&mut isl, &fx, w, 300.0, 40);
        let mut ws: Vec<&Hit> = (1..=10)
            .map(|id| {
                hits.iter()
                    .find(|h| h.act == Act::BarWorkspace(id))
                    .unwrap_or_else(|| panic!("missing persistent workspace pill {id}"))
            })
            .collect();
        ws.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
        for pair in ws.windows(2) {
            assert!(
                pair[0].x + pair[0].w <= pair[1].x + 0.01,
                "persistent workspace pills must not overlap"
            );
        }
        let clock = hits
            .iter()
            .find(|h| h.act == Act::BarCalendar)
            .expect("bar clock hit")
            .clone();
        assert!(
            (clock.x + clock.w / 2.0 - w / 2.0).abs() < 1.0,
            "clock stays centred with ten workspaces"
        );
        let media = hits
            .iter()
            .find(|h| h.act == Act::BarMedia)
            .expect("media pill hit")
            .clone();
        let lyrics = hits
            .iter()
            .find(|h| h.act == Act::BarLyrics)
            .expect("lyrics pill hit")
            .clone();
        let last = ws.last().unwrap();
        assert!(
            last.x + last.w <= media.x + 0.01,
            "workspace pills clear the media pill"
        );
        assert!(
            media.x + media.w <= clock.x + 0.01,
            "media pill stays left of the clock"
        );
        assert!(
            lyrics.x >= clock.x + clock.w - 0.01,
            "lyrics moves right of the clock with >5 workspaces: lyr x={} clock right={}",
            lyrics.x,
            clock.x + clock.w
        );
        assert!(lyrics.x + lyrics.w <= w, "lyrics pill stays on screen");
        // Toggling persistence off drops the synthetic pills (Fx has only workspaces 1..3).
        fx.cfg.bar_ws_persistent = false;
        let (hits, _, _) = bar_frames(&mut isl, &fx, w, 300.0, 4);
        assert!(!hits.iter().any(|h| h.act == Act::BarWorkspace(10)));
    }

    #[test]
    fn top_bar_start_button_opens_a_paged_app_grid() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Bar);
        fx.launcher.debug_set_results(
            (0..20)
                .map(|i| crate::apps::AppEntry {
                    name: format!("App {i}"),
                    exec: format!("app{i}"),
                    icon: String::new(),
                    terminal: false,
                })
                .collect(),
        );
        let w = 1400.0f32;
        let panel_h = 520.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let (hits, bar_pm, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
        let start = hits
            .iter()
            .find(|h| h.act == Act::BarStart)
            .expect("start button hit");
        assert!(start.x < 60.0 && start.h >= crate::appearance::BAR_H);
        // The start button is drawn on the bar strip.
        let sx = (start.x + start.w / 2.0) as u32;
        assert_eq!(px(&bar_pm, sx, (start.h / 2.0) as u32)[3], 255);

        isl.set_state(St::AppLauncher, &fx.now);
        let (hits, _, panel_pm) = bar_frames(&mut isl, &fx, w, panel_h, 30);
        assert!(isl.bar_panel_visible());
        let (rx, _, rw, rh) = isl.bar_panel_rect_for(w);
        assert!((rw - crate::start_ui::START_W).abs() < 1.0);
        assert!((rh - crate::start_ui::START_H).abs() < 1.0);
        assert_eq!(
            rx, 0.0,
            "start menu must be flush with the screen's left edge"
        );
        // Flush left: straight left edge and square bottom-left corner (no shoulder/bottom curve),
        // while the right side keeps its curved shoulder + rounded corner.
        assert_eq!(px(&panel_pm, 0, 2)[3], 255, "top-left touches the bar");
        assert_eq!(
            px(&panel_pm, 1, rh as u32 - 2)[3],
            255,
            "bottom-left must stay square/flush"
        );
        assert_eq!(
            px(&panel_pm, rw as u32 - 2, rh as u32 - 2)[3],
            0,
            "bottom-right keeps its rounded corner"
        );
        // A 4x3 page of tiles (12 of the 20 apps) is hit-testable.
        let off = crate::appearance::BAR_H;
        let tile = hits
            .iter()
            .find(|h| h.act == Act::AppPick(0))
            .expect("first app tile");
        assert!(tile.x >= rx && tile.x + tile.w <= rx + rw);
        assert!(tile.y >= off && tile.y + tile.h <= off + rh);
        for i in 0..12u16 {
            assert!(
                hits.iter().any(|h| h.act == Act::AppPick(i)),
                "missing tile {i}"
            );
        }
        assert!(!hits.iter().any(|h| h.act == Act::AppPick(12)));
        // Page down selection -> next page tiles become hit-testable.
        fx.launcher.grid_page(1);
        let (hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 4);
        assert!(hits.iter().any(|h| h.act == Act::AppPick(12)));
        assert!(!hits.iter().any(|h| h.act == Act::AppPick(0)));
        // The panel is actually painted (opaque background inside the card).
        assert_eq!(
            px(&panel_pm, (rx + rw / 2.0) as u32, off as u32 + 30)[3],
            255
        );
        // Leaving the launcher collapses the panel.
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 20);
        assert!(!isl.bar_panel_visible());
    }

    #[test]
    fn top_bar_settings_docks_flush_to_the_right_edge() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let panel_h = 560.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);

        isl.set_state(St::Settings, &fx.now);
        let (_, _, panel_pm) = bar_frames(&mut isl, &fx, w, panel_h, 40);
        assert!(isl.bar_panel_visible());
        let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
        assert!(
            (rx + rw - w).abs() < 0.5,
            "settings panel must touch the right screen edge: rx={rx} rw={rw} w={w}"
        );
        // Flush right: straight right side and square bottom-right corner, while the left side
        // keeps its curved shoulder join + rounded bottom-left corner.
        assert_eq!(
            px(&panel_pm, w as u32 - 1, 2)[3],
            255,
            "top-right touches the screen/bar edge"
        );
        assert_eq!(
            px(&panel_pm, w as u32 - 2, (ry + rh - 2.0) as u32)[3],
            255,
            "bottom-right must stay square/flush"
        );
        assert_eq!(
            px(&panel_pm, rx as u32 + 1, (ry + rh - 2.0) as u32)[3],
            0,
            "bottom-left keeps its rounded corner"
        );
        assert_eq!(
            px(&panel_pm, (rx - 10.0) as u32, 0)[3],
            255,
            "left shoulder still flares into the bar"
        );
        assert_eq!(
            px(&panel_pm, (rx + rw / 2.0) as u32, (ry + rh / 2.0) as u32)[3],
            255
        );
    }

    #[test]
    fn top_bar_osd_renders_as_a_centered_dropdown_panel() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let panel_h = 400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
        isl.set_state(St::Osd, &fx.now);
        assert!(isl.bar_panel_visible(), "OSD must open a bar panel");
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 30);
        let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
        assert!((rw - 300.0).abs() < 1.0 && (rh - 60.0).abs() < 1.0);
        assert!(
            (rx + rw / 2.0 - w / 2.0).abs() < 1.0,
            "OSD panel stays centred"
        );
        let mut pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
        isl.resize_mask(w as u32, panel_h as u32);
        pm.data_mut().fill(0);
        let _ = isl.render_bar_panel(&mut pm, &fx.ctx(), w, panel_h);
        assert_eq!(
            px(&pm, (rx + rw / 2.0) as u32, (ry + rh / 2.0) as u32)[3],
            255
        );
        // It is a transient pill: once the state leaves it, the panel collapses away.
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 20);
        assert!(!isl.bar_panel_visible());
    }

    #[test]
    fn top_bar_panel_switch_glides_between_modules_instead_of_jumping() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let panel_h = 400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
        isl.set_state(St::OmniCalendar, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 30);
        let (old_x, _, _, _) = isl.bar_panel_rect_for(w);
        let old_anchor = isl.bar_anchor_x.value();

        // Switch to another panel: the notch glides (anchor tween) and morphs size over
        // BAR_SWITCH OutQuint, with the two contents sliding on a shared axis.
        isl.set_state(St::BarVolume, &fx.now);
        assert!(isl.bar_switching);
        assert!(!isl.bar_closing);
        assert!((isl.morph_dur() - BAR_SWITCH).abs() < 1e-6);
        let cx = fx.ctx();
        isl.retarget(&cx);
        assert!(
            !isl.bar_anchor_x.done(),
            "anchor should tween between modules"
        );
        assert!(!isl.w.done() && !isl.h.done());
        assert!((isl.w.w - SHELL_SPRING_W * MORPH / BAR_SWITCH).abs() < 1e-4);
        assert!((isl.h.w - SHELL_SPRING_W * MORPH / BAR_SWITCH).abs() < 1e-4);
        for _ in 0..4 {
            isl.step(1.0 / 60.0);
        }
        let (mid_x, _, mid_w, _) = isl.bar_panel_rect_for(w);
        let target_anchor = isl.bar_panel_anchor.unwrap();
        assert!(
            (mid_x - old_x).abs() > 0.5 && (mid_x + mid_w / 2.0 - target_anchor).abs() > 0.5,
            "panel mid-switch should be between the old and new module"
        );
        let (a_in, s_in) = isl.content_anim();
        assert!(
            a_in > 0.0 && a_in < 1.0,
            "incoming content fades in: {a_in}"
        );
        assert!(s_in > 0.94 && s_in < 1.0);
        let _ = isl.render_bar_panel(
            &mut Pixmap::new(w as u32, panel_h as u32).unwrap(),
            &cx,
            w,
            panel_h,
        );

        for _ in 0..30 {
            isl.step(1.0 / 60.0);
        }
        isl.retarget(&fx.ctx());
        assert!(isl.bar_anchor_x.done());
        assert!(
            !isl.animating(),
            "panel switch should settle within ~300 ms"
        );
        assert!(isl.bar_panel_visible());
        let (new_x, _, _, _) = isl.bar_panel_rect_for(w);
        assert!((isl.bar_anchor_x.value() - target_anchor).abs() < 0.01);
        assert!(
            (new_x - old_x).abs() > 1.0,
            "new panel lives under its own module"
        );
        // No collapse/fade-out during a panel-to-panel switch; the shape stays opaque.
        assert!(isl.content_anim().0 >= 0.999);
    }

    #[test]
    fn top_bar_shows_lyrics_when_toggled_on_and_available() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Bar);
        fx.cfg.islands.lyrics = true;
        fx.lyrics.has = true;
        fx.lyrics.loading = false;
        fx.lyrics.line = "I been thinking of our future, 'cause I'll never see them again".into();
        let w = 1500.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
        let mut hits = Vec::new();
        for _ in 0..40 {
            let cx = fx.ctx();
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            pm.data_mut().fill(0);
            hits = isl.render_bar_strip(&mut pm, &cx);
        }
        let lyr = hits
            .iter()
            .find(|h| h.act == Act::BarLyrics)
            .expect("lyrics module missing");
        assert!(
            lyr.w > 260.0,
            "lyrics pill should use the available bar width: {}",
            lyr.w
        );
        // While the backend is searching (loading) the module still shows up.
        fx.lyrics.has = false;
        fx.lyrics.loading = true;
        fx.lyrics.line.clear();
        let cx = fx.ctx();
        pm.data_mut().fill(0);
        let hits = isl.render_bar_strip(&mut pm, &cx);
        assert!(hits.iter().any(|h| h.act == Act::BarLyrics));
        // Toggled off: no lyrics module in the bar.
        fx.cfg.islands.lyrics = false;
        let cx = fx.ctx();
        pm.data_mut().fill(0);
        let hits = isl.render_bar_strip(&mut pm, &cx);
        assert!(!hits.iter().any(|h| h.act == Act::BarLyrics));
    }

    #[test]
    fn leaving_bar_restores_centered_island_and_outquint_motion() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, 400.0, 40);
        isl.set_state(St::Dashboard, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, 400.0, 40);
        assert!(isl.bar_panel_anchor.is_some());

        // Switch back to Classic while a panel state is open: the rect must be centred again
        // and the tweens back on the 400 ms OutQuint contract.
        fx.cfg.appearance = crate::appearance::Appearance::Classic;
        isl.set_surf_size(crate::island::SURF_W as f32, crate::island::SURF_H as f32);
        let cx = fx.ctx();
        isl.retarget(&cx);
        assert!(isl.bar_panel_anchor.is_none());
        assert!((isl.w.w - SHELL_SPRING_W).abs() < 1e-6);
        assert!((isl.h.w - SHELL_SPRING_W).abs() < 1e-6);
        let (x, y, rw, _) = isl.rect();
        // Classic floats 5 px below the (margin-less) layer surface top edge.
        assert_eq!(y, 5.0, "classic rect keeps its 5 px float");
        assert!(
            (x + rw / 2.0 - crate::island::SURF_W as f32 / 2.0).abs() < 1.0,
            "classic island must be centred, x={x} w={rw}"
        );
    }

    #[test]
    fn top_bar_custom_popovers_replace_the_dashboard_triggers() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let panel_h = 400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let (idle_hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
        let vol_cx = idle_hits
            .iter()
            .find(|h| h.act == Act::BarVolume)
            .map(|h| h.x + h.w / 2.0)
            .unwrap();

        // Volume opens a compact custom popover (slider + mute), not the Dashboard.
        isl.set_state(St::BarVolume, &fx.now);
        let (hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
        assert!(
            hits.iter().any(|h| h.act == Act::Slider(1)),
            "volume slider missing"
        );
        assert!(
            hits.iter().any(|h| h.act == Act::Slider(0)),
            "brightness slider missing"
        );
        assert!(
            hits.iter().any(|h| h.act == Act::BarMute),
            "mute button missing"
        );
        assert!(!hits.iter().any(|h| h.act == Act::OpenDashboard));
        let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
        assert_eq!((rw, rh), (BAR_POP_W, BAR_VOLUME_H));
        assert!((ry - crate::appearance::BAR_GAP).abs() < 0.01);
        let sh_fx = crate::appearance::bar_shoulder(rw, rh).0;
        let room = ((w - rw) / 2.0).max(0.0);
        let margin = (8.0 + sh_fx).min(room).max(0.0);
        let want_x = (vol_cx - rw / 2.0).clamp(margin, (w - rw - margin).max(margin));
        assert!(
            (rx - want_x.round()).abs() < 0.6,
            "volume popover not anchored under icon"
        );
        // Opening the same popover from the brightness module anchors it under the sun icon.
        let bright_cx = idle_hits
            .iter()
            .find(|h| h.act == Act::BarBrightness)
            .map(|h| h.x + h.w / 2.0)
            .unwrap();
        isl.set_bar_controls_source(true);
        let (hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
        assert!(hits.iter().any(|h| h.act == Act::Slider(0)));
        let (brx, _, brw, brh) = isl.bar_panel_rect_for(w);
        let bfx = crate::appearance::bar_shoulder(brw, brh).0;
        let broom = ((w - brw) / 2.0).max(0.0);
        let bmargin = (8.0 + bfx).min(broom).max(0.0);
        let bwant = (bright_cx - brw / 2.0).clamp(bmargin, (w - brw - bmargin).max(bmargin));
        assert!(
            (brx - bwant.round()).abs() < 0.6,
            "brightness popover should anchor under the sun module"
        );
        isl.set_bar_controls_source(false);

        // Battery has its own compact details popover.
        isl.set_state(St::BarBattery, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
        let (_, _, rw, rh) = isl.bar_panel_rect_for(w);
        assert_eq!((rw, rh), (BAR_POP_W, BAR_BATTERY_H));

        // Notifications list is compact and dismissible instead of the big island panel.
        isl.set_state(St::BarNotifs, &fx.now);
        let notes = vec![
            Notif {
                id: 1,
                app: "Chat".into(),
                summary: "Hello".into(),
                body: "A message".into(),
            },
            Notif {
                id: 2,
                app: "Mail".into(),
                summary: "Update".into(),
                body: "New mail".into(),
            },
        ];
        let base = fx.ctx();
        let cx = Ctx {
            notifs: &notes,
            ..base
        };
        let mut pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
        let mut hits = Vec::new();
        for _ in 0..40 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            pm.data_mut().fill(0);
            isl.resize_mask(w as u32, panel_h as u32);
            let mut ph = isl.render_bar_panel(&mut pm, &cx, w, panel_h);
            let off = crate::appearance::BAR_H;
            for h in &mut ph {
                h.y += off;
            }
            hits = ph;
        }
        let (_, _, rw, rh) = isl.bar_panel_rect_for(w);
        assert_eq!(rw, BAR_NOTIF_W);
        assert!(rh < 220.0, "compact notification list too tall: {rh}");
        assert!(hits.iter().any(|h| h.act == Act::Dismiss(1)));
        assert!(hits.iter().any(|h| h.act == Act::Dismiss(2)));
        assert!(hits.iter().any(|h| h.act == Act::ClearAll));
        assert!(!hits.iter().any(|h| h.act == Act::OpenDashboard));
    }

    #[test]
    fn top_bar_lyrics_animates_line_changes_like_the_island_pill() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Bar);
        fx.cfg.islands.lyrics = true;
        fx.lyrics.has = true;
        fx.lyrics.line = "First line".into();
        let w = 1500.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
        for _ in 0..40 {
            let cx = fx.ctx();
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            pm.data_mut().fill(0);
            let _ = isl.render_bar_strip(&mut pm, &cx);
        }
        assert!((isl.lyr_a.value() - 1.0).abs() < 1e-6);
        fx.lyrics.line = "Second line".into();
        let cx = fx.ctx();
        isl.retarget(&cx);
        assert_eq!(isl.lyr_prev, "First line");
        assert!(isl.lyr_y.value() < 0.01 && isl.lyr_a.value() < 0.01);
        isl.step(1.0 / 60.0);
        let y = isl.lyr_y.value();
        let a = isl.lyr_a.value();
        assert!(y > 0.0 && y < 1.0, "lyrics y tween not running: {y}");
        assert!(a > 0.0 && a < 1.0, "lyrics alpha tween not running: {a}");
        for _ in 0..30 {
            isl.step(1.0 / 60.0);
        }
        assert!(isl.lyr_y.done() && isl.lyr_a.done());
    }

    #[test]
    fn top_bar_customization_toggles_modules_labels_and_height() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Bar);
        fx.cfg.bar_height = 44.0;
        fx.cfg.bar_media = false;
        fx.cfg.bar_lyrics = false;
        fx.cfg.bar_volume = false;
        fx.cfg.bar_brightness = false;
        fx.cfg.bar_labels = false;
        fx.cfg.islands.lyrics = true;
        fx.lyrics.has = true;
        fx.lyrics.line = "A line".into();
        let w = 1500.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, 44.0);
        isl.set_state(St::Idle, &fx.now);
        let mut pm = Pixmap::new(w as u32, 44).unwrap();
        let cx = fx.ctx();
        let mut hits = Vec::new();
        for _ in 0..40 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            pm.data_mut().fill(0);
            hits = isl.render_bar_strip(&mut pm, &cx);
        }
        for gone in [
            Act::BarMedia,
            Act::BarLyrics,
            Act::BarVolume,
            Act::BarBrightness,
        ] {
            assert!(
                !hits.iter().any(|h| h.act == gone),
                "module {gone:?} should be hidden"
            );
        }
        assert!(hits.iter().any(|h| h.act == Act::BarCalendar));
        assert!(hits.iter().any(|h| h.act == Act::BarNotif));
        assert!(hits.iter().all(|h| (h.h - 44.0).abs() < 1e-4));
        // The taller background fills the configured height.
        assert_eq!(px(&pm, 10, 43)[3], 255);
    }

    #[test]
    fn top_bar_popup_unfolds_downward_and_collapses_upward() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let panel_h = 400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
        isl.set_state(St::Dashboard, &fx.now);
        let cx = fx.ctx();
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
        let mut pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
        isl.resize_mask(w as u32, panel_h as u32);
        pm.data_mut().fill(0);
        let _ = isl.render_bar_panel(&mut pm, &cx, w, panel_h);
        let presence = isl.content_anim().0.clamp(0.0, 1.0);
        let reveal_bottom = ry + rh * presence;
        assert!(
            presence > 0.05 && presence < 0.9,
            "mid-unfold presence={presence}"
        );
        // The top of the notch is already visible while the lower panel is still clipped away.
        assert!(
            px(&pm, (rx + rw / 2.0) as u32, (ry + 2.0) as u32)[3] > 0,
            "top of unfolding notch should be visible"
        );
        assert_eq!(
            px(&pm, (rx + rw / 2.0) as u32, (ry + rh - 2.0) as u32)[3],
            0,
            "bottom should still be clipped during unfold"
        );
        assert!(reveal_bottom < ry + rh);
        // Settle: full panel visible.
        for _ in 0..20 {
            isl.step(1.0 / 60.0);
        }
        pm.data_mut().fill(0);
        let _ = isl.render_bar_panel(&mut pm, &cx, w, panel_h);
        assert_eq!(
            px(&pm, (rx + rw / 2.0) as u32, (ry + rh - 2.0) as u32)[3],
            255,
            "settled panel should reach its bottom"
        );
        // Close: after a couple of frames the panel has started collapsing upward (bottom gone).
        isl.set_state(St::Idle, &fx.now);
        let cx = fx.ctx();
        isl.retarget(&cx);
        for _ in 0..4 {
            isl.step(1.0 / 60.0);
        }
        pm.data_mut().fill(0);
        let _ = isl.render_bar_panel(&mut pm, &cx, w, panel_h);
        assert_eq!(
            px(&pm, (rx + rw / 2.0) as u32, (ry + rh - 2.0) as u32)[3],
            0,
            "closing panel bottom should clip away"
        );
        assert_eq!(
            px(&pm, (rx + rw / 2.0) as u32, (ry + 2.0) as u32)[3],
            255,
            "closing collapse must clip the notch upward without fading it out"
        );
    }

    #[test]
    fn top_bar_workspace_switch_animates_the_active_pill() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
        let cx1 = fx.ctx();
        isl.retarget(&cx1);
        isl.step(1.0 / 60.0);
        assert_eq!(isl.bar_ws_active, 1);
        assert!(isl.bar_ws_switch.done());
        pm.data_mut().fill(0);
        let _ = isl.render_bar_strip(&mut pm, &cx1);

        // Switching workspace starts the 260 ms slide/morph of the active indicator.
        let cx2 = Ctx {
            ws_active: 2,
            ..fx.ctx()
        };
        isl.retarget(&cx2);
        assert_eq!(isl.bar_ws_prev, 1);
        assert_eq!(isl.bar_ws_active, 2);
        assert!(!isl.bar_ws_switch.done());
        isl.step(1.0 / 60.0);
        assert!(isl.animating(), "workspace switch must drive redraws");
        let mid = isl.bar_ws_switch.value();
        assert!(mid > 0.0 && mid < 1.0, "workspace tween not running: {mid}");
        // The intermediate indicator is wider than either pill while it stretches between them.
        pm.data_mut().fill(0);
        let hits = isl.render_bar_strip(&mut pm, &cx2);
        let x1 = hits
            .iter()
            .find(|h| h.act == Act::BarWorkspace(1))
            .map(|h| h.x + h.w / 2.0)
            .unwrap();
        let x2 = hits
            .iter()
            .find(|h| h.act == Act::BarWorkspace(2))
            .map(|h| h.x + h.w / 2.0)
            .unwrap();
        // Somewhere between the two labels there is the accent indicator at this mid frame.
        let accent = cx2.theme.c[5];
        let mut found = false;
        for x in (x1.min(x2) as u32)..(x1.max(x2) as u32) {
            let p = px(&pm, x, rect_cy(crate::appearance::BAR_H));
            if p[3] > 0 && (p[0] as i32 - accent[0] as i32).abs() < 80 && p[0] != p[1] {
                found = true;
            }
        }
        assert!(
            found,
            "mid-switch accent pill should be between the workspace labels"
        );
        for _ in 0..24 {
            isl.step(1.0 / 60.0);
        }
        assert!(isl.bar_ws_switch.done());
    }

    #[test]
    fn top_bar_collapse_dissolves_content_and_keeps_the_module_lit() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let panel_h = 300.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let (hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
        let vol = hits
            .iter()
            .find(|h| h.act == Act::BarVolume)
            .cloned()
            .expect("volume module");
        let probe = (
            vol.x as u32 + 4,
            (crate::appearance::BAR_H / 2.0 - 9.0) as u32,
        );

        // Open the volume popover and let it settle: its bar module is lit.
        isl.set_state(St::BarVolume, &fx.now);
        let (_, bar_open, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
        let lit = px(&bar_open, probe.0, probe.1);

        // Collapse: the shell retracts, the content dissolves/settles toward the bar edge and
        // the module stays lit while the panel is still on screen.
        isl.set_state(St::Idle, &fx.now);
        let cx = fx.ctx();
        let mut bar_pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
        let mut panel_pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
        let mut mid_alpha = 0.0;
        for i in 0..4 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            if i == 3 {
                mid_alpha = isl.outgoing_anim().0;
            }
            bar_pm.data_mut().fill(0);
            isl.resize_mask(w as u32, panel_h as u32);
            panel_pm.data_mut().fill(0);
            let _ = isl.render_bar_strip(&mut bar_pm, &cx);
            let _ = isl.render_bar_panel(&mut panel_pm, &cx, w, panel_h);
        }
        assert!(
            (0.05..0.95).contains(&mid_alpha),
            "collapse should have moved by frame 4: {mid_alpha}"
        );
        let (a_out, s_out) = isl.outgoing_anim();
        assert!((a_out - mid_alpha).abs() < 1e-4);
        assert!(
            s_out >= 0.965 && s_out < 1.0,
            "collapse content should settle toward the bar: scale={s_out}"
        );
        assert_eq!(
            px(&bar_pm, probe.0, probe.1),
            lit,
            "the bar module must stay lit while its popover collapses"
        );
        // The shell is still visible at the top of the panel at this point.
        let (rx, ry, rw, _) = isl.bar_panel_rect_for(w);
        assert!(px(&panel_pm, (rx + rw / 2.0) as u32, (ry + 2.0) as u32)[3] > 0);

        // Re-opening mid-collapse resumes from the currently drawn opacity/scale (no pop).
        let mid_scale = s_out;
        isl.set_state(St::BarVolume, &fx.now);
        let (a_in, s_in) = isl.content_anim();
        assert!(
            (a_in - mid_alpha).abs() < 1e-3,
            "re-open alpha should resume from the collapse: {a_in} vs {mid_alpha}"
        );
        assert!(
            (s_in - mid_scale).abs() < 1e-3,
            "re-open scale should resume from the collapse: {s_in} vs {mid_scale}"
        );

        // Finish closing: the module highlight returns to its resting state.
        isl.set_state(St::Idle, &fx.now);
        let (_, bar_closed, _) = bar_frames(&mut isl, &fx, w, panel_h, 20);
        assert!(!isl.bar_panel_visible());
        assert_ne!(
            px(&bar_closed, probe.0, probe.1),
            lit,
            "the module highlight should clear once the popover is gone"
        );
    }

    #[test]
    fn appearance_switches_morph_the_shell_between_non_bar_presets() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Classic);
        let mut isl = Island::new();
        isl.state = St::Idle;
        isl.prev_state = St::Idle;
        let cx = fx.ctx();
        isl.retarget(&cx);
        let (w, h, r) = isl.target_cache.unwrap();
        isl.w.jump(w);
        isl.h.jump(h);
        isl.r.jump(r);
        isl.trans = MORPH;
        assert_eq!(isl.rect().1, 5.0);
        assert_eq!(isl.preset_look(), (1.0, 0.0));

        // Classic -> Curved Notch morphs in place over 400 ms OutQuint: the float eases out,
        // the top corners flatten and the shoulders flare in.
        fx.cfg.appearance = crate::appearance::Appearance::CurvedNotch;
        isl.set_appearance_look(crate::appearance::Appearance::CurvedNotch, true);
        isl.invalidate_target();
        let cx = fx.ctx();
        isl.retarget(&cx);
        assert!(isl.animating() && isl.morphing());
        assert_eq!(isl.preset_look(), (1.0, 0.0));
        for _ in 0..6 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
        }
        let (classic, curved) = isl.preset_look();
        assert!(
            classic > 0.0 && classic < 1.0,
            "classic weight mid-morph: {classic}"
        );
        assert!(
            curved > 0.0 && curved < 1.0,
            "curved weight mid-morph: {curved}"
        );
        let y = isl.rect().1;
        assert!(y > 0.0 && y < 5.0, "float offset eases out: {y}");
        assert!(isl.appearance_flare(140.0, 40.0) > 0.0);
        assert!(isl.animating(), "appearance morph must drive redraws");
        for _ in 0..30 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
        }
        assert!(
            !isl.animating(),
            "appearance morph should settle within ~400 ms"
        );
        assert_eq!(isl.preset_look(), (0.0, 1.0));
        assert_eq!(isl.rect().1, 0.0);
        let full = crate::appearance::shoulder(140.0, 40.0).0;
        assert!((isl.appearance_flare(140.0, 40.0) - full).abs() < 1e-4);
        let _ = w;
        let _ = h;
        let _ = r;
    }

    #[test]
    fn bar_to_floating_morphs_the_strip_and_can_be_interrupted() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Bar);
        let w = 1400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.set_state(St::Idle, &fx.now);
        let _ = bar_frames(&mut isl, &fx, w, 300.0, 40);
        assert_eq!(isl.bar_floating(), 0.0);

        // Switching Bar -> Floating starts the 400 ms OutQuint style morph instead of snapping.
        fx.cfg.appearance = crate::appearance::Appearance::Floating;
        isl.set_appearance_look(crate::appearance::Appearance::Floating, true);
        let cx = fx.ctx();
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        let mid = isl.bar_floating();
        assert!(mid > 0.0 && mid < 1.0, "morph should be in flight: {mid}");
        assert!(isl.animating() && isl.morphing());
        let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
        pm.data_mut().fill(0);
        let _ = isl.render_bar_strip(&mut pm, &cx);

        // Reversing mid-flight resumes from the current blend (no pop) and runs back to 0.
        fx.cfg.appearance = crate::appearance::Appearance::Bar;
        isl.set_appearance_look(crate::appearance::Appearance::Bar, true);
        assert!((isl.bar_floating() - mid).abs() < 1e-4);
        let cx = fx.ctx();
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        let back = isl.bar_floating();
        assert!(back < mid && back > 0.0, "reverse should move back: {back}");
        for _ in 0..30 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
        }
        assert_eq!(isl.bar_floating(), 0.0);
        assert!(isl.floating_t.done());
        assert!(!isl.animating());
    }

    #[test]
    fn top_bar_appearance_switch_reveals_the_incoming_surface() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut fx = Fx::new(crate::appearance::Appearance::Classic);
        let w = 1400.0f32;
        let mut isl = Island::new();
        isl.set_surf_size(w, crate::appearance::BAR_H);
        isl.state = St::Idle;
        isl.prev_state = St::Idle;

        // Entering Top Bar: the strip unfolds downward from the screen's top edge.
        fx.cfg.appearance = crate::appearance::Appearance::Bar;
        isl.set_appearance_look(crate::appearance::Appearance::Bar, false);
        isl.start_preset_reveal();
        let cx = fx.ctx();
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
        pm.data_mut().fill(0);
        let _ = isl.render_bar_strip(&mut pm, &cx);
        assert!(
            px(&pm, (w / 2.0) as u32, 0)[3] > 0,
            "top of the unfolding bar should be visible"
        );
        assert_eq!(
            px(&pm, (w / 2.0) as u32, crate::appearance::BAR_H as u32 - 1)[3],
            0,
            "bottom of the bar is still clipped during unfold"
        );
        for _ in 0..20 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
        }
        pm.data_mut().fill(0);
        let _ = isl.render_bar_strip(&mut pm, &cx);
        assert_eq!(
            px(&pm, (w / 2.0) as u32, 0)[3],
            255,
            "settled bar fills the surface"
        );
        assert!(!isl.animating());

        // Leaving Top Bar: the incoming island unfolds downward from the top edge.
        let mut isl2 = Island::new();
        isl2.set_surf_size(SURF_W as f32, SURF_H as f32);
        isl2.state = St::Idle;
        isl2.prev_state = St::Idle;
        fx.cfg.appearance = crate::appearance::Appearance::Classic;
        isl2.set_appearance_look(crate::appearance::Appearance::Classic, false);
        isl2.start_preset_reveal();
        let cx = fx.ctx();
        isl2.retarget(&cx);
        let (w2, h2, r2) = isl2.target_cache.unwrap();
        isl2.w.jump(w2);
        isl2.h.jump(h2);
        isl2.r.jump(r2);
        isl2.trans = MORPH;
        for _ in 0..2 {
            isl2.retarget(&cx);
            isl2.step(1.0 / 60.0);
        }
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        let _ = isl2.render(&mut pm, &cx);
        let (ax, ay, aw, ah) = isl2.rect();
        assert!(
            px(&pm, (ax + aw / 2.0) as u32, (ay + 3.0) as u32)[3] > 0,
            "island top is revealed first"
        );
        assert_eq!(
            px(&pm, (ax + aw / 2.0) as u32, (ay + ah - 2.0) as u32)[3],
            0,
            "island bottom is still hidden mid-reveal"
        );
        for _ in 0..20 {
            isl2.retarget(&cx);
            isl2.step(1.0 / 60.0);
        }
        pm.data_mut().fill(0);
        let _ = isl2.render(&mut pm, &cx);
        assert_eq!(
            px(&pm, (ax + aw / 2.0) as u32, (ay + ah - 2.0) as u32)[3],
            255,
            "settled island is fully visible"
        );
        assert!(!isl2.animating());
    }

    #[test]
    fn top_bar_appearance_switch_retracts_the_outgoing_appearance_upward() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let fx = Fx::new(crate::appearance::Appearance::Classic);
        let mut isl = Island::new();
        isl.state = St::Idle;
        isl.prev_state = St::Idle;
        let cx = fx.ctx();
        isl.retarget(&cx);
        let (w, h, r) = isl.target_cache.unwrap();
        isl.w.jump(w);
        isl.h.jump(h);
        isl.r.jump(r);
        isl.trans = MORPH;

        // Retracting into the top edge: the body is clipped away bottom-up with a soft edge.
        isl.start_preset_exit();
        assert!(isl.animating(), "the retract must drive redraws");
        for _ in 0..2 {
            isl.step(1.0 / 60.0);
        }
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        let _ = isl.render(&mut pm, &cx);
        let (ax, ay, aw, ah) = isl.rect();
        assert!(
            px(&pm, (ax + aw / 2.0) as u32, (ay + 2.0) as u32)[3] > 0,
            "top of the island stays visible while retracting"
        );
        assert_eq!(
            px(&pm, (ax + aw / 2.0) as u32, (ay + ah - 2.0) as u32)[3],
            0,
            "bottom of the island retracts into the top edge"
        );
        for _ in 0..12 {
            isl.step(1.0 / 60.0);
        }
        assert!(isl.preset_exit.done());
        pm.data_mut().fill(0);
        let _ = isl.render(&mut pm, &cx);
        assert_eq!(
            px(&pm, (ax + aw / 2.0) as u32, (ay + 2.0) as u32)[3],
            0,
            "fully retracted appearance is invisible before the swap"
        );
        // Cancelling the retract restores the full appearance immediately.
        isl.cancel_preset_exit();
        pm.data_mut().fill(0);
        let _ = isl.render(&mut pm, &cx);
        assert_eq!(
            px(&pm, (ax + aw / 2.0) as u32, (ay + ah - 2.0) as u32)[3],
            255
        );
        assert!(isl.preset_exit.done());
    }

    #[test]
    fn notch_morph_grows_from_centre_to_full_bar() {
        let _g = crate::gfx::lock_render();
        crate::gfx::set_gscale(1.0);
        let mut isl = Island::new();
        isl.set_surf_size(800.0, 36.0);
        let frame = |isl: &Island| {
            let mut pm = Pixmap::new(800, 36).unwrap();
            pm.data_mut().fill(255);
            isl.draw_notch_morph(&mut pm, 36.0);
            pm
        };
        isl.start_notch_morph(true);
        let pm = frame(&isl);
        assert_eq!(px(&pm, 400, 10)[3], 255);
        assert_eq!(px(&pm, 20, 10)[3], 0);
        for _ in 0..40 {
            isl.step(1.0 / 60.0);
        }
        assert_eq!(px(&frame(&isl), 20, 10)[3], 255);
    }

    fn rect_cy(h: f32) -> u32 {
        (h / 2.0) as u32
    }
}
