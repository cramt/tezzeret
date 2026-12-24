//! The system tray: StatusNotifierItem icons and their D-Bus menus. Also runs
//! the watcher apps register with, unless something else already does.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        LazyLock, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use amane::Service;
use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, Proxy, fdo::DBusProxy},
    fdo::RequestNameFlags,
    interface,
    message::Header,
    names::BusName,
    object_server::SignalEmitter,
    zvariant::{Array, OwnedObjectPath, OwnedValue, Value},
};

use crate::files;

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";

/// Where an item lives.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Address {
    /// The connection's unique name, or the name it registered with.
    bus: String,
    path: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub address: Address,
    pub title: String,
    /// Looked up when it's drawn.
    pub icon_name: String,
    /// What it brings itself.
    pub icon: Option<PathBuf>,
    pub urgent: bool,
    /// It only has a menu, so a left click opens that too.
    pub only_menu: bool,
    menu: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Separator,
    Action {
        id: i32,
        label: String,
        enabled: bool,
        /// Of a checkbox or radio button.
        checked: Option<bool>,
        submenu: Vec<Entry>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub address: Address,
    pub title: String,
    path: String,
    entries: Vec<Entry>,
    /// Ids of the submenus gone into.
    open: Vec<i32>,
}

#[derive(Default)]
pub struct Tray {
    items: Vec<Item>,
    menu: Option<Menu>,
}

enum Message {
    Register(Address),
    Gone(String),
    Changed(String, String),
    MenuChanged(String),
    OpenMenu(Address),
}

static MESSAGES: LazyLock<Channel> = LazyLock::new(|| {
    let (sender, receiver) = mpsc::channel();
    Channel {
        sender,
        receiver: Mutex::new(Some(receiver)),
    }
});

/// Everything that happens goes through one thread, in order.
struct Channel {
    sender: Sender<Message>,
    receiver: Mutex<Option<Receiver<Message>>>,
}

fn send(message: Message) {
    let _ = MESSAGES.sender.send(message);
}

impl Service for Tray {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {
        let receiver = MESSAGES.receiver.lock().ok().and_then(|mut r| r.take());
        let Some(receiver) = receiver else {
            return;
        };
        if let Err(e) = run(&receiver) {
            eprintln!("no system tray: {e}");
        }
    }
}

impl Tray {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    /// Into a submenu, or back out with `None`.
    pub fn browse(into: Option<i32>) {
        if let Some(menu) = &mut Self::write().menu {
            match into {
                Some(id) => menu.open.push(id),
                None => drop(menu.open.pop()),
            }
        }
    }
}

impl Menu {
    /// The submenu being looked at, with its name.
    pub fn shown(&self) -> (Option<&str>, &[Entry]) {
        let mut entries = self.entries.as_slice();
        let mut name = None;
        for open in &self.open {
            let found = entries.iter().find_map(|e| match e {
                Entry::Action {
                    id, label, submenu, ..
                } if id == open => Some((label, submenu)),
                _ => None,
            });
            // The app may have changed the menu under us.
            let Some((label, submenu)) = found else {
                break;
            };
            name = Some(label.as_str());
            entries = submenu;
        }
        (name, entries)
    }

    pub fn click(&self, id: i32) {
        let (address, path) = (self.address.clone(), self.path.clone());
        call(move |bus| {
            let menu = Proxy::new(bus, address.bus, path, MENU)?;
            menu.call_method("Event", &(id, "clicked", Value::from(0), 0u32))?;
            Ok(())
        });
    }
}

impl Item {
    pub fn activate(&self) {
        if self.only_menu {
            self.open_menu();
        } else {
            self.tell("Activate");
        }
    }

    pub fn activate_secondary(&self) {
        self.tell("SecondaryActivate");
    }

    pub fn open_menu(&self) {
        if self.menu.is_some() {
            send(Message::OpenMenu(self.address.clone()));
        } else {
            self.tell("ContextMenu");
        }
    }

    fn tell(&self, method: &'static str) {
        let address = self.address.clone();
        call(move |bus| {
            let item = Proxy::new(bus, address.bus, address.path, ITEM)?;
            item.call_method(method, &(0i32, 0i32))?;
            Ok(())
        });
    }
}

static BUS: LazyLock<zbus::Result<Connection>> = LazyLock::new(Connection::session);

