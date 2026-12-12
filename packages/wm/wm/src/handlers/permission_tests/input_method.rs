use super::*;
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_surface::WlSurface};
use wayland_protocols::{
    ext::session_lock::v1::client::ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    wp::text_input::zv3::client::{
        zwp_text_input_manager_v3::ZwpTextInputManagerV3, zwp_text_input_v3::ZwpTextInputV3,
    },
};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_keyboard_grab_v2::{self as grab, ZwpInputMethodKeyboardGrabV2 as Grab},
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2 as Manager,
    zwp_input_method_v2::{self as method, ZwpInputMethodV2 as Method},
};

delegate_noop!(Probe: ignore Manager);
delegate_noop!(Probe: ignore ZwpTextInputManagerV3);
delegate_noop!(Probe: ignore ZwpTextInputV3);
delegate_noop!(Probe: ignore WlCompositor);
delegate_noop!(Probe: ignore WlSurface);

impl Dispatch<Method, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &Method,
        event: method::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            method::Event::Unavailable => state.unavailable += 1,
            method::Event::Activate => state.activations += 1,
            _ => {}
        }
    }
}

impl Dispatch<Grab, ()> for Probe {
    fn event(
        state: &mut Self,
        _: &Grab,
        event: grab::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let grab::Event::Key { .. } = event {
            state.keys += 1;
        }
    }
}

#[test]
fn input_method_needs_approval_and_never_grabs_locked_presses() {
    let mut seat = TestSeat::new("");
    let q = &seat.queue.handle();
    let manager = seat.bind::<Manager>();
    let wl_seat = seat.bind::<WlSeat>();
    let refused = manager.get_input_method(&wl_seat, q, ());
    let _inert = refused.grab_keyboard(q, ());
    seat.pump();
    assert_eq!(seat.probe.unavailable, 1);

    seat.configure("input-method");
    let method = manager.get_input_method(&wl_seat, q, ());
    let _grab = method.grab_keyboard(q, ());
    let _second = manager.get_input_method(&wl_seat, q, ());
    let _surface = seat.bind::<WlCompositor>().create_surface(q, ());
    let input = seat
        .bind::<ZwpTextInputManagerV3>()
        .get_text_input(&wl_seat, q, ());
    seat.pump();
    assert_eq!(seat.probe.unavailable, 2);
    let id = seat.state.surfaces.iter().next().unwrap().id;
    seat.state.change_focus(Some(id));
    seat.pump();
    input.enable();
    input.commit();
    seat.pump();
    assert_eq!(seat.probe.activations, 1);
    assert!(seat.state.ime_grab_key(1, 48, true));
    assert!(seat.state.ime_grab_key(2, 48, false));
    seat.pump();
    assert_eq!(seat.probe.keys, 2);

    seat.configure("");
    seat.pump();
    assert_eq!(seat.probe.unavailable, 3);
    assert!(!seat.state.ime_grab_key(3, 48, true));
    seat.configure("input-method");
    let new = manager.get_input_method(&wl_seat, q, ());
    let _new_grab = new.grab_keyboard(q, ());
    seat.pump();
    assert_eq!(seat.probe.activations, 2);
    let _lock = seat.bind::<ExtSessionLockManagerV1>().lock(q, ());
    seat.pump();
    assert!(seat.state.session_lock.locked());
    assert!(!seat.state.ime_grab_key(4, 48, true));
    seat.pump();
    assert_eq!(seat.probe.keys, 2);
}
