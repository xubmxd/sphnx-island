//! MPRIS client (polling thread, zbus blocking) + album-art loader.
//! One D-Bus call per player per poll; 1 s while playing, 2 s otherwise. `PropertiesChanged`
//! and `NameOwnerChanged` signals wake the poll immediately, so play/pause/track changes do
//! not wait for the next tick.

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;
use zbus::blocking::{Connection, MessageIterator};
use zbus::{zvariant::OwnedValue, MatchRule};

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerState {
    pub bus: String,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub art_url: String,
    /// `mpris:trackid` (an object path): `SetPosition` needs it to identify the track.
    pub track_id: String,
    pub length_us: i64,
    pub position_us: i64,
    pub can_seek: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_control: bool,
}

pub enum MprisMsg {
    Music(Option<PlayerState>),
    /// 64x64 RGBA8 (straight alpha) for the given url
    Art(String, Vec<u8>),
}

pub enum Cmd {
    PlayPause,
    Next,
    Prev,
    /// Absolute seek to track `track` at `pos_us`, with `rel` (microseconds from the current
    /// position) as the fallback for players without `SetPosition`.
    ///
    /// The absolute call is what makes a click on the timeline land on the requested timestamp:
    /// Chromium/Electron players clamp a relative `Seek` to +/-5 s and ignore the offset, so a
    /// drag across a 2 h video only nudged the playhead by five seconds.
    SeekTo {
        track: String,
        pos_us: i64,
        rel: i64,
    },
    /// a player property changed: re-poll now instead of waiting for the next tick
    Refresh,
}

const PLAYER_IFACE: &str = "org.mpris.MediaPlayer2.Player";
const PLAYER_PATH: &str = "/org/mpris/MediaPlayer2";

/// Wake the poll thread on a match rule, so state changes are picked up immediately.
fn watch(rule: Option<MatchRule<'static>>, tx: std::sync::mpsc::Sender<Cmd>) {
    let Some(rule) = rule else { return };
    let _ = std::thread::Builder::new()
        .name("mpris-signal".into())
        .spawn(move || {
            let Ok(conn) = Connection::session() else {
                return;
            };
            let Ok(mut iter) = MessageIterator::for_match_rule(rule, &conn, Some(8)) else {
                return;
            };
            while let Some(Ok(_)) = iter.next() {
                if tx.send(Cmd::Refresh).is_err() {
                    return;
                }
            }
        });
}

/// `org.freedesktop.DBus.Properties.PropertiesChanged` on any MPRIS player.
fn props_rule() -> Option<MatchRule<'static>> {
    Some(
        MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("org.freedesktop.DBus.Properties")
            .ok()?
            .member("PropertiesChanged")
            .ok()?
            .path(PLAYER_PATH)
            .ok()?
            .build(),
    )
}

/// A player's well-known name appeared or vanished.
fn names_rule() -> Option<MatchRule<'static>> {
    Some(
        MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .sender("org.freedesktop.DBus")
            .ok()?
            .interface("org.freedesktop.DBus")
            .ok()?
            .member("NameOwnerChanged")
            .ok()?
            .arg0ns("org.mpris.MediaPlayer2")
            .ok()?
            .build(),
    )
}

fn as_i64(v: OwnedValue) -> Option<i64> {
    if let Ok(c) = v.try_clone() {
        if let Ok(x) = i64::try_from(c) {
            return Some(x);
        }
    }
    u64::try_from(v).ok().map(|x| x as i64)
}

fn as_bool(v: Option<OwnedValue>) -> bool {
    v.and_then(|v| bool::try_from(v).ok()).unwrap_or(false)
}

fn get_all(conn: &Connection, bus: &str) -> Option<HashMap<String, OwnedValue>> {
    let msg = conn
        .call_method(
            Some(bus),
            PLAYER_PATH,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &(PLAYER_IFACE,),
        )
        .ok()?;
    msg.body().deserialize::<HashMap<String, OwnedValue>>().ok()
}