/// Off the drawing thread: the app may take its time to answer.
fn call(f: impl FnOnce(&Connection) -> zbus::Result<()> + Send + 'static) {
    thread::spawn(move || {
        if let Ok(bus) = &*BUS
            && let Err(e) = f(bus)
        {
            eprintln!("tray: {e}");
        }
    });
}

struct Watcher {
    /// As apps gave them, with the bus name in front.
    items: Vec<Address>,
}

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &mut self,
        service: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = header.sender().map(ToString::to_string).unwrap_or_default();
        // Ayatana apps send a path, KDE ones a name.
        let address = if service.starts_with('/') {
            Address {
                bus: sender,
                path: service.to_owned(),
            }
        } else {
            Address {
                bus: service.to_owned(),
                path: "/StatusNotifierItem".to_owned(),
            }
        };
        if !self.items.contains(&address) {
            self.items.push(address.clone());
            let _ = Self::status_notifier_item_registered(&emitter, &address.joined()).await;
        }
        send(Message::Register(address));
    }

    fn register_status_notifier_host(&self, _service: &str) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.iter().map(Address::joined).collect()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

impl Address {
    fn joined(&self) -> String {
        format!("{}{}", self.bus, self.path)
    }

    fn parse(joined: &str) -> Self {
        match joined.find('/') {
            Some(at) => Self {
                bus: joined[..at].to_owned(),
                path: joined[at..].to_owned(),
            },
            None => Self {
                bus: joined.to_owned(),
                path: "/StatusNotifierItem".to_owned(),
            },
        }
    }
}

fn run(messages: &Receiver<Message>) -> zbus::Result<()> {
    let bus = BUS.as_ref().map_err(Clone::clone)?;
    let dbus = DBusProxy::new(bus)?;

    signals(bus, "org.freedesktop.DBus", |m| {
        let (name, _old, new): (String, String, String) = m.body().deserialize().ok()?;
        new.is_empty().then_some(Message::Gone(name))
    })?;
    signals(bus, ITEM, |m| {
        let header = m.header();
        Some(Message::Changed(
            header.sender()?.to_string(),
            header.path()?.to_string(),
        ))
    })?;
    signals(bus, MENU, |m| {
        Some(Message::MenuChanged(m.header().sender()?.to_string()))
    })?;

    bus.object_server()
        .at(WATCHER_PATH, Watcher { items: Vec::new() })?;
    let ours = bus
        .request_name_with_flags(WATCHER, RequestNameFlags::DoNotQueue.into())
        .is_ok();
    if ours {
        // Apps that started first wait for this.
        let emitter = SignalEmitter::new(bus.inner(), WATCHER_PATH)?;
        zbus::block_on(Watcher::status_notifier_host_registered(&emitter))?;
    } else {
        let watcher = Proxy::new(bus, WATCHER, WATCHER_PATH, WATCHER)?;
        let me = bus
            .unique_name()
            .map(ToString::to_string)
            .unwrap_or_default();
        watcher.call_method("RegisterStatusNotifierHost", &(me,))?;
        signals(bus, WATCHER, |m| {
            let service: String = m.body().deserialize().ok()?;
            let new = m.header().member()?.as_str() == "StatusNotifierItemRegistered";
            new.then(|| Message::Register(Address::parse(&service)))
        })?;
        let known: Vec<String> = watcher.get_property("RegisteredStatusNotifierItems")?;
        known
            .iter()
            .for_each(|k| send(Message::Register(Address::parse(k))));
    }

    // Signals come from unique names, registrations may use another.
    let mut owners: HashMap<Address, String> = HashMap::new();
    for message in messages {
        match message {
            Message::Register(address) => {
                let owner = BusName::try_from(address.bus.as_str())
                    .ok()
                    .and_then(|name| dbus.get_name_owner(name).ok());
                let Some(owner) = owner else {
                    continue;
                };
                owners.insert(address.clone(), owner.to_string());
                refresh(bus, &address);
            }
            Message::Changed(sender, path) => {
                let changed = owners
                    .iter()
                    .find(|(a, owner)| **owner == sender && a.path == path);
                if let Some((address, _)) = changed {
                    refresh(bus, address);
                }
            }
            Message::Gone(name) => {
                let gone = |a: &Address, owner: &String| a.bus == name || *owner == name;
                let left: Vec<_> = owners
                    .extract_if(|a, o| gone(a, o))
                    .map(|(a, _)| a)
                    .collect();
                if left.is_empty() {
                    continue;
                }
                if ours
                    && let Ok(watcher) = bus.object_server().interface::<_, Watcher>(WATCHER_PATH)
                {
                    watcher.get_mut().items.retain(|a| !left.contains(a));
                    let emitter = watcher.signal_emitter();
                    for address in &left {
                        let _ = zbus::block_on(Watcher::status_notifier_item_unregistered(
                            emitter,
                            &address.joined(),
                        ));
                    }
                }
                let mut tray = Tray::write();
                tray.items.retain(|i| !left.contains(&i.address));
                if tray
                    .menu
                    .as_ref()
                    .is_some_and(|m| left.contains(&m.address))
                {
                    tray.menu = None;
                }
            }
            Message::OpenMenu(address) => {
                let item = Tray::read()
                    .items
                    .iter()
                    .find(|i| i.address == address)
                    .cloned();
                let Some(Item {
                    title,
                    menu: Some(path),
                    ..
                }) = item
                else {
                    continue;
                };
                match layout(bus, &address, &path) {
                    Ok(entries) => {
                        Tray::write().menu = Some(Menu {
                            address,
                            title,
                            path,
                            entries,
                            open: Vec::new(),
                        });
                    }
                    Err(e) => eprintln!("tray menu of {title}: {e}"),
                }
            }
            Message::MenuChanged(sender) => {
                let open = Tray::read().menu.clone();
                let Some(open) = open.filter(|m| owners.get(&m.address) == Some(&sender)) else {
                    continue;
                };
                let Ok(entries) = layout(bus, &open.address, &open.path) else {
                    continue;
                };
                if entries != open.entries
                    && let Some(menu) = &mut Tray::write().menu
                {
                    menu.entries = entries;
                }
            }
        }
    }
    Ok(())
}

