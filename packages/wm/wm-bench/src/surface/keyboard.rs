use super::*;
use wayland_client::protocol::wl_keyboard;

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Surface {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        connection: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Key {
                key,
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } if state.mode == Mode::PacingFrames => {
                match key {
                    // Linux input keycodes as delivered by wl_keyboard.
                    30 | 48 => {
                        if key == 30 {
                            state.surface.frame(queue_handle, ());
                        }

                        state.surface.commit();
                        connection.roundtrip().expect("sync pacing commit");
                        println!("synced");
                    }
                    46 => state.input_frame(queue_handle),
                    _ => {}
                }
            }
            wl_keyboard::Event::Key {
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } if state.mode == Mode::KeyFrames => {
                state.input_frame(queue_handle);
            }
            wl_keyboard::Event::Key {
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } if state.mode.stamps_keys() => {
                println!("key {}", stilra_sys::time::monotonic_ns());
            }
            wl_keyboard::Event::Leave { .. } => println!("leave"),
            wl_keyboard::Event::Enter { .. } => println!("enter"),
            _ => {}
        }
    }
}
