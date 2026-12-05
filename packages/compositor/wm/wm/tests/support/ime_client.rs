//! Input method flow clients.
//!
//! `proto-text-input`: maps a window, enables a text input with surrounding text, an email
//! content type and a cursor rectangle once it gets `enter`, and prints every `done` as
//! `ti done serial=<n> preedit=<text@begin-end|-> commit=<text|-> delete=<before>,<after>`.
//! Prints `ti enter` and `ti leave`; exits on leave.
//!
//! `proto-input-method`: the seat's input method with a popup surface and a keyboard grab.
//! Prints `ime ready`, then `ime activate`, `ime surrounding`, `ime content` and `ime done`.
//! On the first `done` after activation it answers with a preedit, then a commit string.
//! Prints grabbed keys (`ime key <code> pressed|released`), popup placement
//! (`ime popup <x> <y> <w> <h>`) and `ime deactivate` (then exits).
//!
//! `proto-input-method-second`: a second input method; prints `ime unavailable`.
use super::protocols_client::{Probe, map_window};
use super::*;
use wayland_client::{WEnum, globals::GlobalList};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3 as input_manager, zwp_text_input_v3 as input,
};

use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_keyboard_grab_v2 as grab, zwp_input_method_manager_v2 as method_manager,
    zwp_input_method_v2 as method, zwp_input_popup_surface_v2 as popup,
};

type Queue = wayland_client::EventQueue<Probe>;
type Error = Box<dyn std::error::Error>;

/// Protocol state shared by the three modes.
#[derive(Default)]
pub(super) struct Events {
    // Text input side: the event batch before `done`.
    preedit: Option<(String, i32, i32)>,
    commit: Option<String>,
    delete: (u32, u32),
    focus_events: Vec<FocusEvent>,
    // Input method side.
    active: bool,
    answered: bool,
    done_count: u32,
    /// The mode has seen the event it waits for: `leave`, `deactivate` or `unavailable`.
    finished: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum FocusEvent {
    Enter(input::ZwpTextInputV3, wl_surface::WlSurface),
    Leave(input::ZwpTextInputV3, wl_surface::WlSurface),
}

pub(super) fn focus_pairs(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    use FocusEvent::{Enter, Leave};
    let handle = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(handle, 1..=5, ())?;
    let manager: input_manager::ZwpTextInputManagerV3 = globals.bind(handle, 1..=1, ())?;
    let input = manager.get_text_input(&seat, handle, ());
    let (first, first_role, _first_buffer) = map_window(globals, queue, probe)?;
    probe.configured = false;
    let (second, second_role, _second_buffer) = map_window(globals, queue, probe)?;
    assert_eq!(
        std::mem::take(&mut probe.ime.focus_events),
        [
            Enter(input.clone(), first.clone()),
            Leave(input.clone(), first.clone()),
            Enter(input.clone(), second.clone()),
        ],
    );

    // Keep the wl_surface alive while closing its role so both focus events
    // can be checked, and bind another input in the same request batch.
    second_role.destroy();
    let late_input = manager.get_text_input(&seat, handle, ());
    queue.roundtrip(probe)?;
    queue.roundtrip(probe)?;
    assert_eq!(
        std::mem::take(&mut probe.ime.focus_events),
        [
            Leave(input.clone(), second),
            Enter(input.clone(), first.clone()),
            Enter(late_input.clone(), first.clone()),
        ],
    );

    first_role.destroy();
    first.destroy();
    queue.roundtrip(probe)?;
    queue.roundtrip(probe)?;
    assert_eq!(
        probe.ime.focus_events,
        [Leave(input, first.clone()), Leave(late_input, first)],
    );

    Ok(())
}

pub(super) fn text_input(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let manager: input_manager::ZwpTextInputManagerV3 = globals.bind(q, 1..=1, ())?;
    let _input = manager.get_text_input(&seat, q, ());
    let _window = map_window(globals, queue, probe)?;

    while !probe.ime.finished {
        queue.blocking_dispatch(probe)?;
    }

    Ok(())
}

pub(super) fn input_method(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let manager: method_manager::ZwpInputMethodManagerV2 = globals.bind(q, 1..=1, ())?;
    let object = manager.get_input_method(&seat, q, ());
    let _grab = object.grab_keyboard(q, ());

    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let surface = compositor.create_surface(q, ());
    let _popup = object.get_input_popup_surface(&surface, q, ());
    let format = wl_shm::Format::Xrgb8888;
    let (buffer, _file) = harness::solid_buffer(globals, q, 40, 20, format, 0x0030_3080)?;
    surface.attach(Some(&buffer), 0, 0);
    surface.damage(0, 0, 40, 20);
    surface.commit();
    queue.roundtrip(probe)?;
    eprintln!("ime ready");

    while !probe.ime.finished {
        queue.blocking_dispatch(probe)?;
    }

    Ok(())
}

pub(super) fn second_method(
    globals: &GlobalList,
    queue: &mut Queue,
    probe: &mut Probe,
) -> Result<(), Error> {
    let q = &queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let manager: method_manager::ZwpInputMethodManagerV2 = globals.bind(q, 1..=1, ())?;
    let _object = manager.get_input_method(&seat, q, ());

    while !probe.ime.finished {
        queue.blocking_dispatch(probe)?;
    }

    Ok(())
}

fn or_dash(text: Option<&str>) -> &str {
    text.unwrap_or("-")
}

impl Dispatch<input::ZwpTextInputV3, ()> for Probe {
    fn event(
        probe: &mut Self,
        object: &input::ZwpTextInputV3,
        event: input::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            input::Event::Enter { surface } => {
                probe
                    .ime
                    .focus_events
                    .push(FocusEvent::Enter(object.clone(), surface));
                eprintln!("ti enter");
                object.enable();
                object.set_surrounding_text("abc".into(), 1, 1);
                object.set_content_type(input::ContentHint::None, input::ContentPurpose::Email);
                object.set_cursor_rectangle(10, 20, 5, 12);
                object.commit();
            }
            input::Event::Leave { surface } => {
                probe
                    .ime
                    .focus_events
                    .push(FocusEvent::Leave(object.clone(), surface));
                eprintln!("ti leave");
                probe.ime.finished = true;
            }
            input::Event::PreeditString {
                text,
                cursor_begin,
                cursor_end,
            } => {
                probe.ime.preedit = text.map(|text| (text, cursor_begin, cursor_end));
            }
            input::Event::CommitString { text } => probe.ime.commit = text,
            input::Event::DeleteSurroundingText {
                before_length,
                after_length,
            } => probe.ime.delete = (before_length, after_length),
            input::Event::Done { serial } => {
                let preedit = probe
                    .ime
                    .preedit
                    .take()
                    .map(|(text, begin, end)| format!("{text}@{begin}-{end}"));
                let commit = probe.ime.commit.take();
                let (before, after) = std::mem::take(&mut probe.ime.delete);
                eprintln!(
                    "ti done serial={serial} preedit={} commit={} delete={before},{after}",
                    or_dash(preedit.as_deref()),
                    or_dash(commit.as_deref()),
                );
            }
            _ => {}
        }
    }
}

