//! Agent daemon client and UI-side model.
//!
//! The Python agent runs as a detached daemon (`agent.py --serve`) and speaks newline-delimited
//! JSON over `$XDG_RUNTIME_DIR/island-agent.sock`. This module spawns it on demand, keeps the
//! connection alive, and mirrors the daemon's transcript/status into `AgentModel`.
//!
//! Worker thread -> calloop channel, exactly like `tray`, `net`, `lyrics` and `mpris`.

use serde_json::{json, Value};
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub const MAX_ENTRIES: usize = 240;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    User,
    Agent,
    Action,
    Output,
    Note,
    Error,
}

impl Role {
    fn parse(s: &str) -> Role {
        match s {
            "user" => Role::User,
            "agent" => Role::Agent,
            "action" => Role::Action,
            "note" => Role::Note,
            "error" => Role::Error,
            _ => Role::Output,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub role: Role,
    pub text: String,
    pub detail: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    #[default]
    Offline,
    Idle,
    Thinking,
    Running,
    Approval,
    Done,
    Error,
}

impl Status {
    fn parse(s: &str) -> Status {
        match s {
            "idle" => Status::Idle,
            "thinking" => Status::Thinking,
            "running" => Status::Running,
            "approval" => Status::Approval,
            "done" => Status::Done,
            "error" => Status::Error,
            _ => Status::Offline,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Status::Offline => "Offline",
            Status::Idle => "Ready",
            Status::Thinking => "Thinking…",
            Status::Running => "Working…",
            Status::Approval => "Needs approval",
            Status::Done => "Done",
            Status::Error => "Error",
        }
    }

    /// Continuous redraw (spinner) while the agent is doing something.
    pub fn busy(self) -> bool {
        matches!(self, Status::Thinking | Status::Running | Status::Approval)
    }
}

#[derive(Clone, Debug)]
pub struct Approval {
    pub id: u64,
    pub action: String,
    pub payload: String,
    pub prompt: String,
}

#[derive(Clone, Debug)]
pub enum AgentEvent {
    Entry(Entry),
    Status(Status),
    Approval(Approval),
    ApprovalClear { auto: bool },
    Auto(bool),
    Full(bool),
    Clear,
}

#[derive(Clone, Debug)]
pub enum AgentMsg {
    Connected(bool),
    Snapshot {
        entries: Vec<Entry>,
        status: Status,
        auto: bool,
        full: bool,
        approval: Option<Approval>,
    },
    Event(AgentEvent),
    Disconnected,
    /// The socket could not be reached (daemon not installed, wrong command, …).
    Offline(String),
    /// The daemon answered with a protocol error while still connected.
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    Yes,
    No,
    Auto,
}

impl Decision {
    fn wire(self) -> &'static str {
        match self {
            Decision::Yes => "yes",
            Decision::No => "no",
            Decision::Auto => "auto",
        }
    }
}

pub enum AgentCmd {
    SetEnabled(bool),
    SetAuto(bool),
    SetFullAccess(bool),
    SetCmd(String),
    Send(String),
    Approve { id: u64, decision: Decision },
    Cancel,
    Clear,
}

#[derive(Clone, Debug)]
pub struct AgentModel {
    pub entries: Vec<Entry>,
    pub status: Status,
    pub approval: Option<Approval>,
    pub auto: bool,
    /// full access: approvals are skipped (the daemon still refuses catastrophic commands)
    pub full: bool,
    pub connected: bool,
    pub unread: bool,
    pub last_error: Option<String>,
}

impl Default for AgentModel {
    fn default() -> Self {
        AgentModel {
            entries: Vec::new(),
            status: Status::Offline,
            approval: None,
            auto: false,
            full: false,
            connected: false,
            unread: false,
            last_error: None,
        }
    }
}

impl AgentModel {
    pub fn new() -> Self {
        Self::default()
    }

    fn push(&mut self, role: Role, text: impl Into<String>, detail: impl Into<String>) {
        self.entries.push(Entry {
            role,
            text: text.into(),
            detail: detail.into(),
        });
        if self.entries.len() > MAX_ENTRIES {
            let drop = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..drop);
        }
    }

