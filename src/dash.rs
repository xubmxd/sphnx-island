//! Dashboard model: sub-views, Wi-Fi + Bluetooth state, slider drag.

use crate::net::{BtDevice, WifiNet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DView {
    Main,
    Wifi,
    WifiDetail,
    WifiPassword,
    Bt,
    BtDetail,
}

/// In-Settings device picker subpage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SetPage {
    AudioOut,
    AudioIn,
    CursorTheme,
    IconTheme,
    GtkTheme,
    DefaultApp(u8),
    AudioProfile,
    AppVolume,
    Bluetooth,
    Keybinds,
}

pub enum KeybindAdd {
    /// Waiting for the shortcut chord.
    Key,
    /// Shortcut captured; editing the command that will run.
    Cmd {
        key: String,
        buf: String,
        edit: crate::input::LineEdit,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flow {
    Password,
    Connecting,
    Success,
    Error,
}

pub struct Dash {
    pub view: DView,
    pub scroll: f32,
    pub wifi_enabled: bool,
    pub wifi_ssid: String,
    pub wifi_list: Vec<WifiNet>,
    pub wifi_scanning: bool,
    pub target_ssid: String,
    pub target_secured: bool,
    pub flow: Flow,
    pub password: String,
    pub password_edit: crate::input::LineEdit,
    pub bt_available: bool,
    pub bt_powered: bool,
    pub bt_scanning: bool,
    /// connected first, then paired, then others
    pub bt_devices: Vec<BtDevice>,
    pub bt_sel: Option<String>,
    /// (slider kind 0=brightness 1=volume, x, width, current value)
    pub drag: Option<(u8, f32, f32, f32)>,
    pub poll_n: u32,
    pub anim_scheduled: bool,
    /// Settings: selected sidebar category, the text row being edited and its working buffer.
    pub set_cat: usize,
    pub set_edit: Option<u8>,
    pub set_buf: String,
    pub set_buf_edit: crate::input::LineEdit,
    /// Settings: audio device subpage, armed destructive action and cached GTK dark state.
    pub set_page: Option<SetPage>,
    pub set_armed: Option<u8>,
    pub set_search: String,
    pub set_search_edit: bool,
    pub set_search_cursor: usize,
    pub set_search_anchor: Option<usize>,
    /// Keyboard focus index into the current page's actionable rows.
    pub set_focus: Option<usize>,
    /// Settings -> Desktop keybind editor: parsed binds, shortcut capture target and command editor.
    pub keybinds: Vec<crate::keybinds::Bind>,
    pub keybind_key: Option<usize>,
    pub keybind_cmd: Option<(usize, String, crate::input::LineEdit)>,
    pub keybind_add: Option<KeybindAdd>,
    pub gtk_dark: Option<bool>,
    /// Live PipeWire sink/source state for the Settings audio rows and device list.
    pub audio: crate::audio::AudioState,
    /// Settings -> Network: one-line active connection summary.
    pub net_summary: String,
    /// Settings -> Appearance: normalized cursor size + current GTK cursor theme.
    pub cursor_size: f32,
    pub cursor_theme: String,
    pub cursor_themes: Vec<String>,
    pub icon_theme: String,
    pub icon_themes: Vec<String>,
    pub gtk_theme: String,
    pub gtk_themes: Vec<String>,
    pub theme_install_busy: bool,
    pub theme_install_status: String,

    pub sys_info: crate::sys::SysInfo,
    pub wifi_ip: String,
    pub wifi_gateway: String,
    pub wifi_dns: String,
    pub ntp_enabled: bool,
    pub timezone: String,
    pub default_apps: [String; 4],
    pub default_app_names: [String; 4],
    pub app_choices: Vec<(String, String)>,
    pub app_pick_kind: u8,
    pub update_count: usize,
    pub update_packages: Vec<String>,
    pub update_checking: bool,
    pub update_running: bool,
    pub update_status: String,
    pub update_checked: bool,
    pub update_progress: String,
    pub update_auth: bool,
    pub update_password: String,
    pub update_password_edit: crate::input::LineEdit,
    pub update_auth_error: String,
    /// Settings -> Desktop: normalized runtime Hyprland values and effect toggles.
    pub gaps: f32,
    pub rounding: f32,
    pub active_opacity: f32,
    pub inactive_opacity: f32,
    pub border_size: f32,
    pub hypr_anim: Option<bool>,
    pub hypr_blur: Option<bool>,
    pub hypr_natural_scroll: Option<bool>,
    pub hypr_tap_click: Option<bool>,
    pub sensitivity: f32,
    pub repeat_rate: f32,
    pub repeat_delay: f32,
}

impl Dash {
    pub fn new() -> Self {
        Dash {
            view: DView::Main,
            scroll: 0.0,
            wifi_enabled: false,
            wifi_ssid: "Disconnected".into(),
            wifi_list: Vec::new(),
            wifi_scanning: false,
            target_ssid: String::new(),
            target_secured: false,
            flow: Flow::Password,
            password: String::new(),
            password_edit: crate::input::LineEdit::new(120),
            bt_available: true,
            bt_powered: false,
            bt_scanning: false,
            bt_devices: Vec::new(),
            bt_sel: None,
            drag: None,
            poll_n: 0,
            anim_scheduled: false,
            set_cat: 0,
            set_edit: None,
            set_buf: String::new(),
            set_buf_edit: crate::input::LineEdit::new(256),
            set_page: None,
            set_armed: None,
            set_search: String::new(),
            set_search_edit: false,
            set_search_cursor: 0,
            set_search_anchor: None,
            set_focus: None,
            keybinds: Vec::new(),
            keybind_key: None,
            keybind_cmd: None,
            keybind_add: None,
            gtk_dark: None,
            audio: crate::audio::AudioState::default(),
            net_summary: "Disconnected".into(),
            cursor_size: 0.0,
            cursor_theme: "default".into(),
            cursor_themes: Vec::new(),
            icon_theme: "Adwaita".into(),
            icon_themes: Vec::new(),
            gtk_theme: "Adwaita".into(),
            gtk_themes: Vec::new(),
            theme_install_busy: false,
            theme_install_status: String::new(),
            sys_info: crate::sys::SysInfo::default(),
            wifi_ip: String::new(),
            wifi_gateway: String::new(),
            wifi_dns: String::new(),
            ntp_enabled: false,
            timezone: String::new(),
            default_apps: Default::default(),
            default_app_names: Default::default(),
            app_choices: Vec::new(),
            app_pick_kind: 0,
            update_count: 0,
            update_packages: Vec::new(),
            update_checking: false,
            update_running: false,
            update_status: String::new(),
            update_checked: false,
            update_progress: String::new(),
            update_auth: false,
            update_password: String::new(),
            update_password_edit: crate::input::LineEdit::new(128),
            update_auth_error: String::new(),
            gaps: 0.0,
            rounding: 0.0,
            active_opacity: 1.0,
            inactive_opacity: 0.375,
            border_size: 0.0,
            hypr_anim: None,
            hypr_blur: None,
            hypr_natural_scroll: None,
            hypr_tap_click: None,
            sensitivity: 0.5,
            repeat_rate: 0.214,
            repeat_delay: 0.667,
        }
    }

    /// Reset when the dashboard closes: drop lists, wipe the password.
    pub fn close(&mut self) {
        self.view = DView::Main;
        self.scroll = 0.0;
        self.wifi_list = Vec::new();
        self.wifi_scanning = false;
        self.flow = Flow::Password;
        self.password.clear();
        self.password.shrink_to_fit();
        self.password_edit.reset();
        self.bt_devices = Vec::new();
        self.bt_scanning = false;
        self.bt_sel = None;
        self.drag = None;
        self.poll_n = 0;
        self.set_cat = 0;
        self.set_edit = None;
        self.set_buf.clear();
        self.set_buf_edit.reset();
        self.set_page = None;
        self.set_armed = None;
        self.set_search.clear();
        self.set_search_edit = false;
        self.set_search_cursor = 0;
        self.set_search_anchor = None;
        self.set_focus = None;
        self.keybinds = Vec::new();
        self.keybind_key = None;
        self.keybind_cmd = None;
        self.keybind_add = None;
        self.gtk_dark = None;
        self.hypr_anim = None;
        self.hypr_blur = None;
        self.hypr_natural_scroll = None;
        self.hypr_tap_click = None;
        self.theme_install_busy = false;
    }

    pub fn set_bt(&mut self, available: bool, powered: bool, mut devices: Vec<BtDevice>) {
        self.bt_available = available;
        self.bt_powered = powered;
        devices.sort_by(|a, b| {
            let rank = |d: &BtDevice| {
                if d.connected {
                    0
                } else if d.paired {
                    1
                } else {
                    2
                }
            };
            rank(a)
                .cmp(&rank(b))
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        self.bt_devices = devices;
    }

    pub fn bt_summary(&self) -> String {
        let n = self.bt_devices.iter().filter(|d| d.connected).count();
        match n {
            0 => "On".to_string(),
            1 => self
                .bt_devices
                .iter()
                .find(|d| d.connected)
                .map(|d| d.name.clone())
                .unwrap_or_default(),
            n => format!("{n} Connected"),
        }
    }

    pub fn bt_selected(&self) -> Option<&BtDevice> {
        let m = self.bt_sel.as_ref()?;
        self.bt_devices.iter().find(|d| &d.mac == m)
    }

    pub fn needs_anim(&self) -> bool {
        (self.view == DView::Wifi && self.wifi_scanning)
            || (self.view == DView::Bt && self.bt_scanning)
            || (self.view == DView::WifiPassword && self.flow == Flow::Connecting)
    }
}
