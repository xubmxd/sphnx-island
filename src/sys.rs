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
