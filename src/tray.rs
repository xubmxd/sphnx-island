//! System tray: StatusNotifierItem host (+ watcher) over D-Bus, and the tray model.
//!
//! * We own `org.kde.StatusNotifierWatcher` (apps register their item there). If another watcher
//!   already runs, we poll its `RegisteredStatusNotifierItems` instead.
//! * One worker thread polls every item (GetAll, 1.5 s) and sends changes to the UI thread.
//!   Icons are resolved in that thread (theme lookup, SVG, IconPixmap) and sent only when they
//!   change. Menus (com.canonical.dbusmenu) are fetched on demand when a menu is opened.

use crate::icons;
use smithay_client_toolkit::reexports::calloop::channel::Sender;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tiny_skia::Pixmap;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedValue, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Passive,
    Active,
    Attention,
}

pub struct ItemMsg {
    pub service: String,
    pub id: String,
    pub title: String,
    pub status: Status,
    pub tip_title: String,
    pub tip_desc: String,
    pub menu_path: Option<String>,
    pub only_menu: bool,
    pub icon_key: String,
    /// straight-alpha RGBA (ICON_PX square) + accent; None = unchanged since the last message
    pub icon: Option<(Vec<u8>, [u8; 4])>,
}

#[derive(Clone, Debug, Default)]
pub struct MenuItem {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub separator: bool,
    /// 0 none, 1 checkmark, 2 radio
    pub check: u8,
    pub checked: bool,
    pub children: Vec<MenuItem>,
}

pub enum TrayMsg {
    Items(Vec<ItemMsg>),
    Menu {
        service: String,
        items: Vec<MenuItem>,
    },
}

pub enum TrayCmd {
    Activate(String),
    Secondary(String),
    Context(String),
    Scroll(String, i32, bool),
    FetchMenu(String, String),
    MenuEvent(String, String, i32),
    /// settings: false = stop polling and report no items (the watcher keeps running)
    SetActive(bool),
}

// ---------------------------------------------------------------- watcher

struct Watcher {
    items: Arc<Mutex<Vec<String>>>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(
        &mut self,
        service: String,
        #[zbus(header)] hdr: zbus::message::Header<'_>,
    ) {
        let sender = hdr.sender().map(|s| s.to_string()).unwrap_or_default();
        let full = if service.starts_with('/') {
            format!("{sender}{service}")
        } else if service.contains('/') {
            service
        } else {
            format!("{service}/StatusNotifierItem")
        };
        let mut v = self.items.lock().unwrap();
        if !v.contains(&full) {
            v.push(full);
        }
    }

    fn register_status_notifier_host(&mut self, _service: String) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().unwrap().clone()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
}

fn split_service(s: &str) -> (String, String) {
    match s.find('/') {
        Some(i) => (s[..i].to_string(), s[i..].to_string()),
        None => (s.to_string(), "/StatusNotifierItem".to_string()),
    }
}

// ---------------------------------------------------------------- D-Bus helpers

fn unvar<'a, 'b>(v: &'a Value<'b>) -> &'a Value<'b> {
    match v {
        Value::Value(inner) => unvar(inner),
        _ => v,
    }
}

fn val_str(v: &Value) -> Option<String> {
    match unvar(v) {
        Value::Str(s) => Some(s.as_str().to_string()),
        Value::ObjectPath(p) => Some(p.as_str().to_string()),
        _ => None,
    }
}

