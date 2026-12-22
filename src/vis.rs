//! Music visualizer data: the external `cava` process in raw mode (`cava -p <conf>`), the same
//! spectrum analyzer the user's terminal runs.
//!
//! cava captures the monitor source of the default sink and prints one frame per redraw as ASCII
//! bar heights: `0;12;34;...;100` followed by a line feed (`bar_delimiter = 59`, i.e. `;`).
//! The shell only reads and parses those frames: no audio is captured and no FFT runs in-process.
//! cava is started only while the visualizer pill is on screen (see `App::sync_vis`) and killed
//! as soon as the island leaves that state, so an idle island pays nothing.

use std::io::Read;
use std::os::fd::AsRawFd;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Duration;

/// Bars in the pill. Must match `bars` in the generated config.
pub const BARS: usize = 18;
/// `ascii_max_range` in the generated config.
pub const MAX: u8 = 100;

const BIN: &str = "cava";

pub struct Vis {
    /// Latest frame from cava, one 0..=MAX value per bar.
    pub bars: [u8; BARS],
}

impl Vis {
    pub fn new() -> Self {
        Vis { bars: [0; BARS] }
    }
}

fn config_path() -> String {
    let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    format!("{rt}/island-cava.conf")
}

/// 18 mono bars at 60 fps, ASCII raw output on stdout, 0..100. `sleep_timer = 0` keeps the
/// analyzer awake while the pill is visible, so bars start moving the moment playback resumes.
fn config() -> String {
    format!(
        "[general]\n\
         bars = {BARS}\n\
         framerate = 60\n\
         sleep_timer = 0\n\
         \n\
         [input]\n\
         method = pulse\n\
         source = auto\n\
         \n\
         [output]\n\
         method = raw\n\
         raw_target = /dev/stdout\n\
         data_format = ascii\n\
         ascii_max_range = {MAX}\n\
         bar_delimiter = 59\n\
         frame_delimiter = 10\n\
         channels = mono\n"
    )
}

/// Write the config and start `cava -p <config>`. `None` when cava is missing.
pub fn spawn() -> Option<(Child, ChildStdout)> {
    let path = config_path();
    if std::fs::write(&path, config()).is_err() {
        return None;
    }
    // Reap an orphan from an earlier shell instance (a capture process that outlived a crash).
    // The pattern includes the private config path, so it cannot match the user's own cava.
    let _ = Command::new("pkill")
        .arg("-f")
        .arg("(^|/)cava -p .*island-cava\\.conf")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    // A `cava` earlier in PATH can be broken (e.g. a local build missing a shared library): it
    // spawns fine, then the dynamic loader exits it immediately. Try the PATH binary, then the
    // distro package at /usr/bin/cava, skipping any candidate that dies right after spawn.
    for bin in [BIN, "/usr/bin/cava"] {
        let Ok(mut child) = Command::new(bin)
            .arg("-p")
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        std::thread::sleep(Duration::from_millis(60));
        if matches!(child.try_wait(), Ok(Some(_))) {
            let _ = child.kill();
            let _ = child.wait();
            continue;
        }
        let Some(out) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            continue;
        };
        unsafe {
            let fd = out.as_raw_fd();
            let fl = libc::fcntl(fd, libc::F_GETFL);
            libc::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK);
        }
        return Some((child, out));
    }
    None
}

/// One `0;12;...` line -> bar heights. A short line (cava still starting) is ignored.
pub fn parse_frame(line: &[u8]) -> Option<[u8; BARS]> {
    let mut bars = [0u8; BARS];
    let mut n = 0;
    for field in line.split(|b| *b == b';') {
        if n == BARS {
            break;
        }
        let field = field.trim_ascii();
        if field.is_empty() {
            continue;
        }
        let mut v: u16 = 0;
        for b in field {
            if !b.is_ascii_digit() {
                return None;
            }
            v = v * 10 + (b - b'0') as u16;
            if v > 255 {
                return None;
            }
        }
        bars[n] = v.min(MAX as u16) as u8;
        n += 1;
    }
    (n == BARS).then_some(bars)
}

/// Drain readable bytes into complete frames. Returns (still_open, frames).
pub fn read_frames(out: &mut ChildStdout, carry: &mut Vec<u8>) -> (bool, Vec<[u8; BARS]>) {
    let mut buf = [0u8; 4096];
    let mut frames = Vec::new();
    loop {
        match out.read(&mut buf) {
            Ok(0) => return (false, frames),
            Ok(n) => {
                carry.extend_from_slice(&buf[..n]);
                let mut start = 0;
                while let Some(p) = carry[start..].iter().position(|b| *b == b'\n') {
                    if let Some(f) = parse_frame(&carry[start..start + p]) {
                        frames.push(f);
                    }
                    start += p + 1;
                }
                carry.drain(..start);
                if carry.len() > 65536 {
                    carry.clear();
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return (true, frames),
            Err(_) => return (false, frames),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_raw_frame() {
        let vals: Vec<String> = (0..BARS).map(|i| (i * 5).to_string()).collect();
        let line = format!("{};", vals.join(";"));
        let f = parse_frame(line.as_bytes()).expect("frame");
        assert_eq!(f[0], 0);
        assert_eq!(f[BARS - 1], ((BARS - 1) * 5) as u8);
    }

    #[test]
    fn config_matches_the_parser() {
        let c = config();
        assert!(c.contains(&format!("bars = {BARS}")));
        assert!(c.contains(&format!("ascii_max_range = {MAX}")));
        assert!(c.contains("bar_delimiter = 59"));
        assert!(c.contains("data_format = ascii"));
    }

    #[test]
    fn rejects_partial_and_bad_frames() {
        let mut line = vec![b'5'; 3];
        assert!(parse_frame(&line).is_none(), "too few bars");
        line = [b"1".as_slice(), &[b';'; 1]].concat();
        for _ in 0..BARS - 1 {
            line.extend_from_slice(b"2;");
        }
        assert!(parse_frame(&line).is_some());
        let bad = [b"x".as_slice(), &[b';'; 1]].concat();
        let mut bad = bad.repeat(BARS);
        bad.pop();
        assert!(parse_frame(&bad).is_none(), "non-numeric bar");
    }
}

