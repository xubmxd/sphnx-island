//! Wi-Fi (nmcli) and Bluetooth (bluetoothctl) backends. Every call runs in a short-lived
//! thread and reports back through a calloop channel, so the UI never blocks.

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub struct WifiNet {
    pub inuse: bool,
    pub ssid: String,
    pub secured: bool,
    pub signal: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BtDevice {
    pub mac: String,
    pub name: String,
    pub connected: bool,
    pub paired: bool,
    pub trusted: bool,
    pub battery: Option<u8>,
}

pub enum NetMsg {
    WifiStatus {
        enabled: bool,
        ssid: String,
    },
    WifiList(Vec<WifiNet>),
    /// result of a connect attempt
    WifiConnect {
        ssid: String,
        ok: bool,
        quick: bool,
    },
    /// a disconnect / forget / radio command finished
    WifiCmdDone,
    Bt {
        available: bool,
        powered: bool,
        devices: Vec<BtDevice>,
    },
    BtScanDone,
    BtCmdDone,
    /// one-line summary of the active network connection
    Summary(String),
    /// IPv4 address / gateway / DNS of the active connection
    WifiDetails {
        ip: String,
        gateway: String,
        dns: String,
    },
}

fn run(prog: &str, args: &[&str]) -> Option<(bool, String)> {
    let out = Command::new(prog)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    Some((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    ))
}

/// Split one `nmcli -t` line on unescaped ':' and unescape `\:` and `\\`.
pub fn nmcli_split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut esc = false;
    for c in line.chars() {
        if esc {
            cur.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == ':' {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    out.push(cur);
    out
}



pub fn wifi_details(tx: Sender<NetMsg>) {
    spawn(move || {
        let mut ip = String::new();
        let mut gateway = String::new();
        let mut dns = String::new();
        if let Some((_, out)) = run(
            "nmcli",
            &["-t", "-f", "IP4.ADDRESS,IP4.GATEWAY,IP4.DNS", "device", "show"],
        ) {
            for block in out.split("\n\n") {
                let mut b_ip = String::new();
                let mut b_gw = String::new();
                let mut b_dns: Vec<String> = Vec::new();
                for line in block.lines() {
                    let Some((k, v)) = line.split_once(':') else {
                        continue;
                    };
                    let v = v.trim();
                    if k.starts_with("IP4.ADDRESS") && !v.starts_with("127.") && b_ip.is_empty() {
                        b_ip = v.split('/').next().unwrap_or(v).to_string();
                    } else if k == "IP4.GATEWAY" && !v.is_empty() {
                        b_gw = v.to_string();
                    } else if k.starts_with("IP4.DNS") && !v.is_empty() {
                        b_dns.push(v.to_string());
                    }
                }
                if !b_ip.is_empty() {
                    ip = b_ip;
                    gateway = b_gw;
                    dns = b_dns.join(", ");
                    break;
                }
            }
        }
        let _ = tx.send(NetMsg::WifiDetails { ip, gateway, dns });
    });
}

/// Read the active wired/wireless connection summary from NetworkManager.
pub fn net_summary(tx: Sender<NetMsg>) {
    spawn(move || {
        let mut summary = String::new();
        if let Some((_, s)) = run(
            "nmcli",
            &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"],
        ) {
            for l in s.lines() {
                let f = nmcli_split(l);
                if f.len() < 4 || !f[2].starts_with("connected") {
                    continue;
                }
                let kind = f[1].as_str();
                let kind = match kind {
                    "wifi" => "Wi-Fi",
                    "ethernet" => "Ethernet",
                    _ => continue,
                };
                let name = if f[3].is_empty() { f[0].clone() } else { f[3].clone() };
                let line = format!("{kind} · {name}");
                if kind == "Ethernet" || summary.is_empty() {
                    summary = line;
                }
            }
        }
        if summary.is_empty() {
            summary = "Disconnected".to_string();
        }
        let _ = tx.send(NetMsg::Summary(summary));
    });
}

fn spawn<F: FnOnce() + Send + 'static>(f: F) {
    let _ = std::thread::Builder::new().name("net".into()).spawn(f);
}

// ---------------- Wi-Fi ----------------

pub fn wifi_status(tx: Sender<NetMsg>) {
    spawn(move || {
        let enabled = run("nmcli", &["-t", "-f", "WIFI", "radio"])
            .map(|(_, s)| s.trim() == "enabled")
            .unwrap_or(false);
        let mut ssid = String::new();
        if enabled {
            if let Some((_, s)) = run("nmcli", &["-t", "-f", "ACTIVE,SSID", "dev", "wifi"]) {
                for l in s.lines() {
                    let f = nmcli_split(l);
                    if f.len() >= 2 && f[0] == "yes" {
                        ssid = f[1].clone();
                        break;
                    }
                }
            }
        }
        let _ = tx.send(NetMsg::WifiStatus { enabled, ssid });
    });
}

pub fn wifi_list(tx: Sender<NetMsg>, rescan: bool) {
    spawn(move || {
        if rescan {
            let _ = run("nmcli", &["device", "wifi", "rescan"]);
        }
        let mut nets: Vec<WifiNet> = Vec::new();
        if let Some((_, s)) = run(
            "nmcli",
            &[
                "-t",
                "-f",
                "IN-USE,SSID,SECURITY,SIGNAL",
                "dev",
                "wifi",
                "list",
            ],
        ) {
            for l in s.lines() {
                let f = nmcli_split(l);
                if f.len() < 4 || f[1].is_empty() {
                    continue;
                }
                let n = WifiNet {
                    inuse: f[0] == "*",
                    ssid: f[1].clone(),
                    secured: !f[2].is_empty() && f[2] != "--",
                    signal: f[3].parse().unwrap_or(0),
                };
                if let Some(e) = nets.iter_mut().find(|e| e.ssid == n.ssid) {
                    e.inuse |= n.inuse;
                    if n.signal > e.signal {
                        e.signal = n.signal;
                    }
                } else {
                    nets.push(n);
                }
            }
        }
        nets.sort_by(|a, b| b.inuse.cmp(&a.inuse).then(b.signal.cmp(&a.signal)));
        let _ = tx.send(NetMsg::WifiList(nets));
    });
}

pub fn wifi_connect(tx: Sender<NetMsg>, ssid: String, password: Option<String>, quick: bool) {
    spawn(move || {
        let mut args: Vec<&str> = vec!["device", "wifi", "connect", &ssid];
        if let Some(p) = &password {
            args.push("password");
            args.push(p);
        }
        let ok = run("nmcli", &args).map(|(ok, _)| ok).unwrap_or(false);
        let _ = tx.send(NetMsg::WifiConnect { ssid, ok, quick });
    });
}

pub fn wifi_cmd(tx: Sender<NetMsg>, args: Vec<String>) {
    spawn(move || {
        let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let _ = run("nmcli", &a);
        let _ = tx.send(NetMsg::WifiCmdDone);
    });
}

// ---------------- Bluetooth ----------------

fn parse_bool(info: &str, key: &str) -> bool {
    info.lines().any(|l| {
        let l = l.trim();
        l.strip_prefix(key)
            .map(|v| v.trim() == "yes")
            .unwrap_or(false)
    })
}

pub fn bt_poll(tx: Sender<NetMsg>) {
    spawn(move || {
        let Some((ok, show)) = run("bluetoothctl", &["show"]) else {
            let _ = tx.send(NetMsg::Bt {
                available: false,
                powered: false,
                devices: vec![],
            });
            return;
        };
        let available = ok && show.contains("Controller");
        let powered = parse_bool(&show, "Powered:");
        let mut devices = Vec::new();
        if available && powered {
            if let Some((_, list)) = run("bluetoothctl", &["devices"]) {
                for l in list.lines() {
                    let mut it = l.splitn(3, ' ');
                    if it.next() != Some("Device") {
                        continue;
                    }
                    let (Some(mac), Some(name)) = (it.next(), it.next()) else {
                        continue;
                    };
                    let info = run("bluetoothctl", &["info", mac])
                        .map(|(_, s)| s)
                        .unwrap_or_default();
                    let battery = info.lines().find_map(|l| {
                        let l = l.trim();
                        let rest = l.strip_prefix("Battery Percentage:")?;
                        let open = rest.find('(')?;
                        rest[open + 1..]
                            .trim_end_matches(')')
                            .trim()
                            .parse::<u8>()
                            .ok()
                    });
                    devices.push(BtDevice {
                        mac: mac.to_string(),
                        name: name.to_string(),
                        connected: parse_bool(&info, "Connected:"),
                        paired: parse_bool(&info, "Paired:"),
                        trusted: parse_bool(&info, "Trusted:"),
                        battery,
                    });
                }
            }
        }
        let _ = tx.send(NetMsg::Bt {
            available,
            powered,
            devices,
        });
    });
}

pub fn bt_cmd(tx: Sender<NetMsg>, args: Vec<String>) {
    spawn(move || {
        let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let _ = run("bluetoothctl", &a);
        let _ = tx.send(NetMsg::BtCmdDone);
    });
}

/// Pair then connect (BlueZ usually wants both for new devices).
pub fn bt_pair(tx: Sender<NetMsg>, mac: String) {
    spawn(move || {
        let _ = run("bluetoothctl", &["pair", &mac]);
        let _ = run("bluetoothctl", &["trust", &mac]);
        let _ = run("bluetoothctl", &["connect", &mac]);
        let _ = tx.send(NetMsg::BtCmdDone);
    });
}

pub fn bt_scan(tx: Sender<NetMsg>) {
    spawn(move || {
        let _ = run("bluetoothctl", &["--timeout", "10", "scan", "on"]);
        let _ = tx.send(NetMsg::BtScanDone);
    });
}
