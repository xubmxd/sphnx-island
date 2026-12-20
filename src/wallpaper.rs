//! Wallpaper picker model: categories (sub-folders), wallpapers, search, cover-flow position,
//! thumbnail cache. Scanning / thumbnailing / backend calls run in short-lived threads.
//!
//! Backend script (same one the quickshell config uses):
//!   ~/.config/hypr/scripts/wallpaper-backend.sh reindex_all | apply <path> | delete <path>

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use smithay_client_toolkit::seat::keyboard::Keysym;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Instant;
use tiny_skia::Pixmap;
use crate::input::LineEdit;

pub const THUMB_W: u32 = 320;
pub const THUMB_H: u32 = 196;
pub const MOVE_SECS: f32 = 0.4; // PathView highlightMoveDuration: 400

#[derive(Clone, Debug)]
pub struct Cat {
    pub path: String,
    pub name: String,
    pub sample: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WView {
    Categories,
    Wallpapers,
}

pub enum WallMsg {
    Cats(Vec<Cat>),
    Walls { cat: String, list: Vec<String> },
    Thumb(String, Option<Vec<u8>>),
    Reindexed,
    Applied,
    Deleted,
}

pub enum KeyRes {
    Ignored,
    Redraw,
    Close,
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn expand(p: &str) -> String {
    match p.strip_prefix('~') {
        Some(rest) => format!("{}{}", home(), rest),
        None => p.to_string(),
    }
}

fn is_image(name: &str) -> bool {
    let l = name.to_lowercase();
    !name.starts_with('.')
        && (l.ends_with(".jpg")
            || l.ends_with(".jpeg")
            || l.ends_with(".png")
            || l.ends_with(".webp"))
}

fn file_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// "prefix02" sorts before "prefix10": digit chunks compare numerically.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn chunks(s: &str) -> Vec<(bool, String)> {
        let mut out: Vec<(bool, String)> = Vec::new();
        for c in s.chars() {
            let d = c.is_ascii_digit();
            match out.last_mut() {
                Some((ld, t)) if *ld == d => t.push(c),
                _ => out.push((d, c.to_string())),
            }
        }
        out
    }
    let (ca, cb) = (chunks(a), chunks(b));
    for i in 0..ca.len().max(cb.len()) {
        let (x, y) = (ca.get(i), cb.get(i));
        match (x, y) {
            (Some((true, x)), Some((true, y))) => {
                let (nx, ny): (u128, u128) = (x.parse().unwrap_or(0), y.parse().unwrap_or(0));
                if nx != ny {
                    return nx.cmp(&ny);
                }
            }
            (Some((_, x)), Some((_, y))) => {
                if x != y {
                    return x.cmp(y);
                }
            }
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, None) => {}
        }
    }
    std::cmp::Ordering::Equal
}

fn display_name(raw: &str) -> String {
    match raw.to_lowercase().as_str() {
        "dinosaurs" => "Dinosaur".into(),
        "2d" => "2D".into(),
        _ => {
            let mut c = raw.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        }
    }
}

/// find -L <dir> -maxdepth 2 -type f -not -name '.*' (jpg/jpeg/png/webp)
fn collect_images(dir: &str, depth: u32, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(md) = std::fs::metadata(&p) else {
            continue;
        }; // follows symlinks
        let ps = p.to_string_lossy().to_string();
        if md.is_file() {
            if is_image(&name) {
                out.push(ps);
            }
        } else if md.is_dir() && depth > 1 && !name.starts_with('.') {
            collect_images(&ps, depth - 1, out);
        }
    }
}

fn spawn<F: FnOnce() + Send + 'static>(f: F) {
    let _ = std::thread::Builder::new().name("wall".into()).spawn(f);
}