fn signals(
    bus: &Connection,
    interface: &'static str,
    read: impl Fn(&zbus::Message) -> Option<Message> + Send + 'static,
) -> zbus::Result<()> {
    let mut rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(interface)?;
    if interface == "org.freedesktop.DBus" {
        rule = rule.member("NameOwnerChanged")?;
    }
    let signals = MessageIterator::for_match_rule(rule.build(), bus, Some(256))?;
    thread::spawn(move || {
        for signal in signals.flatten() {
            if let Some(message) = read(&signal) {
                send(message);
            }
        }
    });
    Ok(())
}

fn refresh(bus: &Connection, address: &Address) {
    let item = match read_item(bus, address) {
        Ok(item) => item,
        Err(e) => return eprintln!("tray item {}: {e}", address.joined()),
    };
    if Tray::read().items.iter().find(|i| i.address == *address) == item.as_ref() {
        return;
    }
    let mut tray = Tray::write();
    let at = tray.items.iter().position(|i| i.address == *address);
    match (at, item) {
        (Some(at), Some(item)) => tray.items[at] = item,
        (Some(at), None) => drop(tray.items.remove(at)),
        (None, Some(item)) => tray.items.push(item),
        (None, None) => {}
    }
}

/// `None` while the item wants to be hidden.
fn read_item(bus: &Connection, address: &Address) -> zbus::Result<Option<Item>> {
    let properties = Proxy::new(
        bus,
        address.bus.as_str(),
        address.path.as_str(),
        "org.freedesktop.DBus.Properties",
    )?;
    let all: HashMap<String, OwnedValue> = properties.call("GetAll", &(ITEM,))?;
    let text = |name: &str| {
        let value = all.get(name).and_then(|v| v.downcast_ref::<&str>().ok());
        value.unwrap_or_default().to_owned()
    };
    let status = text("Status");
    if status == "Passive" {
        return Ok(None);
    }
    let urgent = status == "NeedsAttention";
    let folder = text("IconThemePath");
    // Not every item that wants attention has an icon for that.
    let has = |prefix: &str| {
        !text(&format!("{prefix}IconName")).is_empty()
            || all.contains_key(&format!("{prefix}IconPixmap"))
    };
    let prefix = if urgent && has("Attention") {
        "Attention"
    } else {
        ""
    };
    let icon_name = text(&format!("{prefix}IconName"));
    let icon = files::icon_in(&folder, &icon_name)
        .or_else(|| pixmap(all.get(&format!("{prefix}IconPixmap"))?));
    let title = [text("Title"), text("Id")]
        .into_iter()
        .find(|t| !t.is_empty());
    let menu = all
        .get("Menu")
        .and_then(|v| v.downcast_ref::<zbus::zvariant::ObjectPath>().ok());
    Ok(Some(Item {
        address: address.clone(),
        title: title.unwrap_or_default(),
        icon_name,
        icon,
        urgent,
        only_menu: all
            .get("ItemIsMenu")
            .and_then(|v| v.downcast_ref().ok())
            .unwrap_or(false),
        menu: menu
            .map(|m| m.to_string())
            .filter(|m| m != "/" && m != "/NO_DBUSMENU"),
    }))
}

