//! Desktop entries, favorites, launching, icon lookup (theme PNG + SVG via icons.rs).
//! Idle launcher keeps only favorites in memory; the full index is loaded while searching.

use std::collections::HashMap;
use std::path::PathBuf;
use tiny_skia::Pixmap;
use crate::input::LineEdit;

#[derive(Clone, Debug)]
pub struct AppEntry {
    pub name: String,
    pub exec: String,
    pub icon: String,
    pub terminal: bool,
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn fav_path() -> PathBuf {
    PathBuf::from(format!("{}/.cache/quickshell_favorites.txt", home()))
}

pub fn load_favs() -> Vec<String> {
    std::fs::read_to_string(fav_path())
        .map(|t| {
            t.lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn save_favs(favs: &[String]) {
    let mut s = favs.join("\n");
    s.push('\n');
    let _ = std::fs::write(fav_path(), s);
}

fn app_dirs() -> Vec<String> {
    let h = home();
    vec![
        format!("{h}/.local/share/applications"),
        format!("{h}/.local/share/flatpak/exports/share/applications"),
        "/usr/local/share/applications".into(),
        "/usr/share/applications".into(),
        "/var/lib/flatpak/exports/share/applications".into(),
    ]
}

fn parse_desktop(text: &str) -> Option<AppEntry> {
    let (mut name, mut exec, mut icon) = (None, None, String::new());
    let (mut hidden, mut terminal, mut is_app) = (false, false, true);
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if in_entry {
                break;
            }
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(v) = line.strip_prefix("Name=") {
            if name.is_none() {
                name = Some(v.trim().to_string());
            }
        } else if let Some(v) = line.strip_prefix("Exec=") {
            if exec.is_none() {
                exec = Some(v.trim().to_string());
            }
        } else if let Some(v) = line.strip_prefix("Icon=") {
            if icon.is_empty() {
                icon = v.trim().to_string();
            }
        } else if line == "NoDisplay=true" || line == "Hidden=true" {
            hidden = true;
        } else if line == "Terminal=true" {
            terminal = true;
        } else if let Some(v) = line.strip_prefix("Type=") {
            is_app = v.trim() == "Application";
        }
    }
    if hidden || !is_app {
        return None;
    }
    let (name, exec) = (name?, exec?);
    if name.is_empty() || exec.is_empty() {
        return None;
    }
    Some(AppEntry {
        name,
        exec,
        icon,
        terminal,
    })
}

/// favs = Some(list): keep only those names. None: everything.
fn scan(favs: Option<&[String]>) -> Vec<AppEntry> {
    let mut seen: HashMap<String, ()> = HashMap::new();
    // Higher-priority dirs shadow lower-priority files with the same desktop ID
    // (so a user Hidden=true override masks the system entry).
    let mut ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out = Vec::new();
    for d in app_dirs() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("desktop") {
                continue;
            }
            let id = e.file_name().to_string_lossy().into_owned();
            if !ids.insert(id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            let Some(app) = parse_desktop(&text) else {
                continue;
            };
            if let Some(f) = favs {
                if !f.iter().any(|n| *n == app.name) {
                    continue;
                }
            }
            if seen.insert(app.name.clone(), ()).is_none() {
                out.push(app);
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn clean_exec(exec: &str) -> String {
    let mut out = String::new();
    let mut it = exec.chars().peekable();
    while let Some(c) = it.next() {
        if c == '%' {
            match it.peek() {
                Some('%') => {
                    out.push('%');
                    it.next();
                }
                Some(_) => {
                    it.next();
                }
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

pub fn launch(app: &AppEntry) {
    let cmd = clean_exec(&app.exec);
    if app.terminal {
        let term = std::env::var("TERMINAL").unwrap_or_else(|_| "xterm".into());
        crate::sys::run_detached(&format!("{term} -e {cmd}"));
    } else {
        crate::sys::run_detached(&cmd);
    }
}

// ---------------- icons ----------------

const ICON_PX: u32 = 48;

pub(crate) fn load_icon(icon: &str, theme: &str) -> Option<Pixmap> {
    if icon.is_empty() {
        return None;
    }
    let theme_path = crate::icons::theme_dir(theme);
    let path = crate::icons::find_icon(icon, &theme_path)?;
    let rgba = crate::icons::load_icon_file(&path, ICON_PX)?;
    let mut pm = Pixmap::new(ICON_PX, ICON_PX)?;
    for (d, s) in pm
        .data_mut()
        .chunks_exact_mut(4)
        .zip(rgba.chunks_exact(4))
    {
        let a = s[3] as u32;
        d[0] = ((s[0] as u32 * a + 127) / 255) as u8;
        d[1] = ((s[1] as u32 * a + 127) / 255) as u8;
        d[2] = ((s[2] as u32 * a + 127) / 255) as u8;
        d[3] = s[3];
    }
    Some(pm)
}

// ---------------- launcher state ----------------

pub const MAX_VISIBLE: usize = 7;

/// Icon load request for the background worker thread.
pub struct IconReq {
    pub gen: u64,
    pub icon: String,
    pub theme: String,
}

/// Loaded icon returned to the main loop.
pub struct AppIconMsg {
    pub gen: u64,
    pub icon: String,
    pub pixmap: Option<Pixmap>,
}

pub struct Launcher {
    pub query: String,
    pub favs: Vec<String>,
    all: Vec<AppEntry>,
    full: bool,
    pub results: Vec<AppEntry>,
    pub cur: usize,
    theme: String,
    pub edit: LineEdit,
    icons: HashMap<String, Option<Pixmap>>,
    gen: u64,
    pending: std::collections::HashSet<String>,
    icon_req: Option<std::sync::mpsc::Sender<IconReq>>,
}

impl Launcher {
    pub fn new() -> Self {
        Launcher {
            query: String::new(),
            favs: Vec::new(),
            all: Vec::new(),
            full: false,
            results: Vec::new(),
            cur: 0,
            theme: String::new(),
            edit: LineEdit::new(256),
            icons: HashMap::new(),
            gen: 0,
            pending: std::collections::HashSet::new(),
            icon_req: None,
        }
    }

    /// Load requests go to this worker instead of blocking the frame.
    pub fn set_icon_req(&mut self, tx: std::sync::mpsc::Sender<IconReq>) {
        self.icon_req = Some(tx);
    }

    pub fn open(&mut self, theme: &str) {
        self.query.clear();
        self.edit.reset();
        self.theme = theme.to_string();
        self.gen = self.gen.wrapping_add(1);
        self.icons = HashMap::new();
        self.pending.clear();
        self.favs = load_favs();
        self.all = scan(Some(&self.favs));
        self.full = false;
        self.rebuild();
    }

    pub fn close(&mut self) {
        self.query.clear();
        self.edit.reset();
        self.all = Vec::new();
        self.results = Vec::new();
        self.gen = self.gen.wrapping_add(1);
        self.icons = HashMap::new();
        self.pending.clear();
        self.full = false;
        self.cur = 0;
    }

    pub fn is_fav(&self, name: &str) -> bool {
        self.favs.iter().any(|f| f == name)
    }

    pub fn rebuild(&mut self) {
        let q = self.query.trim().to_lowercase();
        if q.is_empty() && self.full {
            self.all = scan(Some(&self.favs));
            self.full = false;
        } else if !q.is_empty() && !self.full {
            self.all = scan(None);
            self.full = true;
        }
        let mut favs: Vec<AppEntry> = Vec::new();
        let mut others: Vec<AppEntry> = Vec::new();
        for a in &self.all {
            if q.is_empty() || a.name.to_lowercase().contains(&q) {
                if self.is_fav(&a.name) {
                    favs.push(a.clone());
                } else {
                    others.push(a.clone());
                }
            }
        }
        favs.sort_by_key(|a| {
            self.favs
                .iter()
                .position(|f| *f == a.name)
                .unwrap_or(usize::MAX)
        });
        favs.extend(others);
        self.results = favs;
        self.cur = 0;
    }

    pub fn type_str(&mut self, s: &str) {
        self.edit.insert(&mut self.query, s);
        self.rebuild();
    }

    pub fn backspace(&mut self) {
        self.edit
            .handle(&mut self.query, smithay_client_toolkit::seat::keyboard::Keysym::BackSpace, None, false, false);
        self.rebuild();
    }

    /// Single-line editing key (arrows, selection, word delete, clipboard).
    /// Returns Some(changed), or None for keys the caller must handle.
    pub fn edit_key(
        &mut self,
        sym: smithay_client_toolkit::seat::keyboard::Keysym,
        utf8: Option<&str>,
        ctrl: bool,
        shift: bool,
    ) -> Option<bool> {
        let r = self.edit.handle(&mut self.query, sym, utf8, ctrl, shift);
        if let Some(true) = r {
            self.rebuild();
        }
        r
    }

    pub fn clear_query(&mut self) {
        self.query.clear();
        self.edit.reset();
        self.rebuild();
    }

    pub fn step(&mut self, delta: i32) {
        if self.results.is_empty() {
            return;
        }
        let n = self.results.len() as i32;
        self.cur = (self.cur as i32 + delta).clamp(0, n - 1) as usize;
    }

    pub fn toggle_fav_at(&mut self, idx: usize) {
        let Some(app) = self.results.get(idx) else {
            return;
        };
        let name = app.name.clone();
        if let Some(p) = self.favs.iter().position(|f| *f == name) {
            self.favs.remove(p);
        } else {
            self.favs.push(name);
        }
        save_favs(&self.favs);
        if !self.full {
            let favs = self.favs.clone();
            self.all.retain(|a| favs.iter().any(|f| *f == a.name));
        }
        let keep = self.query.clone();
        self.query = keep;
        self.rebuild();
    }

    pub fn first_visible(&self) -> usize {
        let n = self.results.len();
        if n <= MAX_VISIBLE {
            0
        } else {
            (self.cur as i32 - 3).clamp(0, (n - MAX_VISIBLE) as i32) as usize
        }
    }

    pub fn ensure_icons(&mut self) {
        let first = self.first_visible();
        let end = (first + MAX_VISIBLE).min(self.results.len());
        for i in first..end {
            let icon = self.results[i].icon.clone();
            if icon.is_empty() || self.icons.contains_key(&icon) || !self.pending.insert(icon.clone()) {
                continue;
            }
            if let Some(tx) = &self.icon_req {
                let _ = tx.send(IconReq {
                    gen: self.gen,
                    icon,
                    theme: self.theme.clone(),
                });
            }
        }
    }

    /// Accept a background-loaded icon if it still belongs to the open launcher session.
    pub fn on_icon(&mut self, msg: AppIconMsg) {
        if msg.gen != self.gen {
            return;
        }
        self.pending.remove(&msg.icon);
        self.icons.insert(msg.icon, msg.pixmap);
    }

    pub fn icon_for(&self, icon: &str) -> Option<&Pixmap> {
        self.icons.get(icon).and_then(|o| o.as_ref())
    }

    pub fn launch_current(&self) -> bool {
        if let Some(a) = self.results.get(self.cur) {
            launch(a);
            true
        } else {
            false
        }
    }
}

