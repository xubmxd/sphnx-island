//! System package update checks and upgrades (Arch `checkupdates` + `pacman -Syu`).
//! The upgrade asks for the password in the island UI and feeds it to `sudo -S` over stdin, so it
//! works even when no polkit authentication agent is running. Everything runs in a worker thread
//! and reports back through calloop.

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub enum UpdateMsg {
    Checked {
        ok: bool,
        count: usize,
        packages: Vec<String>,
        error: String,
    },
    Progress(String),
    Done {
        ok: bool,
        auth_failed: bool,
        message: String,
    },
}

fn spawn<F: FnOnce() + Send + 'static>(f: F) {
    let _ = std::thread::Builder::new()
        .name("updates".into())
        .spawn(f);
}

fn program(path: &str, fallback: &str) -> String {
    if std::path::Path::new(path).exists() {
        path.to_string()
    } else {
        fallback.to_string()
    }
}

pub fn parse_updates(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.is_empty() {
                return None;
            }
            Some(l.split_whitespace().next().unwrap_or(l).to_string())
        })
        .collect()
}

pub fn check(tx: Sender<UpdateMsg>) {
    spawn(move || {
        let prog = program("/usr/sbin/checkupdates", "checkupdates");
        let res = Command::new(&prog)
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .output();
        let msg = match res {
            Ok(out) if out.status.success() || out.status.code() == Some(2) => {
                let packages = parse_updates(&String::from_utf8_lossy(&out.stdout));
                let count = packages.len();
                UpdateMsg::Checked {
                    ok: true,
                    count,
                    packages,
                    error: String::new(),
                }
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                let line = err
                    .lines()
                    .last()
                    .unwrap_or("checkupdates failed")
                    .trim()
                    .to_string();
                UpdateMsg::Checked {
                    ok: false,
                    count: 0,
                    packages: Vec::new(),
                    error: line,
                }
            }
            Err(e) => UpdateMsg::Checked {
                ok: false,
                count: 0,
                packages: Vec::new(),
                error: format!("checkupdates: {e}"),
            },
        };
        let _ = tx.send(msg);
    });
}

fn clean_line(raw: &[u8]) -> String {
    let s = String::from_utf8_lossy(raw);
    s.chars()
        .filter(|c| !c.is_control())
        .take(180)
        .collect::<String>()
        .trim()
        .to_string()
}

fn is_auth_error(line: &str) -> bool {
    line.contains("Sorry, try again")
        || line.contains("incorrect password")
        || line.contains("Authentication failure")
        || line.contains("no password was provided")
}

fn looks_like_download_error(line: &str) -> bool {
    let l = line.to_lowercase();
    l.contains("failed retrieving file")
        || l.contains("failed to download")
        || l.contains("operation too slow")
        || l.contains("connection timed out")
        || l.contains("could not resolve host")
        || l.contains("failed to connect")
        || l.contains("the requested url returned error")
        || l.contains("transfer failed")
        || l.contains("ssl connect error")
        || l.contains("connection reset")
        || l.contains("connection refused")
        || (l.contains("failed") && l.contains("download"))
        || (l.contains("timed out") && (l.contains("download") || l.contains("operation")))
}

fn looks_like_error(line: &str) -> bool {
    let l = line.to_lowercase();
    l.contains("error")
        || l.contains("failed")
        || l.contains("could not")
        || l.contains("unable")
        || l.contains("too slow")
        || l.contains("timed out")
}