pub fn scan_cats(tx: Sender<WallMsg>) {
    spawn(move || {
        let mut cats = Vec::new();
        for root in [crate::config::get().wallpaper_dir] {
            let root = expand(&root);
            let Ok(rd) = std::fs::read_dir(&root) else {
                continue;
            };
            let mut dirs: Vec<(String, String)> = rd
                .flatten()
                .filter(|e| {
                    std::fs::metadata(e.path())
                        .map(|m| m.is_dir())
                        .unwrap_or(false)
                })
                .map(|e| {
                    (
                        e.file_name().to_string_lossy().to_string(),
                        e.path().to_string_lossy().to_string(),
                    )
                })
                .collect();
            dirs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
            for (name, path) in dirs {
                // skip hidden directories such as .git
                if name.starts_with('.') {
                    continue;
                }
                let mut imgs = Vec::new();
                collect_images(&path, 2, &mut imgs);
                imgs.sort_by(|a, b| natural_cmp(a, b));
                cats.push(Cat {
                    path,
                    name: display_name(&name),
                    sample: imgs.into_iter().next().unwrap_or_default(),
                });
            }
        }
        let _ = tx.send(WallMsg::Cats(cats));
    });
}

pub fn scan_walls(tx: Sender<WallMsg>, cat: String) {
    spawn(move || {
        let mut list = Vec::new();
        collect_images(&cat, 2, &mut list);
        list.sort_by(|a, b| natural_cmp(a, b));
        let _ = tx.send(WallMsg::Walls { cat, list });
    });
}

fn run_backend(tx: Sender<WallMsg>, args: Vec<String>, done: fn() -> WallMsg) {
    spawn(move || {
        let script = format!("{}/.config/hypr/scripts/wallpaper-backend.sh", home());
        let _ = std::process::Command::new("bash")
            .arg(script)
            .args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        let _ = tx.send(done());
    });
}

fn decode_thumb(path: &str) -> Option<Vec<u8>> {
    // shared low-memory decoders (JPEG DCT scaling, streamed PNG): see thumb.rs
    crate::thumb::decode_cover(path, THUMB_W, THUMB_H)
}

pub struct Wallpaper {
    pub open: bool,
    pub view: WView,
    pub query: String,
    pub edit: LineEdit,
    pub cats: Vec<Cat>,
    pub walls: Vec<String>,
    shown: Vec<usize>,
    pub cat_name: String,
    pub cat_path: String,
    pub delete_prompt: Option<String>,
    // cover-flow
    target: i64,
    slide_from: f32,
    slide_t0: Instant,
    // thumbnails
    thumbs: HashMap<String, Pixmap>,
    pending: HashSet<String>,
    queue: VecDeque<String>,
    inflight: usize,
}

impl Wallpaper {
    pub fn new() -> Self {
        Wallpaper {
            open: false,
            view: WView::Categories,
            query: String::new(),
            edit: LineEdit::new(128),
            cats: Vec::new(),
            walls: Vec::new(),
            shown: Vec::new(),
            cat_name: String::new(),
            cat_path: String::new(),
            delete_prompt: None,
            target: 0,
            slide_from: 0.0,
            slide_t0: Instant::now(),
            thumbs: HashMap::new(),
            pending: HashSet::new(),
            queue: VecDeque::new(),
            inflight: 0,
        }
    }

    // ---------------- lifecycle ----------------

    pub fn open(&mut self, tx: &Sender<WallMsg>) {
        self.open = true;
        self.view = WView::Categories;
        self.query.clear();
        self.edit.reset();
        self.delete_prompt = None;
        self.rebuild();
        scan_cats(tx.clone());
        run_backend(tx.clone(), vec!["reindex_all".into()], || {
            WallMsg::Reindexed
        });
    }

    /// Free everything (lists, thumbnails, queue).
    pub fn close(&mut self) {
        self.open = false;
        self.cats = Vec::new();
        self.walls = Vec::new();
        self.shown = Vec::new();
        self.thumbs = HashMap::new();
        self.pending = HashSet::new();
        self.queue = VecDeque::new();
        self.query = String::new();
        self.edit.reset();
        self.delete_prompt = None;
        crate::sys::malloc_trim();
    }

    // ---------------- model ----------------

