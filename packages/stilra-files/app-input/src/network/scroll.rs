use files_app_state::{App, Host};
use stilra_app::wl::PointerEvent;

use super::layout::Geometry;

pub trait NetworkScrollImpl {
    fn network_scroll(&mut self, event: PointerEvent, geometry: &Geometry) -> bool;
}

impl<D: Host> NetworkScrollImpl for App<D> {
    fn network_scroll(&mut self, event: PointerEvent, geometry: &Geometry) -> bool {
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
