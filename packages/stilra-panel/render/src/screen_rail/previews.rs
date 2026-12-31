use crate::{PanelQueue, Popup, Screen};
use panel_dashboard::Detail;
use panel_rail::previews::{input::InputOutcome, peek::sync_peek};
use panel_session::Desktop;
use stilra_wlclient::{Output, PointerEvent, panel_protocol::panel::wm_panel_v1::WmPanelV1};
use wayland_client::QueueHandle;

impl Screen {
    pub fn preview_pointer_over_action(&self) -> bool {
        self.previews
            .as_ref()
            .is_some_and(|previews| previews.target().is_some())
    }

    pub fn preview_pointer(&mut self, event: PointerEvent, desktop: &Desktop) -> bool {
        let Some((previews, _)) = self
            .previews
            .as_mut()
            .zip(self.popup.as_ref())
            .filter(|(_, popup)| matches!(popup.detail, Detail::Previews(_)))
        else {
            return false;
        };

        match previews.handle_pointer(event, desktop) {
            InputOutcome::Ignored => false,
            InputOutcome::Handled { dirty, close } => {
                if close {
                    self.tip_hovered(None);
                } else if dirty {
                    self.dirty_previews();
                }
                true
            }
        }
    }

    pub fn preview_key(&mut self, key: u32, desktop: &Desktop) -> bool {
        let Some(previews) = self.previews.as_mut() else {
            return false;
        };

        match previews.handle_key(key, desktop) {
            InputOutcome::Ignored => false,
            InputOutcome::Handled { dirty, close } => {
                if close {
                    self.tip_hovered(None);
                } else if dirty {
                    self.dirty_previews();
                }
                true
            }
        }
    }

    pub fn refresh_previews(&mut self, desktop: &Desktop) {
        let Some(Detail::Previews(index)) = self.detail else {
            return;
        };

        let app = self.rail.as_ref().and_then(|rail| rail.app_at(index));
        let Some((previews, app)) = self
            .previews
            .as_mut()
            .zip(app)
            .filter(|(p, app)| p.app == app.key)
        else {
            self.close_tip();
            return;
        };

        let windows = desktop.app_windows(&app.ids);

        if windows.is_empty() {
            self.close_tip();
            return;
        }

        previews.set_windows(windows);
        self.dirty_previews();
    }

    pub fn sync_previews<S: PanelQueue>(
        &mut self,
        panel: Option<&WmPanelV1>,
        output: &Output,
        queue: &QueueHandle<S>,
    ) {
        let wanted = self
            .previews
            .as_ref()
            .filter(|_| matches!(self.detail, Some(Detail::Previews(_))))
            .and_then(|previews| previews.peek.window)
            .unwrap_or(0);
        sync_peek(panel, wanted, &mut self.peek_sent);

        let Some((previews, panel)) = self
            .previews
            .as_mut()
            .zip(panel)
            .filter(|_| matches!(self.detail, Some(Detail::Previews(_))))
        else {
            self.previews = None;
            return;
        };

        if let Some((width, height)) = output.oriented_mode_size() {
            debug_assert!(
                matches!(output.mode_size(), Some(raw) if raw == (width,height) || raw == (height,width))
            );
            let logical = |physical| (physical as f32 / self.scale.factor()).floor() as i32;
            previews
                .layout
                .resize((logical(width) - panel_rail::RAIL_WIDTH, logical(height)));

            if previews.peek.keyboard
                && !previews.scrolling_active()
                && let Some(index) = previews.selected
            {
                previews.layout.reveal(index);
            }
        }

        if self.popup.as_ref().is_some_and(Popup::preview_configured) {
            previews.sync_sources(panel, output.id(), self.scale, queue);
        }
    }

    pub fn dirty_previews(&mut self) {
        if let Some(popup) = self.preview_popup() {
            popup.dirty = true;
        }
    }

    pub fn preview_popup(&mut self) -> Option<&mut Popup> {
        self.popup
            .as_mut()
            .filter(|popup| matches!(popup.detail, Detail::Previews(_)))
    }
}
