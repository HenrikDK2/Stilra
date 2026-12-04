//! A solid-color surface with protocol events on stderr for the interaction flows.
use std::{
    io::{Read, Write},
    os::fd::AsFd,
};
use wayland_client::protocol::wl_pointer;
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_data_device, wl_data_device_manager,
        wl_data_offer, wl_data_source, wl_keyboard, wl_registry, wl_seat, wl_shm, wl_shm_pool,
        wl_subcompositor, wl_subsurface, wl_surface,
    },
};
use wayland_protocols::xdg::shell::client::{
    xdg_popup, xdg_positioner, xdg_surface, xdg_toplevel, xdg_wm_base,
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1 as shell, zwlr_layer_surface_v1 as layer,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1, zwlr_virtual_pointer_v1,
};
struct Client {
    dialog: Option<(
        wl_surface::WlSurface,
        wl_buffer::WlBuffer,
        xdg_surface::XdgSurface,
    )>,
    title: Option<(xdg_toplevel::XdgToplevel, wl_seat::WlSeat)>,
    surface: wl_surface::WlSurface,
    buffer: wl_buffer::WlBuffer,
    data_device: wl_data_device::WlDataDevice,
    source: wl_data_source::WlDataSource,
    offer: Option<wl_data_offer::WlDataOffer>,
    serial: u32,
    popup: Option<(
        xdg_surface::XdgSurface,
        wl_surface::WlSurface,
        wl_buffer::WlBuffer,
    )>,
    done: bool,
}
impl Client {
    fn draw(&self) {
        self.surface.attach(Some(&self.buffer), 0, 0);
        self.surface.damage(0, 0, 320, 240);
        self.surface.commit()
    }
}
delegate_noop!(Client: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(Client: ignore wl_subsurface::WlSubsurface);
delegate_noop!(Client: ignore wl_data_offer::WlDataOffer);
delegate_noop!(Client: ignore wl_data_device_manager::WlDataDeviceManager);
impl Dispatch<wl_data_device::WlDataDevice, ()> for Client {
    fn event(
        s: &mut Self,
        _: &wl_data_device::WlDataDevice,
        e: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_device::Event::Selection { id } = e {
            s.offer = id;
            if s.offer.is_some() {
                eprintln!("selection")
            }
        }
    }
    wayland_client::event_created_child!(Client,wl_data_device::WlDataDevice,[0=>(wl_data_offer::WlDataOffer,())]);
}
delegate_noop!(Client: ignore wl_surface::WlSurface);

delegate_noop!(Client: ignore wl_compositor::WlCompositor);
delegate_noop!(Client: ignore wl_shm::WlShm);
delegate_noop!(Client: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Client: ignore wl_seat::WlSeat);
delegate_noop!(Client: ignore shell::ZwlrLayerShellV1);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Client {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
macro_rules! events{($m:ident::$t:ident,|$s:ident,$o:ident,$e:ident|$body:block)=>{impl Dispatch<$m::$t,()> for Client{fn event($s:&mut Self,$o:&$m::$t,$e:$m::Event,_:&(),_:&Connection,_:&QueueHandle<Self>)$body}};}
delegate_noop!(Client: ignore zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1);
delegate_noop!(Client: ignore zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1);
events!(wl_buffer::WlBuffer, |_s, _o, _e| {
    if std::env::args().nth(2).as_deref() == Some("--app-id") {
        eprintln!("mapped {}", std::process::id());
    }
});
events!(wl_pointer::WlPointer, |s, _o, e| {
    match e {
        wl_pointer::Event::Motion {
            surface_x,
            surface_y,
            ..
        } => eprintln!("motion {surface_x} {surface_y}"),
        wl_pointer::Event::Button {
            button,
            serial,
            state: wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed),
            ..
        } => {
            if let Some((top, seat)) = &s.title {
                if button == 272 {
                    top._move(seat, serial)
                } else {
                    top.resize(seat, serial, xdg_toplevel::ResizeEdge::BottomRight)
                }
            }
            eprintln!("button {button}");
        }
        wl_pointer::Event::Button { button, .. } => eprintln!("button up {button}"),
        _ => {}
    }
});
events!(wl_data_source::WlDataSource, |_s, _o, e| {
    if let wl_data_source::Event::Send { fd, .. } = e {
        std::fs::File::from(fd).write_all(b"selected text").unwrap();
    }
});
events!(wl_callback::WlCallback, |_s, _o, _e| {
    eprintln!("frame done")
});
delegate_noop!(Client: ignore xdg_positioner::XdgPositioner);
events!(xdg_popup::XdgPopup, |s, _o, e| {
    if let xdg_popup::Event::PopupDone = e {
        s.done = true;
        eprintln!("dismissed")
    }
});
events!(xdg_wm_base::XdgWmBase, |_s, o, e| {
    if let xdg_wm_base::Event::Ping { serial } = e {
        o.pong(serial)
    }
});
events!(xdg_surface::XdgSurface, |s, o, e| {
    if let xdg_surface::Event::Configure { serial } = e {
        o.ack_configure(serial);
        if let Some((surface, buf, xdg)) = &s.dialog
            && xdg == o
        {
            surface.attach(Some(buf), 0, 0);
            surface.damage(0, 0, 40, 30);
            surface.commit();
        } else if let Some((xdg, child, buf)) = &s.popup
            && xdg == o
        {
            child.attach(Some(buf), 0, 0);
            child.damage(0, 0, 8, 8);
            child.commit()
        } else {
            s.draw()
        }
    }
});
events!(xdg_toplevel::XdgToplevel, |s, _o, e| {
    match e {
        xdg_toplevel::Event::Close => s.done = true,
        xdg_toplevel::Event::Configure { states, .. }
            if states
                .as_chunks::<4>()
                .0
                .iter()
                .any(|b| u32::from_ne_bytes(*b) == xdg_toplevel::State::Fullscreen as u32) =>
        {
            eprintln!("fullscreen")
        }
        _ => {}
    }
});
events!(layer::ZwlrLayerSurfaceV1, |s, o, e| {
    if let layer::Event::Configure { serial, .. } = e {
        o.ack_configure(serial);
        s.draw()
    }
});
events!(wl_keyboard::WlKeyboard, |s, _o, e| {
    match e {
        wl_keyboard::Event::Enter { surface, .. } => {
            if s.popup
                .as_ref()
                .is_some_and(|(_, child, _)| child == &surface)
            {
                eprintln!("menu entered")
            } else {
                eprintln!("entered")
            }
        }
        wl_keyboard::Event::Modifiers { mods_depressed, .. } => eprintln!("mods {mods_depressed}"),
        wl_keyboard::Event::Key {
            key,
            state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Released),
            ..
        } => eprintln!("release {key}"),
        wl_keyboard::Event::Key {
            key,
            serial,
            state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
            ..
        } => {
            if let Some((top, _)) = &s.title {
                if key == 2 {
                    top.set_maximized();
                }
                if key == 3 {
                    top.unset_maximized();
                }
            }
            if key == 46 {
                s.data_device.set_selection(Some(&s.source), serial);
            }
            s.serial = serial;
            eprintln!("key {key}");
            if key == 1 {
                s.done = true
            }
        }
        _ => {}
    }
});
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let color: u8 = std::env::args().nth(1).unwrap().parse()?;
    let conn = Connection::connect_to_env()?;
    let (g, mut queue) = registry_queue_init::<Client>(&conn)?;
    let q = &queue.handle();
    let comp = g.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=4, ())?;
    let shm = g.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
    let seat = g.bind::<wl_seat::WlSeat, _, _>(q, 1..=5, ())?;
    seat.get_keyboard(q, ());
    seat.get_pointer(q, ());
    let dm = g.bind::<wl_data_device_manager::WlDataDeviceManager, _, _>(q, 1..=3, ())?;
    let data_device = dm.get_data_device(&seat, q, ());
    let source = dm.create_data_source(q, ());
    source.offer("text/plain".into());
    let path = std::path::Path::new(&std::env::var("XDG_RUNTIME_DIR")?)
        .join(format!("shm-{}", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)?;
    std::fs::remove_file(&path)?;
    file.write_all(&vec![color; 320 * 240 * 4])?;
    let pool = shm.create_pool(file.as_fd(), 320 * 240 * 4, q, ());
    let format = if std::env::args().nth(2).as_deref() == Some("alpha") {
        use std::os::unix::fs::FileExt;
        file.write_all_at(&[20, 40, 60, 128], 320 * 4 + 4)?;
        let mut ramp = [0; 320 * 4];
        for (x, p) in ramp.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let a = x as u8;
            *p = [a.wrapping_mul(3), a.wrapping_mul(5), 255 - a, a];
        }
        file.write_all_at(&ramp, 2 * 320 * 4)?;
        wl_shm::Format::Argb8888
    } else {
        wl_shm::Format::Xrgb8888
    };
    let small = matches!(
        std::env::args().nth(2).as_deref(),
        Some("float" | "fixed" | "title" | "dialog")
    );
    let buffer = pool.create_buffer(
        0,
        if small { 80 } else { 320 },
        if small { 60 } else { 240 },
        1280,
        format,
        q,
        (),
    );
    let surface = comp.create_surface(q, ());
    let mut role = None;
    if color == 255 {
        let shell = g.bind::<shell::ZwlrLayerShellV1, _, _>(q, 1..=4, ())?;
        let layer =
            shell.get_layer_surface(&surface, None, shell::Layer::Overlay, "flow".into(), q, ());
        layer.set_size(40, 40);
        layer.set_keyboard_interactivity(layer::KeyboardInteractivity::Exclusive);
    } else {
        let base = g.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=1, ())?;
        let xdg = base.get_xdg_surface(&surface, q, ());
        let top = xdg.get_toplevel(q, ());
        if let Some(app_id) = std::env::args().nth(3) {
            if std::env::args().nth(2).as_deref() == Some("--app-id") {
                eprintln!("app {} {app_id}", std::process::id());
            }
            top.set_app_id(app_id);
        }
        if small {
            top.set_min_size(40, 30);
            top.set_max_size(120, 90);
            if std::env::args().nth(2).as_deref() == Some("fixed") {
                top.set_min_size(80, 60);
                top.set_max_size(80, 60);
            }
        }
        role = Some((base, xdg, top));
    }
    surface.frame(q, ());
    if std::env::args().nth(2).as_deref() != Some("pointer") {
        surface.commit();
    }
    let title = role
        .as_ref()
        .filter(|_| std::env::args().nth(2).as_deref() == Some("title"))
        .map(|(_, _, top)| (top.clone(), seat.clone()));
    let mut s = Client {
        dialog: None,
        title,
        surface,
        buffer,
        data_device,
        source,
        offer: None,
        serial: 0,
        popup: None,
        done: false,
    };
    if std::env::args().nth(2).as_deref() == Some("pointer") {
        let manager = g
            .bind::<zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, _, _>(
                q,
                1..=1,
                (),
            )?;
        let p = manager.create_virtual_pointer(None, q, ());
        p.motion_absolute(1, 74, 74, 320, 240);
        p.motion_absolute(2, 78, 78, 320, 240);
        p.button(3, 272, wl_pointer::ButtonState::Pressed);
        p.button(4, 272, wl_pointer::ButtonState::Released);
        p.frame();
        queue.roundtrip(&mut s)?;
        return Ok(());
    }
    while !s.done {
        queue.blocking_dispatch(&mut s)?;
    }
    if std::env::args().nth(2).as_deref() == Some("dialog") {
        let (base, _, parent) = role.as_ref().unwrap();
        let child = comp.create_surface(q, ());
        let xdg = base.get_xdg_surface(&child, q, ());
        let top = xdg.get_toplevel(q, ());
        top.set_parent(Some(parent));
        let buf = pool.create_buffer(0, 40, 30, 1280, format, q, ());
        s.dialog = Some((child.clone(), buf, xdg));
        child.commit();
        s.done = false;
        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }
    }
    if std::env::args().nth(2).as_deref() == Some("paste") {
        let offer = s.offer.as_ref().ok_or("no clipboard offer")?;
        let (mut input, output) = std::os::unix::net::UnixStream::pair()?;
        offer.receive("text/plain".into(), output.as_fd());
        conn.flush()?;
        drop(output);
        let mut text = String::new();
        input.read_to_string(&mut text)?;
        eprintln!("pasted {text}");
    }
    if std::env::args().nth(2).as_deref() == Some("popup") {
        let (base, parent, _) = role.as_ref().ok_or("missing parent")?;
        let pos = base.create_positioner(q, ());
        pos.set_size(8, 8);
        pos.set_anchor_rect(10, 10, 2, 2);
        pos.set_anchor(xdg_positioner::Anchor::BottomRight);
        pos.set_gravity(xdg_positioner::Gravity::BottomRight);
        let child = comp.create_surface(q, ());
        let xdg = base.get_xdg_surface(&child, q, ());
        let popup = xdg.get_popup(Some(parent), &pos, q, ());
        popup.grab(&seat, s.serial);
        let mut tile = std::fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)?;
        std::fs::remove_file(&path)?;
        tile.write_all(&[200; 256])?;
        let pool = shm.create_pool(tile.as_fd(), 256, q, ());
        let buf = pool.create_buffer(0, 8, 8, 32, wl_shm::Format::Xrgb8888, q, ());
        child.commit();
        s.popup = Some((xdg, child, buf));
        s.done = false;
        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }
        popup.destroy();
        s.done = false;
        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }
    }
    if std::env::args().nth(2).as_deref() == Some("sub") {
        let manager = g.bind::<wl_subcompositor::WlSubcompositor, _, _>(q, 1..=1, ())?;
        let child = comp.create_surface(q, ());
        let role = manager.get_subsurface(&child, &s.surface, q, ());
        role.set_position(10, 10);
        let mut tile = std::fs::OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)?;
        std::fs::remove_file(&path)?;
        tile.write_all(&[200; 8 * 8 * 4])?;
        let pool = shm.create_pool(tile.as_fd(), 256, q, ());
        let buffer = pool.create_buffer(0, 8, 8, 32, wl_shm::Format::Xrgb8888, q, ());
        child.attach(Some(&buffer), 0, 0);
        child.damage(0, 0, 8, 8);
        child.commit();
        queue.roundtrip(&mut s)?;
        eprintln!("cached");
        s.done = false;
        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }
        s.surface.commit();
        queue.roundtrip(&mut s)?;
        eprintln!("applied");
        s.done = false;
        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }
        use std::os::unix::fs::FileExt;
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
            s.surface.commit();
            queue.roundtrip(&mut s)?;
            eprintln!("alpha update {name}");
            s.done = false;
            while !s.done {
                queue.blocking_dispatch(&mut s)?;
            }
        }
        tile.set_len(0)?;
        child.attach(Some(&alpha), 0, 0);
        child.damage(0, 0, 8, 8);
        child.commit();
        s.surface.commit();
        queue.roundtrip(&mut s)?;
    }
    if std::env::args().nth(2).as_deref() == Some("reopen") {
        let (base, xdg, top) = role.ok_or("expected toplevel")?;
        top.destroy();
        xdg.destroy();
        queue.roundtrip(&mut s)?;
        base.get_xdg_surface(&s.surface, q, ()).get_toplevel(q, ());
        s.surface.commit();
        s.done = false;
        while !s.done {
            queue.blocking_dispatch(&mut s)?;
        }
    }
    Ok(())
}
