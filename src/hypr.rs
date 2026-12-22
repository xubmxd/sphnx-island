//! Hyprland IPC: workspaces. Events on socket2, queries on socket1.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{mpsc, OnceLock};

/// Slider ranges for the runtime Hyprland controls exposed in Settings.
pub const GAPS_MAX: f32 = 40.0;
pub const ROUNDING_MAX: f32 = 24.0;
pub const BORDER_MAX: f32 = 8.0;
pub const ACTIVE_OPACITY_MIN: f32 = 0.5;
pub const ACTIVE_OPACITY_MAX: f32 = 1.0;
pub const INACTIVE_OPACITY_MIN: f32 = 0.2;
pub const INACTIVE_OPACITY_MAX: f32 = 1.0;
pub const SENSITIVITY_MIN: f32 = -1.0;
pub const SENSITIVITY_MAX: f32 = 1.0;
pub const REPEAT_RATE_MIN: f32 = 10.0;
pub const REPEAT_RATE_MAX: f32 = 80.0;
pub const REPEAT_DELAY_MIN: f32 = 200.0;
pub const REPEAT_DELAY_MAX: f32 = 800.0;

pub struct Hypr {
    pub ids: Vec<i32>,
    pub active: i32,
    pub active_name: String,
    pub buf: Vec<u8>,
}

fn sock(name: &str) -> Option<PathBuf> {
    let rt = std::env::var("XDG_RUNTIME_DIR").ok()?;
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    Some(PathBuf::from(format!("{rt}/hypr/{sig}/{name}")))
}

fn request(cmd: &str) -> Option<String> {
    let mut s = UnixStream::connect(sock(".socket.sock")?).ok()?;
    s.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

fn parse_option(text: &str) -> Option<i32> {
    for line in text.lines() {
        let l = line.trim();
        if let Some(v) = l.strip_prefix("int:") {
            return v.trim().parse().ok();
        }
        if let Some(v) = l.strip_prefix("bool:") {
            return Some(if v.trim() == "true" { 1 } else { 0 });
        }
        if let Some(v) = l.strip_prefix("css gap data:") {
            return v.split_whitespace().next()?.parse().ok();
        }
    }
    None
}

fn parse_float_option(text: &str) -> Option<f32> {
    for line in text.lines() {
        if let Some(v) = line.trim().strip_prefix("float:") {
            return v.trim().parse().ok();
        }
    }
    None
}

/// Raw `getoption` as an integer/bool value (bool is 0/1).
pub fn get_option(key: &str) -> Option<i32> {
    parse_option(&request(&format!("getoption {key}"))?)
}

pub fn get_float_option(key: &str) -> Option<f32> {
    parse_float_option(&request(&format!("getoption {key}"))?)
}

pub fn get_gaps() -> Option<f32> {
    get_option("general:gaps_out").map(|v| v as f32)
}

pub fn get_rounding() -> Option<f32> {
    get_option("decoration:rounding").map(|v| v as f32)
}

pub fn get_bool(key: &str) -> Option<bool> {
    get_option(key).map(|v| v != 0)
}

pub fn get_border_size() -> Option<f32> {
    get_option("general:border_size").map(|v| v as f32)
}

pub fn get_active_opacity() -> Option<f32> {
    get_float_option("decoration:active_opacity")
}

pub fn get_inactive_opacity() -> Option<f32> {
    get_float_option("decoration:inactive_opacity")
}

pub fn get_sensitivity() -> Option<f32> {
    get_float_option("input:sensitivity")
}

pub fn get_repeat_rate() -> Option<f32> {
    get_option("input:repeat_rate").map(|v| v as f32)
}

pub fn get_repeat_delay() -> Option<f32> {
    get_option("input:repeat_delay").map(|v| v as f32)
}

/// One ordered worker for runtime Hyprland changes. Spawning a separate process per call let
/// quick enable/disable toggles race: a power-saver restore could run before its own disable.
fn command_tx() -> mpsc::Sender<Vec<String>> {
    static TX: OnceLock<mpsc::Sender<Vec<String>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Vec<String>>();
        let _ = std::thread::Builder::new()
            .name("hypr-cmd".into())
            .spawn(move || {
                for args in rx {
                    let _ = Command::new("hyprctl")
                        .args(args)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
            });
        tx
    })
    .clone()
}