fn parse(bus: &str, mut p: HashMap<String, OwnedValue>) -> Option<PlayerState> {
    let status = p
        .remove("PlaybackStatus")
        .and_then(|v| String::try_from(v).ok())?;
    let playing = match status.as_str() {
        "Playing" => true,
        "Paused" => false,
        _ => return None,
    };
    let mut md = p
        .remove("Metadata")
        .and_then(|v| HashMap::<String, OwnedValue>::try_from(v).ok())
        .unwrap_or_default();
    let title = md
        .remove("xesam:title")
        .and_then(|v| String::try_from(v).ok())
        .unwrap_or_default();
    if title.trim().is_empty() {
        return None;
    }
    let artist = md
        .remove("xesam:artist")
        .and_then(|v| Vec::<String>::try_from(v).ok())
        .map(|a| a.join(", "))
        .unwrap_or_default();
    let art_url = md
        .remove("mpris:artUrl")
        .and_then(|v| String::try_from(v).ok())
        .unwrap_or_default();
    let length_us = md.remove("mpris:length").and_then(as_i64).unwrap_or(0);
    // `mpris:trackid` is a D-Bus object path (`o`), not a string: `String::try_from` on it fails
    // with "incorrect type" and `SetPosition` would then never be used.
    let track_id = md
        .remove("mpris:trackid")
        .and_then(|v| zbus::zvariant::OwnedObjectPath::try_from(v).ok())
        .map(|p| p.to_string())
        .unwrap_or_default();
    let position_us = p.remove("Position").and_then(as_i64).unwrap_or(0);
    Some(PlayerState {
        bus: bus.to_string(),
        playing,
        title: crate::notif::clean(&title),
        artist: crate::notif::clean(&artist),
        art_url,
        track_id,
        length_us,
        position_us,
        can_seek: as_bool(p.remove("CanSeek")),
        can_prev: as_bool(p.remove("CanGoPrevious")),
        can_next: as_bool(p.remove("CanGoNext")),
        can_control: as_bool(p.remove("CanControl")),
    })
}

fn poll(conn: &Connection) -> Option<PlayerState> {
    let names: Vec<String> = conn
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "ListNames",
            &(),
        )
        .ok()?
        .body()
        .deserialize()
        .ok()?;
    let mut paused: Option<PlayerState> = None;
    for n in names
        .iter()
        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
    {
        let Some(props) = get_all(conn, n) else {
            continue;
        };
        if let Some(st) = parse(n, props) {
            if st.playing {
                return Some(st);
            }
            if paused.is_none() {
                paused = Some(st);
            }
        }
    }
    paused
}

fn send_cmd(conn: &Connection, bus: &str, cmd: &Cmd) {
    let call =
        |method: &str| conn.call_method(Some(bus), PLAYER_PATH, Some(PLAYER_IFACE), method, &());
    match cmd {
        Cmd::PlayPause => {
            let _ = call("PlayPause");
        }
        Cmd::Next => {
            let _ = call("Next");
        }
        Cmd::Prev => {
            let _ = call("Previous");
        }
        Cmd::SeekTo { track, pos_us, rel } => {
            // absolute first: relative offsets are clamped (Chromium: +/-5 s, offset ignored)
            let abs = zbus::zvariant::ObjectPath::try_from(track.as_str())
                .ok()
                .map(|p| {
                    conn.call_method(
                        Some(bus),
                        PLAYER_PATH,
                        Some(PLAYER_IFACE),
                        "SetPosition",
                        &(p, *pos_us),
                    )
                });
            match abs {
                Some(Ok(_)) => {}
                abs => {
                    if let Some(Err(e)) = abs {
                        crate::ipc_log(&format!("seek: SetPosition rejected ({e}), using Seek"));
                    }
                    let r = conn.call_method(
                        Some(bus),
                        PLAYER_PATH,
                        Some(PLAYER_IFACE),
                        "Seek",
                        &(*rel,),
                    );
                    if let Err(e) = r {
                        crate::ipc_log(&format!("seek: player refused the seek: {e}"));
                    }
                }
            }
        }
        // never forwarded: the poll thread handles it before reaching this point
        Cmd::Refresh => {}
    }
}

