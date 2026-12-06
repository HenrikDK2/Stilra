//! Dock preview policy: selection, activation and the visible capture set.

use crate::{
    Screen, State,
    desktop::{Desktop, WindowHandle, WindowInfo},
    popup::Detail,
};

use stilra_panel_protocol::panel::wm_panel_v1::WmPanelV1;
use stilra_share_protocol::thumbnail::Thumbnail;

use stilra_ui::{
    Rect,
    widgets::{Brush, WindowPreviews},
};

use stilra_wlclient::Output;
use wayland_client::{Proxy, QueueHandle};

#[path = "previews/events.rs"]
mod events;

pub struct Previews {
    app: String,
    windows: Vec<WindowInfo>,
    sources: Vec<(WindowHandle, Thumbnail)>,
    first: usize,
    capacity: usize,
    selected: Option<usize>,
    hover: Option<(usize, bool)>,
}

impl Previews {
    pub fn new(app: String, windows: Vec<WindowInfo>) -> Self {
        Self {
            app,
            windows,
            sources: Vec::new(),
            first: 0,
            capacity: 1,
            selected: None,
            hover: None,
        }
    }

    fn count(&self) -> usize {
        self.windows.len().min(self.capacity)
    }

    pub fn size(&self) -> (i32, i32) {
        WindowPreviews::size(self.count())
    }

    fn sync_sources(
        &mut self,
        panel: &WmPanelV1,
        output: u32,
        scale: stilra_ui::Scale,
        queue: &QueueHandle<State>,
    ) {
        let wanted = &self.windows[self.first..self.first + self.count()];
        self.sources.retain(|(handle, _)| {
            wanted
                .iter()
                .any(|window| window.handle.as_ref() == Some(handle))
        });

        let (width, height) = WindowPreviews::IMAGE_SIZE;
        let width = scale.physical(width).clamp(1, 320) as u32;
        let height = scale.physical(height).clamp(1, 200) as u32;

        for handle in wanted.iter().filter_map(|window| window.handle.as_ref()) {
            if !self.sources.iter().any(|(window, _)| window == handle) {
                let session =
                    panel.preview(handle.id().protocol_id(), width, height, queue, output);
                self.sources.push((handle.clone(), Thumbnail::new(session)));
            }
        }
    }

    fn set_windows(&mut self, windows: Vec<WindowInfo>) {
        let selected = self
            .selected
            .and_then(|index| self.windows.get(index))
            .and_then(|window| window.handle.as_ref());
        self.selected = selected.and_then(|handle| {
            windows
                .iter()
                .position(|window| window.handle.as_ref() == Some(handle))
        });
        self.windows = windows;
        self.first = self
            .first
            .min(self.windows.len().saturating_sub(self.capacity));
    }

    fn select(&mut self, delta: isize) {
        let index = self
            .selected
            .map_or(self.first, |index| index.saturating_add_signed(delta))
            .min(self.windows.len().saturating_sub(1));
        self.selected = Some(index);
        self.first = self.first.min(index);
        self.first = self.first.max((index + 1).saturating_sub(self.capacity));
    }

    fn action(&self, desktop: &Desktop, index: usize, close: bool) -> bool {
        let Some(handle) = self
            .windows
            .get(index)
            .and_then(|window| window.handle.as_ref())
        else {
            return false;
        };

        if close {
            handle.close();
            false
        } else {
            desktop.activate_window(handle);
            true
        }
    }

    pub fn paint(&self, brush: &mut Brush, icons: &mut stilra_icons::Icons, body: Rect) {
        let popup = WindowPreviews::new(body, self.count());
        popup.paint(brush);

        for (local, window) in self.windows[self.first..self.first + self.count()]
            .iter()
            .enumerate()
        {
            let image = self
                .sources
                .iter()
                .find(|(handle, _)| window.handle.as_ref() == Some(handle))
                .and_then(|(_, thumbnail)| thumbnail.image())
                .map(|image| ((image.width, image.height), image.pixels.as_slice()));
            let title = if window.title.is_empty() {
                &self.app
            } else {
                &window.title
            };
            let hover = self
                .hover
                .filter(|(index, _)| *index == local)
                .map(|(_, close)| close);
            popup.paint_card(
                brush,
                (icons, &self.app),
                title,
                image,
                (local, hover, self.selected == Some(self.first + local)),
            );
        }
    }
}