fn run(args: Vec<String>) {
    let _ = command_tx().send(args);
}

/// Apply a runtime option through Hyprland's Lua config API.
pub fn eval_lua(code: String) {
    run(vec!["repl".into(), code]);
}

/// Lua expression that focuses workspace `id` (Hyprland 0.57 Lua dispatch API).
fn workspace_focus_lua(id: i32) -> String {
    format!("hl.dispatch(hl.dsp.focus({{ workspace = {id} }}))")
}

/// Switch to a workspace (Top Bar workspace pill click).
/// Hyprland 0.57 dispatches through its Lua API; the old `hyprctl dispatch workspace N`
/// shorthand fails to parse (`hl.dispatch(workspace N)` is invalid Lua).
pub fn switch_workspace(id: i32) {
    eval_lua(workspace_focus_lua(id));
}

/// Lua chunk that sets the persistent workspace rules for workspaces 1..=10: the first `count`
/// stay alive (`persistent = true`) and the rest are cleared (`persistent = false`), so lowering
/// the count or turning the toggle off releases the workspaces we created.
pub fn persistent_rules_lua(count: Option<u8>) -> String {
    let n = count.unwrap_or(0).min(10) as i32;
    let mut code = String::new();
    for i in 1..=10 {
        let p = i <= n;
        code.push_str(&format!(
            "hl.workspace_rule({{ workspace = \"{i}\", persistent = {p} }}); "
        ));
    }
    code
}

/// Keep workspaces 1..N alive in Hyprland (persistent workspace rules).
pub fn set_persistent_workspaces(count: Option<u8>) {
    eval_lua(persistent_rules_lua(count));
}

pub fn set_gaps(px: i32) {
    let px = px.clamp(0, GAPS_MAX as i32);
    eval_lua(format!("hl.config({{ general = {{ gaps_out = {px} }} }})"));
}

pub fn set_rounding(px: i32) {
    let px = px.clamp(0, ROUNDING_MAX as i32);
    eval_lua(format!("hl.config({{ decoration = {{ rounding = {px} }} }})"));
}

pub fn set_border_size(px: i32) {
    let px = px.clamp(0, BORDER_MAX as i32);
    eval_lua(format!("hl.config({{ general = {{ border_size = {px} }} }})"));
}

pub fn set_active_opacity(value: f32) {
    let value = value.clamp(ACTIVE_OPACITY_MIN, ACTIVE_OPACITY_MAX);
    eval_lua(format!(
        "hl.config({{ decoration = {{ active_opacity = {value:.2} }} }})"
    ));
}

pub fn set_inactive_opacity(value: f32) {
    let value = value.clamp(INACTIVE_OPACITY_MIN, INACTIVE_OPACITY_MAX);
    eval_lua(format!(
        "hl.config({{ decoration = {{ inactive_opacity = {value:.2} }} }})"
    ));
}

pub fn set_sensitivity(value: f32) {
    let value = value.clamp(SENSITIVITY_MIN, SENSITIVITY_MAX);
    eval_lua(format!(
        "hl.config({{ input = {{ sensitivity = {value:.2} }} }})"
    ));
}

pub fn set_natural_scroll(on: bool) {
    eval_lua(format!(
        "hl.config({{ input = {{ touchpad = {{ natural_scroll = {on} }} }} }})"
    ));
}

pub fn set_tap_to_click(on: bool) {
    eval_lua(format!(
        "hl.config({{ input = {{ touchpad = {{ tap_to_click = {on} }} }} }})"
    ));
}

pub fn set_repeat_rate(hz: i32) {
    let hz = hz.clamp(REPEAT_RATE_MIN as i32, REPEAT_RATE_MAX as i32);
    eval_lua(format!("hl.config({{ input = {{ repeat_rate = {hz} }} }})"));
}

