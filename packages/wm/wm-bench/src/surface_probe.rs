use crate::{Result, private_connection, surface::Surface};
use wayland_client::{Proxy, globals::registry_queue_init, protocol::wl_compositor::WlCompositor};

/// Destroy surfaces before committing their requested frame callbacks.
pub(crate) fn pending_callbacks() -> Result<()> {
    let connection = private_connection()?;
    let (globals, queue) = registry_queue_init::<Surface>(&connection)?;
    let handle = &queue.handle();
    let compositor = globals.bind::<WlCompositor, _, _>(handle, 1..=1, ())?;

    for _ in 0..16 {
        let surface = compositor.create_surface(handle, ());
        let callback = surface.frame(handle, ());
        println!("{}", callback.id().protocol_id());
        surface.destroy();
    }

    // The second sync also covers cleanup performed after the first dispatch.
    connection.roundtrip()?;
    connection.roundtrip()?;

    Ok(())
}
