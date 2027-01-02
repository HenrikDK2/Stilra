//! Surface-only mapped windows, as in PassHarness; no SHM or GPU is needed.
use super::protocol::{Peer, confined, locked, manager, relative_manager};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase;
use wayland_server::Display;
use wm::testing::PassHarness;
use wm::testing::internals::handlers::cleanup::LifecycleCleanupState as _;
use wm::testing::internals::handlers::pass::PassState as _;
use wm::testing::internals::input::focus::FocusStateApi as _;
use wm::testing::internals::input::pointer::motion::PointerMotionState as _;
use wm::testing::internals::window_management::indicator::IndicatorArrangeState as _;
use wm_core::config::{FocusIndicator, IndicatorStyle};
use wm_core::layout::Rect;
use wm_input_base::input::pointer::coalesce::CoalesceState as _;
use wm_state::{State, Surface};
use wm_window_ops::arrange::ArrangeState as _;

#[derive(Clone, Copy, Debug)]
pub(super) enum Mode {
    Locked,
    Confined,
}

pub(super) const MODES: [Mode; 2] = [Mode::Locked, Mode::Confined];
pub(super) const LIFETIMES: [manager::Lifetime; 2] =
    [manager::Lifetime::Oneshot, manager::Lifetime::Persistent];

pub(super) enum Constraint {
    Locked(locked::ZwpLockedPointerV1),
    Confined(confined::ZwpConfinedPointerV1),
}

impl Constraint {
    pub fn destroy(&self) {
        match self {
            Self::Locked(object) => object.destroy(),
            Self::Confined(object) => object.destroy(),
        }
    }
}

pub(super) struct Fixture {
    pub state: State,
    display: Display<State>,
    pub peer: Peer,
    pub windows: Vec<(u32, WlSurface)>,
    pointer: WlPointer,
}

impl Fixture {
    pub fn new() -> Self {
        let (harness, stream) = PassHarness::new(false);
        let (mut display, mut state) = harness.into_parts();
        state.configure_indicator(FocusIndicator {
            style: IndicatorStyle::Outline,
            ..Default::default()
        });
        let mut peer = Peer::new(stream);
        peer.dispatch();
        display.dispatch_clients(&mut state).unwrap();
        state.flush_client_events(&mut display).unwrap();
        peer.dispatch();
        let pointer = peer
            .bind_default::<WlSeat>()
            .get_pointer(&peer.queue.handle(), ());
        let mut fixture = Self {
            state,
            display,
            peer,
            windows: Vec::new(),
            pointer,
        };
        fixture.window(Rect::new(100, 100, 100, 100));
        fixture.window(Rect::new(400, 100, 100, 100));
        fixture.focus(0);
        fixture.state.motion(1, 120.0, 120.0);
        fixture.state.flush_motion();
        fixture.pump();
        fixture.peer.probe.motions.clear();
        fixture
    }

    fn window(&mut self, rect: Rect) {
        let queue = self.peer.queue.handle();
        let surface = self
            .peer
            .bind_default::<WlCompositor>()
            .create_surface(&queue, ());
        let xdg = self
            .peer
            .bind_default::<XdgWmBase>()
            .get_xdg_surface(&surface, &queue, ());
        xdg.get_toplevel(&queue, ());
        surface.commit();
        self.pump();
        let owner = self.state.surfaces.last_mut().unwrap();
        owner.mapped = true;
        owner.image.w = 100;
        owner.image.h = 100;
        let id = owner.id;
        self.windows.push((id, surface));
        self.state.model.insert_with_geometry(id, None, None);
        assert!(self.state.model.set_float(id, true, rect));
        self.state.arrange();
        self.pump();
    }

    pub fn pump(&mut self) {
        self.peer.dispatch();
        self.display.dispatch_clients(&mut self.state).unwrap();
        self.state.cleanup();
        self.state.flush_client_events(&mut self.display).unwrap();
        self.peer.dispatch();
    }

    pub fn surface(&mut self) -> &mut Surface {
        let id = self.windows[0].0;
        self.state
            .surfaces
            .iter_mut()
            .find(|surface| surface.id == id)
            .unwrap()
    }

    pub fn focus(&mut self, index: usize) {
        let id = self.windows[index].0;
        self.state.model.focus(id);
        self.state.change_focus(Some(id));
        self.pump();
    }

    pub fn constraint(&mut self, mode: Mode, lifetime: manager::Lifetime) -> Constraint {
        let manager = self.peer.bind_default::<manager::ZwpPointerConstraintsV1>();
        let surface = &self.windows[0].1;
        let queue = self.peer.queue.handle();
        let object = match mode {
            Mode::Locked => Constraint::Locked(manager.lock_pointer(
                surface,
                &self.pointer,
                None,
                lifetime,
                &queue,
                (),
            )),
            Mode::Confined => Constraint::Confined(manager.confine_pointer(
                surface,
                &self.pointer,
                None,
                lifetime,
                &queue,
                (),
            )),
        };
        self.pump();
        object
    }

    pub fn events(&mut self) -> Vec<bool> {
        std::mem::take(&mut self.peer.probe.constraints)
    }

    pub fn arrange_size(&mut self, width: i32, height: i32) {
        self.state
            .model
            .place(self.windows[0].0, Rect::new(100, 100, width, height));
        self.state.arrange();
        self.pump();
    }

    pub fn unmap(&mut self) {
        self.windows[0].1.attach(None, 0, 0);
        self.windows[0].1.commit();
        self.pump();
        assert!(!self.surface().mapped);
        assert!(self.surface().rect.is_none());
    }

    pub fn relative_pointer(&mut self) {
        self.peer
            .bind_default::<relative_manager::ZwpRelativePointerManagerV1>()
            .get_relative_pointer(&self.pointer, &self.peer.queue.handle(), ());
        self.pump();
    }

    pub fn return_pointer(&mut self) {
        self.state.motion(2, 120.0, 120.0);
        self.state.motion(3, 121.0, 121.0);
        self.state.flush_motion();
        self.pump();
    }
}