    pub fn apply(&mut self, msg: AgentMsg) {
        match msg {
            AgentMsg::Connected(true) => {
                self.connected = true;
                self.last_error = None;
                if self.status == Status::Offline {
                    self.status = Status::Idle;
                }
            }
            AgentMsg::Connected(false) | AgentMsg::Disconnected => {
                self.connected = false;
                self.status = Status::Offline;
                self.approval = None;
            }
            AgentMsg::Snapshot {
                entries,
                status,
                auto,
                full,
                approval,
            } => {
                self.entries = entries;
                self.status = status;
                self.auto = auto;
                self.full = full;
                self.approval = approval;
                self.connected = true;
                self.last_error = None;
            }
            AgentMsg::Failed(e) => {
                if self.last_error.as_deref() != Some(e.as_str()) {
                    self.push(Role::Error, e.clone(), "");
                }
                self.last_error = Some(e);
                self.status = Status::Error;
            }
            AgentMsg::Offline(e) => {
                if self.last_error.as_deref() != Some(e.as_str()) {
                    self.push(Role::Error, e.clone(), "");
                }
                self.last_error = Some(e);
                self.status = Status::Offline;
                self.connected = false;
                self.approval = None;
            }
            AgentMsg::Event(ev) => match ev {
                AgentEvent::Entry(e) => self.push(e.role, e.text, e.detail),
                AgentEvent::Status(s) => self.status = s,
                AgentEvent::Approval(a) => {
                    self.approval = Some(a);
                    // The daemon owns `status=approval`; mirror it so an older daemon that
                    // only sends the card still flips the header/ring out of "working".
                    self.status = Status::Approval;
                }
                AgentEvent::ApprovalClear { auto } => {
                    self.approval = None;
                    self.auto = auto;
                    if self.status == Status::Approval {
                        self.status = Status::Running;
                    }
                }
                AgentEvent::Auto(on) => self.auto = on,
                AgentEvent::Full(on) => self.full = on,
                AgentEvent::Clear => self.entries.clear(),
            },
        }
    }

    pub fn visible_on_open(&mut self) {
        self.unread = false;
    }
}

// ---------------------------------------------------------------- wire parsing

