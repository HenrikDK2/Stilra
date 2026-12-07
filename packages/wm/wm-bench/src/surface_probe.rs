use crate::{Result, private_connection, surface::Surface};
use wayland_client::{
    Proxy, delegate_noop,
    globals::registry_queue_init,
    protocol::{wl_compositor::WlCompositor, wl_subcompositor::WlSubcompositor, wl_subsurface},
};

delegate_noop!(Surface: ignore WlSubcompositor);
delegate_noop!(Surface: ignore wl_subsurface::WlSubsurface);

/// Destroy surfaces before committing their requested frame callbacks.
pub(crate) fn pending_callbacks() -> Result<()> {
    let connection = private_connection()?;
    let (globals, queue) = registry_queue_init::<Surface>(&connection)?;
    let handle = &queue.handle();
    let compositor = globals.bind::<WlCompositor, _, _>(handle, 1..=1, ())?;
    let subcompositor = globals.bind::<WlSubcompositor, _, _>(handle, 1..=1, ())?;
    let parent = compositor.create_surface(handle, ());

    // Cover role teardown with an uncommitted callback, a sequence real apps
    // do not reliably produce.
    for index in 0..16 {
        let surface = compositor.create_surface(handle, ());
        let role =
            (index % 2 == 0).then(|| subcompositor.get_subsurface(&surface, &parent, handle, ()));
        let callback = surface.frame(handle, ());
        println!("{}", callback.id().protocol_id());

        if let Some(role) = role {
            role.destroy();
        }

        surface.destroy();
    }

    parent.destroy();

    // The second sync also covers cleanup performed after the first dispatch.
    connection.roundtrip()?;
    connection.roundtrip()?;

    Ok(())
}
