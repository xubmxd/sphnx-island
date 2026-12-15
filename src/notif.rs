//! Notification store + org.freedesktop.Notifications D-Bus server (zbus, blocking).

use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

pub const MAX_NOTIFS: usize = 10;

#[derive(Clone, Debug)]
pub struct Notif {
    pub id: u32,
    pub app: String,
    pub summary: String,
    pub body: String,
}

pub enum Msg {
    Notify(Notif),
    Close(u32),
}

#[derive(Default)]
pub struct Store {
    pub list: Vec<Notif>,
    pub latest: Option<Notif>,
}

impl Store {
    pub fn add(&mut self, n: Notif) {
        if let Some(slot) = self.list.iter_mut().find(|x| x.id == n.id) {
            *slot = n.clone();
        } else {
            while self.list.len() >= MAX_NOTIFS {
                self.list.remove(0);
            }
            self.list.push(n.clone());
        }
        self.latest = Some(n);
    }

    pub fn remove(&mut self, id: u32) {
        self.list.retain(|n| n.id != id);
        if self.latest.as_ref().map(|n| n.id) == Some(id) {
            self.latest = self.list.last().cloned();
        }
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.latest = None;
    }
}

/// Strip tags, decode basic entities, collapse whitespace.
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            _ => out.push(c),
        }
    }
    let out = out
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Server {
    tx: Sender<Msg>,
    next: Arc<AtomicU32>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<String> {
        vec!["body".to_string()]
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &mut self,
        app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        _actions: Vec<String>,
        _hints: HashMap<String, zbus::zvariant::Value<'_>>,
        _expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id > 0 {
            replaces_id
        } else {
            self.next.fetch_add(1, Ordering::Relaxed)
        };
        let _ = self.tx.send(Msg::Notify(Notif {
            id,
            app: clean(&app_name),
            summary: clean(&summary),
            body: clean(&body),
        }));
        id
    }

    fn close_notification(&self, id: u32) {
        let _ = self.tx.send(Msg::Close(id));
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "island-shell".into(),
            "island".into(),
            "0.2".into(),
            "1.2".into(),
        )
    }
}

/// Keep the returned connection alive for as long as the server should run.
pub fn start_server(tx: Sender<Msg>) -> Result<zbus::blocking::Connection, zbus::Error> {
    let server = Server {
        tx,
        next: Arc::new(AtomicU32::new(1)),
    };
    zbus::blocking::connection::Builder::session()?
        .name("org.freedesktop.Notifications")?
        .serve_at("/org/freedesktop/Notifications", server)?
        .build()
}