    fn rebuild(&mut self) {
        let q = self.query.to_lowercase();
        let q = q.trim();
        self.shown = match self.view {
            WView::Categories => (0..self.cats.len())
                .filter(|i| q.is_empty() || self.cats[*i].name.to_lowercase().contains(q))
                .collect(),
            WView::Wallpapers => (0..self.walls.len())
                .filter(|i| q.is_empty() || file_name(&self.walls[*i]).to_lowercase().contains(q))
                .collect(),
        };
        self.target = 0;
        self.slide_from = 0.0;
        self.slide_t0 = Instant::now() - std::time::Duration::from_secs(5);
    }

    pub fn count(&self) -> usize {
        self.shown.len()
    }

    /// Cover-flow wraps like PathView when there are at least 5 items.
    pub fn wraps(&self) -> bool {
        self.count() >= 5
    }

    pub fn picker_width(&self) -> f32 {
        let n = self.count();
        if n <= 1 {
            return 360.0;
        }
        let k = n.min(5) as f32;
        360.0 + (700.0 - 360.0) * (k - 1.0) / 4.0
    }

    pub fn current(&self) -> Option<usize> {
        self.index_of(self.target)
    }

    fn index_of(&self, k: i64) -> Option<usize> {
        let n = self.count() as i64;
        if n == 0 {
            return None;
        }
        if self.wraps() {
            Some(k.rem_euclid(n) as usize)
        } else if (0..n).contains(&k) {
            Some(k as usize)
        } else {
            None
        }
    }

    /// Animated cover-flow position (in item units, unwrapped).
    pub fn pos(&self) -> f32 {
        let t = (self.slide_t0.elapsed().as_secs_f32() / MOVE_SECS).clamp(0.0, 1.0);
        if t >= 1.0 {
            return self.target as f32;
        }
        // InOutQuad (QML PathView highlight move)
        let e = if t < 0.5 {
            2.0 * t * t
        } else {
            1.0 - (-2.0 * t + 2.0).powi(2) / 2.0
        };
        self.slide_from + (self.target as f32 - self.slide_from) * e
    }

    pub fn animating(&self) -> bool {
        self.open && self.slide_t0.elapsed().as_secs_f32() < MOVE_SECS
    }

    /// Item at unwrapped slot `k` -> (index into shown list)
    pub fn item_at(&self, k: i64) -> Option<usize> {
        self.index_of(k)
    }

    pub fn item_title(&self, i: usize) -> String {
        match self.view {
            WView::Categories => self.cats[self.shown[i]].name.clone(),
            WView::Wallpapers => file_name(&self.walls[self.shown[i]]).to_string(),
        }
    }

    fn thumb_path(&self, i: usize) -> Option<String> {
        let p = match self.view {
            WView::Categories => self.cats[*self.shown.get(i)?].sample.clone(),
            WView::Wallpapers => self.walls[*self.shown.get(i)?].clone(),
        };
        if p.is_empty() {
            None
        } else {
            Some(p)
        }
    }

    pub fn thumb(&self, i: usize) -> Option<&Pixmap> {
        let p = self.thumb_path(i)?;
        self.thumbs.get(&p)
    }

    pub fn step(&mut self, delta: i64, tx: &Sender<WallMsg>) {
        let n = self.count() as i64;
        if n == 0 {
            return;
        }
        let new = if self.wraps() {
            self.target + delta
        } else {
            (self.target + delta).clamp(0, n - 1)
        };
        if new == self.target {
            return;
        }
        self.slide_from = self.pos();
        self.slide_t0 = Instant::now();
        self.target = new;
        self.want_thumbs(tx);
    }

    // ---------------- thumbnails ----------------

    /// Request thumbs for the visible window, drop the rest.
    pub fn want_thumbs(&mut self, tx: &Sender<WallMsg>) {
        let mut keep: HashSet<String> = HashSet::new();
        let mut order: Vec<String> = Vec::new();
        for d in [0i64, 1, -1, 2, -2, 3, -3] {
            if let Some(i) = self.index_of(self.target + d) {
                if let Some(p) = self.thumb_path(i) {
                    if keep.insert(p.clone()) {
                        order.push(p);
                    }
                }
            }
        }
        self.thumbs.retain(|k, _| keep.contains(k));
        self.queue.retain(|k| keep.contains(k));
        for p in order {
            if !self.thumbs.contains_key(&p) && self.pending.insert(p.clone()) {
                self.queue.push_back(p);
            }
        }
        self.pump(tx);
    }

