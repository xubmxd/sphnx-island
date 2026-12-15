//! Hyprland IPC: workspaces. Events on socket2, queries on socket1.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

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