fn str_field(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

fn parse_entry(v: &Value) -> Option<Entry> {
    let role = Role::parse(&str_field(v, "role"));
    let text = str_field(v, "text");
    let detail = str_field(v, "detail");
    Some(Entry { role, text, detail })
}

fn parse_approval(v: &Value) -> Option<Approval> {
    let id = v.get("id").and_then(|x| x.as_u64())?;
    let payload = match v.get("payload") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    Some(Approval {
        id,
        action: str_field(v, "action"),
        payload,
        prompt: str_field(v, "prompt"),
    })
}

/// Parse one daemon line. Unknown message types and malformed lines are ignored.
pub fn parse_wire(line: &str) -> Option<AgentMsg> {
    let v: Value = serde_json::from_str(line).ok()?;
    let typ = v.get("type")?.as_str()?;
    match typ {
        "snapshot" => {
            let entries = v
                .get("entries")
                .and_then(|x| x.as_array())
                .map(|a| a.iter().filter_map(parse_entry).collect())
                .unwrap_or_default();
            Some(AgentMsg::Snapshot {
                entries,
                status: Status::parse(&str_field(&v, "status")),
                auto: v.get("auto").and_then(|x| x.as_bool()).unwrap_or(false),
                full: v
                    .get("full_access")
                    .and_then(|x| x.as_bool())
                    .unwrap_or(false),
                approval: v.get("approval").and_then(parse_approval),
            })
        }
        "event" => {
            let kind = str_field(&v, "kind");
            let ev = match kind.as_str() {
                "entry" => {
                    let e = v.get("entry").and_then(parse_entry)?;
                    AgentEvent::Entry(e)
                }
                "status" => AgentEvent::Status(Status::parse(&str_field(&v, "status"))),
                "approval" => {
                    let a = parse_approval(&v)?;
                    AgentEvent::Approval(a)
                }
                "approval_clear" => AgentEvent::ApprovalClear {
                    auto: v.get("auto").and_then(|x| x.as_bool()).unwrap_or(false),
                },
                "auto" => AgentEvent::Auto(v.get("on").and_then(|x| x.as_bool()).unwrap_or(false)),
                "full_access" => {
                    AgentEvent::Full(v.get("on").and_then(|x| x.as_bool()).unwrap_or(false))
                }
                "clear" => AgentEvent::Clear,
                _ => return None,
            };
            Some(AgentMsg::Event(ev))
        }
        "error" => Some(AgentMsg::Failed(str_field(&v, "text"))),
        "pong" => None,
        _ => None,
    }
}

// ---------------------------------------------------------------- client thread

fn runtime_dir() -> String {
    match std::env::var("XDG_RUNTIME_DIR") {
        Ok(v) if !v.is_empty() => v,
        _ => format!("/run/user/{}", unsafe { libc::getuid() }),
    }
}

pub fn socket_path() -> String {
    format!("{}/island-agent.sock", runtime_dir())
}

fn spawn_daemon(cmd: &str) {
    let cmd = cmd.trim();
    if cmd.is_empty() {
        return;
    }
    // Detached: the daemon must outlive the island and a closed chat window.
    let script = format!("setsid -f {cmd} >>/tmp/island-agent.log 2>&1 </dev/null");
    let _ = std::process::Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

fn connect(sock: &str, cmd: &str, last_spawn: &mut Option<Instant>) -> Option<UnixStream> {
    for attempt in 0..25 {
        if let Ok(s) = UnixStream::connect(sock) {
            return Some(s);
        }
        let may_spawn = last_spawn
            .map(|t| t.elapsed() > Duration::from_secs(5))
            .unwrap_or(true);
        if attempt == 0 && may_spawn {
            spawn_daemon(cmd);
            *last_spawn = Some(Instant::now());
        }
        thread::sleep(Duration::from_millis(80));
    }
    None
}

fn send_obj(w: &mut UnixStream, v: Value) -> bool {
    let mut s = v.to_string();
    s.push('\n');
    w.write_all(s.as_bytes()).and_then(|_| w.flush()).is_ok()
}

fn write_cmd(w: &mut UnixStream, cmd: AgentCmd) -> bool {
    match cmd {
        AgentCmd::SetEnabled(_) | AgentCmd::SetCmd(_) => true,
        AgentCmd::SetAuto(on) => send_obj(w, json!({"v":1,"type":"set_auto","on":on})),
        AgentCmd::SetFullAccess(on) => send_obj(w, json!({"v":1,"type":"set_full_access","on":on})),
        AgentCmd::Send(text) => send_obj(w, json!({"v":1,"type":"task","text":text})),
        AgentCmd::Approve { id, decision } => send_obj(
            w,
            json!({"v":1,"type":"approval","id":id,"decision":decision.wire()}),
        ),
        AgentCmd::Cancel => send_obj(w, json!({"v":1,"type":"cancel"})),
        AgentCmd::Clear => send_obj(w, json!({"v":1,"type":"clear"})),
    }
}

/// Start the client thread. `enabled` / `agent_cmd` come from the config.
pub fn spawn(tx: Sender<AgentMsg>, rx: Receiver<AgentCmd>, enabled: bool, agent_cmd: String) {
    let _ = thread::Builder::new()
        .name("agent".into())
        .spawn(move || manager(tx, rx, enabled, agent_cmd));
}

fn manager(tx: Sender<AgentMsg>, rx: Receiver<AgentCmd>, mut enabled: bool, mut cmd: String) {
    let sock = socket_path();
    let mut last_spawn: Option<Instant> = None;
    let mut auto = false;
    let mut full = false;
    let mut queued_send: Option<String> = None;
    let mut backoff = 300u64;

    loop {
        if !enabled {
            match rx.recv() {
                Ok(AgentCmd::SetEnabled(true)) => {
                    enabled = true;
                    backoff = 300;
                }
                Ok(AgentCmd::SetAuto(on)) => auto = on,
                Ok(AgentCmd::SetFullAccess(on)) => full = on,
                Ok(AgentCmd::SetCmd(c)) => cmd = c,
                Ok(AgentCmd::Send(t)) => queued_send = Some(t),
                Ok(AgentCmd::Approve { .. }) | Ok(AgentCmd::Cancel) | Ok(AgentCmd::Clear) => {}
                Ok(AgentCmd::SetEnabled(false)) => {}
                Err(_) => return,
            }
            continue;
        }

        let Some(stream) = connect(&sock, &cmd, &mut last_spawn) else {
            let _ = tx.send(AgentMsg::Offline(
                "agent daemon unavailable (check the Agent command in Settings)".into(),
            ));
            // Stay responsive: allow SetEnabled(false) / a fixed command path to take effect.
            let deadline = Instant::now() + Duration::from_millis(1600);
            while Instant::now() < deadline {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(AgentCmd::SetEnabled(false)) => {
                        enabled = false;
                        break;
                    }
                    Ok(AgentCmd::SetEnabled(true)) => {}
                    Ok(AgentCmd::SetAuto(on)) => auto = on,
                    Ok(AgentCmd::SetFullAccess(on)) => full = on,
                    Ok(AgentCmd::SetCmd(c)) => cmd = c,
                    Ok(AgentCmd::Send(t)) => queued_send = Some(t),
                    Ok(AgentCmd::Approve { .. }) | Ok(AgentCmd::Cancel) | Ok(AgentCmd::Clear) => {}
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            continue;
        };

        let _ = tx.send(AgentMsg::Connected(true));
        let mut writer = stream.try_clone().ok();
        if let Some(w) = writer.as_mut() {
            let _ = send_obj(w, json!({"v":1,"type":"set_auto","on":auto}));
            let _ = send_obj(w, json!({"v":1,"type":"set_full_access","on":full}));
            if let Some(text) = queued_send.take() {
                let _ = send_obj(w, json!({"v":1,"type":"task","text":text}));
            }
        }

        let closed = Arc::new(AtomicBool::new(false));
        let closed_reader = closed.clone();
        let tx_reader = tx.clone();
        let reader = thread::Builder::new()
            .name("agent-read".into())
            .spawn(move || {
                let mut br = BufReader::new(stream);
                let mut line = String::new();
                loop {
                    line.clear();
                    match br.read_line(&mut line) {
                        Ok(0) => break,
                        Ok(_) => {
                            if let Some(m) = parse_wire(line.trim_end()) {
                                if tx_reader.send(m).is_err() {
                                    break;
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
                closed_reader.store(true, Ordering::Relaxed);
                let _ = tx_reader.send(AgentMsg::Disconnected);
            })
            .ok();

        loop {
            match rx.recv_timeout(Duration::from_millis(120)) {
                Ok(AgentCmd::SetEnabled(false)) => {
                    enabled = false;
                    break;
                }
                Ok(AgentCmd::SetEnabled(true)) => {}
                Ok(AgentCmd::SetAuto(on)) => {
                    auto = on;
                    if let Some(w) = writer.as_mut() {
                        if !write_cmd(w, AgentCmd::SetAuto(on)) {
                            break;
                        }
                    }
                }
                Ok(AgentCmd::SetFullAccess(on)) => {
                    full = on;
                    if let Some(w) = writer.as_mut() {
                        if !write_cmd(w, AgentCmd::SetFullAccess(on)) {
                            break;
                        }
                    }
                }
                Ok(AgentCmd::SetCmd(c)) => {
                    cmd = c;
                    break;
                }
                Ok(c) => {
                    if let Some(w) = writer.as_mut() {
                        if !write_cmd(w, c) {
                            break;
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if closed.load(Ordering::Relaxed) {
                break;
            }
        }

        // Unblock a reader that is waiting on read_line, then let it report the disconnect.
        if let Some(w) = writer.as_ref() {
            let _ = w.shutdown(Shutdown::Both);
        }
        drop(writer);
        if let Some(r) = reader {
            let _ = r.join();
        }
        let _ = tx.send(AgentMsg::Disconnected);
        if enabled {
            thread::sleep(Duration::from_millis(backoff));
            backoff = (backoff * 2).min(3000);
        } else {
            backoff = 300;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_snapshot() {
        let line = r#"{"v":1,"type":"snapshot","connected":true,"status":"approval","auto":true,"approval":{"id":7,"action":"run_cmd","payload":"rm -rf /tmp/x","prompt":"Execute command?"},"entries":[{"role":"user","text":"hi","detail":""},{"role":"agent","text":"ok","detail":""}]}"#;
        let msg = parse_wire(line).unwrap();
        match msg {
            AgentMsg::Snapshot {
                entries,
                status,
                auto,
                full,
                approval,
            } => {
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[0].role, Role::User);
                assert_eq!(status, Status::Approval);
                assert!(auto);
                assert!(!full);
                assert_eq!(approval.unwrap().id, 7);
            }
            _ => panic!("wrong message"),
        }
    }

    #[test]
    fn parses_events() {
        let msg = parse_wire(r#"{"v":1,"type":"event","kind":"entry","entry":{"role":"output","text":"x","detail":"y"}}"#).unwrap();
        match msg {
            AgentMsg::Event(AgentEvent::Entry(e)) => {
                assert_eq!(e.role, Role::Output);
                assert_eq!(e.detail, "y");
            }
            _ => panic!("wrong message"),
        }
        let msg =
            parse_wire(r#"{"v":1,"type":"event","kind":"status","status":"running"}"#).unwrap();
        assert!(matches!(
            msg,
            AgentMsg::Event(AgentEvent::Status(Status::Running))
        ));
        let msg = parse_wire(r#"{"v":1,"type":"event","kind":"approval","id":3,"action":"edit_file","payload":{"path":"/x"},"prompt":"?"}"#).unwrap();
        match msg {
            AgentMsg::Event(AgentEvent::Approval(a)) => {
                assert_eq!(a.id, 3);
                assert!(a.payload.contains("/x"));
            }
            _ => panic!("wrong message"),
        }
    }

    #[test]
    fn trims_entries() {
        let mut m = AgentModel::new();
        for i in 0..(MAX_ENTRIES + 20) {
            m.apply(AgentMsg::Event(AgentEvent::Entry(Entry {
                role: Role::Output,
                text: i.to_string(),
                detail: String::new(),
            })));
        }
        assert_eq!(m.entries.len(), MAX_ENTRIES);
        assert_eq!(
            m.entries.last().unwrap().text,
            (MAX_ENTRIES + 19).to_string()
        );
    }

    #[test]
    fn failed_does_not_spam_entries() {
        let mut m = AgentModel::new();
        m.apply(AgentMsg::Failed("down".into()));
        m.apply(AgentMsg::Failed("down".into()));
        assert_eq!(m.entries.len(), 1);
        assert_eq!(m.status, Status::Error);
    }

    #[test]
    fn approval_card_sets_status() {
        let mut m = AgentModel::new();
        m.apply(AgentMsg::Event(AgentEvent::Status(Status::Running)));
        let card = parse_wire(
            r#"{"v":1,"type":"event","kind":"approval","id":3,"action":"run_cmd","payload":"rm -rf /x","prompt":"?"}"#,
        )
        .unwrap();
        m.apply(card);
        assert_eq!(m.status, Status::Approval);
        assert_eq!(m.approval.as_ref().unwrap().id, 3);
        m.apply(AgentMsg::Event(AgentEvent::ApprovalClear { auto: false }));
        assert_eq!(m.status, Status::Running);
        assert!(m.approval.is_none());
    }

    #[test]
    fn full_access_round_trips() {
        let mut m = AgentModel::new();
        assert!(!m.full);
        let snap =
            parse_wire(r#"{"v":1,"type":"snapshot","auto":false,"full_access":true,"entries":[]}"#)
                .unwrap();
        m.apply(snap);
        assert!(m.full && !m.auto);
        // `always` on an approval card only turns on auto, never full access.
        m.apply(AgentMsg::Event(AgentEvent::ApprovalClear { auto: true }));
        assert!(m.auto && m.full);
        m.apply(parse_wire(r#"{"v":1,"type":"event","kind":"full_access","on":false}"#).unwrap());
        assert!(!m.full);
    }

    #[test]
    fn auto_is_not_a_status() {
        assert_eq!(Status::parse("auto"), Status::Offline);
        assert!(Status::Approval.busy());
        assert!(!Status::Done.busy());
    }
}
