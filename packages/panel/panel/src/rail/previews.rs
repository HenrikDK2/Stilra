//! Dock preview policy: selection, activation and the visible capture set.

use crate::{
    Screen, State,
    desktop::{Desktop, WindowHandle, WindowInfo},
    popup::Detail,
};

use stilra_panel_protocol::panel::wm_panel_v1::WmPanelV1;
use stilra_share_protocol::thumbnail::Thumbnail;

use stilra_ui::{
    grid::Step,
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
    source_size: (u32, u32),
    layout: WindowPreviews,
    selected: Option<usize>,
    pointer: Option<(i32, i32)>,
    /// Monotonic expiry while the pointer is outside the tile corridor and popup.
    pub(crate) dismiss_at: Option<u64>,
}

impl Previews {
    pub fn new(app: String, windows: Vec<WindowInfo>) -> Self {
        let layout = WindowPreviews::new(windows.len());
        Self {
            app,
            windows,
            sources: Vec::new(),
            source_size: (0, 0),
            layout,
            selected: None,
            pointer: None,
            dismiss_at: None,
        }
    }

    pub fn size(&self) -> (i32, i32) {
        self.layout.size()
    }

    fn sync_sources(
        &mut self,
        panel: &WmPanelV1,
        output: u32,
        scale: stilra_ui::Scale,
        queue: &QueueHandle<State>,
    ) {
        let (width, height) = self.layout.image_size();
        let width = scale.physical(width).clamp(1, 320) as u32;
        let height = scale.physical(height).clamp(1, 200) as u32;

        if self.source_size != (width, height) {
            self.sources.clear();
            self.source_size = (width, height);
        }

        let wanted = &self.windows[self.layout.visible()];
        self.sources.retain(|(handle, _)| {
            wanted
                .iter()
                .any(|window| window.handle.as_ref() == Some(handle))
        });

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
        self.layout.set_count(self.windows.len());

        if let Some(index) = self.selected {
            self.layout.reveal(index);
        }
    }

    fn select(&mut self, step: Step) {
        let index = self.selected.map_or_else(
            || self.layout.visible().start,
            |index| self.layout.step(index, step),
        );
        self.selected = Some(index);
        self.layout.reveal(index);
    }

    fn hover(&self) -> Option<(usize, bool)> {
        let (x, y) = self.pointer.filter(|_| self.selected.is_none())?;
        self.layout.hit(x, y)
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

    pub fn paint(&self, brush: &mut Brush, icons: &mut stilra_icons::Icons) {
        self.layout.paint(brush);
        let hover = self.hover();

        for index in self.layout.visible() {
            let window = &self.windows[index];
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
            let hover = hover
                .filter(|(pointed, _)| *pointed == index)
                .map(|(_, close)| close);
            self.layout.paint_card(
                brush,
                (icons, &self.app),
                title,
                image,
                (index, hover, self.selected == Some(index)),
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

        if let Some((width, height)) = output.mode_size() {
            let logical = |physical| (physical as f32 / self.scale.factor()).floor() as i32;
            previews
                .layout
                .resize((logical(width) - crate::paint::RAIL_WIDTH, logical(height)));

            if let Some(index) = previews.selected {
                previews.layout.reveal(index);
            }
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
        let Some((previews, _)) = self
            .previews
            .as_mut()
            .zip(self.popup.as_ref())
            .filter(|(_, popup)| matches!(popup.detail, Detail::Previews(_)))
        else {
            return false;
        };

        let changed = match event {
            PointerEvent::Enter { x, y } | PointerEvent::Move { x, y } => {
                let old = previews.hover();
                previews.pointer = Some((x.floor() as i32, y.floor() as i32));
                let selected = previews.selected.take().is_some();
                old != previews.hover() || selected
            }
            PointerEvent::Leave => {
                let hover = previews.hover().is_some();
                previews.pointer = None;
                hover
            }
            PointerEvent::Button {
                button: BUTTON_LEFT,
                pressed: true,
                x,
                y,
            } => {
                let (x, y) = (x.floor() as i32, y.floor() as i32);

                if let Some((index, close)) = previews.layout.hit(x, y)
                    && previews.action(desktop, index, close)
                {
                    self.tip_hovered(None);
                    return true;
                }

                if previews.layout.seek(x, y) {
                    previews.selected = None;
                    true
                } else {
                    false
                }
            }
            PointerEvent::Scroll { vertical } if vertical != 0. => {
                let selected = previews.selected.take().is_some();
                previews.layout.scroll_rows(vertical.signum() as i32) || selected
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
                previews.select(match key {
                    KEY_LEFT => Step::Left,
                    KEY_RIGHT => Step::Right,
                    KEY_UP => Step::Up,
                    _ => Step::Down,
                });
                self.dirty_previews();
            }
            KEY_ENTER => {
                let index = previews
                    .selected
                    .unwrap_or_else(|| previews.layout.visible().start);

                if previews.action(desktop, index, false) {
                    self.tip_hovered(None);
                }
            }
            _ => return false,
        }

        true
    }
}
