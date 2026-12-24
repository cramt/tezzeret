//! What the compositor knows and Amane doesn't read by itself: workspaces
//! (ext-workspace), the focused window (wlr-foreign-toplevel) and what gets
//! copied (ext-data-control). One Wayland connection of our own, on the
//! service's thread.

use std::{
    collections::HashMap,
    io::Read,
    os::fd::AsFd,
    sync::{Mutex, PoisonError},
    thread,
};

use amane::Service;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    backend::ObjectId,
    delegate_noop, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_output::{self, WlOutput},
        wl_registry::{self, WlRegistry},
        wl_seat::WlSeat,
    },
};
use wayland_protocols::ext::{
    data_control::v1::client::{
        ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
        ext_data_control_manager_v1::ExtDataControlManagerV1,
        ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    },
    workspace::v1::client::{
        ext_workspace_group_handle_v1::{self, ExtWorkspaceGroupHandleV1},
        ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1, State as Flags},
        ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1},
    },
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

use crate::{
    bar,
    clipboard::{Clip, History},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    pub name: String,
    pub active: bool,
    pub urgent: bool,
    handle: ExtWorkspaceHandleV1,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub title: String,
    pub app_id: String,
}

#[derive(Default)]
pub struct Desktop {
    /// By monitor name, in the order tezzeret puts them.
    workspaces: HashMap<String, Vec<Workspace>>,
    focused: Option<Window>,
    /// The monitor with the focused window, or the last one that had it.
    monitor: Option<String>,
}

/// For clicks, which come from another thread.
static MANAGER: Mutex<Option<(Connection, ExtWorkspaceManagerV1)>> = Mutex::new(None);

impl Service for Desktop {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {
        // Panicking makes Amane call this again in a few seconds.
        watch().expect("lost the compositor");
    }
}

impl Desktop {
    pub fn workspaces(&self, monitor: &str) -> &[Workspace] {
        self.workspaces.get(monitor).map_or(&[], Vec::as_slice)
    }

    pub fn focused(&self) -> Option<&Window> {
        self.focused.as_ref()
    }

    /// Whether panels opened with a key belong on this monitor.
    pub fn is_current(&self, monitor: &str) -> bool {
        match &self.monitor {
            Some(current) if self.workspaces.contains_key(current) => current == monitor,
            _ => match self.workspaces.keys().min() {
                Some(first) => first == monitor,
                None => true,
            },
        }
    }
}

impl Workspace {
    pub fn activate(&self) {
        let manager = MANAGER.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((connection, manager)) = &*manager {
            self.handle.activate();
            manager.commit();
            let _ = connection.flush();
        }
    }
}

#[derive(Default)]
struct WorkspaceInfo {
    name: String,
    coordinates: Vec<u8>,
    active: bool,
    urgent: bool,
    hidden: bool,
}

#[derive(Default)]
struct Group {
    outputs: Vec<ObjectId>,
    workspaces: Vec<ExtWorkspaceHandleV1>,
}

#[derive(Default)]
struct Toplevel {
    title: String,
    app_id: String,
    active: bool,
    outputs: Vec<ObjectId>,
}

#[derive(Default)]
struct State {
    outputs: HashMap<ObjectId, String>,
    groups: HashMap<ObjectId, Group>,
    workspaces: HashMap<ObjectId, WorkspaceInfo>,
    toplevels: HashMap<ObjectId, Toplevel>,
    offers: HashMap<ObjectId, Vec<String>>,
}