/// The biggest of `a(iiay)`.
fn pixmap(value: &OwnedValue) -> Option<PathBuf> {
    let Value::Array(all) = &**value else {
        return None;
    };
    let sizes = all.iter().filter_map(|picture| {
        let Value::Structure(picture) = picture else {
            return None;
        };
        let [Value::I32(width), Value::I32(height), Value::Array(bytes)] = picture.fields() else {
            return None;
        };
        Some((
            u32::try_from(*width).ok()?,
            u32::try_from(*height).ok()?,
            bytes,
        ))
    });
    let (width, height, bytes) = sizes.max_by_key(|(width, ..)| *width)?;
    files::argb_png(width, height, &bytes_of(bytes)?)
}

fn bytes_of(array: &Array<'_>) -> Option<Vec<u8>> {
    array
        .iter()
        .map(|v| if let Value::U8(b) = v { Some(*b) } else { None })
        .collect()
}

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

fn layout(bus: &Connection, address: &Address, path: &str) -> zbus::Result<Vec<Entry>> {
    let path = OwnedObjectPath::try_from(path)?;
    let menu = Proxy::new(bus, address.bus.clone(), path, MENU)?;
    // Some apps only fill the menu in when asked this, some don't know it.
    let _ = menu.call_method("AboutToShow", &(0i32,));
    let (_revision, root): (u32, Layout) =
        menu.call("GetLayout", &(0i32, -1i32, Vec::<&str>::new()))?;
    Ok(entries(root.2))
}

fn entries(children: Vec<OwnedValue>) -> Vec<Entry> {
    let mut all = Vec::new();
    for child in children {
        let Ok((id, properties, children)) = Layout::try_from(child) else {
            continue;
        };
        let text = |name: &str| {
            properties
                .get(name)
                .and_then(|v| v.downcast_ref::<&str>().ok())
        };
        let flag = |name: &str| {
            properties
                .get(name)
                .and_then(|v| v.downcast_ref::<bool>().ok())
        };
        if flag("visible") == Some(false) {
            continue;
        }
        if text("type") == Some("separator") {
            // Hidden entries can leave two in a row.
            if !matches!(all.last(), None | Some(Entry::Separator)) {
                all.push(Entry::Separator);
            }
            continue;
        }
        let state = properties
            .get("toggle-state")
            .and_then(|v| v.downcast_ref::<i32>().ok());
        all.push(Entry::Action {
            id,
            label: without_mnemonic(text("label").unwrap_or_default()),
            enabled: flag("enabled").unwrap_or(true),
            checked: text("toggle-type")
                .filter(|t| !t.is_empty())
                .map(|_| state == Some(1)),
            submenu: entries(children),
        });
    }
    if let Some(Entry::Separator) = all.last() {
        all.pop();
    }
    all
}

/// `_Quit` is Quit with the Q underlined, `__` a real underscore.
fn without_mnemonic(label: &str) -> String {
    let mut out = String::new();
    let mut letters = label.chars();
    while let Some(c) = letters.next() {
        match c {
            '_' => out.extend(letters.next()),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mnemonics() {
        assert_eq!(without_mnemonic("_Quit"), "Quit");
        assert_eq!(without_mnemonic("a__b"), "a_b");
    }

    #[test]
    fn addresses() {
        let address = Address::parse(":1.5/org/ayatana/item");
        assert_eq!(
            (address.bus.as_str(), address.path.as_str()),
            (":1.5", "/org/ayatana/item")
        );
        assert_eq!(Address::parse(&address.joined()), address);
        assert_eq!(Address::parse("org.a.b").path, "/StatusNotifierItem");
    }
}
