//! Rail tooltips State-level coordination (per-screen logic lives in `panel-render`).

use crate::{Content, State, dashboard::popup::Detail};
pub use panel_rail_tray::app_tip::*;
use std::io;
use stilra_app::Timeout;
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::REQ_PREVIEW_SINCE;
use wayland_client::Proxy;

impl State {
    /// Runs after pointer dispatch, including leave and enter across surfaces.
    pub fn preview_hover_deadline(&mut self, monotonic_now_ns: u64) -> Option<u64> {
        let pointer = self.seat.pointer_focus();
        let position = self.seat.position();
        let mut next = None;
        let mut restore_rail_hover = false;

        for (output, screen) in self.screens.iter_mut() {
            let Some(Detail::Previews(anchor)) = screen.detail else {
                continue;
            };

            let hovered = pointer.is_some_and(|pointer| {
                pointer.output == output && screen.preview_hovered(pointer.popup, position, anchor)
            });
            let Some(previews) = screen.previews.as_mut() else {
                continue;
            };

            if hovered {
                previews.dismiss_at_monotonic_ns = None;
                continue;
            }

            let expiry = *previews.dismiss_at_monotonic_ns.get_or_insert_with(|| {
                monotonic_now_ns + PREVIEW_GRACE_NS / u64::from(stilra_os::time::scale())
            });

            if expiry <= monotonic_now_ns {
                screen.tip_hovered(None);
                screen.close_tip();
                restore_rail_hover |= pointer.is_some_and(|key| key.output == output && !key.popup);
            } else {
                next = Some(next.map_or(expiry, |earliest: u64| earliest.min(expiry)));
            }
        }

        if restore_rail_hover {
            self.hover(Some(position));
        }

        next
    }

    /// Starts or cancels the tooltip timer after hover changes.
    pub fn arm_tooltip(&mut self, timer: &Timeout) -> io::Result<()> {
        let mut changed = false;

        for (_, screen) in self.screens.iter_mut() {
            changed |= std::mem::take(&mut screen.tip.arm);
        }

        if !changed {
            return Ok(());
        }

        if self
            .screens
            .iter()
            .any(|(_, screen)| screen.tip.hover.is_some())
        {
            timer.reset(DELAY / stilra_os::time::scale())
        } else {
            timer.cancel()
        }
    }

    /// The tooltip delay passed.
    pub fn show_tooltips(&mut self, content: &Content) {
        for (_, screen) in self.screens.iter_mut() {
            screen.show_tip(
                content,
                &self.desktop,
                self.panel
                    .as_ref()
                    .is_some_and(|panel| panel.version() >= REQ_PREVIEW_SINCE),
            );
        }
    }
}

#[cfg(test)]
mod tests;
