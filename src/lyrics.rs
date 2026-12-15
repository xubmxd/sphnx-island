//! Lyrics: talks to the external `~/.local/bin/lyricsmpris --pipe` backend (same as the QML
//! shell). It prints one JSON object per line:
//!   {"type":"status","status":"synced|plain|searching|retrying|idle|error|not_found"}
//!   {"type":"line","text":"..."}
//! The shell never touches the network: the backend does the lyrics lookup.

use std::io::Read;
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Instant;

pub struct Lyrics {
    pub has: bool,
    pub loading: bool,
    pub line: String,
    prev: String,
    last_change: Instant,
}

#[derive(Default, Clone, Copy)]
pub struct Changed {
    /// has || loading flipped (island order / eviction)
    pub avail: bool,
    pub line: bool,
}

impl Lyrics {
    pub fn new() -> Self {
        Lyrics {
            has: false,
            loading: false,
            line: String::new(),
            prev: String::new(),
            last_change: Instant::now(),
        }
    }

    pub fn available(&self) -> bool {
        self.has || self.loading
    }

    pub fn reset(&mut self) -> Changed {
        let before = (self.available(), self.line.clone());
        self.has = false;
        self.loading = false;
        self.line.clear();
        self.prev.clear();
        Changed {
            avail: before.0 != self.available(),
            line: before.1 != self.line,
        }
    }

    pub fn handle(&mut self, v: &serde_json::Value) -> Changed {
        let Some(t) = v.get("type").and_then(|x| x.as_str()) else {
            return Changed::default();
        };
        let before = (self.available(), self.line.clone());
        match t {
            "status" => match v.get("status").and_then(|x| x.as_str()) {
                Some("synced") | Some("plain") => {
                    self.has = true;
                    self.loading = false;
                }
                Some("searching") | Some("retrying") => self.loading = true,
                Some("idle") | Some("error") | Some("not_found") => {
                    self.has = false;
                    self.loading = false;
                    self.line.clear();
                }
                _ => {}
            },
            "line" => {
                let incoming = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
                if incoming == self.line {
                    return Changed::default();
                }
                // ignore a flip back to the previous line within 400 ms (backend jitter)
                if incoming == self.prev && self.last_change.elapsed().as_millis() < 400 {
                    return Changed::default();
                }
                self.prev = std::mem::replace(&mut self.line, incoming.to_string());
                self.last_change = Instant::now();
            }
            _ => {}
        }
        Changed {
            avail: before.0 != self.available(),
            line: before.1 != self.line,
        }
    }
}

pub fn backend_path() -> String {
    format!(
        "{}/.local/bin/lyricsmpris",
        std::env::var("HOME").unwrap_or_default()
    )
}

/// Start the backend; None when it is not installed.
pub fn spawn_backend() -> Option<(Child, ChildStdout)> {
    let bin = backend_path();
    if !std::path::Path::new(&bin).exists() {
        return None;
    }
    // Reap orphans from earlier shell instances: an idle backend never sees SIGPIPE.
    // The anchored pattern cannot match this process or terminal invocations.
    let _ = Command::new("pkill")
        .arg("-f")
        .arg(format!("^{bin} --pipe"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let mut child = Command::new(&bin)
        .arg("--pipe")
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

/// Drain readable bytes into complete lines. Returns (still_open, lines).
pub fn read_lines(out: &mut ChildStdout, carry: &mut String) -> (bool, Vec<String>) {
    let mut buf = [0u8; 4096];
    let mut lines = Vec::new();
    loop {
        match out.read(&mut buf) {
            Ok(0) => return (false, lines),
            Ok(n) => {
                carry.push_str(&String::from_utf8_lossy(&buf[..n]));
                while let Some(p) = carry.find('\n') {
                    let l: String = carry.drain(..=p).collect();
                    let l = l.trim().to_string();
                    if !l.is_empty() {
                        lines.push(l);
                    }
                }
                if carry.len() > 65536 {
                    carry.clear();
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return (true, lines),
            Err(_) => return (false, lines),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn j(s: &str) -> serde_json::Value {
        serde_json::from_str(s).unwrap()
    }

    #[test]
    fn status_flow() {
        let mut l = Lyrics::new();
        let c = l.handle(&j(r#"{"type":"status","status":"searching"}"#));
        assert!(c.avail && l.loading && !l.has);
        let c = l.handle(&j(r#"{"type":"status","status":"synced"}"#));
        assert!(!c.avail && l.has && !l.loading); // still available
        let c = l.handle(&j(r#"{"type":"line","text":"hello"}"#));
        assert!(c.line && l.line == "hello");
        let c = l.handle(&j(r#"{"type":"status","status":"not_found"}"#));
        assert!(c.avail && c.line && l.line.is_empty());
    }

    #[test]
    fn duplicate_and_bounce_lines_are_ignored() {
        let mut l = Lyrics::new();
        l.handle(&j(r#"{"type":"line","text":"a"}"#));
        assert!(!l.handle(&j(r#"{"type":"line","text":"a"}"#)).line);
        l.handle(&j(r#"{"type":"line","text":"b"}"#));
        // bounce back to "a" within 400 ms is dropped
        assert!(!l.handle(&j(r#"{"type":"line","text":"a"}"#)).line);
        assert_eq!(l.line, "b");
    }
}
