//! Small system helpers: detached commands, volume (wpctl + pactl events), brightness (sysfs).

use std::io::Read;
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStdout, Command, Stdio};

/// Run a shell command fully detached (setsid -f), returns immediately.
pub fn run_detached(cmd: &str) {
    let _ = Command::new("sh")
        .arg("-c")
        .arg(format!("setsid -f {cmd} >/dev/null 2>&1"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// (volume 0..1+, muted)
pub fn read_volume() -> Option<(f32, bool)> {
    let out = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let v: f32 = s.split_whitespace().nth(1)?.parse().ok()?;
    Some((v, s.contains("[MUTED]")))
}

pub fn toggle_mute() {
    run_detached("wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle");
}

pub fn volume_step(delta_percent: i32) {
    let arg = if delta_percent >= 0 {
        format!("{}%+", delta_percent)
    } else {
        format!("{}%-", -delta_percent)
    };
    run_detached(&format!(
        "wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ {arg}"
    ));
}

/// `pactl subscribe` as an event source. Returns the child and its (nonblocking) stdout.
pub fn spawn_pactl_subscribe() -> Option<(Child, ChildStdout)> {
    let mut child = Command::new("pactl")
        .arg("subscribe")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    unsafe {
        let fd = out.as_raw_fd();
        let fl = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK);
    }
    Some((child, out))
}

/// Drain whatever is readable. Returns (still_open, saw_sink_event).
pub fn drain_pactl(out: &mut ChildStdout, carry: &mut String) -> (bool, bool) {
    let mut buf = [0u8; 2048];
    let mut sink_event = false;
    loop {
        match out.read(&mut buf) {
            Ok(0) => return (false, sink_event),
            Ok(n) => {
                carry.push_str(&String::from_utf8_lossy(&buf[..n]));
                while let Some(p) = carry.find('\n') {
                    let line: String = carry.drain(..=p).collect();
                    if line.contains(" on sink #") || line.contains(" on server") {
                        sink_event = true;
                    }
                }
                if carry.len() > 8192 {
                    carry.clear();
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return (true, sink_event),
            Err(_) => return (false, sink_event),
        }
    }
}

/// Backlight as 0..1, or None when there is no backlight device.
pub fn read_brightness() -> Option<f32> {
    let rd = std::fs::read_dir("/sys/class/backlight").ok()?;
    for e in rd.flatten() {
        let p = e.path();
        let cur: f32 = std::fs::read_to_string(p.join("brightness"))
            .ok()?
            .trim()
            .parse()
            .ok()?;
        let max: f32 = std::fs::read_to_string(p.join("max_brightness"))
            .ok()?
            .trim()
            .parse()
            .ok()?;
        if max > 0.0 {
            return Some((cur / max).clamp(0.0, 1.0));
        }
    }
    None
}

/// GTK dark preference (`prefer-dark` color scheme), or None when gsettings/schema is missing.
pub fn read_gtk_dark() -> Option<bool> {
    let out = Command::new("gsettings")
        .args([
            "get",
            "org.gnome.desktop.interface",
            "color-scheme",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    if s.trim().is_empty() {
        return None;
    }
    Some(s.contains("prefer-dark"))
}

pub fn set_gtk_dark(dark: bool) {
    let scheme = if dark { "prefer-dark" } else { "default" };
    run_detached(&format!(
        "gsettings set org.gnome.desktop.interface color-scheme {scheme}"
    ));
}

/// Cursor size slider range in pixels.
pub const CURSOR_MIN: f32 = 16.0;
pub const CURSOR_MAX: f32 = 48.0;

pub fn read_cursor_theme() -> String {
    let out = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "cursor-theme"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok();
    out.map(|o| {
        String::from_utf8_lossy(&o.stdout)
            .trim()
            .trim_matches('\'')
            .trim_matches('"')
            .to_string()
    })
    .filter(|s| !s.is_empty())
    .unwrap_or_else(|| "default".to_string())
}

pub fn read_cursor_size() -> Option<f32> {
    let out = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "cursor-size"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f32>()
        .ok()
        .map(|v| v.clamp(CURSOR_MIN, CURSOR_MAX))
}

fn cursor_theme_arg(theme: &str) -> String {
    let theme = theme.replace('\'', "");
    if theme.is_empty() {
        "default".to_string()
    } else {
        theme
    }
}

/// Cursor themes installed in user or system icon directories (those with a `cursors/` folder).
pub fn list_cursor_themes() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        format!("{home}/.icons"),
        format!("{home}/.local/share/icons"),
        "/usr/share/icons".to_string(),
        "/usr/local/share/icons".to_string(),
    ];
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() || !p.join("cursors").is_dir() {
                continue;
            }
            let Some(name) = e.file_name().into_string().ok() else {
                continue;
            };
            if !name.starts_with('.') && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    out
}

pub fn set_cursor_size(px: i32, theme: &str) {
    let px = px.clamp(CURSOR_MIN as i32, CURSOR_MAX as i32);
    run_detached(&format!(
        "gsettings set org.gnome.desktop.interface cursor-size {px}"
    ));
    let theme = cursor_theme_arg(theme);
    run_detached(&format!("hyprctl setcursor '{theme}' {px}"));
}

pub fn set_cursor_theme(theme: &str, px: i32) {
    let px = px.clamp(CURSOR_MIN as i32, CURSOR_MAX as i32);
    let theme = cursor_theme_arg(theme);
    run_detached(&format!(
        "gsettings set org.gnome.desktop.interface cursor-theme '{theme}'"
    ));
    run_detached(&format!("hyprctl setcursor '{theme}' {px}"));
}


fn read_gsettings_string(schema: &str, key: &str) -> Option<String> {
    let out = Command::new("gsettings")
        .args(["get", schema, key])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout)
        .trim()
        .trim_matches('\'')
        .trim_matches('"')
        .to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub fn read_icon_theme() -> String {
    read_gsettings_string("org.gnome.desktop.interface", "icon-theme")
        .unwrap_or_else(|| "Adwaita".to_string())
}

pub fn read_gtk_theme() -> String {
    read_gsettings_string("org.gnome.desktop.interface", "gtk-theme")
        .unwrap_or_else(|| "Adwaita".to_string())
}

pub fn set_icon_theme(theme: &str) {
    let theme = theme.replace('\'', "");
    run_detached(&format!(
        "gsettings set org.gnome.desktop.interface icon-theme '{theme}'"
    ));
}

pub fn set_gtk_theme(theme: &str) {
    let theme = theme.replace('\'', "");
    run_detached(&format!(
        "gsettings set org.gnome.desktop.interface gtk-theme '{theme}'"
    ));
}

/// Icon themes installed in user or system icon directories. Cursor-only themes (only `cursors/`)
/// are excluded; normal icon themes carry `index.theme` plus icon size/category folders.
pub fn list_icon_themes() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        format!("{home}/.icons"),
        format!("{home}/.local/share/icons"),
        "/usr/share/icons".to_string(),
        "/usr/local/share/icons".to_string(),
    ];
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() || !p.join("index.theme").is_file() {
                continue;
            }
            let has_icons = std::fs::read_dir(&p)
                .map(|rd| {
                    rd.flatten().any(|c| {
                        c.path().is_dir() && c.file_name().to_string_lossy() != "cursors"
                    })
                })
                .unwrap_or(false);
            if !has_icons {
                continue;
            }
            let Some(name) = e.file_name().into_string().ok() else {
                continue;
            };
            if !name.starts_with('.') && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    out
}

/// GTK themes installed in user or system theme directories (those with a gtk-2.0/3.0/4.0 dir).
pub fn list_gtk_themes() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        format!("{home}/.themes"),
        format!("{home}/.local/share/themes"),
        "/usr/share/themes".to_string(),
        "/usr/local/share/themes".to_string(),
    ];
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            if !["gtk-2.0", "gtk-3.0", "gtk-4.0"].iter().any(|d| p.join(d).is_dir()) {
                continue;
            }
            let Some(name) = e.file_name().into_string().ok() else {
                continue;
            };
            if !name.starts_with('.') && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    out
}


