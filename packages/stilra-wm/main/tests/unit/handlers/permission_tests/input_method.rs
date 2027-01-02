use super::*;
use stilra_wlclient::noop_core;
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
use wm::testing::internals::handlers::seat::input_method::grab::ImeGrab as _;
use wm::testing::internals::input::focus::FocusStateApi as _;
use wm::testing::internals::input::input_devices::apply::DeviceApplyState as _;

noop_core!(Probe: Manager, ZwpTextInputManagerV3, ZwpTextInputV3, WlCompositor, WlSurface);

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
        match event {
            grab::Event::Key { .. } => state.keys += 1,
            grab::Event::RepeatInfo { rate, delay } => state.repeats.push((rate, delay)),
            _ => {}
        }
    }
}

#[stilra_unit::test]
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
    let id = seat.state.surfaces.first().unwrap().id;
    seat.state.change_focus(Some(id));
    seat.pump();
    input.enable();
    input.commit();
    seat.pump();
    assert_eq!(seat.probe.activations, 1);
    assert!(seat.state.ime_grab_key(1, 48, true, seat.state.seat.mods));
    assert!(seat.state.ime_grab_key(2, 48, false, seat.state.seat.mods));
    seat.pump();
    assert_eq!(seat.probe.keys, 2);

    seat.configure("");
    seat.pump();
    assert_eq!(seat.probe.unavailable, 3);
    assert!(!seat.state.ime_grab_key(3, 48, true, seat.state.seat.mods));
    seat.configure("input-method");
    let new = manager.get_input_method(&wl_seat, q, ());
    let _new_grab = new.grab_keyboard(q, ());
    seat.pump();
    assert_eq!(seat.probe.activations, 2);
    let _lock = seat.bind::<ExtSessionLockManagerV1>().lock(q, ());
    seat.pump();
    assert!(seat.state.session.lock.locked());
    assert!(!seat.state.ime_grab_key(4, 48, true, seat.state.seat.mods));
    seat.pump();
    assert_eq!(seat.probe.keys, 2);
}

delegate_noop!(Probe: ignore wayland_protocols_misc::zwp_input_method_v2::client::zwp_input_popup_surface_v2::ZwpInputPopupSurfaceV2);

/// The method repeats held keys itself, so it needs the user's setting and every change of it.
#[stilra_unit::test]
fn a_grab_learns_the_key_repeat_setting() {
    let mut seat = TestSeat::new("input-method");
    let repeat = |seat: &mut TestSeat, rate, delay| {
        let rule = wm_core::config::InputRule {
            repeat_rate: Some(rate),
            repeat_delay: Some(delay),
            ..Default::default()
        };
        seat.state
            .configure_input(vec![rule], true, Default::default());
    };
    repeat(&mut seat, 40, 300);

    let q = &seat.queue.handle();
    let manager = seat.bind::<Manager>();
    let method = manager.get_input_method(&seat.bind::<WlSeat>(), q, ());
    let _grab = method.grab_keyboard(q, ());
    seat.pump();
    assert_eq!(seat.probe.repeats, [(40, 300)]);

    repeat(&mut seat, 10, 500);
    seat.pump();
    assert_eq!(seat.probe.repeats, [(40, 300), (10, 500)]);
}

#[stilra_unit::test]
fn revoked_popup_cannot_return_with_a_new_registration() {
    use wm_core::layout::Rect;
    let mut seat = TestSeat::new("input-method");
    let q = &seat.queue.handle();
    let manager = seat.bind::<Manager>();
    let wl_seat = seat.bind::<WlSeat>();
    let method = manager.get_input_method(&wl_seat, q, ());
    let compositor = seat.bind::<WlCompositor>();
    let _field = compositor.create_surface(q, ());
    let surface = compositor.create_surface(q, ());
    let _popup = method.get_input_popup_surface(&surface, q, ());
    let input = seat
        .bind::<ZwpTextInputManagerV3>()
        .get_text_input(&wl_seat, q, ());
    seat.pump();
    let field = &mut seat.state.surfaces[0];
    field.rect = Some(Rect::new(0, 0, 200, 200));
    let id = field.id;
    let popup = &mut seat.state.surfaces[1];
    popup.mapped = true;
    popup.image.w = 20;
    popup.image.h = 20;
    seat.state.change_focus(Some(id));
    seat.pump();
    input.enable();
    input.commit();
    seat.pump();
    assert!(seat.state.surfaces[1].rect.is_some());
    seat.configure("");
    assert!(seat.state.surfaces[1].rect.is_none());
    seat.configure("input-method");
    let _new = manager.get_input_method(&wl_seat, q, ());
    seat.pump();
    assert_eq!(seat.probe.activations, 2);
    assert!(seat.state.surfaces[1].rect.is_none());
}
