use super::harness::Announce;
use super::*;

impl Client {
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

impl Dispatch<wl_callback::WlCallback, Announce> for Client {
    fn event(
        _: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        announce: &Announce,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        announce.print();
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
            if button == 272 {
                s.uri_start_drag(serial, connection, queue);
            }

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
events!(wl_data_source::WlDataSource, |s, _o, e| {
    s.uri_source_event(e);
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
events!(xdg_surface::XdgSurface, |s, o, e, connection, queue| {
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
            s.draw();

            // A flow that changes the window size waits for this line: the
            // compositor has the resized buffer before the flow dumps a frame.
            if let Some(follow) = &mut s.follow
                && std::mem::take(&mut follow.resized)
            {
                Announce::after_sync(connection, queue, "resized");
            }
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
mod keyboard;
pub(super) use keyboard::LayoutProbe;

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