    fn pump(&mut self, tx: &Sender<WallMsg>) {
        while self.inflight < 2 {
            let Some(p) = self.queue.pop_front() else {
                break;
            };
            self.inflight += 1;
            let tx2 = tx.clone();
            spawn(move || {
                let data = decode_thumb(&p);
                let _ = tx2.send(WallMsg::Thumb(p, data));
            });
        }
    }

    // ---------------- messages ----------------

    /// Returns true when the picker needs a redraw.
    pub fn on_msg(&mut self, m: WallMsg, tx: &Sender<WallMsg>) -> bool {
        match m {
            WallMsg::Thumb(path, data) => {
                self.inflight = self.inflight.saturating_sub(1);
                self.pending.remove(&path);
                if self.open {
                    if let Some(d) = data {
                        if d.len() == (THUMB_W * THUMB_H * 4) as usize {
                            if let Some(mut pm) = Pixmap::new(THUMB_W, THUMB_H) {
                                for (dst, s) in
                                    pm.data_mut().chunks_exact_mut(4).zip(d.chunks_exact(4))
                                {
                                    let a = s[3] as u32;
                                    dst[0] = ((s[0] as u32 * a + 127) / 255) as u8;
                                    dst[1] = ((s[1] as u32 * a + 127) / 255) as u8;
                                    dst[2] = ((s[2] as u32 * a + 127) / 255) as u8;
                                    dst[3] = s[3];
                                }
                                self.thumbs.insert(path, pm);
                            }
                        }
                    }
                }
                self.pump(tx);
                self.open
            }
            _ if !self.open => false,
            WallMsg::Cats(c) => {
                self.cats = c;
                if self.view == WView::Categories {
                    self.rebuild();
                    self.want_thumbs(tx);
                }
                true
            }
            WallMsg::Walls { cat, list } => {
                if self.view == WView::Wallpapers && cat == self.cat_path {
                    self.walls = list;
                    self.rebuild();
                    self.want_thumbs(tx);
                }
                true
            }
            WallMsg::Reindexed => {
                scan_cats(tx.clone());
                if self.view == WView::Wallpapers {
                    scan_walls(tx.clone(), self.cat_path.clone());
                }
                false
            }
            WallMsg::Applied => false,
            WallMsg::Deleted => {
                if self.view == WView::Wallpapers {
                    scan_walls(tx.clone(), self.cat_path.clone());
                }
                scan_cats(tx.clone());
                false
            }
        }
    }

    // ---------------- actions ----------------

    pub fn activate(&mut self, tx: &Sender<WallMsg>) {
        let Some(i) = self.current() else { return };
        match self.view {
            WView::Categories => {
                let c = self.cats[self.shown[i]].clone();
                self.view = WView::Wallpapers;
                self.cat_name = c.name;
                self.cat_path = c.path.clone();
                self.query.clear();
                self.edit.reset();
                self.walls = Vec::new();
                self.thumbs = HashMap::new();
                self.rebuild();
                scan_walls(tx.clone(), c.path);
            }
            WView::Wallpapers => {
                let p = self.walls[self.shown[i]].clone();
                run_backend(tx.clone(), vec!["apply".into(), p], || WallMsg::Applied);
            }
        }
    }

    pub fn back(&mut self, tx: &Sender<WallMsg>) {
        self.view = WView::Categories;
        self.query.clear();
        self.edit.reset();
        self.walls = Vec::new();
        self.thumbs = HashMap::new();
        self.rebuild();
        self.want_thumbs(tx);
    }

    /// Click on the card at slot offset `d` from the current one.
    pub fn click_offset(&mut self, d: i64, tx: &Sender<WallMsg>) {
        if d == 0 {
            self.activate(tx);
        } else {
            self.step(d, tx);
        }
    }