pub const APP_BROWSER: u8 = 0;
pub const APP_FILE_MANAGER: u8 = 1;
pub const APP_TERMINAL: u8 = 2;
pub const APP_IMAGE_VIEWER: u8 = 3;

fn parse_desktop_entry(path: &std::path::Path) -> Option<(String, String, String, String)> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name: Option<String> = None;
    let mut categories = String::new();
    let mut mimes = String::new();
    let mut exec = String::new();
    let mut hidden = false;
    for line in text.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_entry = l == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(v) = l.strip_prefix("Name=") {
            name.get_or_insert_with(|| v.trim().to_string());
        } else if let Some(v) = l.strip_prefix("Categories=") {
            categories = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("MimeType=") {
            mimes = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("Exec=") {
            exec = v.trim().to_string();
        } else if l == "NoDisplay=true" || l == "Hidden=true" {
            hidden = true;
        }
    }
    if hidden {
        return None;
    }
    let name = name?;
    let id = path.file_name()?.to_str()?.to_string();
    Some((name, id, categories, format!("{exec}\n{mimes}")))
}

fn desktop_matches_kind(kind: u8, categories: &str, extra: &str) -> bool {
    let has = |cat: &str| categories.split(';').any(|c| c.trim() == cat);
    match kind {
        APP_BROWSER => has("WebBrowser"),
        APP_FILE_MANAGER => has("FileManager"),
        APP_TERMINAL => has("TerminalEmulator"),
        APP_IMAGE_VIEWER => {
            has("ImageViewer") || (has("Graphics") && !has("WebBrowser"))
        }
        _ => false,
    }
}

