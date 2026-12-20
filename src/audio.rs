//! PipeWire / PulseAudio device model: default sink/source discovery and microphone mute.
//! External `pactl` / `wpctl` calls run in short-lived threads and report back through a calloop
//! channel, mirroring `net.rs`.

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::process::{Command, Stdio};

#[derive(Clone, Debug, PartialEq)]
pub struct AudioDevice {
    pub name: String,
    pub desc: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioProfile {
    pub name: String,
    pub desc: String,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioCard {
    pub name: String,
    pub desc: String,
    pub active: String,
    pub profiles: Vec<AudioProfile>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioApp {
    pub id: u32,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioState {
    pub sinks: Vec<AudioDevice>,
    pub sources: Vec<AudioDevice>,
    pub cards: Vec<AudioCard>,
    pub apps: Vec<AudioApp>,
    pub default_sink: String,
    pub default_source: String,
    pub mic_muted: bool,
    pub mic_volume: f32,
    pub available: bool,
}

impl Default for AudioState {
    fn default() -> Self {
        AudioState {
            sinks: Vec::new(),
            sources: Vec::new(),
            cards: Vec::new(),
            apps: Vec::new(),
            default_sink: String::new(),
            default_source: String::new(),
            mic_muted: false,
            mic_volume: 0.0,
            available: false,
        }
    }
}

impl AudioState {
    pub fn default_sink_desc(&self) -> String {
        device_desc(&self.sinks, &self.default_sink)
    }

    pub fn default_source_desc(&self) -> String {
        device_desc(&self.sources, &self.default_source)
    }

    pub fn active_profile_desc(&self) -> String {
        self.cards
            .iter()
            .find_map(|c| {
                c.profiles
                    .iter()
                    .find(|p| p.name == c.active)
                    .map(|p| {
                        if p.desc.is_empty() {
                            c.active.clone()
                        } else {
                            p.desc.clone()
                        }
                    })
            })
            .unwrap_or_else(|| "None".to_string())
    }
}

fn device_desc(devices: &[AudioDevice], name: &str) -> String {
    if name.is_empty() {
        return "None".to_string();
    }
    devices
        .iter()
        .find(|d| d.name == name)
        .map(|d| {
            if d.desc.is_empty() {
                d.name.clone()
            } else {
                d.desc.clone()
            }
        })
        .unwrap_or_else(|| name.to_string())
}

pub enum AudioMsg {
    State(AudioState),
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

fn spawn<F: FnOnce() + Send + 'static>(f: F) {
    let _ = std::thread::Builder::new().name("audio".into()).spawn(f);
}

/// Parse `pactl list sinks` / `pactl list sources` into devices.
/// `header` is the section prefix (`"Sink #"` or `"Source #"`). `skip_monitor` drops the
/// `.monitor` pseudo-sources that mirror output devices.
pub fn parse_pactl_list(text: &str, header: &str, skip_monitor: bool) -> Vec<AudioDevice> {
    fn push(
        out: &mut Vec<AudioDevice>,
        name: &mut Option<String>,
        desc: &mut Option<String>,
        skip_monitor: bool,
    ) {
        if let Some(name) = name.take() {
            if !(skip_monitor && name.ends_with(".monitor")) {
                out.push(AudioDevice {
                    name,
                    desc: desc.take().unwrap_or_default(),
                });
            }
        }
        *desc = None;
    }

    let mut out = Vec::new();
    let mut name = None;
    let mut desc = None;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with(header) {
            push(&mut out, &mut name, &mut desc, skip_monitor);
        } else if let Some(v) = t.strip_prefix("Name:") {
            name = Some(v.trim().to_string());
        } else if let Some(v) = t.strip_prefix("Description:") {
            desc = Some(v.trim().to_string());
        }
    }
    push(&mut out, &mut name, &mut desc, skip_monitor);
    out
}


/// Parse `pactl list cards` into cards + profiles.
fn parse_pactl_cards(text: &str) -> Vec<AudioCard> {
    let mut out: Vec<AudioCard> = Vec::new();
    let mut cur: Option<AudioCard> = None;
    let mut in_profiles = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("Card #") {
            if let Some(c) = cur.take() {
                out.push(c);
            }
            cur = Some(AudioCard {
                name: String::new(),
                desc: String::new(),
                active: String::new(),
                profiles: Vec::new(),
            });
            in_profiles = false;
            continue;
        }
        let Some(card) = cur.as_mut() else {
            continue;
        };
        if let Some(v) = t.strip_prefix("Name:") {
            if card.name.is_empty() {
                card.name = v.trim().to_string();
            }
        } else if let Some(v) = t.strip_prefix("device.description = ") {
            if card.desc.is_empty() {
                card.desc = v.trim().trim_matches('"').to_string();
            }
        } else if t.starts_with("Profiles:") {
            in_profiles = true;
        } else if let Some(v) = t.strip_prefix("Active Profile:") {
            card.active = v.trim().to_string();
            in_profiles = false;
        } else if in_profiles {
            if let Some((name, rest)) = t.split_once(':') {
                let available = rest.contains("available: yes");
                let desc = rest.split(" (").next().unwrap_or("").trim().to_string();
                card.profiles.push(AudioProfile {
                    name: name.trim().to_string(),
                    desc,
                    available,
                });
            }
        }
    }
    if let Some(c) = cur {
        out.push(c);
    }
    out
}

fn first_percent(s: &str) -> Option<f32> {
    let pct = s.find('%')?;
    let bytes = s.as_bytes();
    let mut end = pct;
    while end > 0 && (bytes[end - 1] == b' ' || bytes[end - 1] == b'.') {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
        start -= 1;
    }
    s[start..end].parse::<f32>().ok().map(|v| (v / 100.0).clamp(0.0, 1.0))
}

/// Parse `pactl list sink-inputs` into per-application volume rows.
fn parse_sink_inputs(text: &str) -> Vec<AudioApp> {
    let mut out: Vec<AudioApp> = Vec::new();
    let mut cur: Option<AudioApp> = None;
    let mut media_name: Option<String> = None;
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Sink Input #") {
            if let Some(a) = cur.take() {
                out.push(a);
            }
            cur = Some(AudioApp {
                id: rest.trim().parse().unwrap_or(0),
                name: String::new(),
                volume: 0.0,
                muted: false,
            });
            media_name = None;
            continue;
        }
        let Some(app) = cur.as_mut() else {
            continue;
        };
        if t.starts_with("Volume:") {
            if let Some(v) = first_percent(t) {
                app.volume = v;
            }
        } else if t.starts_with("Mute:") {
            app.muted = t.contains("yes");
        } else if let Some(v) = t.strip_prefix("application.name = ") {
            app.name = v.trim().trim_matches('"').to_string();
        } else if app.name.is_empty() {
            if let Some(v) = t.strip_prefix("media.name = ") {
                media_name = Some(v.trim().trim_matches('"').to_string());
            } else if let Some(v) = t.strip_prefix("process.binary = ") {
                app.name = v.trim().trim_matches('"').to_string();
            }
        }
    }
    if let Some(a) = cur {
        out.push(a);
    }
    for a in &mut out {
        if a.name.is_empty() {
            if let Some(m) = media_name.take() {
                a.name = m;
            } else {
                a.name = "Application".to_string();
            }
        }
    }
    out
}

