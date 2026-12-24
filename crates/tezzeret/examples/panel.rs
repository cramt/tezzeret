//! The workspace part of a panel, for testing.
//!
//! `panel` prints what there is: `HEADLESS-1: 1 [2] 3 | HEADLESS-2: [1]`.
//! `panel HEADLESS-1 3` clicks on one.

use std::collections::HashMap;

use anyhow::Context;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    backend::ObjectId,
    event_created_child,
    protocol::{wl_output, wl_registry},
};
use wayland_protocols::ext::workspace::v1::client::{
    ext_workspace_group_handle_v1::{self, ExtWorkspaceGroupHandleV1},
    ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1, State as Shown},
    ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1},
};

#[derive(Default)]
struct Workspace {
    name: String,
    coordinates: Vec<u8>,
    active: bool,
}

#[derive(Default)]
struct Group {
    outputs: Vec<ObjectId>,
    workspaces: Vec<ExtWorkspaceHandleV1>,
}

#[derive(Default)]
struct Panel {
    manager: Option<ExtWorkspaceManagerV1>,
    outputs: HashMap<ObjectId, String>,
    groups: HashMap<ObjectId, Group>,
    workspaces: HashMap<ObjectId, Workspace>,
}

impl Panel {
    /// Output names with their workspaces, both in order.
    fn rows(&self) -> Vec<(&str, Vec<(&ExtWorkspaceHandleV1, &Workspace)>)> {
        let mut rows: Vec<_> = self
            .groups
            .values()
            .flat_map(|g| g.outputs.iter().map(move |o| (o, g)))
            .map(|(output, group)| {
                let mut all: Vec<_> = group
                    .workspaces
                    .iter()
                    .filter_map(|w| Some((w, self.workspaces.get(&w.id())?)))
                    .collect();
                all.sort_by_key(|(_, w)| {
                    let bytes = w.coordinates.first_chunk().copied();
                    bytes.map(u32::from_ne_bytes)
                });
                (self.outputs[output].as_str(), all)
            })
            .collect();
        rows.sort_by_key(|(name, _)| *name);
        rows
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Panel {
    fn event(
        panel: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "wl_output" => drop(registry.bind::<wl_output::WlOutput, _, _>(name, 4, qh, ())),
                "ext_workspace_manager_v1" => {
                    panel.manager = Some(registry.bind(name, 1, qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Panel {
    fn event(
        panel: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Name { name } = event {
            panel.outputs.insert(output.id(), name);
        }
    }
}

impl Dispatch<ExtWorkspaceManagerV1, ()> for Panel {
    fn event(
        panel: &mut Self,
        _: &ExtWorkspaceManagerV1,
        event: ext_workspace_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_manager_v1::Event;
        match event {
            Event::WorkspaceGroup { workspace_group } => {
                panel.groups.insert(workspace_group.id(), Group::default());
            }
            Event::Workspace { workspace } => {
                panel
                    .workspaces
                    .insert(workspace.id(), Workspace::default());
            }
            _ => {}
        }
    }

    event_created_child!(Panel, ExtWorkspaceManagerV1, [
        ext_workspace_manager_v1::EVT_WORKSPACE_GROUP_OPCODE => (ExtWorkspaceGroupHandleV1, ()),
        ext_workspace_manager_v1::EVT_WORKSPACE_OPCODE => (ExtWorkspaceHandleV1, ()),
    ]);
}

impl Dispatch<ExtWorkspaceGroupHandleV1, ()> for Panel {
    fn event(
        panel: &mut Self,
        group: &ExtWorkspaceGroupHandleV1,
        event: ext_workspace_group_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_group_handle_v1::Event;
        let Some(g) = panel.groups.get_mut(&group.id()) else {
            return;
        };
        match event {
            Event::OutputEnter { output } => g.outputs.push(output.id()),
            Event::OutputLeave { output } => g.outputs.retain(|o| *o != output.id()),
            Event::WorkspaceEnter { workspace } => g.workspaces.push(workspace),
            Event::WorkspaceLeave { workspace } => g.workspaces.retain(|w| *w != workspace),
            Event::Removed => drop(panel.groups.remove(&group.id())),
            _ => {}
        }
    }
}

impl Dispatch<ExtWorkspaceHandleV1, ()> for Panel {
    fn event(
        panel: &mut Self,
        workspace: &ExtWorkspaceHandleV1,
        event: ext_workspace_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_handle_v1::Event;
        let Some(w) = panel.workspaces.get_mut(&workspace.id()) else {
            return;
        };
        match event {
            Event::Name { name } => w.name = name,
            Event::Coordinates { coordinates } => w.coordinates = coordinates,
            Event::State {
                state: WEnum::Value(state),
            } => w.active = state.contains(Shown::Active),
            Event::Removed => drop(panel.workspaces.remove(&workspace.id())),
            _ => {}
        }
    }
}

fn main() -> anyhow::Result<()> {
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let _registry = connection.display().get_registry(&queue.handle(), ());
    let mut panel = Panel::default();
    queue.roundtrip(&mut panel)?;
    queue.roundtrip(&mut panel)?;
    let manager = panel
        .manager
        .clone()
        .context("no ext_workspace_manager_v1")?;

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [output, name] = args.as_slice() {
        let rows = panel.rows();
        let (_, all) = rows
            .iter()
            .find(|(o, _)| o == output)
            .context("no such output")?;
        let (handle, _) = all
            .iter()
            .find(|(_, w)| w.name == *name)
            .context("no such workspace")?;
        handle.activate();
        manager.commit();
        connection.roundtrip()?;
        return Ok(());
    }
    let rows: Vec<String> = panel
        .rows()
        .iter()
        .map(|(output, all)| {
            let names: Vec<_> = all
                .iter()
                .map(|(_, w)| match w.active {
                    true => format!("[{}]", w.name),
                    false => w.name.clone(),
                })
                .collect();
            format!("{output}: {}", names.join(" "))
        })
        .collect();
    println!("{}", rows.join(" | "));
    Ok(())
}
