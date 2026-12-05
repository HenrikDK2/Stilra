use super::*;

impl Client {
    pub(super) fn paste(&self, connection: &Connection) -> Result<(), Box<dyn std::error::Error>> {
        let offer = self.offer.as_ref().ok_or("no clipboard offer")?;
        let (mut input, output) = std::os::unix::net::UnixStream::pair()?;
        offer.receive("text/plain".into(), output.as_fd());
        connection.flush()?;
        drop(output);
        let mut text = String::new();
        input.read_to_string(&mut text)?;
        eprintln!("pasted {text}");

        Ok(())
    }

    pub(super) fn draw(&mut self) {
        if effect_client::patch_mode() && !self.busy.contains(&self.buffer) {
            self.busy.push(self.buffer.clone());
        }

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
delegate_noop!(Client: ignore wl_output::WlOutput);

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

macro_rules! events {
    ($m:ident::$t:ident, |$s:ident, $o:ident, $e:ident| $body:block) => {
        events!($m::$t, |$s, $o, $e, _connection, _queue| $body);
    };
    ($m:ident::$t:ident, |$s:ident, $o:ident, $e:ident, $connection:ident, $queue:ident| $body:block) => {
        impl Dispatch<$m::$t, ()> for Client {
            fn event(
                $s: &mut Self,
                $o: &$m::$t,
                $e: $m::Event,
                _: &(),
                $connection: &Connection,
                $queue: &QueueHandle<Self>,
            ) $body
        }
    };
}

impl Dispatch<wl_callback::WlCallback, &'static str> for Client {
    fn event(
        _: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        request: &&'static str,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        eprintln!("{request} applied");
    }
}
delegate_noop!(Client: ignore zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1);
delegate_noop!(Client: ignore zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1);
events!(wl_buffer::WlBuffer, |s, o, _e| {
    if o == &s.buffer
        && std::env::args()
            .nth(2)
            .is_some_and(|m| m.starts_with("dma-"))
    {
        eprintln!("buffer released");
    }

    s.busy.retain(|b| b != o);

    if std::env::args().nth(2).as_deref() == Some("--app-id") {
        eprintln!("mapped {}", std::process::id());
    } else if std::env::args().nth(2).as_deref() == Some("rail") {
        eprintln!("rail mapped");
    }
});
events!(wl_pointer::WlPointer, |s, _o, e, connection, queue| {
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

                connection.display().sync(queue, "title drag");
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
events!(wl_callback::WlCallback, |s, _o, _e| {
    if effect_client::patch_mode()
        || std::env::args()
            .nth(2)
            .is_some_and(|m| m.starts_with("dma-"))
    {
        s.done = true;
    }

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
events!(xdg_toplevel::XdgToplevel, |s, _o, e, _connection, queue| {
    match e {
        xdg_toplevel::Event::Close => s.done = true,
        xdg_toplevel::Event::Configure {
            width,
            height,
            states,
        } => {
            let full = states
                .as_chunks::<4>()
                .0
                .iter()
                .any(|b| u32::from_ne_bytes(*b) == xdg_toplevel::State::Fullscreen as u32);
            if full {
                eprintln!("fullscreen");
            }

            if s.fullscreen.as_ref() == Some(_o) {
                eprintln!("configure {width}x{height} fullscreen={full}");
            }

            s.follow_configure((width, height), full, queue);
        }
        _ => {}
    }
});
events!(layer::ZwlrLayerSurfaceV1, |s, o, e| {
    match e {
        layer::Event::Configure { serial, .. } => {
            o.ack_configure(serial);
            s.layer = Some(o.clone());
            s.draw()
        }
        layer::Event::Closed => eprintln!("layer closed"),
        _ => {}
    }
});
events!(wl_keyboard::WlKeyboard, |s, _o, e, connection, queue| {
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
                if key == 19 {
                    top.set_title("Renamed".into());
                    top.set_app_id("renamed-app".into());
                }

                if key == 2 {
                    top.set_maximized();
                    connection.display().sync(queue, "maximize");
                }

                if key == 3 {
                    top.unset_maximized();
                    connection.display().sync(queue, "unmaximize");
                }
            }

            if let Some(top) = &s.fullscreen {
                match key {
                    2 => top.set_fullscreen(None),
                    3 => top.unset_fullscreen(),
                    _ => {}
                }
            }

            if key == 32
                && let Some(role) = &s.layer
            {
                role.set_size(76, 0);
                s.surface.commit();
            }

            if key == 22 && std::env::args().nth(2).as_deref() == Some("rail") {
                s.surface.attach(None, 0, 0);
                s.surface.commit();
            }

            s.primary_key(key, serial);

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

pub(super) fn point(
    g: &wayland_client::globals::GlobalList,
    q: &QueueHandle<Client>,
    queue: &mut wayland_client::EventQueue<Client>,
    s: &mut Client,
) -> Result<(), Box<dyn std::error::Error>> {
    use zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
    let manager = g.bind::<ZwlrVirtualPointerManagerV1, _, _>(q, 1..=1, ())?;
    let p = manager.create_virtual_pointer(None, q, ());
    p.motion_absolute(1, 74, 74, 320, 240);
    p.motion_absolute(2, 78, 78, 320, 240);
    p.button(3, 272, wl_pointer::ButtonState::Pressed);
    p.button(4, 272, wl_pointer::ButtonState::Released);
    p.frame();
    queue.roundtrip(s)?;
    Ok(())
}
