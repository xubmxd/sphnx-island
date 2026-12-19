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
    /// visual appearance preset (Classic, Notch, or Curved Notch)
    pub appearance: Appearance,
    /// use pywal's palette from ~/.cache/wal/colors.json; off = Tide fallback colours
    pub pywal: bool,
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
            appearance: Appearance::Classic,
            pywal: true,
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
pub const TOGGLES: usize = 16;
pub const X_WALLPAPER: u8 = 20;
pub const X_GIF: u8 = 21;
pub const X_AGENT_CMD: u8 = 22;
pub const X_THEME_INSTALL: u8 = 23;
pub const X_TRAY_HIDDEN: u8 = 24;
pub const C_APPEARANCE: u8 = 0;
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
/// Read-only info rows.
pub const I_BATTERY: u8 = 140;
pub const I_NETWORK: u8 = 141;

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
pub const CATEGORIES: [Category; 11] = [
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
            rh(RowKind::Choice, "Appearance", C_APPEARANCE, "Classic, Notch or Curved Notch"),
            rh(RowKind::Toggle, "Pywal colors", T_PYWAL, "Follow the pywal wallpaper palette"),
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
            r(RowKind::Section, "DISPLAY", 0),
            r(RowKind::Slider, "Brightness", S_BRIGHT),
        ],
    },
    Category {
        name: "Desktop",
        group: "SYSTEM",
        icon: CatIcon::Desktop,
        desc: "Hyprland effects (runtime), cursor size and reload actions.",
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
            r(RowKind::Section, "STATUS", 0),
            r(RowKind::Info, "Battery", I_BATTERY),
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
        _ => {}
    }
}

pub fn text_get(c: &Config, id: u8) -> String {
    match id {
        X_WALLPAPER => c.wallpaper_dir.clone(),
        X_GIF => c.gif_dir.clone(),
        X_AGENT_CMD => c.agent_cmd.clone(),
        X_TRAY_HIDDEN => c.tray_hidden.join(", "),
        _ => String::new(),
    }
}

/// Current display label of a `RowKind::Choice` setting.
pub fn choice_get(c: &Config, id: u8) -> String {
    match id {
        C_APPEARANCE => c.appearance.label().to_string(),
        _ => String::new(),
    }
}

/// Advance a `RowKind::Choice` setting to its next option.
pub fn choice_cycle(c: &mut Config, id: u8) {
    match id {
        C_APPEARANCE => c.appearance = c.appearance.next(),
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
        _ => {}
    }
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
        assert!(!c.clock_seconds && c.music_hover_expand && !c.power_saver);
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
        let json = serde_json::to_string(&c).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(back.appearance, Appearance::CurvedNotch);
        choice_cycle(&mut c, C_APPEARANCE);
        assert_eq!(c.appearance, Appearance::Classic);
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
        assert_eq!(CATEGORIES.len(), 11);
        let island = CATEGORIES.iter().filter(|c| c.group == "ISLAND").count();
        let system = CATEGORIES.iter().filter(|c| c.group == "SYSTEM").count();
        assert_eq!((island, system), (7, 4));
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
        let time = CATEGORIES.iter().find(|c| c.name == "Time").unwrap();
        assert!(time.rows.iter().any(|r| r.id == T_SECONDS));
        let islands = CATEGORIES.iter().find(|c| c.name == "Islands").unwrap();
        assert!(islands.rows.iter().any(|r| r.id == T_MUSIC_HOVER));
        let power = CATEGORIES.iter().find(|c| c.name == "Power").unwrap();
        assert!(power.rows.iter().any(|r| r.id == T_POWER_SAVER));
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
}