pub fn spawn(tx: Sender<MprisMsg>, rx: Receiver<Cmd>, cmd_tx: std::sync::mpsc::Sender<Cmd>) {
    // Signals only shorten the latency; the poll below stays the source of truth.
    watch(props_rule(), cmd_tx.clone());
    watch(names_rule(), cmd_tx);

    let _ = std::thread::Builder::new()
        .name("mpris".into())
        .spawn(move || {
            let Ok(conn) = Connection::session() else {
                return;
            };
            let mut last: Option<PlayerState> = None;
            let mut first = true;
            let mut target: Option<String> = None;
            let mut interval = Duration::from_millis(1000);
            loop {
                match rx.recv_timeout(interval) {
                    Ok(Cmd::Refresh) => {}
                    Ok(cmd) => {
                        if let Some(t) = &target {
                            send_cmd(&conn, t, &cmd);
                            std::thread::sleep(Duration::from_millis(80));
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                let cur = poll(&conn);
                target = cur.as_ref().map(|c| c.bus.clone());
                interval =
                    Duration::from_millis(if cur.as_ref().map(|c| c.playing).unwrap_or(false) {
                        1000
                    } else {
                        2000
                    });
                if first || cur != last {
                    first = false;
                    if tx.send(MprisMsg::Music(cur.clone())).is_err() {
                        return;
                    }
                    last = cur;
                }
            }
        });
}

// ---------------- album art ----------------

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Album art edge in px: 60 px logical at 1.25 scale is 75 physical px, so 128 stays sharp.
pub const ART_PX: u32 = 128;

fn fetch(url: &str, dest: &str) -> bool {
    // external curl / wget: no TLS stack inside this process
    let curl = std::process::Command::new("curl")
        .args([
            "-sfL",
            "-m",
            "8",
            "--max-filesize",
            "12000000",
            "-o",
            dest,
            url,
        ])
        .stdin(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if curl {
        return true;
    }
    std::process::Command::new("wget")
        .args(["-q", "-T", "8", "-O", dest, url])
        .stdin(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn load_art(url: &str) -> Option<Vec<u8>> {
    use std::hash::{Hash, Hasher};

    let (path, temp) = if let Some(p) = url.strip_prefix("file://") {
        (
            percent_decode(p.strip_prefix("localhost").unwrap_or(p)),
            false,
        )
    } else if url.starts_with('/') {
        (url.to_string(), false)
    } else if url.starts_with("http://") || url.starts_with("https://") {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        url.hash(&mut h);
        let rt = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
        let p = format!("{rt}/island-art-{:x}", h.finish());
        if !fetch(url, &p) {
            let _ = std::fs::remove_file(&p);
            crate::ipc_log(&format!("art: download failed (need curl or wget): {url}"));
            return None;
        }
        (p, true)
    } else {
        crate::ipc_log(&format!("art: unsupported url scheme: {url}"));
        return None;
    };

    // The downloaded file has no extension, so the format must come from the file content
    // (the shared decoder sniffs the header): `image::open` guesses by extension and fails.
    let res = crate::thumb::decode_cover(&path, ART_PX, ART_PX);
    if res.is_none() {
        crate::ipc_log(&format!("art: could not decode image from {url}"));
    }
    if temp {
        let _ = std::fs::remove_file(&path);
    }
    crate::sys::malloc_trim();
    res
}

pub fn spawn_art(url: String, tx: Sender<MprisMsg>) {
    if url.is_empty() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("art".into())
        .spawn(move || {
            if let Some(data) = load_art(&url) {
                let _ = tx.send(MprisMsg::Art(url, data));
            }
        });
}
