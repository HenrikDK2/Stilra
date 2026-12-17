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
            wl_keyboard::Event::Leave { .. } => println!("leave"),
            wl_keyboard::Event::Enter { .. } => println!("enter"),
            wl_keyboard::Event::Key { .. } => state.echo(queue_handle),
            _ => {}
        }
    }
}
