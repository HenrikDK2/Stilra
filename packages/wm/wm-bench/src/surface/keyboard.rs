use super::*;
use wayland_client::protocol::wl_keyboard;

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Surface {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Key {
                state: wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } if state.mode == Mode::KeyFrames => {
                let received = stilra_sys::time::monotonic_ns();
                state.frame(queue_handle);
                println!("received {received}");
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
