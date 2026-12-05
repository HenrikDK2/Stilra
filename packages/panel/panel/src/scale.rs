//! Fractional scale: which surface a preferred-scale event belongs to.

use crate::{State, paint::Shapes};
use stilra_ui::Scale;
use stilra_wlclient::ScaleHandler;

/// A surface of screen `u32` whose scale the compositor reports.
#[derive(Clone, Copy)]
pub enum ScaleTarget {
    /// The rail and dashboard layer surface.
    Rail(u32),
    /// The detail popup of the screen.
    Popup(u32),
}

stilra_wlclient::delegate_scaling!(State);

impl ScaleHandler for State {
    type Key = ScaleTarget;

    fn scale_changed(&mut self, target: ScaleTarget, _: Scale) {
        match target {
            ScaleTarget::Rail(id) => {
                if let Some(screen) = self.screens.get_mut(&id) {
                    screen.sync_scale();
                }
            }
            ScaleTarget::Popup(id) => {
                let Some(screen) = self.screens.get_mut(&id) else {
                    return;
                };

                screen.popup_shapes = Shapes::default();

                if let Some(popup) = &mut screen.popup {
                    popup.rescale();
                }
            }
        }
    }
}