/// Installed applications for one of the default-app pickers (user overrides win over system).
pub fn list_default_apps(kind: u8) -> Vec<(String, String)> {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        format!("{home}/.local/share/applications"),
        "/usr/share/applications".to_string(),
        "/usr/local/share/applications".to_string(),
    ];
    let mut out: Vec<(String, String)> = Vec::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("desktop") {
                continue;
            }
            if let Some((name, id, cats, extra)) = parse_desktop_entry(&p) {
                if desktop_matches_kind(kind, &cats, &extra)
                    && !out.iter().any(|(_, existing)| *existing == id)
                {
                    out.push((name, id));
                }
            }
        }
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

fn desktop_exec(id: &str) -> Option<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    for dir in [
        format!("{home}/.local/share/applications"),
        "/usr/share/applications".to_string(),
        "/usr/local/share/applications".to_string(),
    ] {
        let p = std::path::Path::new(&dir).join(id);
        if let Some((_, _, _, extra)) = parse_desktop_entry(&p) {
            let exec = extra.lines().next().unwrap_or("").trim();
            if !exec.is_empty() {
                return Some(exec.split_whitespace().next().unwrap_or(exec).to_string());
            }
        }
    }
    None
}

pub fn read_default_app(kind: u8) -> String {
    match kind {
        APP_BROWSER => {
            let out = Command::new("xdg-settings")
                .args(["get", "default-web-browser"])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok();
            out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_default()
        }
        APP_FILE_MANAGER => command_output("xdg-mime", &["query", "default", "inode/directory"])
            .unwrap_or_default(),
        APP_TERMINAL => {
            let cur = read_gsettings_string(
                "org.gnome.desktop.default-applications.terminal",
                "exec",
            )
            .unwrap_or_else(|| "xdg-terminal-exec".to_string());
            for (name, id) in list_default_apps(APP_TERMINAL) {
                if desktop_exec(&id).as_deref() == Some(cur.as_str()) {
                    return id;
                }
                let _ = name;
            }
            cur
        }
        APP_IMAGE_VIEWER => command_output("xdg-mime", &["query", "default", "image/png"])
            .unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn set_default_app(kind: u8, desktop_id: &str) {
    let id = desktop_id.replace('\'', "");
    match kind {
        APP_BROWSER => {
            run_detached(&format!("xdg-settings set default-web-browser '{id}'"));
            for scheme in ["x-scheme-handler/http", "x-scheme-handler/https"] {
                run_detached(&format!("xdg-mime default '{id}' {scheme}"));
            }
        }
        APP_FILE_MANAGER => {
            run_detached(&format!("xdg-mime default '{id}' inode/directory"));
        }
        APP_TERMINAL => {
            if let Some(cmd) = desktop_exec(&id) {
                let cmd = cmd.replace('\'', "");
                run_detached(&format!(
                    "gsettings set org.gnome.desktop.default-applications.terminal exec '{cmd}'"
                ));
                run_detached("gsettings set org.gnome.desktop.default-applications.terminal exec-arg '--'");
            }
        }
        APP_IMAGE_VIEWER => {
            for mime in [
                "image/png",
                "image/jpeg",
                "image/webp",
                "image/gif",
                "image/bmp",
            ] {
                run_detached(&format!("xdg-mime default '{id}' {mime}"));
            }
        }
        _ => {}
    }
}

pub fn read_timezone() -> String {
    command_output("timedatectl", &["show", "-p", "Timezone", "--value"])
        .unwrap_or_else(|| "unknown".to_string())
}

pub fn read_ntp() -> bool {
    command_output("timedatectl", &["show", "-p", "NTP", "--value"])
        .map(|s| s.trim() == "yes")
        .unwrap_or(false)
}

pub fn set_ntp(on: bool) {
    let arg = if on { "true" } else { "false" };
    run_detached(&format!("pkexec timedatectl set-ntp {arg}"));
}

fn foot_ini_path() -> Option<std::path::PathBuf> {
    let base = match std::env::var("XDG_CONFIG_HOME") {
        Ok(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => std::path::PathBuf::from(std::env::var("HOME").ok()?).join(".config"),
    };
    Some(base.join("foot/foot.ini"))
}

fn edit_foot_theme(text: &str, alpha: &str, blur: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut section = String::new();
    for line in text.split_inclusive('\n') {
        let (content, nl) = match line.strip_suffix('\n') {
            Some(c) => (c, "\n"),
            None => (line, ""),
        };
        let trimmed = content.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].trim().to_string();
            out.push_str(content);
            out.push_str(nl);
            continue;
        }
        let target = section == "colors-dark" || section == "colors";
        if target && (trimmed.starts_with("alpha=") || trimmed.starts_with("alpha =")) {
            out.push_str(&format!("alpha={alpha}{nl}"));
        } else if target && (trimmed.starts_with("blur=") || trimmed.starts_with("blur =")) {
            out.push_str(&format!("blur={blur}{nl}"));
        } else {
            out.push_str(content);
            out.push_str(nl);
        }
    }
    out
}

/// Power saver adjusts foot's configured background alpha: 0.95 solid with blur off, and restores
/// the original file (via a backup) when the mode is turned off. Existing foot processes only
/// pick this up on their next start, since foot does not reload its config live.
pub fn set_foot_power_saver(on: bool) {
    let Some(path) = foot_ini_path() else {
        return;
    };
    if !path.exists() {
        return;
    }
    let backup = path.with_extension("ini.island-powersaver.bak");
    if on {
        if !backup.exists() {
            if let Ok(orig) = std::fs::read(&path) {
                let _ = std::fs::write(&backup, orig);
            }
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            let edited = edit_foot_theme(&text, "0.95", "no");
            if edited != text {
                let tmp = path.with_extension("ini.tmp");
                if std::fs::write(&tmp, edited).is_ok() {
                    let _ = std::fs::rename(&tmp, &path);
                }
            }
        }
    } else if backup.exists() {
        if let Ok(orig) = std::fs::read(&backup) {
            if std::fs::write(&path, orig).is_ok() {
                let _ = std::fs::remove_file(&backup);
            }
        }
    } else if let Ok(text) = std::fs::read_to_string(&path) {
        let edited = edit_foot_theme(&text, "0.8", "yes");
        if edited != text {
            let tmp = path.with_extension("ini.tmp");
            if std::fs::write(&tmp, edited).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    }
}


#[derive(Default, Clone)]
pub struct SysInfo {
    pub host: String,
    pub kernel: String,
    pub hyprland: String,
    pub ips: String,
    pub uptime: String,
    pub deps: Vec<(String, bool)>,
}

fn command_output(prog: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn format_uptime(secs: u64) -> String {
    let d = secs / 86400;
    let h = (secs % 86400) / 3600;
    let m = (secs % 3600) / 60;
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

fn tool_available(name: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let mut paths: Vec<std::path::PathBuf> = std::env::var("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Ok(home) = std::env::var("HOME") {
        paths.push(std::path::PathBuf::from(home).join(".local/bin"));
    }
    for dir in paths {
        let p = dir.join(name);
        if let Ok(md) = std::fs::metadata(&p) {
            if md.is_file() && (md.permissions().mode() & 0o111 != 0) {
                return true;
            }
        }
    }
    false
}

pub fn collect_sys_info() -> SysInfo {
    let host = std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "unknown".to_string());
    let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".to_string());
    let hyprland = command_output("hyprctl", &["version"])
        .and_then(|s| {
            let line = s.lines().next().unwrap_or("").to_string();
            let mut it = line.split_whitespace();
            match (it.next(), it.next()) {
                (Some("Hyprland"), Some(v)) => Some(format!("Hyprland {v}")),
                _ => Some(line).filter(|l| !l.is_empty()),
            }
        })
        .unwrap_or_else(|| "not running".to_string());
    let ips = command_output("hostname", &["-I"]).unwrap_or_default();
    let uptime = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
        .map(|s| format_uptime(s as u64))
        .unwrap_or_else(|| "unknown".to_string());
    let deps = crate::config::DEP_TOOLS
        .iter()
        .map(|t| (t.to_string(), tool_available(t)))
        .collect();
    SysInfo {
        host,
        kernel,
        hyprland,
        ips,
        uptime,
        deps,
    }
}

/// Return freed heap pages to the OS (glibc). Cheap; used after big transient buffers.
pub fn malloc_trim() {
    unsafe {
        libc::malloc_trim(0);
    }
}

/// glibc tuning: big buffers go to mmap (returned immediately on free), few arenas, eager trim.
/// Values are the M_* constants from <malloc.h>: TRIM_THRESHOLD=-1, MMAP_THRESHOLD=-3, ARENA_MAX=-8.
pub fn tune_malloc() {
    unsafe {
        libc::mallopt(-3, 128 * 1024);
        libc::mallopt(-1, 256 * 1024);
        libc::mallopt(-8, 2);
    }
}

/// Wayland clipboard through wl-clipboard (no data-device protocol code in the shell).
pub fn clipboard_set(text: &str) -> bool {
    use std::io::Write;
    let Ok(mut child) = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut si) = child.stdin.take() {
        let _ = si.write_all(text.as_bytes());
    }
    let _ = child.wait();
    true
}

pub fn clipboard_get() -> Option<String> {
    let out = Command::new("wl-paste")
        .args(["--no-newline", "--type", "text/plain"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::edit_foot_theme;

    #[test]
    fn foot_theme_edit_only_touches_colors_dark() {
        let src = "[main]\nfont=Terminess\n\n[colors-dark]\nalpha=0.8\nblur=yes\nforeground=cccccc\n";
        let out = edit_foot_theme(src, "0.95", "no");
        assert!(out.contains("[colors-dark]\nalpha=0.95\nblur=no\nforeground=cccccc"));
        assert!(out.contains("[main]\nfont=Terminess"));
    }
}
