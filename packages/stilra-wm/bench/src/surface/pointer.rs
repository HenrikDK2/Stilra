use super::*;
use wayland_client::protocol::wl_pointer;

impl Dispatch<wl_pointer::WlPointer, ()> for Surface {
    fn event(
        state: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        if matches!(
            event,
            wl_pointer::Event::Motion { .. } | wl_pointer::Event::Button { .. }
        ) {
            state.echo(queue_handle);
        }
    }
}
