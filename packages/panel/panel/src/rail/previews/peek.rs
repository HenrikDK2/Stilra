//! Dock-preview peek: which window the compositor shows through the windows covering it.

use super::{Detail, Previews, Screen, Target};
use stilra_panel_protocol::panel::wm_panel_v1::WmPanelV1;
use wayland_client::Proxy;

impl Previews {
    /// Pointer over a card peeks it; leaving the popup ends the peek, gaps and the
    /// scrollbar keep it so crossing between cards never flashes the stacking back.
    pub(super) fn follow_peek(&mut self) {
        match (self.pointer, self.target()) {
            (_, Some(Target::Activate(id) | Target::Close(id))) => self.peek = Some(id),
            (None, _) => self.peek = None,
            _ => {}
        }
    }
}

impl Screen {
    /// Tells the compositor which window to peek; closing the previews ends it.
    pub(super) fn sync_peek(&mut self, panel: Option<&WmPanelV1>) {
        let wanted = self
            .previews
            .as_ref()
            .filter(|_| matches!(self.detail, Some(Detail::Previews(_))))
            .and_then(|previews| previews.peek)
            .unwrap_or(0);

        if let Some(panel) = panel.filter(|panel| panel.version() >= 13 && wanted != self.peek_sent)
        {
            panel.peek(wanted);
            self.peek_sent = wanted;
        }
    }
}
