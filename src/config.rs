//! User settings: ~/.config/island-shell/config.json
//! One global (read from anywhere with `config::get()`), saved on every change from the settings
//! screen, reloaded when the file changes on disk. Unknown / missing keys fall back to defaults.

pub use crate::appearance::Appearance;
use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};
use std::time::SystemTime;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Islands {
    pub omni: bool,
    pub music: bool,
    /// wide visualizer pill in the rotation (needs a playing track)
    pub visualizer: bool,
    pub lyrics: bool,
    pub timer: bool,
}

impl Default for Islands {
    fn default() -> Self {
        Islands {
            omni: true,
            music: true,
            visualizer: true,
            lyrics: true,
            timer: true,
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// which islands take part in the swipe / nextIsland rotation (the clock is always there)
    pub islands: Islands,
    pub clock_24h: bool,
    /// include seconds in the shell clocks
    pub clock_seconds: bool,
    /// expand the compact music pill when hovered
    pub music_hover_expand: bool,
    /// power saver mode: lower brightness, disable Hyprland animations/blur
    pub power_saver: bool,
    /// show the date in the compact clock pill
    pub clock_date: bool,
    /// notification pill timeout in milliseconds
    pub notification_timeout_ms: u32,
    /// quick timer preset buttons in minutes
    pub timer_presets: Vec<u32>,
    /// show the left-side system update bubble when updates are available
    pub update_bubble: bool,
    /// visual appearance preset (Classic, Notch, or Curved Notch)
    pub appearance: Appearance,
    /// use pywal's palette from ~/.cache/wal/colors.json; off = Tide fallback colours
    pub pywal: bool,
    /// Top Bar geometry and module visibility (Appearance::Bar only)
    pub bar_height: f32,
    pub bar_start: bool,
    pub bar_workspaces: bool,
    /// Keep workspaces 1..bar_ws_count alive in Hyprland and always shown in the bar.
    pub bar_ws_persistent: bool,
    /// How many workspaces to keep available when `bar_ws_persistent` is on (1-10).
    pub bar_ws_count: u8,
    pub bar_media: bool,
    pub bar_lyrics: bool,
    pub bar_clock: bool,
    pub bar_volume: bool,
    pub bar_brightness: bool,
    pub bar_battery: bool,
    pub bar_notifications: bool,
    pub bar_settings: bool,
    /// show percentage labels next to the volume / brightness / battery icons
    pub bar_labels: bool,
    pub tray_enabled: bool,
    /// tray apps hidden by their `Id`
    pub tray_hidden: Vec<String>,
    pub wallpaper_dir: String,
    pub gif_dir: String,
    /// show the agent bubble + allow opening the chat window
    pub agent_enabled: bool,
    /// start every task with auto-approve (dangerous: arbitrary commands / file writes)
    pub agent_auto: bool,
    /// skip approval prompts entirely (still refuses catastrophic commands)
    pub agent_full_access: bool,
    /// shell command that starts the Python daemon (must end in --serve)
    pub agent_cmd: String,
    /// suppress notification popups while still storing history
    pub dnd: bool,
    /// show notification popups when DND is off
    pub notification_popups: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            islands: Islands::default(),
            clock_24h: false,
            clock_seconds: false,
            music_hover_expand: true,
            power_saver: false,
            clock_date: false,
            notification_timeout_ms: 2500,
            timer_presets: vec![1, 5, 10, 15, 20, 30],
            update_bubble: true,
            appearance: Appearance::Classic,
            pywal: true,
            bar_height: 36.0,
            bar_start: true,
            bar_workspaces: true,
            bar_ws_persistent: false,
            bar_ws_count: 5,
            bar_media: true,
            bar_lyrics: true,
            bar_clock: true,
            bar_volume: true,
            bar_brightness: true,
            bar_battery: true,
            bar_notifications: true,
            bar_settings: true,
            bar_labels: true,
            tray_enabled: true,
            tray_hidden: vec!["nm-applet".to_string()],
            wallpaper_dir: "~/Pictures/wallpapers".to_string(),
            gif_dir: "~/Pictures/gifs".to_string(),
            agent_enabled: true,
            agent_auto: false,
            agent_full_access: false,
            agent_cmd: "python3 ~/Desktop/personal/projects/custom-agent/agent.py --serve"
                .to_string(),
            dnd: false,
            notification_popups: true,
        }
    }
}

fn cell() -> &'static RwLock<Config> {
    static CFG: OnceLock<RwLock<Config>> = OnceLock::new();
    CFG.get_or_init(|| RwLock::new(Config::default()))
}

pub fn get() -> Config {
    cell().read().map(|c| c.clone()).unwrap_or_default()
}

pub fn set(c: Config) {
    if let Ok(mut g) = cell().write() {
        *g = c;
    }
}

pub fn path() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    format!("{home}/.config/island-shell/config.json")
}

pub fn mtime() -> Option<SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}

/// Load from disk (defaults when missing / broken) and publish it as the global.
pub fn load() -> Config {
    let c = std::fs::read_to_string(path())
        .ok()
        .and_then(|t| serde_json::from_str::<Config>(&t).ok())
        .unwrap_or_default();
    set(c.clone());
    c
}

