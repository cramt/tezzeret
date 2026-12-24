//! Tells river which workspaces there are, and river tells the panels
//! (`ext-workspace-v1`). River 0.5 can't do this yet; then there is no
//! `river_workspace_manager_v1` and none of this runs.

use std::collections::HashMap;

use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};

use crate::{
    desk::{MonitorId, WorkspaceId, WorkspaceInfo},
    river::{
        river_output_v1::RiverOutputV1,
        river_workspace_group_v1::{self, RiverWorkspaceGroupV1},
        river_workspace_manager_v1::RiverWorkspaceManagerV1,
        river_workspace_v1::{self, Capabilities, RiverWorkspaceV1, State},
    },
    wm::App,
};

/// One group per monitor, and what river was last told about each workspace.
pub struct Workspaces {
    manager: RiverWorkspaceManagerV1,
    groups: HashMap<MonitorId, RiverWorkspaceGroupV1>,
    told: HashMap<WorkspaceId, (RiverWorkspaceV1, WorkspaceInfo)>,
}

impl Workspaces {
    pub fn new(manager: RiverWorkspaceManagerV1) -> Self {
        Self {
            manager,
            groups: HashMap::new(),
            told: HashMap::new(),
        }
    }

    /// Only allowed during a manage sequence.
    pub fn sync<'a>(
        &mut self,
        now: &[WorkspaceInfo],
        outputs: impl Iterator<Item = (MonitorId, &'a RiverOutputV1)>,
        qh: &QueueHandle<App>,
    ) {
        for (id, output) in outputs {
            self.groups.entry(id).or_insert_with(|| {
                let nothing = river_workspace_group_v1::Capabilities::empty();
                let group = self.manager.create_workspace_group(nothing, qh, ());
                group.output_add(output);
                group
            });
        }
        for ws in now {
            let Some(group) = self.groups.get(&ws.monitor) else {
                continue;
            };
            let name = (ws.index + 1).to_string();
            let before = self.told.get(&ws.id).map(|(_, before)| *before);
            let (proxy, told) = self.told.entry(ws.id).or_insert_with(|| {
                let can = Capabilities::Activate;
                let proxy = group.create_workspace(None, name.clone(), can, qh, ws.id);
                (proxy, *ws)
            });
            if before.is_some_and(|b| b.monitor != ws.monitor) {
                proxy.assign(group);
            }
            if before.is_some_and(|b| b.index != ws.index) {
                proxy.set_name(name);
            }
            if before.is_none_or(|b| b.index != ws.index) {
                proxy.set_coordinates(ws.index.to_ne_bytes().to_vec());
            }
            if before.is_none_or(|b| b.active != ws.active) {
                proxy.set_state(if ws.active {
                    State::Active
                } else {
                    State::Default
                });
            }
            *told = *ws;
        }
        self.told.retain(|id, (proxy, _)| {
            let there = now.iter().any(|ws| ws.id == *id);
            if !there {
                proxy.destroy();
            }
            there
        });
    }

    /// After [`Workspaces::sync`], so its workspaces have moved out already:
    /// a group takes what is still in it along.
    pub fn drop_groups(&mut self, keep: impl Fn(MonitorId) -> bool) {
        self.groups.retain(|id, group| {
            let keep = keep(*id);
            if !keep {
                group.destroy();
            }
            keep
        });
    }
}

impl Dispatch<RiverWorkspaceV1, WorkspaceId> for App {
    fn event(
        app: &mut Self,
        _: &RiverWorkspaceV1,
        event: river_workspace_v1::Event,
        id: &WorkspaceId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let river_workspace_v1::Event::ActivateRequested = event {
            app.workspace_clicked(*id);
        }
    }
}

delegate_noop!(App: RiverWorkspaceManagerV1);
// Panels don't get to make workspaces: they come and go by themselves.
delegate_noop!(App: ignore RiverWorkspaceGroupV1);
