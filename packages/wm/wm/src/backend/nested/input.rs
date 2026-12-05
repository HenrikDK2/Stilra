//! Host seat input: keyboard and pointer events from the host compositor.

use super::*;

events!(wl_seat::WlSeat, (), |s, o, e, _d, q| {
    if let wl_seat::Event::Capabilities {
        capabilities: WEnum::Value(c),
    } = e
    {
        if c.contains(wl_seat::Capability::Keyboard) {
            if s.host.keyboard.is_none() {
                s.host.keyboard = Some(o.get_keyboard(q, ()))
            }
        } else if let Some(k) = s.host.keyboard.take()
            && k.version() >= 3
        {
            k.release()
        }

        if c.contains(wl_seat::Capability::Pointer) {
            if s.host.pointer.is_none() {
                let pointer = o.get_pointer(q, ());
                s.host.cursor.attach(&pointer, q);
                s.host.pointer = Some(pointer);
            }
        } else if let Some(p) = s.host.pointer.take() {
            s.host.pointer_inside = false;

            if p.version() >= 3 {
                p.release();
            }
        }
    }
});
events!(wl_keyboard::WlKeyboard, (), |s, _o, e, _d, _q| {
    use wl_keyboard::Event::*;

    match e {
        Keymap {
            format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
            fd,
            size,
        } => s.set_keymap(fd.into(), size),
        Modifiers {
            mods_depressed,
            mods_latched,
            mods_locked,
            group,
            ..
        } => s.source_modifiers([mods_depressed, mods_latched, mods_locked, group]),
        Key {
            time,
            key,
            state: WEnum::Value(state),
            ..
        } => {
            let pressed = state == wl_keyboard::KeyState::Pressed;

            let position = s.host.logical_pointer();

            if !s.host.capture.key(key, pressed, position) {
                s.key(time, key, pressed);
            }
        }
        Leave { .. } => {
            let position = s.host.logical_pointer();
            s.host.capture.release(position);
            s.reset_input();
        }
        _ => {}
    }
});
events!(wl_pointer::WlPointer, (), |s, o, e, _d, q| {
    use wl_pointer::Event::*;
    s.serial = s.serial.wrapping_add(1);
    let scale = s.host.output_scale().factor();

    match e {
        Enter {
            serial,
            surface_x,
            surface_y,
            ..
        } => {
            s.host.cursor.entered(serial);
            s.host.pointer_inside = true;
            s.repoint(0, surface_x * scale, surface_y * scale);
        }
        Motion {
            time,
            surface_x,
            surface_y,
        } => s.motion(time, surface_x * scale, surface_y * scale),
        Leave { .. } => {
            s.host.pointer_inside = false;
            s.pointer_leave();
        }
        Button {
            time,
            button,
            state: WEnum::Value(value),
            ..
        } => {
            let pressed = value == wl_pointer::ButtonState::Pressed;

            // The click that captures input also reaches the nested wm.
            if pressed {
                s.host.capture.click(o, q);
            }

            s.pointer_button(
                time,
                button,
                if pressed {
                    server_pointer::ButtonState::Pressed
                } else {
                    server_pointer::ButtonState::Released
                },
            );
        }
        Axis {
            time,
            axis: WEnum::Value(axis),
            value,
        } => {
            s.note_input();

            for p in s.pointer_targets() {
                p.axis(
                    time,
                    if axis == wl_pointer::Axis::VerticalScroll {
                        server_pointer::Axis::VerticalScroll
                    } else {
                        server_pointer::Axis::HorizontalScroll
                    },
                    value,
                );

                if p.version() >= 5 {
                    p.frame()
                }
            }
        }
        _ => {}
    }
});