/// Publish and write atomically.
pub fn save(c: &Config) {
    set(c.clone());
    let p = path();
    if let Some(dir) = std::path::Path::new(&p).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut s) = serde_json::to_string_pretty(c) {
        s.push('\n');
        let tmp = format!("{p}.tmp");
        if std::fs::write(&tmp, s).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

/// `~` expansion for folder settings.
pub fn expand(p: &str) -> String {
    match p.strip_prefix('~') {
        Some(rest) => format!("{}{}", std::env::var("HOME").unwrap_or_default(), rest),
        None => p.to_string(),
    }
}

// ---------------------------------------------------------------- settings rows

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowKind {
    Section,
    Toggle,
    Text,
    /// Cycles through a small set of named options (e.g. appearance presets).
    Choice,
    /// Live system level (brightness / volume), dragged like the dashboard sliders.
    Slider,
    /// Opens another view or runs a one-shot action (network pages, power menu).
    Action,
    /// Read-only status row (battery, etc.).
    Info,
}

pub struct Row {
    pub kind: RowKind,
    pub label: &'static str,
    pub id: u8,
    /// Optional short explanation under the label; empty = single-line row.
    pub hint: &'static str,
}

pub const T_OMNI: u8 = 0;
pub const T_MUSIC: u8 = 1;
pub const T_LYRICS: u8 = 2;
pub const T_TIMER: u8 = 3;
pub const T_24H: u8 = 4;
pub const T_TRAY: u8 = 5;
pub const T_PYWAL: u8 = 6;
pub const T_AGENT: u8 = 7;
pub const T_AGENT_AUTO: u8 = 8;
pub const T_AGENT_FULL: u8 = 9;
pub const T_VISUAL: u8 = 10;
pub const T_DND: u8 = 11;
pub const T_POPUPS: u8 = 12;
pub const T_SECONDS: u8 = 13;
pub const T_MUSIC_HOVER: u8 = 14;
pub const T_POWER_SAVER: u8 = 15;
pub const T_CLOCK_DATE: u8 = 16;
pub const T_UPDATE_BUBBLE: u8 = 17;
pub const T_BAR_WORKSPACES: u8 = 18;
pub const T_BAR_MEDIA: u8 = 19;
pub const T_BAR_LYRICS: u8 = 20;
pub const T_BAR_CLOCK: u8 = 21;
pub const T_BAR_VOLUME: u8 = 22;
pub const T_BAR_BRIGHTNESS: u8 = 23;
pub const T_BAR_BATTERY: u8 = 24;
pub const T_BAR_NOTIFICATIONS: u8 = 25;
pub const T_BAR_SETTINGS: u8 = 26;
pub const T_BAR_LABELS: u8 = 27;
pub const T_BAR_START: u8 = 28;
pub const T_BAR_WS_PERSISTENT: u8 = 29;
pub const TOGGLES: usize = 30;
/// Live system toggle for NTP (not persisted).
pub const T_NTP: u8 = 97;
pub const X_WALLPAPER: u8 = 60;
pub const X_GIF: u8 = 61;
pub const X_AGENT_CMD: u8 = 62;
pub const X_THEME_INSTALL: u8 = 63;
pub const X_TRAY_HIDDEN: u8 = 64;
pub const X_TIMER_PRESETS: u8 = 65;
pub const C_APPEARANCE: u8 = 30;
pub const C_NOTIF_TIMEOUT: u8 = 31;
pub const C_BAR_HEIGHT: u8 = 32;
pub const C_BAR_WS_COUNT: u8 = 33;
/// Live system toggles (not persisted in config.json).
pub const T_WIFI: u8 = 100;
pub const T_BT: u8 = 101;
pub const T_MUTE: u8 = 102;
pub const T_AIRPLANE: u8 = 103;
pub const T_MIC_MUTE: u8 = 104;
pub const T_GTK: u8 = 105;
pub const T_ANIM: u8 = 106;
pub const T_BLUR: u8 = 107;
pub const T_NATURAL_SCROLL: u8 = 108;
pub const T_TAP_CLICK: u8 = 109;
/// Live system sliders.
pub const S_VOLUME: u8 = 110;
pub const S_BRIGHT: u8 = 111;
pub const S_GAPS: u8 = 112;
pub const S_ROUNDING: u8 = 113;
pub const S_MIC_VOLUME: u8 = 114;
pub const S_CURSOR: u8 = 115;
pub const S_ACTIVE_OPACITY: u8 = 116;
pub const S_INACTIVE_OPACITY: u8 = 117;
pub const S_BORDER: u8 = 118;
pub const S_POINTER_SENS: u8 = 119;
pub const S_REPEAT_RATE: u8 = 120;
pub const S_REPEAT_DELAY: u8 = 121;
/// Action rows.
pub const A_WIFI: u8 = 120;
pub const A_BT: u8 = 121;
pub const A_POWER: u8 = 122;
pub const A_LOCK: u8 = 123;
pub const A_WIFI_DISC: u8 = 124;
pub const A_SUSPEND: u8 = 125;
pub const A_REBOOT: u8 = 126;
pub const A_POWEROFF: u8 = 127;
pub const A_CLEAR_NOTIF: u8 = 128;
pub const A_OPEN_WALL: u8 = 129;
pub const A_OPEN_GIF: u8 = 130;
pub const A_AUDIO_OUT: u8 = 131;
pub const A_AUDIO_IN: u8 = 132;
pub const A_HYPR_RELOAD: u8 = 133;
pub const A_CURSOR_THEME: u8 = 134;
pub const A_ICON_THEME: u8 = 135;
pub const A_GTK_THEME: u8 = 136;
pub const A_DEFAULT_BROWSER: u8 = 137;
pub const A_RESET_CATEGORY: u8 = 138;
pub const A_RESET_ALL: u8 = 139;
pub const A_FILE_MANAGER: u8 = 144;
pub const A_TERMINAL: u8 = 145;
pub const A_IMAGE_VIEWER: u8 = 146;
pub const A_AUDIO_PROFILE: u8 = 147;
pub const A_APP_VOLUME: u8 = 148;
pub const A_CHECK_UPDATES: u8 = 160;
pub const A_UPDATE_SYSTEM: u8 = 161;
pub const A_EDIT_KEYBINDS: u8 = 162;
/// Read-only info rows.
pub const I_BATTERY: u8 = 140;
pub const I_NETWORK: u8 = 141;
pub const I_BATTERY_HEALTH: u8 = 142;
pub const I_BATTERY_CYCLES: u8 = 143;
// System / About info rows
pub const I_HOST: u8 = 150;
pub const I_KERNEL: u8 = 151;
pub const I_HYPR: u8 = 152;
pub const I_IP: u8 = 153;
pub const I_UPTIME: u8 = 154;
pub const I_TIMEZONE: u8 = 155;
pub const I_UPDATES: u8 = 156;
// Dependency check rows (order matches DEP_TOOLS)
pub const I_DEP_BASE: u8 = 200;
pub const DEP_TOOLS: [&str; 12] = [
    "nmcli",
    "bluetoothctl",
    "pactl",
    "wpctl",
    "brightnessctl",
    "hyprctl",
    "curl",
    "wget",
    "tar",
    "unzip",
    "cava",
    "lyricsmpris",
];

const fn r(kind: RowKind, label: &'static str, id: u8) -> Row {
    Row {
        kind,
        label,
        id,
        hint: "",
    }
}

const fn rh(kind: RowKind, label: &'static str, id: u8, hint: &'static str) -> Row {
    Row {
        kind,
        label,
        id,
        hint,
    }
}

/// Sidebar icon of a settings category.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CatIcon {
    Islands,
    Bell,
    Appearance,
    Time,
    Tray,
    Agent,
    Folders,
    Network,
    Sound,
    Desktop,
    System,
    Info,
}

/// One sidebar page of the settings window.
pub struct Category {
    pub name: &'static str,
    /// Sidebar group heading (`ISLAND` or `SYSTEM`).
    pub group: &'static str,
    pub icon: CatIcon,
    pub desc: &'static str,
    pub rows: &'static [Row],
}

