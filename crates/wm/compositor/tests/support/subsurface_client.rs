use super::*;
use std::os::unix::fs::FileExt;

pub(super) fn exercise(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Client>,
    client: &mut Client,
    comp: &wl_compositor::WlCompositor,
    shm: &wl_shm::WlShm,
    path: &std::path::Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let q = &queue.handle();
    let manager = globals.bind::<wl_subcompositor::WlSubcompositor, _, _>(q, 1..=1, ())?;
    let child = comp.create_surface(q, ());
    let role = manager.get_subsurface(&child, &client.surface, q, ());
    role.set_position(10, 10);
    let mut tile = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(path)?;
    std::fs::remove_file(path)?;
    tile.write_all(&[200; 8 * 8 * 4])?;
    let pool = shm.create_pool(tile.as_fd(), 256, q, ());
    let buffer = pool.create_buffer(0, 8, 8, 32, wl_shm::Format::Xrgb8888, q, ());
    child.attach(Some(&buffer), 0, 0);
    child.damage(0, 0, 8, 8);
    child.commit();
    queue.roundtrip(client)?;
    eprintln!("cached");
    client.done = false;
    while !client.done {
        queue.blocking_dispatch(client)?;
    }
    client.surface.commit();
    queue.roundtrip(client)?;
    eprintln!("applied");
    client.done = false;
    while !client.done {
        queue.blocking_dispatch(client)?;
    }
    let alpha = pool.create_buffer(0, 8, 8, 32, wl_shm::Format::Argb8888, q, ());
    let opaque = [255; 256];
    let translucent = [128; 256];
    let dot = [20, 40, 60, 255];
    let moved = [128, 128, 128, 128, 20, 40, 60, 255];
    let flat_row = [64; 32];
    for (name, bytes, offset, x, y, w, h) in [
        ("opaque", opaque.as_slice(), 0, 0, 0, 8, 8),
        ("translucent", translucent.as_slice(), 0, 0, 0, 8, 8),
        ("dot", dot.as_slice(), 36, 1, 1, 1, 1),
        ("moved", moved.as_slice(), 36, 1, 1, 2, 1),
        ("flat", flat_row.as_slice(), 32, 0, 1, 8, 1),
    ] {
        tile.write_all_at(bytes, offset)?;
        child.attach(Some(&alpha), 0, 0);
        child.damage(x, y, w, h);
        child.commit();
        client.surface.commit();
        queue.roundtrip(client)?;
        eprintln!("alpha update {name}");
        client.done = false;
        while !client.done {
            queue.blocking_dispatch(client)?;
        }
    }
    tile.set_len(0)?;
    child.attach(Some(&alpha), 0, 0);
    child.damage(0, 0, 8, 8);
    child.commit();
    client.surface.commit();
    queue.roundtrip(client)?;
    Ok(())
}
