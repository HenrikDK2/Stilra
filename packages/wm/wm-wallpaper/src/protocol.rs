//! Wayland event handlers. Each updates `State` and the affected `Screen`.

use crate::{State, screen::Screen};
use stilra_wlclient::{
    LayerHandler, Output, OutputHandler, OutputId, Outputs, Scale, ScaleHandler, Size,
    wayland_client::{Connection, Dispatch, QueueHandle, protocol::wl_callback},
};

stilra_wlclient::delegate_core!(State);
stilra_wlclient::delegate_outputs!(State);
stilra_wlclient::delegate_layer!(State);
stilra_wlclient::delegate_scaling!(State);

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

impl OutputHandler for State {
    fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    /// A new output gets a screen; a renamed or rescaled one starts over.
    fn output_changed(&mut self, id: OutputId) {
        let scale = Scale::from_integer(self.outputs.get(id).map_or(1, Output::scale));

        match self.screens.get_mut(&id) {
            Some(screen) => {
                screen.set_output_scale(scale);
                screen.reset();
            }
            None => {
                self.screens.insert(id, Screen::new(scale));
            }
        }
    }

    fn output_removed(&mut self, id: OutputId) {
        self.screens.remove(&id);
    }
}

/// Layer surfaces are keyed by the id of the output they cover.
impl LayerHandler for State {
    type Key = OutputId;

    fn layer_configure(&mut self, id: OutputId, size: Size) {
        let Some(screen) = self.screens.get_mut(&id) else {
            return;
        };

        if screen.logical != size {
            screen.logical = size;
            screen.reset();
        }
    }

    fn layer_closed(&mut self, id: OutputId) {
        self.screens.remove(&id);
    }
}

/// The compositor prefers a new (fractional) scale: redraw at the new buffer size.
impl ScaleHandler for State {
    type Key = OutputId;

    fn scale_changed(&mut self, id: OutputId, _: Scale) {
        if let Some(screen) = self.screens.get_mut(&id) {
            screen.sync_scale();
        }
    }
}
