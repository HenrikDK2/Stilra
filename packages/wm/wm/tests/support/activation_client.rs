//! `xdg_activation_v1` modes of the protocols client.
//!
//! `proto-activate`: maps `first` then `second`; a token from the focused
//! `second` activates `first` (prints `activated`); a token without serial or
//! surface, then the used-up valid token, leave focus on `first` (prints `urgent`).
//! `proto-urgent`: the same, then keeps both windows mapped.
//! `proto-activate-env`: maps a window and activates it with
//! `XDG_ACTIVATION_TOKEN` (prints `activation env <token>`, then `activation env done`).
use super::protocols_client::{Probe, map_window};
use super::*;
use wayland_client::globals::GlobalList;
use wayland_protocols::xdg::activation::v1::client::{
    xdg_activation_token_v1 as token, xdg_activation_v1 as activation,
};

type Queue = wayland_client::EventQueue<Probe>;
type Error = Box<dyn std::error::Error>;

pub(super) fn run(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
    linger: bool,
) -> Result<(), Error> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    seat.get_keyboard(q, ());
    let manager: activation::XdgActivationV1 = globals.bind(q, 1..=1, ())?;
    let (first, _first_role, _first_file) = map_window(globals, queue, probe)?;
    probe.configured = false;
    let (second, _second_role, _second_file) = map_window(globals, queue, probe)?;
    wait_focus(queue, probe, &second)?;

    // The focused window may pass focus on.
    let valid = request_token(&manager, queue, probe, Some(&second))?;
    manager.activate(valid.clone(), &first);
    wait_focus(queue, probe, &first)?;
    eprintln!("activated");

    // Neither serial nor focused surface: the window only becomes urgent.
    let invalid = request_token(&manager, queue, probe, None)?;
    manager.activate(invalid, &second);
    queue.roundtrip(probe)?;
    assert_eq!(probe.keyboard.as_ref(), Some(&first));

    // Tokens are single use.
    manager.activate(valid, &second);
    queue.roundtrip(probe)?;
    assert_eq!(probe.keyboard.as_ref(), Some(&first));
    eprintln!("urgent");

    // Keep both windows mapped for a client that inspects the result.
    if linger {
        loop {
            queue.blocking_dispatch(probe)?;
        }
    }

    Ok(())
}

/// `proto-activate-deferred`: takes a valid token while `focused` holds the keyboard, prints
/// `token ready`, waits for a stdin line, then activates `target`. When the keyboard returns
/// it prints `keyboard kept` if `focused` has it (the activation was refused) or
/// `keyboard stolen`. Used while an exclusive overlay holds the keyboard in between.
pub(super) fn deferred(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    seat.get_keyboard(q, ());
    let manager: activation::XdgActivationV1 = globals.bind(q, 1..=1, ())?;
    let (target, _target_role, _target_file) = map_window(globals, queue, probe)?;
    probe.configured = false;
    let (focused, _focused_role, _focused_file) = map_window(globals, queue, probe)?;
    wait_focus(queue, probe, &focused)?;
    let token = request_token(&manager, queue, probe, Some(&focused))?;
    println!("token ready");

    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    manager.activate(token, &target);
    queue.roundtrip(probe)?;
    println!("activated");

    while probe.keyboard.is_none() {
        queue.blocking_dispatch(probe)?;
    }

    println!(
        "{}",
        if probe.keyboard.as_ref() == Some(&focused) {
            "keyboard kept"
        } else {
            "keyboard stolen"
        }
    );

    Ok(())
}

pub(super) fn expired(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    seat.get_keyboard(q, ());
    let manager: activation::XdgActivationV1 = globals.bind(q, 1..=1, ())?;
    let (target, _target_role, _target_file) = map_window(globals, queue, probe)?;
    probe.configured = false;
    let (focused, _focused_role, _focused_file) = map_window(globals, queue, probe)?;
    wait_focus(queue, probe, &focused)?;
    let token = request_token(&manager, queue, probe, Some(&focused))?;

    // The test scales token life to 10 ms. Two refreshes at 60 Hz exceed it.
    while probe.activation_frames < 2 {
        let next = probe.activation_frames + 1;
        focused.frame(q, ());
        focused.commit();

        while probe.activation_frames < next {
            queue.blocking_dispatch(probe)?;
        }
    }

    manager.activate(token, &target);
    queue.roundtrip(probe)?;
    assert_eq!(probe.keyboard.as_ref(), Some(&focused));

    Ok(())
}

impl Dispatch<wl_callback::WlCallback, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        probe.activation_frames += 1;
    }
}

pub(super) fn env(globals: &GlobalList, queue: &mut Queue, probe: &mut Probe) -> Result<(), Error> {
    let name = std::env::var("XDG_ACTIVATION_TOKEN")?;
    eprintln!("activation env {name}");

    let q = &queue.handle();
    let manager: activation::XdgActivationV1 = globals.bind(q, 1..=1, ())?;
    let (surface, _role, _file) = map_window(globals, queue, probe)?;
    manager.activate(name, &surface);
    queue.roundtrip(probe)?;
    eprintln!("activation env done");

    Ok(())
}

fn request_token(
    manager: &activation::XdgActivationV1,
    queue: &mut Queue,
    probe: &mut Probe,
    surface: Option<&wl_surface::WlSurface>,
) -> Result<String, Error> {
    let object = manager.get_activation_token(&queue.handle(), ());

    if let Some(surface) = surface {
        object.set_surface(surface);
    }

    object.commit();
    probe.token = None;

    while probe.token.is_none() {
        queue.blocking_dispatch(probe)?;
    }

    object.destroy();

    probe.token.take().ok_or_else(|| "no token".into())
}

fn wait_focus(
    queue: &mut Queue,
    probe: &mut Probe,
    surface: &wl_surface::WlSurface,
) -> Result<(), Error> {
    while probe.keyboard.as_ref() != Some(surface) {
        queue.blocking_dispatch(probe)?;
    }

    Ok(())
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { surface, .. } => probe.keyboard = Some(surface),
            wl_keyboard::Event::Leave { .. } => probe.keyboard = None,
            wl_keyboard::Event::Key {
                serial,
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => probe.dnd.pressed = Some(serial),
            _ => {}
        }
    }
}

impl Dispatch<token::XdgActivationTokenV1, ()> for Probe {
    fn event(
        probe: &mut Self,
        _: &token::XdgActivationTokenV1,
        event: token::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let token::Event::Done { token } = event {
            probe.token = Some(token);
        }
    }
}

delegate_noop!(Probe: ignore activation::XdgActivationV1);