/// The settings window, sidebar top to bottom. The first group configures the island shell, the
/// second controls the machine itself. Add a row to a category here + its getter/setter below.
pub const CATEGORIES: [Category; 12] = [
    Category {
        name: "Islands",
        group: "ISLAND",
        icon: CatIcon::Islands,
        desc: "Choose which islands take part in the rotation.",
        rows: &[
            rh(RowKind::Toggle, "Omni pill", T_OMNI, "Media info and clock in the omni strip"),
            rh(RowKind::Toggle, "Music player", T_MUSIC, "Compact and expanded music controls"),
            rh(RowKind::Toggle, "Visualizer", T_VISUAL, "Live spectrum pill while audio plays"),
            rh(RowKind::Toggle, "Lyrics", T_LYRICS, "Synced lyrics pill from lyricsmpris"),
            rh(RowKind::Toggle, "Timer", T_TIMER, "Countdown timer island"),
            rh(
                RowKind::Toggle,
                "Hover expands music",
                T_MUSIC_HOVER,
                "Open the player when hovering the compact pill",
            ),
        ],
    },
    Category {
        name: "Notifications",
        group: "ISLAND",
        icon: CatIcon::Bell,
        desc: "Popup behavior and notification history.",
        rows: &[
            r(RowKind::Section, "BEHAVIOR", 0),
            rh(
                RowKind::Toggle,
                "Do not disturb",
                T_DND,
                "Suppress popups; keep notifications in history",
            ),
            rh(
                RowKind::Toggle,
                "Notification popups",
                T_POPUPS,
                "Show a pill when a notification arrives",
            ),
            rh(
                RowKind::Choice,
                "Popup timeout",
                C_NOTIF_TIMEOUT,
                "How long the notification pill stays on screen",
            ),
            r(RowKind::Section, "HISTORY", 0),
            rh(
                RowKind::Action,
                "Clear notification history",
                A_CLEAR_NOTIF,
                "Remove every stored notification",
            ),
        ],
    },
    Category {
        name: "Appearance",
        group: "ISLAND",
        icon: CatIcon::Appearance,
        desc: "Choose the look of the island and its colors.",
        rows: &[
            rh(RowKind::Choice, "Appearance", C_APPEARANCE, "Classic, Notch, Curved Notch or Top Bar"),
            rh(RowKind::Toggle, "Pywal colors", T_PYWAL, "Follow the pywal wallpaper palette"),
            r(RowKind::Section, "TOP BAR", 0),
            rh(
                RowKind::Choice,
                "Top Bar height",
                C_BAR_HEIGHT,
                "36 (normal), 40 or 44 px tall",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: start menu",
                T_BAR_START,
                "Start button and app launcher on the left",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: workspaces",
                T_BAR_WORKSPACES,
                "Workspace pills on the left",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: keep workspaces",
                T_BAR_WS_PERSISTENT,
                "Keep workspaces 1..N available at all times",
            ),
            rh(
                RowKind::Choice,
                "Top Bar: workspaces kept",
                C_BAR_WS_COUNT,
                "How many workspaces stay available (1-10)",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: media",
                T_BAR_MEDIA,
                "Current track pill and visualizer",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: lyrics",
                T_BAR_LYRICS,
                "Synced lyric line beside the media pill",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: clock",
                T_BAR_CLOCK,
                "Date and time in the centre",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: volume",
                T_BAR_VOLUME,
                "Speaker module and volume slider popover",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: brightness",
                T_BAR_BRIGHTNESS,
                "Sun module and brightness slider popover",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: battery",
                T_BAR_BATTERY,
                "Battery module and details popover",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: notifications",
                T_BAR_NOTIFICATIONS,
                "Bell module and compact notification list",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: settings",
                T_BAR_SETTINGS,
                "Settings sliders button on the right",
            ),
            rh(
                RowKind::Toggle,
                "Top Bar: percentage labels",
                T_BAR_LABELS,
                "Show numeric % beside volume, brightness and battery",
            ),
        ],
    },
    Category {
        name: "Time",
        group: "ISLAND",
        icon: CatIcon::Time,
        desc: "Clock format used by every island.",
        rows: &[
            rh(
                RowKind::Toggle,
                "24-hour clock",
                T_24H,
                "Use 24-hour time on every clock",
            ),
            rh(
                RowKind::Toggle,
                "Show seconds",
                T_SECONDS,
                "Include seconds on every shell clock",
            ),
            rh(
                RowKind::Toggle,
                "Date in compact clock",
                T_CLOCK_DATE,
                "Show the date beside the time on the clock pill",
            ),
            r(RowKind::Text, "Timer presets (minutes)", X_TIMER_PRESETS),
            r(RowKind::Section, "SYSTEM CLOCK", 0),
            r(RowKind::Info, "Timezone", I_TIMEZONE),
            rh(
                RowKind::Toggle,
                "Automatic time (NTP)",
                T_NTP,
                "Sync the system clock over the network (asks for auth)",
            ),
        ],
    },
    Category {
        name: "System Tray",
        group: "ISLAND",
        icon: CatIcon::Tray,
        desc: "Control the tray icons beside the island.",
        rows: &[
            rh(
                RowKind::Toggle,
                "Show tray icons",
                T_TRAY,
                "StatusNotifier items beside the island",
            ),
            r(RowKind::Section, "HIDDEN", 0),
            r(RowKind::Text, "Hidden tray app IDs", X_TRAY_HIDDEN),
        ],
    },
    Category {
        name: "Agent",
        group: "ISLAND",
        icon: CatIcon::Agent,
        desc: "Assistant bubble, approvals and the agent command.",
        rows: &[
            rh(
                RowKind::Toggle,
                "Show agent bubble",
                T_AGENT,
                "Assistant bubble beside the island",
            ),
            rh(
                RowKind::Toggle,
                "Auto-approve actions",
                T_AGENT_AUTO,
                "Run commands without asking (dangerous)",
            ),
            rh(
                RowKind::Toggle,
                "Full access (no approvals)",
                T_AGENT_FULL,
                "Skip approvals; destructive commands still blocked",
            ),
            r(RowKind::Text, "Agent command", X_AGENT_CMD),
        ],
    },
    Category {
        name: "Folders",
        group: "ISLAND",
        icon: CatIcon::Folders,
        desc: "Where the wallpaper and GIF pickers look for files.",
        rows: &[
            r(RowKind::Text, "Wallpapers", X_WALLPAPER),
            r(RowKind::Text, "GIFs", X_GIF),
            r(RowKind::Section, "QUICK OPEN", 0),
            rh(
                RowKind::Action,
                "Open wallpaper picker",
                A_OPEN_WALL,
                "Browse categories and wallpapers",
            ),
            rh(
                RowKind::Action,
                "Open GIF picker",
                A_OPEN_GIF,
                "Browse local GIF wallpapers",
            ),
        ],
    },
    Category {
        name: "Network",
        group: "SYSTEM",
        icon: CatIcon::Network,
        desc: "Wi-Fi and Bluetooth radios, networks and devices.",
        rows: &[
            r(RowKind::Section, "STATUS", 0),
            r(RowKind::Info, "Connection", I_NETWORK),
            r(RowKind::Section, "WIRELESS", 0),
            rh(RowKind::Toggle, "Wi-Fi", T_WIFI, "Wireless network radio"),
            rh(
                RowKind::Action,
                "Wi-Fi networks",
                A_WIFI,
                "Connect, disconnect or forget networks",
            ),
            rh(
                RowKind::Action,
                "Disconnect Wi-Fi",
                A_WIFI_DISC,
                "Drop the current wireless connection",
            ),
            rh(RowKind::Toggle, "Bluetooth", T_BT, "Bluetooth radio and device power"),
            rh(
                RowKind::Action,
                "Bluetooth devices",
                A_BT,
                "Pair, connect and manage devices",
            ),
            r(RowKind::Section, "RADIOS", 0),
            rh(
                RowKind::Toggle,
                "Airplane mode",
                T_AIRPLANE,
                "Turn Wi-Fi and Bluetooth off together",
            ),
        ],
    },
    Category {
        name: "Sound & Display",
        group: "SYSTEM",
        icon: CatIcon::Sound,
        desc: "Audio devices, volume, microphone and screen brightness.",
        rows: &[
            r(RowKind::Section, "AUDIO", 0),
            r(RowKind::Slider, "Volume", S_VOLUME),
            rh(
                RowKind::Toggle,
                "Mute audio",
                T_MUTE,
                "Silence the default audio output",
            ),
            rh(
                RowKind::Action,
                "Output device",
                A_AUDIO_OUT,
                "Default speaker or headphones",
            ),
            rh(
                RowKind::Action,
                "Input device",
                A_AUDIO_IN,
                "Default microphone or capture source",
            ),
            r(RowKind::Slider, "Microphone volume", S_MIC_VOLUME),
            rh(
                RowKind::Toggle,
                "Mute microphone",
                T_MIC_MUTE,
                "Silence the default audio input",
            ),
            rh(
                RowKind::Action,
                "Output profile",
                A_AUDIO_PROFILE,
                "Audio card profile (speakers, HDMI, duplex)",
            ),
            rh(
                RowKind::Action,
                "App volumes",
                A_APP_VOLUME,
                "Per-application volume for active audio streams",
            ),
            r(RowKind::Section, "DISPLAY", 0),
            r(RowKind::Slider, "Brightness", S_BRIGHT),
        ],
    },
    Category {
        name: "Desktop",
        group: "SYSTEM",
        icon: CatIcon::Desktop,
        desc: "Hyprland effects (runtime), cursor size, keybinds and reload actions.",
        rows: &[
            r(RowKind::Section, "HYPRLAND", 0),
            rh(
                RowKind::Toggle,
                "Animations",
                T_ANIM,
                "Window and workspace animations",
            ),
            rh(
                RowKind::Toggle,
                "Blur",
                T_BLUR,
                "Compositor background blur",
            ),
            r(RowKind::Section, "LAYOUT", 0),
            r(RowKind::Slider, "Window gaps", S_GAPS),
            r(RowKind::Slider, "Corner rounding", S_ROUNDING),
            r(RowKind::Slider, "Border size", S_BORDER),
            r(RowKind::Slider, "Active opacity", S_ACTIVE_OPACITY),
            r(RowKind::Slider, "Inactive opacity", S_INACTIVE_OPACITY),
            r(RowKind::Section, "INPUT", 0),
            r(RowKind::Slider, "Pointer sensitivity", S_POINTER_SENS),
            rh(
                RowKind::Toggle,
                "Natural scrolling",
                T_NATURAL_SCROLL,
                "Invert touchpad scroll direction",
            ),
            rh(
                RowKind::Toggle,
                "Tap to click",
                T_TAP_CLICK,
                "Tap the touchpad to click",
            ),
            r(RowKind::Slider, "Keyboard repeat rate", S_REPEAT_RATE),
            r(RowKind::Slider, "Keyboard repeat delay", S_REPEAT_DELAY),
            r(RowKind::Section, "CURSOR", 0),
            r(RowKind::Slider, "Cursor size", S_CURSOR),
            rh(
                RowKind::Action,
                "Cursor theme",
                A_CURSOR_THEME,
                "Choose the pointer theme for the desktop",
            ),
            r(RowKind::Section, "THEMES", 0),
            rh(
                RowKind::Action,
                "Icon theme",
                A_ICON_THEME,
                "Application icons and file manager symbols",
            ),
            rh(
                RowKind::Action,
                "GTK theme",
                A_GTK_THEME,
                "Window and control theme for GTK applications",
            ),
            rh(
                RowKind::Toggle,
                "GTK dark style",
                T_GTK,
                "Dark color scheme for GTK applications",
            ),
            r(RowKind::Text, "Install theme (cursor / icon / GTK)", X_THEME_INSTALL),
            r(RowKind::Section, "APPLICATIONS", 0),
            rh(
                RowKind::Action,
                "Default browser",
                A_DEFAULT_BROWSER,
                "Application used to open web links",
            ),
            rh(
                RowKind::Action,
                "File manager",
                A_FILE_MANAGER,
                "Application used to open folders",
            ),
            rh(
                RowKind::Action,
                "Terminal",
                A_TERMINAL,
                "Application used to open terminal windows",
            ),
            rh(
                RowKind::Action,
                "Image viewer",
                A_IMAGE_VIEWER,
                "Application used to open images",
            ),
            r(RowKind::Section, "KEYBINDS", 0),
            rh(
                RowKind::Action,
                "Edit keybinds",
                A_EDIT_KEYBINDS,
                "Change shortcuts and commands in keybinds.lua",
            ),
            r(RowKind::Section, "ACTIONS", 0),
            rh(
                RowKind::Action,
                "Reload Hyprland config",
                A_HYPR_RELOAD,
                "Re-read the Hyprland configuration",
            ),
        ],
    },
    Category {
        name: "Power",
        group: "SYSTEM",
        icon: CatIcon::System,
        desc: "Battery status and session power actions.",
        rows: &[
            r(RowKind::Section, "BATTERY", 0),
            r(RowKind::Info, "Battery", I_BATTERY),
            r(RowKind::Info, "Battery health", I_BATTERY_HEALTH),
            r(RowKind::Info, "Charge cycles", I_BATTERY_CYCLES),
            r(RowKind::Section, "POWER MODE", 0),
            rh(
                RowKind::Toggle,
                "Power saver",
                T_POWER_SAVER,
                "Lower brightness, disable blur/animations, foot to 95% solid",
            ),
            r(RowKind::Section, "SESSION", 0),
            rh(
                RowKind::Action,
                "Lock screen",
                A_LOCK,
                "Lock the current session now",
            ),
            rh(
                RowKind::Action,
                "Suspend",
                A_SUSPEND,
                "Suspend the machine to RAM",
            ),
            rh(
                RowKind::Action,
                "Power menu",
                A_POWER,
                "Lock, suspend, restart or power off",
            ),
            r(RowKind::Section, "POWER", 0),
            rh(
                RowKind::Action,
                "Restart",
                A_REBOOT,
                "Reboot the machine (asks to confirm)",
            ),
            rh(
                RowKind::Action,
                "Power off",
                A_POWEROFF,
                "Shut the machine down (asks to confirm)",
            ),
        ],
    },
    Category {
        name: "System",
        group: "SYSTEM",
        icon: CatIcon::Info,
        desc: "System information, dependency checks and settings reset.",
        rows: &[
            r(RowKind::Section, "SYSTEM INFORMATION", 0),
            r(RowKind::Info, "Hostname", I_HOST),
            r(RowKind::Info, "Kernel", I_KERNEL),
            r(RowKind::Info, "Hyprland", I_HYPR),
            r(RowKind::Info, "IP addresses", I_IP),
            r(RowKind::Info, "Uptime", I_UPTIME),
            r(RowKind::Section, "UPDATES", 0),
            r(RowKind::Info, "Updates", I_UPDATES),
            rh(
                RowKind::Action,
                "Check for updates",
                A_CHECK_UPDATES,
                "Refresh available package updates now",
            ),
            rh(
                RowKind::Action,
                "Update system",
                A_UPDATE_SYSTEM,
                "Run pacman -Syu (asks for admin authentication)",
            ),
            rh(
                RowKind::Toggle,
                "Update bubble",
                T_UPDATE_BUBBLE,
                "Show a left-side bubble when updates are available",
            ),
            r(RowKind::Section, "SETTINGS", 0),
            rh(
                RowKind::Action,
                "Reset all settings",
                A_RESET_ALL,
                "Restore every island-shell setting to its default",
            ),
            r(RowKind::Section, "DEPENDENCIES", 0),
            r(RowKind::Info, "nmcli", I_DEP_BASE + 0),
            r(RowKind::Info, "bluetoothctl", I_DEP_BASE + 1),
            r(RowKind::Info, "pactl", I_DEP_BASE + 2),
            r(RowKind::Info, "wpctl", I_DEP_BASE + 3),
            r(RowKind::Info, "brightnessctl", I_DEP_BASE + 4),
            r(RowKind::Info, "hyprctl", I_DEP_BASE + 5),
            r(RowKind::Info, "curl", I_DEP_BASE + 6),
            r(RowKind::Info, "wget", I_DEP_BASE + 7),
            r(RowKind::Info, "tar", I_DEP_BASE + 8),
            r(RowKind::Info, "unzip", I_DEP_BASE + 9),
            r(RowKind::Info, "cava", I_DEP_BASE + 10),
            r(RowKind::Info, "lyricsmpris", I_DEP_BASE + 11)
        ],
    },
];

