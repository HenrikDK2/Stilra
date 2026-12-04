use super::*;
use std::io::BufRead;
use std::os::unix::fs::FileExt;

pub fn patch_mode() -> bool {
    std::env::args().nth(2).as_deref() == Some("patch")
}

pub fn setup_layer(
    g: &wayland_client::globals::GlobalList,
    surface: &wl_surface::WlSurface,
    q: &QueueHandle<Client>,
) -> Result<layer::ZwlrLayerSurfaceV1, Box<dyn std::error::Error>> {
    let shell = g.bind::<shell::ZwlrLayerShellV1, _, _>(q, 1..=4, ())?;
    if std::env::args().nth(2).as_deref() == Some("rail") {
        let role = shell.get_layer_surface(surface, None, shell::Layer::Top, "rail".into(), q, ());
        role.set_size(48, 0);
        role.set_anchor(layer::Anchor::Left | layer::Anchor::Top | layer::Anchor::Bottom);
        role.set_margin(0, 0, 0, 8);
        role.set_exclusive_zone(72);
        role.set_keyboard_interactivity(layer::KeyboardInteractivity::OnDemand);
        Ok(role)
    } else if patch_mode() {
        let role = shell.get_layer_surface(
            surface,
            None,
            shell::Layer::Background,
            "edge".into(),
            q,
            (),
        );
        role.set_size(320, 240);
        Ok(role)
    } else {
        let role =
            shell.get_layer_surface(surface, None, shell::Layer::Overlay, "flow".into(), q, ());
        role.set_size(40, 40);
        role.set_keyboard_interactivity(layer::KeyboardInteractivity::Exclusive);
        Ok(role)
    }
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
pub fn patches(
    s: &mut Client,
    queue: &mut wayland_client::EventQueue<Client>,
    file: &std::fs::File,
) -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("background ready");
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        let recommit = line == "recommit";
        let (x, y, w, h) = if recommit {
            (0, 0, 320, 240)
        } else {
            let fields: Vec<i32> = line
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<_, _>>()?;
            let [x, y, w, h, color] = fields[..] else {
                return Err("expected x y width height color".into());
            };
            let row = vec![color as u8; w as usize * 4];
            for v in y..y + h {
                file.write_all_at(&row, ((v * 320 + x) * 4) as u64)?;
            }
            (x, y, w, h)
        };
        s.surface.attach(Some(&s.buffer), 0, 0);
        s.surface.damage(x, y, w, h);
        s.surface.frame(&queue.handle(), ());
        s.surface.commit();
        s.done = false;
        while !s.done {
            queue.blocking_dispatch(s)?;
        }
        eprintln!("patch shown");
    }
    Ok(())
}

pub fn buffer_format(file: &std::fs::File) -> std::io::Result<wl_shm::Format> {
    Ok(if std::env::args().nth(2).as_deref() == Some("alpha") {
        file.write_all_at(&[20, 40, 60, 128], 320 * 4 + 4)?;
        let mut ramp = [0; 320 * 4];
        for (x, p) in ramp.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let a = x as u8;
            *p = [a.wrapping_mul(3), a.wrapping_mul(5), 255 - a, a];
        }
        file.write_all_at(&ramp, 2 * 320 * 4)?;
        wl_shm::Format::Argb8888
    } else if alpha(file)? {
        wl_shm::Format::Argb8888
    } else {
        wl_shm::Format::Xrgb8888
    })
}

fn alpha(file: &std::fs::File) -> std::io::Result<bool> {
    if std::env::args().nth(2).as_deref() == Some("solid-glass") {
        let row = [[36, 36, 36, 255]; 320];
        for y in 0..240 {
            file.write_all_at(row.as_flattened(), y * 1280)?;
        }
        return Ok(true);
    }
    if std::env::args().nth(2).as_deref() != Some("glass-alpha") {
        return Ok(false);
    }
    let mut row = [[0; 4]; 320];
    row[32..64].fill([16, 24, 32, 128]);
    row[160..].fill([61, 61, 61, 255]);
    for y in 0..240 {
        file.write_all_at(row.as_flattened(), y * 1280)?;
    }
    Ok(true)
}

pub fn region(
    comp: &wl_compositor::WlCompositor,
    s: &wl_surface::WlSurface,
    q: &QueueHandle<Client>,
) {
    if std::env::args().nth(2).as_deref() == Some("glass-alpha") {
        let r = comp.create_region(q, ());
        r.add(160, 0, 160, 240);
        s.set_opaque_region(Some(&r));
        r.destroy();
    }
}
delegate_noop!(Client: ignore wayland_client::protocol::wl_region::WlRegion);

pub fn shm_file() -> Result<std::fs::File, Box<dyn std::error::Error>> {
    let path = std::path::Path::new(&std::env::var("XDG_RUNTIME_DIR")?)
        .join(format!("shm-{}", std::process::id()));
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)?;
    std::fs::remove_file(&path)?;
    Ok(file)
}
