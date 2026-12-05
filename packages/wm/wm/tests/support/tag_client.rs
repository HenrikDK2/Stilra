//! `xdg_toplevel_tag_v1` tag of the default flow-client window:
//! `--tag <name>` sets the toplevel tag (and, as for every third argument, the app id).
use super::*;
use wayland_client::globals::GlobalList;
use wayland_protocols::xdg::toplevel_tag::v1::client::xdg_toplevel_tag_manager_v1 as manager;

delegate_noop!(Client: ignore manager::XdgToplevelTagManagerV1);

pub(super) fn set_tag(
    globals: &GlobalList,
    toplevel: &xdg_toplevel::XdgToplevel,
    queue: &QueueHandle<Client>,
    tag: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let manager = globals.bind::<manager::XdgToplevelTagManagerV1, _, _>(queue, 1..=1, ())?;
    manager.set_toplevel_tag(toplevel, tag.into());
    manager.set_toplevel_description(toplevel, format!("{tag} window"));
    manager.destroy();

    Ok(())
}