/// Run a full system upgrade. The password comes from the island's own prompt and is written to
/// `sudo -S` stdin. `stdbuf -oL` keeps pacman line-buffered and pacman's `\r` progress updates are
/// parsed too, so the panel shows live progress instead of a silent pipe until exit. Slow/flaky
/// mirrors are handled with `--disable-download-timeout` and up to three automatic retries when the
/// failure is a download/network error; pacman resumes from its package cache each time.
pub fn run_update(tx: Sender<UpdateMsg>, password: String) {
    const MAX_ATTEMPTS: u32 = 3;
    spawn(move || {
        let pacman = program("/usr/sbin/pacman", "pacman");
        let sudo = program("/usr/bin/sudo", "sudo");
        let stdbuf = program("/usr/bin/stdbuf", "stdbuf");
        let mut attempts = 0u32;
        loop {
            attempts += 1;
            let cmd = format!(
                "exec {sudo} -S -p '' {stdbuf} -oL -eL {pacman} --disable-download-timeout -Syu --noconfirm 2>&1"
            );
            let child = Command::new("sh")
                .args(["-c", &cmd])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            let mut child = match child {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(UpdateMsg::Done {
                        ok: false,
                        auth_failed: false,
                        message: format!("sudo: {e}"),
                    });
                    return;
                }
            };
            if let Some(mut si) = child.stdin.take() {
                let _ = si.write_all(password.as_bytes());
                let _ = si.write_all(b"\n");
                let _ = si.flush();
            }
            let mut saw_auth_error = false;
            let mut download_error = false;
            let mut last_error: Option<String> = None;
            let mut pending: Option<String> = None;
            let mut last_sent = Instant::now() - Duration::from_millis(200);
            let mut emit = |text: String| {
                if text.is_empty() {
                    return;
                }
                if is_auth_error(&text) {
                    saw_auth_error = true;
                }
                if looks_like_download_error(&text) {
                    download_error = true;
                }
                if looks_like_error(&text) {
                    last_error = Some(text.clone());
                }
                pending = Some(text);
                if last_sent.elapsed() >= Duration::from_millis(120) {
                    if let Some(t) = pending.take() {
                        let _ = tx.send(UpdateMsg::Progress(t));
                    }
                    last_sent = Instant::now();
                }
            };
            if let Some(mut out) = child.stdout.take() {
                let mut buf = [0u8; 4096];
                let mut line = Vec::new();
                loop {
                    match out.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            for &b in &buf[..n] {
                                if b == b'\n' || b == b'\r' {
                                    if !line.is_empty() {
                                        let t = clean_line(&line);
                                        line.clear();
                                        if !t.is_empty() {
                                            emit(t);
                                        }
                                    }
                                } else {
                                    line.push(b);
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                if !line.is_empty() {
                    let t = clean_line(&line);
                    if !t.is_empty() {
                        emit(t);
                    }
                }
            }
            if let Some(t) = pending.take() {
                let _ = tx.send(UpdateMsg::Progress(t));
            }
            let ok = child.wait().map(|s| s.success()).unwrap_or(false);
            if ok {
                let _ = tx.send(UpdateMsg::Done {
                    ok: true,
                    auth_failed: false,
                    message: "System updated".to_string(),
                });
                return;
            }
            if saw_auth_error {
                let _ = tx.send(UpdateMsg::Done {
                    ok: false,
                    auth_failed: true,
                    message: "Incorrect password".to_string(),
                });
                return;
            }
            if download_error && attempts < MAX_ATTEMPTS {
                let _ = tx.send(UpdateMsg::Progress(format!(
                    "Download interrupted — retrying ({attempts}/{MAX_ATTEMPTS})…"
                )));
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            let message = last_error.unwrap_or_else(|| "pacman exited with an error".to_string());
            let _ = tx.send(UpdateMsg::Done {
                ok: false,
                auth_failed: false,
                message,
            });
            return;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{is_auth_error, looks_like_download_error, looks_like_error, parse_updates};

    #[test]
    fn classifies_pacman_failures_and_auth_errors() {
        assert!(is_auth_error("Sorry, try again."));
        assert!(!is_auth_error("error: failed to commit transaction"));
        assert!(looks_like_download_error(
            "error: failed retrieving file 'linux-6.12.2' from mirror : Operation too slow"
        ));
        assert!(looks_like_download_error("error: failed to download file"));
        assert!(!looks_like_download_error("error: failed to commit transaction"));
        assert!(looks_like_error("error: failed to commit transaction"));
        assert!(!looks_like_error("downloading linux-6.12.2"));
    }

    #[test]
    fn parses_checkupdates_lines() {
        let out = "linux 6.12.1-1 -> 6.12.2-1\nfoot 1.28.0-1 -> 1.28.1-1\n";
        assert_eq!(parse_updates(out), vec!["linux", "foot"]);
        assert!(parse_updates("\n").is_empty());
    }
}