pub fn toggle_value(c: &Config, id: u8) -> bool {
    match id {
        T_OMNI => c.islands.omni,
        T_MUSIC => c.islands.music,
        T_VISUAL => c.islands.visualizer,
        T_LYRICS => c.islands.lyrics,
        T_TIMER => c.islands.timer,
        T_24H => c.clock_24h,
        T_TRAY => c.tray_enabled,
        T_PYWAL => c.pywal,
        T_AGENT => c.agent_enabled,
        T_AGENT_AUTO => c.agent_auto,
        T_AGENT_FULL => c.agent_full_access,
        T_DND => c.dnd,
        T_POPUPS => c.notification_popups,
        T_SECONDS => c.clock_seconds,
        T_MUSIC_HOVER => c.music_hover_expand,
        T_POWER_SAVER => c.power_saver,
        T_CLOCK_DATE => c.clock_date,
        T_UPDATE_BUBBLE => c.update_bubble,
        T_BAR_WORKSPACES => c.bar_workspaces,
        T_BAR_MEDIA => c.bar_media,
        T_BAR_LYRICS => c.bar_lyrics,
        T_BAR_CLOCK => c.bar_clock,
        T_BAR_VOLUME => c.bar_volume,
        T_BAR_BRIGHTNESS => c.bar_brightness,
        T_BAR_BATTERY => c.bar_battery,
        T_BAR_NOTIFICATIONS => c.bar_notifications,
        T_BAR_SETTINGS => c.bar_settings,
        T_BAR_LABELS => c.bar_labels,
        T_BAR_START => c.bar_start,
        T_BAR_WS_PERSISTENT => c.bar_ws_persistent,
        _ => false,
    }
}