impl Dispatch<method::ZwpInputMethodV2, ()> for Probe {
    fn event(
        probe: &mut Self,
        object: &method::ZwpInputMethodV2,
        event: method::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            method::Event::Activate => {
                eprintln!("ime activate");
                probe.ime.active = true;
            }
            method::Event::Deactivate => {
                eprintln!("ime deactivate");
                probe.ime.active = false;
                probe.ime.finished = true;
            }
            method::Event::SurroundingText {
                text,
                cursor,
                anchor,
            } => eprintln!("ime surrounding {text} {cursor} {anchor}"),
            method::Event::ContentType { purpose, .. } => {
                eprintln!("ime content {purpose:?}");
            }
            method::Event::Done => {
                probe.ime.done_count += 1;
                eprintln!("ime done");

                if probe.ime.active && !probe.ime.answered {
                    probe.ime.answered = true;
                    let serial = probe.ime.done_count;
                    object.set_preedit_string("he".into(), 0, 2);
                    object.commit(serial);
                    object.commit_string("hello".into());
                    object.delete_surrounding_text(1, 0);
                    object.commit(serial);
                }
            }
            method::Event::Unavailable => {
                eprintln!("ime unavailable");
                probe.ime.finished = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<popup::ZwpInputPopupSurfaceV2, ()> for Probe {
    fn event(
        _: &mut Self,
        _: &popup::ZwpInputPopupSurfaceV2,
        event: popup::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let popup::Event::TextInputRectangle {
            x,
            y,
            width,
            height,
        } = event
        {
            eprintln!("ime popup {x} {y} {width} {height}");
        }
    }
}

impl Dispatch<grab::ZwpInputMethodKeyboardGrabV2, ()> for Probe {
    fn event(
        _: &mut Self,
        _: &grab::ZwpInputMethodKeyboardGrabV2,
        event: grab::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let grab::Event::Key { key, state, .. } = event {
            let pressed = matches!(state, WEnum::Value(wl_keyboard::KeyState::Pressed));
            eprintln!(
                "ime key {key} {}",
                if pressed { "pressed" } else { "released" }
            );
        }
    }
}

delegate_noop!(Probe: ignore input_manager::ZwpTextInputManagerV3);
delegate_noop!(Probe: ignore method_manager::ZwpInputMethodManagerV2);
