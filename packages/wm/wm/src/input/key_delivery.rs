//! Glue to `wm_input::route`: the surface view, the seat context, the Xwayland
//! sink and key delivery to the focused client.

use crate::{
    state::{State, Surface},
    xwayland::FocusDelivery,
};

use wayland_server::protocol::wl_surface::WlSurface;
use wm_core::config::Combo;
use wm_input::{InputContext, InputSink, InputSurface};

impl InputSurface for Surface {
    fn id(&self) -> u32 {
        self.id
    }

    fn obj(&self) -> &WlSurface {
        &self.obj
    }

    fn mapped(&self) -> bool {
        self.mapped
    }

    fn xwindow(&self) -> Option<u32> {
        self.x.window
    }

    fn pass_combos(&self) -> &[Combo] {
        &self.pass_combos
    }
}

/// Keys reach clients through the Xwayland focus handover first. A local wrapper:
/// the trait and `FocusDelivery` both live in other crates.
struct XFocus<'a>(&'a mut FocusDelivery);

impl InputSink for XFocus<'_> {
    fn hold_xkey(&mut self, serial: u32, time: u32, key: u32, down: bool, mods: [u32; 4]) -> bool {
        self.0.hold(serial, time, key, down, mods)
    }
}

/// The seat context borrowed from `State` fields.
macro_rules! seat_context {
    ($state:expr) => {
        wm_input::InputContext {
            seat: &mut $state.seat,
            serial: &mut $state.serial,
            focused: $state.focused.as_ref(),
            surfaces: &$state.surfaces,
            trace: &mut $state.trace,
        }
    };
}

pub(crate) use seat_context;

impl State {
    #[cold]
    pub(super) fn profile_dispatch_delay(
        &self,
        id: wm_core::trace::InputId,
        dispatch: &stilra_trace::profile::Span,
    ) {
        if self.fake_kms_clock
            && stilra_sys::test_string!("WM_TEST_FRAME_PROFILE_DELAY").as_deref() == Some("input")
        {
            let _delay = stilra_trace::profile::span!(
                "input-dispatch-delay",
                [dispatch.timestamp_ns(), id.value(), 0, 0]
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    pub(super) fn deliver_key(
        &mut self,
        time: u32,
        key: u32,
        down: bool,
        id: wm_core::trace::InputId,
        dispatch: Option<&stilra_trace::profile::Span>,
    ) {
        let ctx: InputContext<'_, _, Surface, _> = seat_context!(self);
        let mut sink = XFocus(&mut self.x.focus);
        let held = wm_input::route::deliver_key(ctx, &mut sink, (time, key, down), id, dispatch);
        self.record_key_grab(key, down && !held);
    }
}