pub fn toggle_set(c: &mut Config, id: u8, v: bool) {
    match id {
        T_OMNI => c.islands.omni = v,
        T_MUSIC => c.islands.music = v,
        T_VISUAL => c.islands.visualizer = v,
        T_LYRICS => c.islands.lyrics = v,
        T_TIMER => c.islands.timer = v,
        T_24H => c.clock_24h = v,
        T_TRAY => c.tray_enabled = v,
        T_PYWAL => c.pywal = v,
        T_AGENT => c.agent_enabled = v,
        T_AGENT_AUTO => c.agent_auto = v,
        T_AGENT_FULL => c.agent_full_access = v,
        T_DND => c.dnd = v,
        T_POPUPS => c.notification_popups = v,
        T_SECONDS => c.clock_seconds = v,
        T_MUSIC_HOVER => c.music_hover_expand = v,
        T_POWER_SAVER => c.power_saver = v,
        T_CLOCK_DATE => c.clock_date = v,
        T_UPDATE_BUBBLE => c.update_bubble = v,
        T_BAR_WORKSPACES => c.bar_workspaces = v,
        T_BAR_MEDIA => c.bar_media = v,
        T_BAR_LYRICS => c.bar_lyrics = v,
        T_BAR_CLOCK => c.bar_clock = v,
        T_BAR_VOLUME => c.bar_volume = v,
        T_BAR_BRIGHTNESS => c.bar_brightness = v,
        T_BAR_BATTERY => c.bar_battery = v,
        T_BAR_NOTIFICATIONS => c.bar_notifications = v,
        T_BAR_SETTINGS => c.bar_settings = v,
        T_BAR_LABELS => c.bar_labels = v,
        T_BAR_START => c.bar_start = v,
        T_BAR_WS_PERSISTENT => c.bar_ws_persistent = v,
        _ => {}
    }
}

