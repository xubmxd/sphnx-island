//! GIF picker model (QML `GifPicker.qml`): ~/Pictures/gifs, search, cover-flow, live playback of the
//! current GIF, delete prompt, apply through the same backend script as the wallpaper picker.
//!
//! RAM: GIFs are never loaded whole. Non-current cards show a cached first-frame thumbnail (max 7);
//! only the current GIF plays, decoded frame by frame in one worker thread and scaled to
//! thumbnail size, so memory stays at a few frames regardless of the GIF size.

use crate::wallpaper::{KeyRes, MOVE_SECS, THUMB_H, THUMB_W};
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use smithay_client_toolkit::seat::keyboard::Keysym;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender as StdSender};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use crate::input::LineEdit;

pub const PICKER_W: f32 = 800.0;
pub const PICKER_H: f32 = 280.0;

pub enum GifMsg {
    Files(Vec<String>),
    Thumb(String, Option<Vec<u8>>),
    Frame(String, Vec<u8>),
}

enum PlayerCmd {
    Play(String),
    Quit,
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn root() -> String {
    crate::config::expand(&crate::config::get().gif_dir)
}

fn file_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

fn spawn<F: FnOnce() + Send + 'static>(f: F) {
    let _ = std::thread::Builder::new().name("gif".into()).spawn(f);
}

fn collect_gifs(dir: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(md) = std::fs::metadata(&p) else {
            continue;
        };
        let ps = p.to_string_lossy().to_string();
        if md.is_dir() {
            collect_gifs(&ps, out);
        } else if md.is_file() && ps.to_lowercase().ends_with(".gif") {
            out.push(ps);
        }
    }
}

/// Keep the collection named gif01.gif, gif02.gif ... (oldest first), like the QML re-indexer.
/// Temporary names prevent collisions.
fn reindex() {
    let dir = root();
    let _ = std::fs::create_dir_all(&dir);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = rd
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            e.path().is_file() && n.ends_with(".gif")
        })
        .map(|e| {
            (
                e.metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH),
                e.path(),
            )
        })
        .collect();
    files.sort();
    let pid = std::process::id();
    let mut tmps = Vec::new();
    for (i, (_, p)) in files.iter().enumerate() {
        let tmp =
            std::path::Path::new(&dir).join(format!(".gif_reindex_tmp_{pid}_{:04}.gif", i + 1));
        if std::fs::rename(p, &tmp).is_ok() {
            tmps.push(tmp);
        }
    }
    for (i, tmp) in tmps.iter().enumerate() {
        let _ = std::fs::rename(
            tmp,
            std::path::Path::new(&dir).join(format!("gif{:02}.gif", i + 1)),
        );
    }
}

fn scan() -> Vec<String> {
    let mut v = Vec::new();
    collect_gifs(&root(), &mut v);
    v.retain(|p| !file_name(p).starts_with('.'));
    v.sort();
    v
}

fn player_loop(tx: Sender<GifMsg>, rx: Receiver<PlayerCmd>) {
    use image::imageops::FilterType;
    use image::{AnimationDecoder, DynamicImage};
    let mut cur: Option<String> = None;
    'outer: loop {
        let path = match cur.clone() {
            Some(p) => p,
            None => match rx.recv() {
                Ok(PlayerCmd::Play(p)) => p,
                Ok(PlayerCmd::Quit) | Err(_) => return,
            },
        };
        cur = Some(path.clone());
        let Ok(file) = std::fs::File::open(&path) else {
            cur = None;
            continue;
        };
        let Ok(dec) = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(file)) else {
            cur = None;
            continue;
        };
        let mut count = 0u32;
        for frame in dec.into_frames() {
            let Ok(frame) = frame else {
                cur = None;
                continue 'outer;
            };
            count += 1;
            let (n, d) = frame.delay().numer_denom_ms();
            let delay = if d == 0 { 100 } else { (n / d).max(20) };
            let bytes = DynamicImage::ImageRgba8(frame.into_buffer())
                .resize_to_fill(THUMB_W, THUMB_H, FilterType::Triangle)
                .to_rgba8()
                .into_raw();
            if tx.send(GifMsg::Frame(path.clone(), bytes)).is_err() {
                return;
            }
            match rx.recv_timeout(Duration::from_millis(delay as u64)) {
                Ok(PlayerCmd::Play(p)) => {
                    cur = Some(p);
                    continue 'outer;
                }
                Ok(PlayerCmd::Quit) => return,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        if count <= 1 {
            // still image: nothing to loop, wait for the next command
            match rx.recv() {
                Ok(PlayerCmd::Play(p)) => cur = Some(p),
                Ok(PlayerCmd::Quit) | Err(_) => return,
            }
        }
        // animation ended: loop (reopen the same file)
    }
}