fn get_default(kind: &str) -> String {
    let arg = format!("get-default-{kind}");
    run("pactl", &[&arg])
        .filter(|(ok, _)| *ok)
        .map(|(_, s)| s.trim().to_string())
        .unwrap_or_default()
}

fn read_state() -> AudioState {
    let (available, sinks_text) = match run("pactl", &["list", "sinks"]) {
        Some((ok, s)) => (ok, s),
        None => (false, String::new()),
    };
    let sinks = if available {
        parse_pactl_list(&sinks_text, "Sink #", false)
    } else {
        Vec::new()
    };
    let sources = if available {
        run("pactl", &["list", "sources"])
            .filter(|(ok, _)| *ok)
            .map(|(_, s)| parse_pactl_list(&s, "Source #", true))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut default_sink = get_default("sink");
    if default_sink.is_empty() {
        default_sink = sinks.first().map(|d| d.name.clone()).unwrap_or_default();
    }
    let mut default_source = get_default("source");
    if default_source.is_empty() {
        default_source = sources.first().map(|d| d.name.clone()).unwrap_or_default();
    }
    let cards = if available {
        run("pactl", &["list", "cards"])
            .filter(|(ok, _)| *ok)
            .map(|(_, s)| parse_pactl_cards(&s))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let apps = if available {
        run("pactl", &["list", "sink-inputs"])
            .filter(|(ok, _)| *ok)
            .map(|(_, s)| parse_sink_inputs(&s))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let mic_out = run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"])
        .filter(|(ok, _)| *ok)
        .map(|(_, s)| s)
        .unwrap_or_default();
    let mic_muted = mic_out.contains("[MUTED]");
    let mic_volume = mic_out
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<f32>().ok())
        .unwrap_or(0.0);
    AudioState {
        sinks,
        sources,
        cards,
        apps,
        default_sink,
        default_source,
        mic_muted,
        mic_volume,
        available,
    }
}

fn send_state(tx: Sender<AudioMsg>) {
    let _ = tx.send(AudioMsg::State(read_state()));
}

pub fn poll(tx: Sender<AudioMsg>) {
    spawn(move || send_state(tx));
}

pub fn set_default_sink(tx: Sender<AudioMsg>, name: String) {
    spawn(move || {
        let _ = run("pactl", &["set-default-sink", &name]);
        send_state(tx);
    });
}

pub fn set_default_source(tx: Sender<AudioMsg>, name: String) {
    spawn(move || {
        let _ = run("pactl", &["set-default-source", &name]);
        send_state(tx);
    });
}

pub fn toggle_mic_mute(tx: Sender<AudioMsg>) {
    spawn(move || {
        let _ = run(
            "wpctl",
            &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"],
        );
        send_state(tx);
    });
}

pub fn set_card_profile(tx: Sender<AudioMsg>, card: String, profile: String) {
    spawn(move || {
        let _ = run("pactl", &["set-card-profile", &card, &profile]);
        send_state(tx);
    });
}

pub fn set_app_volume(tx: Sender<AudioMsg>, id: u32, volume: f32) {
    spawn(move || {
        let pct = (volume.clamp(0.0, 1.0) * 100.0).round() as i32;
        let arg = id.to_string();
        let vol = format!("{pct}%");
        let _ = run("pactl", &["set-sink-input-volume", &arg, &vol]);
        send_state(tx);
    });
}

pub fn set_mic_volume(tx: Sender<AudioMsg>, volume: f32) {
    spawn(move || {
        let v = volume.clamp(0.0, 1.0);
        let _ = run(
            "wpctl",
            &[
                "set-volume",
                "-l",
                "1.0",
                "@DEFAULT_AUDIO_SOURCE@",
                &format!("{v:.2}"),
            ],
        );
        send_state(tx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SINKS: &str = "\tSink #55\n\t\tName: alsa_output.pci-0000_00_1f.3.analog-stereo\n\t\tDescription: Built-in Audio Analog Stereo\n\t\tState: SUSPENDED\n\tSink #56\n\t\tName: bluez_output.aa:bb.cc:dd:ee:ff.1\n\t\tDescription: WH-1000XM5\n";

    const SOURCES: &str = "\tSource #55\n\t\tName: alsa_output.pci-0000_00_1f.3.analog-stereo.monitor\n\t\tDescription: Monitor of Built-in Audio Analog Stereo\n\tSource #56\n\t\tName: alsa_input.pci-0000_00_1f.3.analog-stereo\n\t\tDescription: Built-in Audio Analog Stereo\n";

    #[test]
    fn parses_sinks_with_descriptions() {
        let v = parse_pactl_list(SINKS, "Sink #", false);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "alsa_output.pci-0000_00_1f.3.analog-stereo");
        assert_eq!(v[0].desc, "Built-in Audio Analog Stereo");
        assert_eq!(v[1].desc, "WH-1000XM5");
    }

    #[test]
    fn hides_monitor_pseudo_sources() {
        let v = parse_pactl_list(SOURCES, "Source #", true);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "alsa_input.pci-0000_00_1f.3.analog-stereo");
        assert_eq!(v[0].desc, "Built-in Audio Analog Stereo");
    }

    #[test]
    fn device_labels_fall_back_to_the_device_name() {
        let st = AudioState {
            sinks: vec![AudioDevice {
                name: "sink.a".into(),
                desc: "Desk speakers".into(),
            }],
            default_sink: "sink.a".into(),
            ..Default::default()
        };
        assert_eq!(st.default_sink_desc(), "Desk speakers");
        assert_eq!(st.default_source_desc(), "None");
    }
    #[test]
    fn parses_card_profiles_and_sink_inputs() {
        let cards = "\tCard #1\n\t\tName: alsa_card.pci\n\t\tProperties:\n\t\t\tdevice.description = \"Built-in Audio\"\n\t\tProfiles:\n\t\t\toff: Off (sinks: 0, sources: 0, available: yes)\n\t\t\toutput:analog-stereo: Analog Stereo Output (sinks: 1, sources: 0, available: yes)\n\t\tActive Profile: output:analog-stereo\n";
        let c = parse_pactl_cards(cards);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].desc, "Built-in Audio");
        assert_eq!(c[0].active, "output:analog-stereo");
        assert_eq!(c[0].profiles.len(), 2);
        assert!(c[0].profiles[1].available);
        let apps = "Sink Input #55\n\tVolume: front-left: 32768 /  50% / -6.00 dB, front-right: 32768 / 50%\n\tMute: no\n\tProperties:\n\t\tapplication.name = \"foot\"\n";
        let a = parse_sink_inputs(apps);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].id, 55);
        assert_eq!(a[0].name, "foot");
        assert!((a[0].volume - 0.5).abs() < 0.02);
        assert!(!a[0].muted);
    }

}