pub fn text_get(c: &Config, id: u8) -> String {
    match id {
        X_WALLPAPER => c.wallpaper_dir.clone(),
        X_GIF => c.gif_dir.clone(),
        X_AGENT_CMD => c.agent_cmd.clone(),
        X_TRAY_HIDDEN => c.tray_hidden.join(", "),
        X_TIMER_PRESETS => c
            .timer_presets
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

/// Current display label of a `RowKind::Choice` setting.
const TIMEOUT_CHOICES: [u32; 4] = [2500, 5000, 8000, 12000];
const BAR_HEIGHT_CHOICES: [f32; 3] = [36.0, 40.0, 44.0];

fn timeout_label(ms: u32) -> String {
    if ms % 1000 == 0 {
        format!("{} s", ms / 1000)
    } else {
        format!("{:.1} s", ms as f32 / 1000.0)
    }
}

pub fn choice_get(c: &Config, id: u8) -> String {
    match id {
        C_APPEARANCE => c.appearance.label().to_string(),
        C_NOTIF_TIMEOUT => timeout_label(c.notification_timeout_ms),
        C_BAR_HEIGHT => format!("{} px", c.bar_height.round() as i32),
        C_BAR_WS_COUNT => format!("{}", c.bar_ws_count.clamp(1, 10)),
        _ => String::new(),
    }
}

/// Advance a `RowKind::Choice` setting to its next option.
pub fn choice_cycle(c: &mut Config, id: u8) {
    match id {
        C_APPEARANCE => c.appearance = c.appearance.next(),
        C_NOTIF_TIMEOUT => {
            let cur = TIMEOUT_CHOICES
                .iter()
                .position(|v| *v == c.notification_timeout_ms)
                .unwrap_or(0);
            c.notification_timeout_ms = TIMEOUT_CHOICES[(cur + 1) % TIMEOUT_CHOICES.len()];
        }
        C_BAR_HEIGHT => {
            let cur = BAR_HEIGHT_CHOICES
                .iter()
                .position(|v| (*v - c.bar_height).abs() < 0.01)
                .unwrap_or(0);
            c.bar_height = BAR_HEIGHT_CHOICES[(cur + 1) % BAR_HEIGHT_CHOICES.len()];
        }
        C_BAR_WS_COUNT => {
            let cur = c.bar_ws_count.clamp(1, 10) as u8;
            c.bar_ws_count = if cur >= 10 { 1 } else { cur + 1 };
        }
        _ => {}
    }
}

pub fn text_set(c: &mut Config, id: u8, v: String) {
    let v = v.trim().to_string();
    if v.is_empty() && id != X_TRAY_HIDDEN {
        return;
    }
    match id {
        X_WALLPAPER => c.wallpaper_dir = v,
        X_GIF => c.gif_dir = v,
        X_AGENT_CMD => c.agent_cmd = v,
        X_TRAY_HIDDEN => {
            c.tray_hidden = v
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
        }
        X_TIMER_PRESETS => {
            let vals: Vec<u32> = v
                .split(',')
                .filter_map(|s| s.trim().parse::<u32>().ok())
                .filter(|n| *n >= 1 && *n <= 180)
                .take(6)
                .collect();
            if !vals.is_empty() {
                c.timer_presets = vals;
            }
        }
        _ => {}
    }
}


fn reset_id(c: &mut Config, id: u8) -> bool {
    let d = Config::default();
    match id {
        T_OMNI => c.islands.omni = d.islands.omni,
        T_MUSIC => c.islands.music = d.islands.music,
        T_VISUAL => c.islands.visualizer = d.islands.visualizer,
        T_LYRICS => c.islands.lyrics = d.islands.lyrics,
        T_TIMER => c.islands.timer = d.islands.timer,
        T_MUSIC_HOVER => c.music_hover_expand = d.music_hover_expand,
        T_DND => c.dnd = d.dnd,
        T_POPUPS => c.notification_popups = d.notification_popups,
        T_24H => c.clock_24h = d.clock_24h,
        T_SECONDS => c.clock_seconds = d.clock_seconds,
        T_CLOCK_DATE => c.clock_date = d.clock_date,
        T_UPDATE_BUBBLE => c.update_bubble = d.update_bubble,
        T_TRAY => c.tray_enabled = d.tray_enabled,
        T_PYWAL => c.pywal = d.pywal,
        T_AGENT => c.agent_enabled = d.agent_enabled,
        T_AGENT_AUTO => c.agent_auto = d.agent_auto,
        T_AGENT_FULL => c.agent_full_access = d.agent_full_access,
        T_POWER_SAVER => c.power_saver = d.power_saver,
        T_BAR_WORKSPACES => c.bar_workspaces = d.bar_workspaces,
        T_BAR_MEDIA => c.bar_media = d.bar_media,
        T_BAR_LYRICS => c.bar_lyrics = d.bar_lyrics,
        T_BAR_CLOCK => c.bar_clock = d.bar_clock,
        T_BAR_VOLUME => c.bar_volume = d.bar_volume,
        T_BAR_BRIGHTNESS => c.bar_brightness = d.bar_brightness,
        T_BAR_BATTERY => c.bar_battery = d.bar_battery,
        T_BAR_NOTIFICATIONS => c.bar_notifications = d.bar_notifications,
        T_BAR_SETTINGS => c.bar_settings = d.bar_settings,
        T_BAR_LABELS => c.bar_labels = d.bar_labels,
        T_BAR_START => c.bar_start = d.bar_start,
        T_BAR_WS_PERSISTENT => c.bar_ws_persistent = d.bar_ws_persistent,
        C_APPEARANCE => c.appearance = d.appearance,
        C_NOTIF_TIMEOUT => c.notification_timeout_ms = d.notification_timeout_ms,
        C_BAR_HEIGHT => c.bar_height = d.bar_height,
        C_BAR_WS_COUNT => c.bar_ws_count = d.bar_ws_count,
        X_WALLPAPER => c.wallpaper_dir = d.wallpaper_dir,
        X_GIF => c.gif_dir = d.gif_dir,
        X_AGENT_CMD => c.agent_cmd = d.agent_cmd,
        X_TRAY_HIDDEN => c.tray_hidden = d.tray_hidden,
        X_TIMER_PRESETS => c.timer_presets = d.timer_presets,
        _ => return false,
    }
    true
}

pub fn category_resettable(cat: usize) -> bool {
    CATEGORIES
        .get(cat)
        .map(|c| c.rows.iter().any(|r| {
            let mut probe = Config::default();
            reset_id(&mut probe, r.id)
        }))
        .unwrap_or(false)
}

/// Restore the default value of every config field owned by one Settings category.
pub fn reset_category(c: &mut Config, cat: usize) -> bool {
    let Some(category) = CATEGORIES.get(cat) else {
        return false;
    };
    let mut changed = false;
    for row in category.rows {
        if reset_id(c, row.id) {
            changed = true;
        }
    }
    changed
}


/// Every non-section row whose label, hint or category name matches `query` (case-insensitive).
pub fn search_rows(query: &str) -> Vec<(usize, &'static Row)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (ci, cat) in CATEGORIES.iter().enumerate() {
        let cat_match = cat.name.to_lowercase().contains(&q);
        for row in cat.rows {
            if row.kind == RowKind::Section {
                continue;
            }
            if cat_match
                || row.label.to_lowercase().contains(&q)
                || row.hint.to_lowercase().contains(&q)
            {
                out.push((ci, row));
            }
        }
    }
    out
}

/// Category index that owns a config row id (used to restore the right category when a search
/// result opens an in-Settings subpage).
pub fn category_of_row(id: u8) -> Option<usize> {
    CATEGORIES
        .iter()
        .position(|c| c.rows.iter().any(|r| r.id == id))
}

/// Row height in the settings list.
pub fn row_height(row: &Row) -> f32 {
    match row.kind {
        RowKind::Section => 22.0,
        RowKind::Slider => 64.0,
        RowKind::Text => 58.0,
        RowKind::Toggle | RowKind::Choice | RowKind::Action | RowKind::Info => {
            if row.hint.is_empty() {
                44.0
            } else {
                56.0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_keys_use_defaults() {
        let c: Config = serde_json::from_str(r#"{"clock_24h": true}"#).unwrap();
        assert!(c.clock_24h && c.tray_enabled && c.pywal && c.islands.omni);
        assert!(c.islands.visualizer, "the visualizer pill is on by default");
        assert_eq!(c.appearance, Appearance::Classic);
        assert_eq!(c.gif_dir, "~/Pictures/gifs");
        assert!(c.agent_enabled && !c.agent_auto && !c.agent_full_access);
        assert!(c.agent_cmd.ends_with("--serve"));
        assert!(!c.dnd && c.notification_popups);
        assert!(!c.clock_seconds && c.music_hover_expand && !c.power_saver && c.update_bubble);
        let c: Config = serde_json::from_str(r#"{"islands": {"lyrics": false}}"#).unwrap();
        assert!(!c.islands.lyrics && c.islands.music && c.islands.visualizer);
    }

    #[test]
    fn toggles_round_trip() {
        let mut c = Config::default();
        for id in 0..TOGGLES as u8 {
            let before = toggle_value(&c, id);
            toggle_set(&mut c, id, !before);
            assert_eq!(toggle_value(&c, id), !before);
        }
    }

    #[test]
    fn appearance_choice_persists_and_defaults_to_classic() {
        let mut c = Config::default();
        assert_eq!(choice_get(&c, C_APPEARANCE), "Classic");
        choice_cycle(&mut c, C_APPEARANCE);
        assert_eq!(c.appearance, Appearance::Notch);
        assert_eq!(choice_get(&c, C_APPEARANCE), "Notch");
        choice_cycle(&mut c, C_APPEARANCE);
        assert_eq!(c.appearance, Appearance::CurvedNotch);
        assert_eq!(choice_get(&c, C_APPEARANCE), "Curved Notch");
        choice_cycle(&mut c, C_APPEARANCE);
        assert_eq!(c.appearance, Appearance::Bar);
        assert_eq!(choice_get(&c, C_APPEARANCE), "Top Bar");
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.appearance, Appearance::Bar);
        choice_cycle(&mut c, C_APPEARANCE);
        assert_eq!(c.appearance, Appearance::Classic);
    }

    #[test]
    fn workspace_kept_count_cycles_one_to_ten_and_persists() {
        let mut c = Config::default();
        assert!(!c.bar_ws_persistent);
        assert_eq!(c.bar_ws_count, 5);
        assert_eq!(choice_get(&c, C_BAR_WS_COUNT), "5");
        c.bar_ws_count = 10;
        choice_cycle(&mut c, C_BAR_WS_COUNT);
        assert_eq!(c.bar_ws_count, 1, "wraps from 10 back to 1");
        assert_eq!(choice_get(&c, C_BAR_WS_COUNT), "1");
        choice_cycle(&mut c, C_BAR_WS_COUNT);
        assert_eq!(c.bar_ws_count, 2);
        c.bar_ws_count = 99;
        assert_eq!(choice_get(&c, C_BAR_WS_COUNT), "10");
        toggle_set(&mut c, T_BAR_WS_PERSISTENT, true);
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert!(back.bar_ws_persistent);
        let appearance = CATEGORIES.iter().position(|x| x.name == "Appearance").unwrap();
        c.bar_ws_count = 7;
        c.bar_ws_persistent = true;
        assert!(reset_category(&mut c, appearance));
        assert!(!c.bar_ws_persistent);
        assert_eq!(c.bar_ws_count, 5);
    }

    #[test]
    fn the_notch_loads_from_its_draft_name_and_is_written_as_notch() {
        // The preset was drafted as "capsule"; a config written back then must keep working and
        // be normalised to "notch" the next time it is saved.
        let c: Config = serde_json::from_str(r#"{"appearance":"capsule"}"#).unwrap();
        assert_eq!(c.appearance, Appearance::Notch);
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains(r#""appearance":"notch""#), "{json}");
    }

    #[test]
    fn settings_are_grouped_into_island_and_system_pages() {
        assert_eq!(CATEGORIES.len(), 12);
        let island = CATEGORIES.iter().filter(|c| c.group == "ISLAND").count();
        let system = CATEGORIES.iter().filter(|c| c.group == "SYSTEM").count();
        assert_eq!((island, system), (7, 5));
        let desktop = CATEGORIES.iter().find(|c| c.name == "Desktop").unwrap();
        assert!(desktop.rows.iter().any(|r| r.id == S_GAPS));
        assert!(desktop.rows.iter().any(|r| r.id == S_ROUNDING));
        assert!(desktop.rows.iter().any(|r| r.id == T_ANIM));
        assert!(desktop.rows.iter().any(|r| r.id == T_BLUR));
        assert!(desktop.rows.iter().any(|r| r.id == S_ACTIVE_OPACITY));
        assert!(desktop.rows.iter().any(|r| r.id == S_BORDER));
        assert!(desktop.rows.iter().any(|r| r.id == S_CURSOR));
        assert!(desktop.rows.iter().any(|r| r.id == A_CURSOR_THEME));
        assert!(desktop.rows.iter().any(|r| r.id == A_ICON_THEME));
        assert!(desktop.rows.iter().any(|r| r.id == A_GTK_THEME));
        assert!(desktop.rows.iter().any(|r| r.id == T_GTK));
        assert!(desktop.rows.iter().any(|r| r.id == X_THEME_INSTALL));
        assert!(desktop.rows.iter().any(|r| r.id == S_POINTER_SENS));
        assert!(desktop.rows.iter().any(|r| r.id == T_NATURAL_SCROLL));
        assert!(desktop.rows.iter().any(|r| r.id == S_REPEAT_RATE));
        assert!(desktop.rows.iter().any(|r| r.id == A_DEFAULT_BROWSER));
        assert!(desktop.rows.iter().any(|r| r.id == A_FILE_MANAGER));
        assert!(desktop.rows.iter().any(|r| r.id == A_TERMINAL));
        assert!(desktop.rows.iter().any(|r| r.id == A_IMAGE_VIEWER));
        let time = CATEGORIES.iter().find(|c| c.name == "Time").unwrap();
        assert!(time.rows.iter().any(|r| r.id == T_SECONDS));
        assert!(time.rows.iter().any(|r| r.id == T_NTP));
        assert!(time.rows.iter().any(|r| r.id == I_TIMEZONE));
        let islands = CATEGORIES.iter().find(|c| c.name == "Islands").unwrap();
        assert!(islands.rows.iter().any(|r| r.id == T_MUSIC_HOVER));
        let power = CATEGORIES.iter().find(|c| c.name == "Power").unwrap();
        assert!(power.rows.iter().any(|r| r.id == T_POWER_SAVER));
        let system = CATEGORIES.iter().find(|c| c.name == "System").unwrap();
        assert!(system.rows.iter().any(|r| r.id == I_HOST));
        assert!(system.rows.iter().any(|r| r.id == I_DEP_BASE));
        assert!(system.rows.iter().any(|r| r.id == I_UPDATES));
        assert!(system.rows.iter().any(|r| r.id == T_UPDATE_BUBBLE));
        let tray = CATEGORIES.iter().find(|c| c.name == "System Tray").unwrap();
        assert!(tray.rows.iter().any(|r| r.id == X_TRAY_HIDDEN));
        let appearance = CATEGORIES.iter().find(|c| c.name == "Appearance").unwrap();
        assert!(!appearance.rows.iter().any(|r| r.id == S_CURSOR));
        assert!(!appearance.rows.iter().any(|r| r.id == T_GTK));
        let sound = CATEGORIES.iter().find(|c| c.name == "Sound & Display").unwrap();
        assert!(sound.rows.iter().any(|r| r.id == S_VOLUME));
        assert!(sound.rows.iter().any(|r| r.id == S_BRIGHT));
        assert!(sound.rows.iter().any(|r| r.id == A_AUDIO_OUT));
        assert!(sound.rows.iter().any(|r| r.id == A_AUDIO_IN));
        assert!(sound.rows.iter().any(|r| r.id == T_MIC_MUTE));
        assert!(sound.rows.iter().any(|r| r.id == S_MIC_VOLUME));
        assert!(sound.rows.iter().any(|r| r.id == A_AUDIO_PROFILE));
        assert!(sound.rows.iter().any(|r| r.id == A_APP_VOLUME));
        let net = CATEGORIES.iter().find(|c| c.name == "Network").unwrap();
        assert!(net.rows.iter().any(|r| r.id == I_NETWORK));
        assert!(net.rows.iter().any(|r| r.id == T_WIFI));
        assert!(net.rows.iter().any(|r| r.id == T_BT));
        assert!(net.rows.iter().any(|r| r.id == T_AIRPLANE));
        let notif = CATEGORIES.iter().find(|c| c.name == "Notifications").unwrap();
        assert!(notif.rows.iter().any(|r| r.id == T_DND));
        assert!(notif.rows.iter().any(|r| r.id == T_POPUPS));
    }

    #[test]
    fn tray_hidden_ids_parse_and_can_be_cleared() {
        let mut c = Config::default();
        assert_eq!(text_get(&c, X_TRAY_HIDDEN), "nm-applet");
        text_set(&mut c, X_TRAY_HIDDEN, "nm-applet, discord , ".into());
        assert_eq!(c.tray_hidden, vec!["nm-applet", "discord"]);
        text_set(&mut c, X_TRAY_HIDDEN, "  ".into());
        assert!(c.tray_hidden.is_empty());
    }

    #[test]
    fn empty_text_is_ignored() {
        let mut c = Config::default();
        text_set(&mut c, X_GIF, "   ".into());
        assert_eq!(c.gif_dir, "~/Pictures/gifs");
        text_set(&mut c, X_GIF, " /data/gifs ".into());
        assert_eq!(c.gif_dir, "/data/gifs");
    }
    #[test]
    fn search_finds_rows_and_resets_restore_defaults() {
        assert!(search_rows("Wi-Fi")
            .iter()
            .any(|(_, r)| r.id == T_WIFI));
        assert!(search_rows("cursor")
            .iter()
            .any(|(_, r)| r.id == S_CURSOR));
        assert!(search_rows("").is_empty());
        let mut c = Config::default();
        c.clock_24h = true;
        c.notification_popups = false;
        let time = CATEGORIES.iter().position(|x| x.name == "Time").unwrap();
        assert!(reset_category(&mut c, time));
        assert!(!c.clock_24h);
        assert!(!c.notification_popups);
        let notif = CATEGORIES.iter().position(|x| x.name == "Notifications").unwrap();
        assert!(reset_category(&mut c, notif));
        assert!(c.notification_popups);
        let mut c = Config::default();
        text_set(&mut c, X_TIMER_PRESETS, "2, 5, 12".into());
        assert_eq!(c.timer_presets, vec![2, 5, 12]);
        assert_eq!(text_get(&c, X_TIMER_PRESETS), "2, 5, 12");
        let before = choice_get(&c, C_NOTIF_TIMEOUT);
        choice_cycle(&mut c, C_NOTIF_TIMEOUT);
        assert_ne!(choice_get(&c, C_NOTIF_TIMEOUT), before);
    }

}