pub struct GifPicker {
    pub open: bool,
    pub query: String,
    pub edit: LineEdit,
    pub search_active: bool,
    /// typing goes to the search field
    pub search_focus: bool,
    pub delete_prompt: Option<String>,
    files: Vec<String>,
    shown: Vec<usize>,
    target: i64,
    slide_from: f32,
    slide_t0: Instant,
    thumbs: HashMap<String, Pixmap>,
    pending: HashSet<String>,
    queue: VecDeque<String>,
    inflight: usize,
    // live playback
    player: Option<StdSender<PlayerCmd>>,
    played: String,
    play_path: String,
    play_pm: Option<Pixmap>,
}

fn premultiply_into(pm: &mut Pixmap, rgba: &[u8]) {
    for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        let a = s[3] as u32;
        d[0] = ((s[0] as u32 * a + 127) / 255) as u8;
        d[1] = ((s[1] as u32 * a + 127) / 255) as u8;
        d[2] = ((s[2] as u32 * a + 127) / 255) as u8;
        d[3] = s[3];
    }
}

impl GifPicker {
    pub fn new() -> Self {
        GifPicker {
            open: false,
            query: String::new(),
            edit: LineEdit::new(128),
            search_active: false,
            search_focus: false,
            delete_prompt: None,
            files: Vec::new(),
            shown: Vec::new(),
            target: 0,
            slide_from: 0.0,
            slide_t0: Instant::now(),
            thumbs: HashMap::new(),
            pending: HashSet::new(),
            queue: VecDeque::new(),
            inflight: 0,
            player: None,
            played: String::new(),
            play_path: String::new(),
            play_pm: None,
        }
    }

    // ---------------- lifecycle ----------------

    pub fn open(&mut self, tx: &Sender<GifMsg>) {
        self.open = true;
        self.query.clear();
        self.edit.reset();
        self.search_active = false;
        self.search_focus = false;
        self.delete_prompt = None;
        self.rebuild();
        // re-index first, then scan the final names
        let t = tx.clone();
        spawn(move || {
            reindex();
            let _ = t.send(GifMsg::Files(scan()));
        });
        let (ptx, prx) = std::sync::mpsc::channel();
        let t2 = tx.clone();
        spawn(move || player_loop(t2, prx));
        self.player = Some(ptx);
    }

    pub fn close(&mut self) {
        self.open = false;
        if let Some(p) = self.player.take() {
            let _ = p.send(PlayerCmd::Quit);
        }
        self.files = Vec::new();
        self.shown = Vec::new();
        self.thumbs = HashMap::new();
        self.pending = HashSet::new();
        self.queue = VecDeque::new();
        self.query = String::new();
        self.edit.reset();
        self.delete_prompt = None;
        self.played = String::new();
        self.play_path = String::new();
        self.play_pm = None;
        crate::sys::malloc_trim();
    }

    // ---------------- model ----------------

    fn rebuild(&mut self) {
        let q = self.query.to_lowercase();
        let q = q.trim();
        self.shown = (0..self.files.len())
            .filter(|i| q.is_empty() || file_name(&self.files[*i]).to_lowercase().contains(q))
            .collect();
        self.target = 0;
        self.slide_from = 0.0;
        self.slide_t0 = Instant::now() - Duration::from_secs(5);
    }

