use super::*;
use wayland_client::protocol::wl_keyboard;

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Surface {
    fn event(
        _: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Leave { .. } => println!("leave"),
            wl_keyboard::Event::Enter { .. } => println!("enter"),
            _ => {}
        }
    }
}
