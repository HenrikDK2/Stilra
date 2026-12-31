use super::{App, layout::Geometry};
use stilra_app::wl::PointerEvent;

impl App {
    pub(super) fn network_scroll(&mut self, event: PointerEvent, geometry: &Geometry) -> bool {
        let Some(dialog) = self.network.active.browse_mut() else {
            return false;
        };
        if !dialog.scroll_pointer(event, geometry) {
            return false;
        }
        self.invalidate();
        true
    }
}