fn watch() -> anyhow::Result<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
    let qh = queue.handle();
    let mut state = State::default();

    globals.contents().with_list(|list| {
        for global in list.iter().filter(|g| g.interface == "wl_output") {
            let version = global.version.min(4);
            globals
                .registry()
                .bind::<WlOutput, _, _>(global.name, version, &qh, ());
        }
    });
    // Each is optional: without it, its part of the bar stays empty.
    let workspaces = globals
        .bind::<ExtWorkspaceManagerV1, _, _>(&qh, 1..=1, ())
        .ok();
    let _toplevels = globals.bind::<ZwlrForeignToplevelManagerV1, _, _>(&qh, 1..=3, ());
    let clipboard = globals.bind::<ExtDataControlManagerV1, _, _>(&qh, 1..=1, ());
    let seat = globals.bind::<WlSeat, _, _>(&qh, 1..=1, ());
    let _device = match (&clipboard, &seat) {
        (Ok(manager), Ok(seat)) => Some(manager.get_data_device(seat, &qh, ())),
        _ => None,
    };
    *MANAGER.lock().unwrap_or_else(PoisonError::into_inner) =
        workspaces.map(|manager| (connection.clone(), manager));

    loop {
        queue.blocking_dispatch(&mut state)?;
        state.publish();
    }
}

impl State {
    fn publish(&self) {
        let mut workspaces = HashMap::new();
        for group in self.groups.values() {
            let mut list: Vec<_> = group
                .workspaces
                .iter()
                .filter_map(|handle| Some((handle, self.workspaces.get(&handle.id())?)))
                .filter(|(_, info)| !info.hidden)
                .collect();
            list.sort_by_key(|(_, info)| {
                info.coordinates
                    .first_chunk()
                    .copied()
                    .map(u32::from_ne_bytes)
            });
            let list: Vec<_> = list
                .into_iter()
                .map(|(handle, info)| Workspace {
                    name: info.name.clone(),
                    active: info.active,
                    urgent: info.urgent,
                    handle: handle.clone(),
                })
                .collect();
            for output in &group.outputs {
                if let Some(name) = self.outputs.get(output) {
                    workspaces.insert(name.clone(), list.clone());
                }
            }
        }
        let active = self.toplevels.values().find(|t| t.active);
        let focused = active.map(|t| Window {
            title: t.title.clone(),
            app_id: t.app_id.clone(),
        });
        let monitor = active
            .and_then(|t| t.outputs.first())
            .and_then(|o| self.outputs.get(o))
            .cloned();

        // Every write redraws the windows that show this, so only real changes.
        let changed = {
            let old = Desktop::read();
            old.workspaces != workspaces
                || old.focused != focused
                || (monitor.is_some() && old.monitor != monitor)
        };
        if changed {
            for (monitor, list) in &workspaces {
                bar::animate_pills(monitor, list);
            }
            let mut desktop = Desktop::write();
            desktop.workspaces = workspaces;
            desktop.focused = focused;
            desktop.monitor = monitor.or(desktop.monitor.take());
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        // Monitors come and go with the KVM switch.
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
            && interface == "wl_output"
        {
            let output: WlOutput = registry.bind(name, version.min(4), qh, ());
            state.outputs.remove(&output.id());
        }
    }
}

impl Dispatch<WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            state.outputs.insert(output.id(), name);
        }
    }
}

impl Dispatch<ExtWorkspaceManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtWorkspaceManagerV1,
        event: ext_workspace_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_manager_v1::Event;
        match event {
            Event::WorkspaceGroup { workspace_group } => {
                state.groups.insert(workspace_group.id(), Group::default());
            }
            Event::Workspace { workspace } => {
                state
                    .workspaces
                    .insert(workspace.id(), WorkspaceInfo::default());
            }
            _ => {}
        }
    }

    event_created_child!(State, ExtWorkspaceManagerV1, [
        ext_workspace_manager_v1::EVT_WORKSPACE_GROUP_OPCODE => (ExtWorkspaceGroupHandleV1, ()),
        ext_workspace_manager_v1::EVT_WORKSPACE_OPCODE => (ExtWorkspaceHandleV1, ()),
    ]);
}

impl Dispatch<ExtWorkspaceGroupHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ExtWorkspaceGroupHandleV1,
        event: ext_workspace_group_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_group_handle_v1::Event;
        if let Event::Removed = event {
            state.groups.remove(&handle.id());
            handle.destroy();
            return;
        }
        let Some(group) = state.groups.get_mut(&handle.id()) else {
            return;
        };
        match event {
            Event::OutputEnter { output } => group.outputs.push(output.id()),
            Event::OutputLeave { output } => group.outputs.retain(|o| *o != output.id()),
            Event::WorkspaceEnter { workspace } => group.workspaces.push(workspace),
            Event::WorkspaceLeave { workspace } => group.workspaces.retain(|w| *w != workspace),
            _ => {}
        }
    }
}

impl Dispatch<ExtWorkspaceHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ExtWorkspaceHandleV1,
        event: ext_workspace_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_handle_v1::Event;
        if let Event::Removed = event {
            state.workspaces.remove(&handle.id());
            handle.destroy();
            return;
        }
        let Some(info) = state.workspaces.get_mut(&handle.id()) else {
            return;
        };
        match event {
            Event::Name { name } => info.name = name,
            Event::Coordinates { coordinates } => info.coordinates = coordinates,
            Event::State {
                state: WEnum::Value(flags),
            } => {
                info.active = flags.contains(Flags::Active);
                info.urgent = flags.contains(Flags::Urgent);
                info.hidden = flags.contains(Flags::Hidden);
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } = event {
            state.toplevels.insert(toplevel.id(), Toplevel::default());
        }
    }

    event_created_child!(State, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_foreign_toplevel_handle_v1::{Event, State as Flag};
        if let Event::Closed = event {
            state.toplevels.remove(&handle.id());
            handle.destroy();
            return;
        }
        let Some(toplevel) = state.toplevels.get_mut(&handle.id()) else {
            return;
        };
        match event {
            Event::Title { title } => toplevel.title = title,
            Event::AppId { app_id } => toplevel.app_id = app_id,
            Event::OutputEnter { output } => toplevel.outputs.push(output.id()),
            Event::OutputLeave { output } => toplevel.outputs.retain(|o| *o != output.id()),
            // An array of native-endian u32s.
            Event::State { state } => {
                toplevel.active = state
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|flag| u32::from_ne_bytes(*flag) == Flag::Activated as u32);
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtDataControlDeviceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_data_control_device_v1::Event;
        match event {
            Event::DataOffer { id } => {
                state.offers.insert(id.id(), Vec::new());
            }
            Event::Selection { id: Some(offer) } => {
                let types = state.offers.remove(&offer.id()).unwrap_or_default();
                if let Some(kind) = Clip::wanted(&types) {
                    receive(&offer, kind, connection);
                }
                offer.destroy();
            }
            Event::PrimarySelection { id: Some(offer) } => {
                state.offers.remove(&offer.id());
                offer.destroy();
            }
            _ => {}
        }
    }

    event_created_child!(State, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, ()),
    ]);
}

fn receive(offer: &ExtDataControlOfferV1, kind: &'static str, connection: &Connection) {
    let Ok((reader, writer)) = std::io::pipe() else {
        return;
    };
    offer.receive(kind.to_owned(), writer.as_fd());
    drop(writer);
    let _ = connection.flush();
    // The other app may take its time.
    thread::spawn(move || {
        let mut data = Vec::new();
        // One byte over the limit says it was too much.
        let limit = Clip::MAX_BYTES as u64 + 1;
        if reader.take(limit).read_to_end(&mut data).is_ok()
            && let Some(clip) = Clip::new(kind, data)
        {
            History::write().add(clip);
        }
    });
}

impl Dispatch<ExtDataControlOfferV1, ()> for State {
    fn event(
        state: &mut Self,
        offer: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event
            && let Some(types) = state.offers.get_mut(&offer.id())
        {
            types.push(mime_type);
        }
    }
}

delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ExtDataControlManagerV1);