impl Screen {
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

    pub fn sync_previews(
        &mut self,
        panel: Option<&WmPanelV1>,
        output: &Output,
        queue: &QueueHandle<State>,
    ) {
        let Some((previews, panel)) = self
            .previews
            .as_mut()
            .zip(panel)
            .filter(|_| matches!(self.detail, Some(Detail::Previews(_))))
        else {
            self.previews = None;
            return;
        };
        let width = output.mode_size().map_or(0, |(width, _)| width);
        let logical = (width as f32 / self.scale.factor()).floor() as i32;
        let capacity = WindowPreviews::capacity(logical - crate::paint::RAIL_WIDTH);

        if capacity != previews.capacity {
            previews.capacity = capacity;
            previews.first = previews
                .first
                .min(previews.windows.len().saturating_sub(capacity));
        }

        if self
            .popup
            .as_ref()
            .is_some_and(crate::popup::Popup::preview_configured)
        {
            previews.sync_sources(panel, output.id(), self.scale, queue);
        }
    }

    pub fn dirty_previews(&mut self) {
        if let Some(popup) = self
            .popup
            .as_mut()
            .filter(|popup| matches!(popup.detail, Detail::Previews(_)))
        {
            popup.dirty = true;
        }
    }

    pub fn preview_pointer(
        &mut self,
        event: stilra_wlclient::PointerEvent,
        desktop: &Desktop,
    ) -> bool {
        use stilra_wlclient::{BUTTON_LEFT, PointerEvent};
        let Some((previews, popup)) = self
            .previews
            .as_mut()
            .zip(self.popup.as_ref())
            .filter(|(_, popup)| matches!(popup.detail, Detail::Previews(_)))
        else {
            return false;
        };
        let layout = WindowPreviews::new(popup.bounds(), previews.count());

        let changed = match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                let hit = layout.hit(x.floor() as i32, y.floor() as i32);
                let old = std::mem::replace(&mut previews.hover, hit);
                let selected = previews.selected.take().is_some();
                old != hit || selected
            }
            PointerEvent::Leave => previews.hover.take().is_some(),
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                ..
            } => {
                if let Some((index, close)) = previews.hover
                    && previews.action(desktop, previews.first + index, close)
                {
                    self.tip_hovered(None);
                }

                false
            }
            PointerEvent::Scroll { vertical } if vertical != 0. => {
                let limit = previews.windows.len().saturating_sub(previews.capacity);

                let next = if vertical > 0. {
                    previews.first + 1
                } else {
                    previews.first.saturating_sub(1)
                }
                .min(limit);
                let old = std::mem::replace(&mut previews.first, next);
                previews.selected = None;
                old != next
            }
            _ => false,
        };

        if changed {
            self.dirty_previews();
        }

        true
    }

    pub fn preview_key(&mut self, key: u32, desktop: &Desktop) -> bool {
        use crate::input::keyboard::{
            KEY_DOWN, KEY_ENTER, KEY_ESCAPE, KEY_LEFT, KEY_RIGHT, KEY_UP,
        };

        let Some(previews) = self.previews.as_mut() else {
            return false;
        };

        match key {
            KEY_ESCAPE => self.tip_hovered(None),
            KEY_LEFT | KEY_UP | KEY_RIGHT | KEY_DOWN => {
                previews.hover = None;
                previews.select(if matches!(key, KEY_LEFT | KEY_UP) {
                    -1
                } else {
                    1
                });
                self.dirty_previews();
            }
            KEY_ENTER => {
                if previews.action(desktop, previews.selected.unwrap_or(previews.first), false) {
                    self.tip_hovered(None);
                }
            }
            _ => return false,
        }

        true
    }
}

impl State {
    /// Leave and enter of adjacent surfaces are dispatched together.
    pub fn finish_preview_hover(&mut self) {
        let pointer = self.seat.pointer_focus();

        for (output, screen) in self.screens.iter_mut() {
            if screen.previews.is_some() && pointer.is_none_or(|key| key.output != output) {
                screen.tip_hovered(None);
                screen.close_tip();
            }
        }
    }
}