    pub fn count(&self) -> usize {
        self.shown.len()
    }

    pub fn wraps(&self) -> bool {
        self.count() >= 5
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

    pub fn current(&self) -> Option<usize> {
        self.index_of(self.target)
    }

    pub fn item_at(&self, k: i64) -> Option<usize> {
        self.index_of(k)
    }

    pub fn target_k(&self) -> i64 {
        self.target
    }

    pub fn path(&self, i: usize) -> Option<&str> {
        self.files.get(*self.shown.get(i)?).map(|s| s.as_str())
    }

    pub fn name(&self, i: usize) -> String {
        self.path(i)
            .map(|p| file_name(p).to_string())
            .unwrap_or_default()
    }

    pub fn pos(&self) -> f32 {
        let t = (self.slide_t0.elapsed().as_secs_f32() / MOVE_SECS).clamp(0.0, 1.0);
        if t >= 1.0 {
            return self.target as f32;
        }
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

    /// Card image: the live frame for the playing GIF, else its cached first frame.
    pub fn image(&self, i: usize) -> Option<&Pixmap> {
        let p = self.path(i)?;
        if p == self.play_path {
            if let Some(pm) = &self.play_pm {
                return Some(pm);
            }
        }
        self.thumbs.get(p)
    }

    // ---------------- navigation ----------------

    pub fn step(&mut self, delta: i64, tx: &Sender<GifMsg>) {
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
        self.on_current_changed(tx);
    }

    pub fn click_offset(&mut self, d: i64, tx: &Sender<GifMsg>) -> Option<String> {
        if d == 0 {
            self.current()
                .and_then(|i| self.path(i).map(|s| s.to_string()))
        } else {
            self.step(d, tx);
            None
        }
    }

    fn on_current_changed(&mut self, tx: &Sender<GifMsg>) {
        self.want_thumbs(tx);
        self.want_player();
    }

    fn want_player(&mut self) {
        let cur = self
            .current()
            .and_then(|i| self.path(i).map(|s| s.to_string()))
            .unwrap_or_default();
        if cur == self.played {
            return;
        }
        self.played = cur.clone();
        self.play_path = cur.clone();
        self.play_pm = None;
        if let Some(p) = &self.player {
            if !cur.is_empty() {
                let _ = p.send(PlayerCmd::Play(cur));
            }
        }
    }

    // ---------------- thumbnails (first frame, max 7) ----------------

    pub fn want_thumbs(&mut self, tx: &Sender<GifMsg>) {
        let mut keep: HashSet<String> = HashSet::new();
        let mut order: Vec<String> = Vec::new();
        for d in [0i64, 1, -1, 2, -2, 3, -3] {
            if let Some(i) = self.index_of(self.target + d) {
                if let Some(p) = self.path(i).map(|s| s.to_string()) {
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

    fn pump(&mut self, tx: &Sender<GifMsg>) {
        while self.inflight < 2 {
            let Some(p) = self.queue.pop_front() else {
                break;
            };
            self.inflight += 1;
            let t = tx.clone();
            spawn(move || {
                let data = crate::thumb::decode_cover(&p, THUMB_W, THUMB_H);
                let _ = t.send(GifMsg::Thumb(p, data));
            });
        }
    }

    /// Returns true when a redraw is needed.
    pub fn on_msg(&mut self, m: GifMsg, tx: &Sender<GifMsg>) -> bool {
        match m {
            GifMsg::Thumb(path, data) => {
                self.inflight = self.inflight.saturating_sub(1);
                self.pending.remove(&path);
                if self.open {
                    if let Some(d) = data {
                        if d.len() == (THUMB_W * THUMB_H * 4) as usize {
                            if let Some(mut pm) = Pixmap::new(THUMB_W, THUMB_H) {
                                premultiply_into(&mut pm, &d);
                                self.thumbs.insert(path, pm);
                            }
                        }
                    }
                }
                self.pump(tx);
                self.open
            }
            _ if !self.open => false,
            GifMsg::Files(f) => {
                self.files = f;
                self.rebuild();
                self.on_current_changed(tx);
                true
            }
            GifMsg::Frame(path, data) => {
                if path != self.play_path || data.len() != (THUMB_W * THUMB_H * 4) as usize {
                    return false;
                }
                // reuse the pixmap allocation frame to frame
                if self.play_pm.is_none() {
                    self.play_pm = Pixmap::new(THUMB_W, THUMB_H);
                }
                if let Some(pm) = self.play_pm.as_mut() {
                    premultiply_into(pm, &data);
                }
                true
            }
        }
    }

    // ---------------- actions ----------------

    pub fn apply(path: &str) {
        let p = path.to_string();
        spawn(move || {
            let script = format!("{}/.config/hypr/scripts/wallpaper-backend.sh", home());
            let _ = std::process::Command::new("bash")
                .arg(script)
                .arg("apply")
                .arg(p)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
    }

    fn delete(path: String, tx: &Sender<GifMsg>) {
        let t = tx.clone();
        spawn(move || {
            let _ = std::fs::remove_file(&path);
            reindex();
            let _ = t.send(GifMsg::Files(scan()));
        });
    }

    pub fn toggle_search(&mut self) {
        self.search_active = !self.search_active;
        self.search_focus = self.search_active;
        if !self.search_active {
            self.query.clear();
            self.edit.reset();
            self.rebuild();
        } else {
            self.edit.to_end(&self.query);
        }
    }

    pub fn handle_key(
        &mut self,
        sym: Keysym,
        utf8: Option<&str>,
        shift: bool,
        ctrl: bool,
        tx: &Sender<GifMsg>,
    ) -> KeyRes {
        if let Some(path) = self.delete_prompt.clone() {
            match sym {
                Keysym::Escape => self.delete_prompt = None,
                Keysym::Return | Keysym::KP_Enter => {
                    Self::delete(path, tx);
                    self.delete_prompt = None;
                }
                _ => return KeyRes::Ignored,
            }
            return KeyRes::Redraw;
        }
        if sym == Keysym::Delete && shift {
            if let Some(p) = self
                .current()
                .and_then(|i| self.path(i).map(|s| s.to_string()))
            {
                self.delete_prompt = Some(p);
            }
            return KeyRes::Redraw;
        }
        if self.search_focus {
            match sym {
                Keysym::Escape => {
                    self.search_active = false;
                    self.search_focus = false;
                    self.query.clear();
                    self.edit.reset();
                    self.rebuild();
                    self.on_current_changed(tx);
                }
                Keysym::Return | Keysym::KP_Enter => {
                    self.search_focus = false;
                    self.edit.anchor = None;
                }
                _ => match self.edit.handle(&mut self.query, sym, utf8, ctrl, shift) {
                    Some(changed) => {
                        if changed {
                            self.rebuild();
                            self.on_current_changed(tx);
                        }
                    }
                    None => return KeyRes::Ignored,
                },
            }
            return KeyRes::Redraw;
        }
        match sym {
            Keysym::Left => self.step(-1, tx),
            Keysym::Right => self.step(1, tx),
            Keysym::Return | Keysym::KP_Enter => {
                if let Some(p) = self
                    .current()
                    .and_then(|i| self.path(i).map(|s| s.to_string()))
                {
                    Self::apply(&p);
                }
            }
            Keysym::Escape => {
                if self.search_active {
                    self.search_active = false;
                    self.query.clear();
                    self.edit.reset();
                    self.rebuild();
                    self.on_current_changed(tx);
                } else {
                    return KeyRes::Close;
                }
            }
            _ => return KeyRes::Ignored,
        }
        KeyRes::Redraw
    }
}
