//! River's protocols, generated from the XML files river ships.

pub use generated::{
    river_decoration_v1, river_input_device_v1, river_input_manager_v1,
    river_layer_shell_output_v1, river_layer_shell_seat_v1, river_layer_shell_v1,
    river_libinput_config_v1, river_libinput_device_v1, river_libinput_result_v1, river_node_v1,
    river_output_v1, river_pointer_binding_v1, river_seat_v1, river_shell_surface_v1,
    river_window_manager_v1, river_window_v1, river_workspace_group_v1, river_workspace_manager_v1,
    river_workspace_v1, river_xkb_binding_v1, river_xkb_bindings_seat_v1, river_xkb_bindings_v1,
};

#[allow(clippy::all, unsafe_code, missing_docs, unused)]
mod generated {
    pub extern crate wayland_client;
    pub use wayland_client::protocol::*;

    mod interfaces {
        pub(super) mod management {
            pub use wayland_client::protocol::__interfaces::*;
            wayland_scanner::generate_interfaces!("./protocol/river-window-management-v1.xml");
        }
        pub(super) mod keys {
            use super::management::*;
            wayland_scanner::generate_interfaces!("./protocol/river-xkb-bindings-v1.xml");
        }
        pub(super) mod layers {
            use super::management::*;
            wayland_scanner::generate_interfaces!("./protocol/river-layer-shell-v1.xml");
        }
        pub(super) mod workspaces {
            use super::management::*;
            wayland_scanner::generate_interfaces!("./protocol/river-workspace-v1.xml");
        }
        pub(super) mod devices {
            pub use wayland_client::protocol::__interfaces::*;
            wayland_scanner::generate_interfaces!("./protocol/river-input-management-v1.xml");
        }
        pub(super) mod libinput {
            use super::devices::*;
            wayland_scanner::generate_interfaces!("./protocol/river-libinput-config-v1.xml");
        }
    }

    use self::interfaces::{
        devices::*, keys::*, layers::*, libinput::*, management::*, workspaces::*,
    };
    wayland_scanner::generate_client_code!("./protocol/river-window-management-v1.xml");
    wayland_scanner::generate_client_code!("./protocol/river-xkb-bindings-v1.xml");
    wayland_scanner::generate_client_code!("./protocol/river-layer-shell-v1.xml");
    wayland_scanner::generate_client_code!("./protocol/river-workspace-v1.xml");
    wayland_scanner::generate_client_code!("./protocol/river-input-management-v1.xml");
    wayland_scanner::generate_client_code!("./protocol/river-libinput-config-v1.xml");
}