pub fn set_repeat_delay(ms: i32) {
    let ms = ms.clamp(REPEAT_DELAY_MIN as i32, REPEAT_DELAY_MAX as i32);
    eval_lua(format!("hl.config({{ input = {{ repeat_delay = {ms} }} }})"));
}

pub fn set_animations(on: bool) {
    eval_lua(format!("hl.config({{ animations = {{ enabled = {on} }} }})"));
}

pub fn set_blur(on: bool) {
    eval_lua(format!(
        "hl.config({{ decoration = {{ blur = {{ enabled = {on} }} }} }})"
    ));
}

pub fn reload() {
    run(vec!["reload".into()]);
}

pub fn open_events() -> Option<UnixStream> {
    let s = UnixStream::connect(sock(".socket2.sock")?).ok()?;
    s.set_nonblocking(true).ok()?;
    Some(s)
}

impl Hypr {
    pub fn new() -> Self {
        let mut h = Hypr {
            ids: vec![],
            active: 1,
            active_name: "1".into(),
            buf: vec![],
        };
        h.refresh();
        h
    }

    /// Re-query state. Returns true if active workspace changed.
    pub fn refresh(&mut self) -> bool {
        let before = self.active;
        if let Some(t) = request("j/workspaces") {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) {
                if let Some(arr) = v.as_array() {
                    let mut ids: Vec<i32> = arr
                        .iter()
                        .filter_map(|w| w.get("id").and_then(|x| x.as_i64()))
                        .map(|x| x as i32)
                        .filter(|x| *x > 0)
                        .collect();
                    ids.sort_unstable();
                    self.ids = ids;
                }
            }
        }
        if let Some(t) = request("j/activeworkspace") {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) {
                if let Some(id) = v.get("id").and_then(|x| x.as_i64()) {
                    self.active = id as i32;
                }
                if let Some(n) = v.get("name").and_then(|x| x.as_str()) {
                    self.active_name = n.to_string();
                }
            }
        }
        before != self.active
    }

    /// Feed raw socket2 bytes. Returns (anything_changed, active_changed).
    pub fn feed(&mut self, data: &[u8]) -> (bool, bool) {
        self.buf.extend_from_slice(data);
        let mut relevant = false;
        while let Some(pos) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line);
            let name = line.split(">>").next().unwrap_or("");
            if matches!(
                name,
                "workspacev2"
                    | "workspace"
                    | "createworkspacev2"
                    | "destroyworkspacev2"
                    | "focusedmonv2"
                    | "moveworkspacev2"
            ) {
                relevant = true;
            }
        }
        if self.buf.len() > 65536 {
            self.buf.clear();
        }
        if relevant {
            let before_ids = self.ids.clone();
            let active_changed = self.refresh();
            (active_changed || before_ids != self.ids, active_changed)
        } else {
            (false, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_float_option, parse_option, persistent_rules_lua, workspace_focus_lua};

    #[test]
    fn workspace_switch_uses_the_lua_focus_dispatcher() {
        assert_eq!(
            workspace_focus_lua(3),
            "hl.dispatch(hl.dsp.focus({ workspace = 3 }))"
        );
    }

    #[test]
    fn persistent_workspace_rules_mark_the_kept_range_only() {
        let code = persistent_rules_lua(Some(3));
        assert!(code.contains("workspace = \"1\", persistent = true"));
        assert!(code.contains("workspace = \"3\", persistent = true"));
        assert!(code.contains("workspace = \"4\", persistent = false"));
        assert!(code.contains("workspace = \"10\", persistent = false"));
        let off = persistent_rules_lua(None);
        assert!(!off.contains("persistent = true"));
    }

    #[test]
    fn parses_hyprland_getoption_outputs() {
        assert_eq!(parse_option("int: 10\nset: true"), Some(10));
        assert_eq!(parse_option("bool: true\nset: false"), Some(1));
        assert_eq!(parse_option("bool: false\nset: true"), Some(0));
        assert_eq!(parse_option("css gap data: 3 3 3 3\nset: true"), Some(3));
        assert_eq!(parse_option("unknown"), None);
        assert_eq!(parse_float_option("float: 0.500000\nset: true"), Some(0.5));
    }
}
