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
    Toast,
}

stilra_wlclient::delegate_scaling!(State);

impl From<u32> for ScaleTarget {
    fn from(id: u32) -> Self {
        Self::Rail(id)
    }
}

impl ScaleHandler for State {
    type Key = ScaleTarget;

    fn scale_changed(&mut self, target: ScaleTarget, scale: Scale) {
        match target {
            ScaleTarget::Toast => {
                if let Some(view) = &mut self.toast.view {
                    view.invalidate();
                }
            }
            ScaleTarget::Rail(id) => {
                self.screens.scaled(id);

                if let Some(screen) = self.screens.get_mut(id) {
                    screen.set_scale(scale);
                }
            }
            ScaleTarget::Popup(id) => {
                let Some(screen) = self.screens.get_mut(id) else {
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