    pub fn handle_key(
        &mut self,
        sym: Keysym,
        utf8: Option<&str>,
        shift: bool,
        ctrl: bool,
        tx: &Sender<WallMsg>,
    ) -> KeyRes {
        if let Some(path) = self.delete_prompt.clone() {
            match sym {
                Keysym::Escape => self.delete_prompt = None,
                Keysym::Return | Keysym::KP_Enter => {
                    run_backend(tx.clone(), vec!["delete".into(), path], || WallMsg::Deleted);
                    self.delete_prompt = None;
                }
                _ => return KeyRes::Ignored,
            }
            return KeyRes::Redraw;
        }
        match sym {
            Keysym::Delete if shift && self.view == WView::Wallpapers => {
                if let Some(i) = self.current() {
                    self.delete_prompt = Some(self.walls[self.shown[i]].clone());
                }
            }
            Keysym::Down | Keysym::Tab => self.step(1, tx),
            Keysym::Up | Keysym::ISO_Left_Tab => self.step(-1, tx),
            Keysym::Right if self.query.is_empty() => self.step(1, tx),
            Keysym::Left if self.query.is_empty() => self.step(-1, tx),
            Keysym::Return | Keysym::KP_Enter => self.activate(tx),
            Keysym::Escape => {
                // QML: Esc first clears a search query, then leaves the category, then closes
                if !self.query.is_empty() {
                    self.query.clear();
                    self.edit.reset();
                    self.rebuild();
                    self.want_thumbs(tx);
                } else if self.view == WView::Wallpapers {
                    self.back(tx);
                } else {
                    return KeyRes::Close;
                }
            }
            _ => match self.edit.handle(&mut self.query, sym, utf8, ctrl, shift) {
                Some(changed) => {
                    if changed {
                        self.rebuild();
                        self.want_thumbs(tx);
                    }
                }
                None => return KeyRes::Ignored,
            },
        }
        KeyRes::Redraw
    }
}

impl Wallpaper {
    /// Unwrapped slot of the selected item (for click offsets / borders).
    pub fn target_k(&self) -> i64 {
        self.target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chan() -> Sender<WallMsg> {
        let (tx, rx) = smithay_client_toolkit::reexports::calloop::channel::channel();
        std::mem::forget(rx); // keep the sender usable; nothing reads these messages
        tx
    }

    #[test]
    fn escape_clears_the_query_before_leaving_or_closing() {
        let tx = chan();
        let mut w = Wallpaper::new();
        w.open = true;
        w.query = "ani".into();
        assert!(matches!(
            w.handle_key(Keysym::Escape, None, false, false, &tx),
            KeyRes::Redraw
        ));
        assert!(w.query.is_empty(), "first Esc clears the search");
        assert_eq!(w.view, WView::Categories);
        assert!(matches!(
            w.handle_key(Keysym::Escape, None, false, false, &tx),
            KeyRes::Close
        ));
    }

    #[test]
    fn escape_returns_to_categories_before_closing() {
        let tx = chan();
        let mut w = Wallpaper::new();
        w.open = true;
        w.view = WView::Wallpapers;
        assert!(matches!(
            w.handle_key(Keysym::Escape, None, false, false, &tx),
            KeyRes::Redraw
        ));
        assert_eq!(w.view, WView::Categories);
        assert!(matches!(
            w.handle_key(Keysym::Escape, None, false, false, &tx),
            KeyRes::Close
        ));
    }

    #[test]
    fn width_follows_the_visible_count() {
        let mut w = Wallpaper::new();
        assert_eq!(w.picker_width(), 360.0);
        for n in 2..=5 {
            w.shown = (0..n).collect();
            assert_eq!(w.picker_width(), 360.0 + 340.0 * (n as f32 - 1.0) / 4.0);
        }
        w.shown = (0..9).collect();
        assert_eq!(
            w.picker_width(),
            700.0,
            "five visible cards already fill the max"
        );
    }
}