fn val_bool(v: &Value) -> Option<bool> {
    match unvar(v) {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

fn val_i32(v: &Value) -> Option<i32> {
    match unvar(v) {
        Value::I32(i) => Some(*i),
        _ => None,
    }
}

fn get_all(conn: &Connection, bus: &str, path: &str) -> Option<HashMap<String, OwnedValue>> {
    conn.call_method(
        Some(bus),
        path,
        Some("org.freedesktop.DBus.Properties"),
        "GetAll",
        &("org.kde.StatusNotifierItem",),
    )
    .ok()?
    .body()
    .deserialize::<HashMap<String, OwnedValue>>()
    .ok()
}

fn get_prop(conn: &Connection, bus: &str, path: &str, name: &str) -> Option<OwnedValue> {
    conn.call_method(
        Some(bus),
        path,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &("org.kde.StatusNotifierItem", name),
    )
    .ok()?
    .body()
    .deserialize::<OwnedValue>()
    .ok()
}

/// a(iiay) -> [(w, h, bytes)]
fn parse_pixmaps(v: &Value) -> Vec<(i32, i32, Vec<u8>)> {
    let mut out = Vec::new();
    let Value::Array(arr) = unvar(v) else {
        return out;
    };
    for e in arr.iter() {
        let Value::Structure(st) = unvar(e) else {
            continue;
        };
        let f = st.fields();
        if f.len() < 3 {
            continue;
        }
        let (Some(w), Some(h)) = (val_i32(&f[0]), val_i32(&f[1])) else {
            continue;
        };
        let Value::Array(bytes) = unvar(&f[2]) else {
            continue;
        };
        let data: Vec<u8> = bytes
            .iter()
            .filter_map(|b| {
                if let Value::U8(x) = unvar(b) {
                    Some(*x)
                } else {
                    None
                }
            })
            .collect();
        out.push((w, h, data));
    }
    out
}

// ---------------------------------------------------------------- dbusmenu

fn clean_label(s: &str) -> String {
    // mnemonics: "_File" -> "File", "__" -> "_"
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '_' {
            if it.peek() == Some(&'_') {
                out.push('_');
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_child(v: &Value) -> Option<MenuItem> {
    let Value::Structure(st) = unvar(v) else {
        return None;
    };
    let f = st.fields();
    if f.len() < 3 {
        return None;
    }
    let id = val_i32(&f[0])?;
    let mut item = MenuItem {
        id,
        enabled: true,
        ..Default::default()
    };
    let mut visible = true;
    if let Value::Dict(d) = unvar(&f[1]) {
        for (k, val) in d.iter() {
            let Some(key) = val_str(k) else { continue };
            match key.as_str() {
                "label" => item.label = clean_label(&val_str(val).unwrap_or_default()),
                "enabled" => item.enabled = val_bool(val).unwrap_or(true),
                "visible" => visible = val_bool(val).unwrap_or(true),
                "type" => item.separator = val_str(val).as_deref() == Some("separator"),
                "toggle-type" => {
                    item.check = match val_str(val).as_deref() {
                        Some("checkmark") => 1,
                        Some("radio") => 2,
                        _ => 0,
                    }
                }
                "toggle-state" => item.checked = val_i32(val) == Some(1),
                _ => {}
            }
        }
    }
    if !visible {
        return None;
    }
    if let Value::Array(a) = unvar(&f[2]) {
        item.children = a.iter().filter_map(parse_child).collect();
    }
    Some(item)
}

fn fetch_menu(conn: &Connection, bus: &str, path: &str) -> Vec<MenuItem> {
    let _ = conn.call_method(
        Some(bus),
        path,
        Some("com.canonical.dbusmenu"),
        "AboutToShow",
        &(0i32,),
    );
    let Ok(msg) = conn.call_method(
        Some(bus),
        path,
        Some("com.canonical.dbusmenu"),
        "GetLayout",
        &(0i32, -1i32, Vec::<String>::new()),
    ) else {
        return Vec::new();
    };
    let Ok((_rev, (_id, _props, children))) = msg
        .body()
        .deserialize::<(u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>))>()
    else {
        return Vec::new();
    };
    children.iter().filter_map(|c| parse_child(c)).collect()
}

// ---------------------------------------------------------------- worker thread

type Sig = (
    String,
    String,
    String,
    Status,
    String,
    String,
    Option<String>,
    bool,
    String,
);

struct Resolved {
    msg: ItemMsg,
}

fn resolve_item(
    conn: &Connection,
    service: &str,
    sent: &mut HashMap<String, String>,
) -> Option<Resolved> {
    let (bus, path) = split_service(service);
    let props = get_all(conn, &bus, &path)?;
    let s = |k: &str| props.get(k).and_then(|v| val_str(v)).unwrap_or_default();

    let id = s("Id");
    let title = s("Title");
    let status = match s("Status").as_str() {
        "NeedsAttention" => Status::Attention,
        "Passive" => Status::Passive,
        _ => Status::Active,
    };
    let attention = status == Status::Attention;
    let icon_name = if attention && !s("AttentionIconName").is_empty() {
        s("AttentionIconName")
    } else {
        s("IconName")
    };
    let theme_path = s("IconThemePath");
    let menu_path = props
        .get("Menu")
        .and_then(|v| val_str(v))
        .filter(|p| !p.is_empty() && p != "/NO_DMENU");
    let only_menu = props
        .get("ItemIsMenu")
        .and_then(|v| val_bool(v))
        .unwrap_or(false);

    // tooltip: (icon name, icon data, title, description)
    let (mut tip_title, mut tip_desc) = (String::new(), String::new());
    if let Some(t) = get_prop(&bus_conn(conn), &bus, &path, "ToolTip") {
        if let Value::Structure(st) = unvar(&t) {
            let f = st.fields();
            if f.len() >= 4 {
                tip_title = val_str(&f[2]).unwrap_or_default();
                tip_desc = val_str(&f[3]).unwrap_or_default();
            }
        }
    }

    // icon
    let mut pix_entries: Vec<(i32, i32, Vec<u8>)> = Vec::new();
    let mut pix_hash = 0u64;
    if icon_name.is_empty() {
        let key = if attention {
            "AttentionIconPixmap"
        } else {
            "IconPixmap"
        };
        if let Some(v) = get_prop(conn, &bus, &path, key) {
            pix_entries = parse_pixmaps(&v);
        }
        if pix_entries.is_empty() && attention {
            if let Some(v) = get_prop(conn, &bus, &path, "IconPixmap") {
                pix_entries = parse_pixmaps(&v);
            }
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (w, hh, d) in &pix_entries {
            w.hash(&mut h);
            hh.hash(&mut h);
            d.hash(&mut h);
        }
        pix_hash = h.finish();
    }
    let icon_key = format!("{status:?}|{icon_name}|{theme_path}|{pix_hash:x}");
    let icon = if sent.get(service) != Some(&icon_key) {
        let rgba = if !icon_name.is_empty() {
            icons::find_icon(&icon_name, &theme_path)
                .and_then(|p| icons::load_icon_file(&p, icons::ICON_PX))
        } else {
            icons::from_argb_pixmap(&pix_entries, icons::ICON_PX)
        };
        sent.insert(service.to_string(), icon_key.clone());
        Some(match rgba {
            Some(r) => {
                let a = icons::accent(&r);
                (r, a)
            }
            None => (Vec::new(), [255, 255, 255, 20]),
        })
    } else {
        None
    };

    Some(Resolved {
        msg: ItemMsg {
            service: service.to_string(),
            id,
            title,
            status,
            tip_title,
            tip_desc,
            menu_path,
            only_menu,
            icon_key,
            icon,
        },
    })
}

fn bus_conn(c: &Connection) -> Connection {
    c.clone()
}

fn item_call(conn: &Connection, service: &str, method: &str, args: &(i32, i32)) {
    let (bus, path) = split_service(service);
    let _ = conn.call_method(
        Some(bus.as_str()),
        path.as_str(),
        Some("org.kde.StatusNotifierItem"),
        method,
        args,
    );
}

pub fn spawn(tx: Sender<TrayMsg>, rx: Receiver<TrayCmd>) {
    let _ = std::thread::Builder::new()
        .name("tray".into())
        .spawn(move || {
            let shared: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
            // own the watcher if nobody does
            let owned = zbus::blocking::connection::Builder::session()
                .and_then(|b| b.name("org.kde.StatusNotifierWatcher"))
                .and_then(|b| {
                    b.serve_at(
                        "/StatusNotifierWatcher",
                        Watcher {
                            items: shared.clone(),
                        },
                    )
                })
                .and_then(|b| b.build())
                .ok();
            let is_owner = owned.is_some();
            let Some(conn) = owned.or_else(|| Connection::session().ok()) else {
                return;
            };
            let _ = conn.request_name(
                format!("org.kde.StatusNotifierHost-{}-1", std::process::id()).as_str(),
            );

            let mut sent: HashMap<String, String> = HashMap::new();
            let mut prev: Vec<Sig> = Vec::new();
            let mut fails: HashMap<String, u32> = HashMap::new();
            let mut first = true;
            let mut active = true;

            loop {
                // another watcher owns the name: mirror its registered list
                if !is_owner {
                    if let Ok(m) = conn.call_method(
                        Some("org.kde.StatusNotifierWatcher"),
                        "/StatusNotifierWatcher",
                        Some("org.freedesktop.DBus.Properties"),
                        "Get",
                        &(
                            "org.kde.StatusNotifierWatcher",
                            "RegisteredStatusNotifierItems",
                        ),
                    ) {
                        if let Ok(v) = m.body().deserialize::<OwnedValue>() {
                            if let Value::Array(a) = unvar(&v) {
                                let list: Vec<String> = a.iter().filter_map(val_str).collect();
                                *shared.lock().unwrap() = list;
                            }
                        }
                    }
                }

                // settings can switch the tray off: no polling, no items
                let services = if active {
                    shared.lock().unwrap().clone()
                } else {
                    Vec::new()
                };
                let mut msgs: Vec<ItemMsg> = Vec::new();
                let mut dead: Vec<String> = Vec::new();
                for svc in &services {
                    match resolve_item(&conn, svc, &mut sent) {
                        Some(r) => {
                            fails.remove(svc);
                            msgs.push(r.msg);
                        }
                        None => {
                            let n = fails.entry(svc.clone()).or_insert(0);
                            *n += 1;
                            if *n >= 2 {
                                dead.push(svc.clone());
                            }
                        }
                    }
                }
                if !dead.is_empty() {
                    shared.lock().unwrap().retain(|s| !dead.contains(s));
                    for d in &dead {
                        sent.remove(d);
                        fails.remove(d);
                    }
                }
                let sig: Vec<Sig> = msgs
                    .iter()
                    .map(|m| {
                        (
                            m.service.clone(),
                            m.id.clone(),
                            m.title.clone(),
                            m.status,
                            m.tip_title.clone(),
                            m.tip_desc.clone(),
                            m.menu_path.clone(),
                            m.only_menu,
                            m.icon_key.clone(),
                        )
                    })
                    .collect();
                if first || sig != prev || msgs.iter().any(|m| m.icon.is_some()) {
                    first = false;
                    prev = sig;
                    if tx.send(TrayMsg::Items(msgs)).is_err() {
                        return;
                    }
                }

                // sleep until the next poll, but react to commands immediately
                match rx.recv_timeout(Duration::from_millis(1500)) {
                    Ok(cmd) => {
                        dispatch(&conn, &tx, cmd, &mut active, &mut first);
                        while let Ok(c) = rx.try_recv() {
                            dispatch(&conn, &tx, c, &mut active, &mut first);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
}

fn dispatch(
    conn: &Connection,
    tx: &Sender<TrayMsg>,
    cmd: TrayCmd,
    active: &mut bool,
    first: &mut bool,
) {
    match cmd {
        TrayCmd::SetActive(b) => {
            *active = b;
            *first = true; // re-send the (possibly empty) item list
        }
        other => handle_cmd(conn, tx, other),
    }
}

fn handle_cmd(conn: &Connection, tx: &Sender<TrayMsg>, cmd: TrayCmd) {
    match cmd {
        TrayCmd::SetActive(_) => {}
        TrayCmd::Activate(s) => item_call(conn, &s, "Activate", &(0, 0)),
        TrayCmd::Secondary(s) => item_call(conn, &s, "SecondaryActivate", &(0, 0)),
        TrayCmd::Context(s) => item_call(conn, &s, "ContextMenu", &(0, 0)),
        TrayCmd::Scroll(s, delta, horizontal) => {
            let (bus, path) = split_service(&s);
            let orient = if horizontal { "horizontal" } else { "vertical" };
            let _ = conn.call_method(
                Some(bus.as_str()),
                path.as_str(),
                Some("org.kde.StatusNotifierItem"),
                "Scroll",
                &(delta, orient),
            );
        }
        TrayCmd::FetchMenu(service, menu_path) => {
            let (bus, _) = split_service(&service);
            let items = fetch_menu(conn, &bus, &menu_path);
            let _ = tx.send(TrayMsg::Menu { service, items });
        }
        TrayCmd::MenuEvent(service, menu_path, id) => {
            let (bus, _) = split_service(&service);
            let _ = conn.call_method(
                Some(bus.as_str()),
                menu_path.as_str(),
                Some("com.canonical.dbusmenu"),
                "Event",
                &(id, "clicked", Value::I32(0), 0u32),
            );
        }
    }
}

// ---------------------------------------------------------------- UI-side model

pub struct TrayEntry {
    pub service: String,
    pub id: String,
    pub title: String,
    pub status: Status,
    pub tip_title: String,
    pub tip_desc: String,
    pub menu_path: Option<String>,
    pub only_menu: bool,
    pub icon_key: String,
    pub pix: Option<Pixmap>,
    pub accent: [u8; 4],
}

pub struct Row<'a> {
    pub depth: u8,
    pub item: &'a MenuItem,
}

pub struct TrayModel {
    pub items: Vec<TrayEntry>,
    /// index of the item whose menu is open
    pub menu_for: Option<usize>,
    pub menu: Vec<MenuItem>,
    pub expanded: HashSet<i32>,
    pub menu_loading: bool,
}

impl TrayModel {
    pub fn new() -> Self {
        TrayModel {
            items: Vec::new(),
            menu_for: None,
            menu: Vec::new(),
            expanded: HashSet::new(),
            menu_loading: false,
        }
    }

    pub fn apply(&mut self, msgs: Vec<ItemMsg>) {
        let open_service = self
            .menu_for
            .and_then(|i| self.items.get(i))
            .map(|e| e.service.clone());
        // hidden tray apps come from the settings (default: nm-applet)
        let hidden = crate::config::get().tray_hidden;
        let mut old: HashMap<String, TrayEntry> = self
            .items
            .drain(..)
            .map(|e| (e.service.clone(), e))
            .collect();
        for m in msgs {
            if hidden.iter().any(|h| *h == m.id) {
                continue;
            }
            let prev = old.remove(&m.service);
            let (pix, accent) = match (m.icon, prev) {
                (Some((rgba, acc)), _) => (build_pixmap(&rgba), acc),
                (None, Some(p)) => (p.pix, p.accent),
                (None, None) => (None, [255, 255, 255, 20]),
            };
            self.items.push(TrayEntry {
                service: m.service,
                id: m.id,
                title: m.title,
                status: m.status,
                tip_title: m.tip_title,
                tip_desc: m.tip_desc,
                menu_path: m.menu_path,
                only_menu: m.only_menu,
                icon_key: m.icon_key,
                pix,
                accent,
            });
        }
        // keep the menu attached to the same app even if the order changed
        self.menu_for =
            open_service.and_then(|svc| self.items.iter().position(|e| e.service == svc));
        if self.menu_for.is_none() {
            self.menu.clear();
            self.expanded.clear();
            self.menu_loading = false;
        }
    }

    pub fn close_menu(&mut self) {
        self.menu_for = None;
        self.menu.clear();
        self.expanded.clear();
        self.menu_loading = false;
    }

    /// Flattened visible rows: top level, plus the children of expanded submenus (inline).
    pub fn rows(&self) -> Vec<Row<'_>> {
        fn walk<'a>(items: &'a [MenuItem], depth: u8, exp: &HashSet<i32>, out: &mut Vec<Row<'a>>) {
            for it in items {
                out.push(Row { depth, item: it });
                if !it.children.is_empty() && exp.contains(&it.id) {
                    walk(&it.children, depth + 1, exp, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.menu, 0, &self.expanded, &mut out);
        out
    }
}

fn build_pixmap(rgba: &[u8]) -> Option<Pixmap> {
    let n = icons::ICON_PX;
    if rgba.len() != (n * n * 4) as usize {
        return None;
    }
    let mut pm = Pixmap::new(n, n)?;
    for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
        let a = s[3] as u32;
        d[0] = ((s[0] as u32 * a + 127) / 255) as u8;
        d[1] = ((s[1] as u32 * a + 127) / 255) as u8;
        d[2] = ((s[2] as u32 * a + 127) / 255) as u8;
        d[3] = s[3];
    }
    Some(pm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_split() {
        assert_eq!(
            split_service(":1.42/StatusNotifierItem"),
            (":1.42".into(), "/StatusNotifierItem".into())
        );
        assert_eq!(
            split_service("org.foo"),
            ("org.foo".into(), "/StatusNotifierItem".into())
        );
        assert_eq!(
            split_service(":1.9/org/ayatana/NotificationItem/x").1,
            "/org/ayatana/NotificationItem/x"
        );
    }

    #[test]
    fn mnemonics() {
        assert_eq!(clean_label("_File"), "File");
        assert_eq!(clean_label("a__b"), "a_b");
    }
}
