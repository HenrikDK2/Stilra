use super::{App, Dialog, Focus, layout::Geometry};
use stilra_app::wl::{BUTTON_LEFT, PointerEvent};
use stilra_ui::scroll::thumb::Drag;

impl App {
    pub(super) fn network_scroll(&mut self, event: PointerEvent, geometry: &Geometry) -> bool {
        let dialog = self.network.active.browse_mut().expect("network dialog");
        if !dialog.scroll_pointer(event, geometry) {
            return false;
        }
        self.invalidate();
        true
    }
}

impl Dialog {
    pub(super) fn scroll_pointer(&mut self, event: PointerEvent, geometry: &Geometry) -> bool {
        if !self.enabled(Focus::Entries) || self.scroll.max() == 0 {
            self.scrollbar_drag = None;
            return false;
        }
        let track = geometry.track();
        if let PointerEvent::Button {
            button: BUTTON_LEFT,
            pressed: true,
            x,
            y,
        } = event
        {
            let hit = stilra_ui::Rect::new(track.x - 6, track.y, track.width + 12, track.height);
            if hit.contains(x as i32, y as i32) {
                self.scrollbar_drag =
                    Drag::begin(track, self.scroll.offset(), self.scroll.max(), y as i32);
                self.pointer = Default::default();
                self.scroll_feed = Default::default();
            }
        }
        let Some(drag) = self.scrollbar_drag else {
            return false;
        };
        if let Some((_, y)) = event.position() {
            let offset = drag.offset(track, self.scroll.max(), y as i32);
            self.scroll.feed(|s| s.jump(f64::from(offset)));
        }
        if matches!(
            event,
            PointerEvent::Leave
                | PointerEvent::Button {
                    button: BUTTON_LEFT,
                    pressed: false,
                    ..
                }
        ) {
            self.scrollbar_drag = None;
        }
        true
    }
}
