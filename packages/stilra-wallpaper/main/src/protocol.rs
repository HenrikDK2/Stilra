use crate::State;
use stilra_wlclient::wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_callback};

stilra_app::layer_views!(State, screens);
stilra_wlclient::wayland_client::delegate_noop!(State: ignore crate::WpSinglePixelBufferManagerV1);
stilra_wlclient::wayland_client::delegate_noop!(State: ignore stilra_wlclient::wayland_client::protocol::wl_buffer::WlBuffer);

/// Frame callback for a painted buffer in measure mode.
pub struct MeasureFrame;

impl Dispatch<wl_callback::WlCallback, MeasureFrame> for State {
    fn event(
        _: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &MeasureFrame,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        eprintln!("wallpaper-frame-ready");
    }
}
