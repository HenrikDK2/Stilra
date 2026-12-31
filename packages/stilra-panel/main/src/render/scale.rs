//! Fractional scale: which surface a preferred-scale event belongs to.

use crate::{State, rail::paint::Shapes};
pub use panel_render::scale::ScaleTarget;
use stilra_ui::Scale;
use stilra_wlclient::ScaleHandler;

stilra_wlclient::delegate_scaling!(State);

impl ScaleHandler for State {
    type Key = ScaleTarget;

    fn scale_changed(&mut self, target: ScaleTarget, scale: Scale) {
        match target {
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
