//! Dock preview policy: selection, activation and the visible capture set.

use crate::{
    Screen, State,
    desktop::{Desktop, WindowHandle, WindowInfo},
    popup::Detail,
};

use stilra_share_protocol::thumbnail::Thumbnail;
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::WmPanelV1;

use stilra_ui::{
    grid::Step,
    interact::PointerFeedback,
    widgets::{Brush, PreviewAction, WindowPreviews},
};

use stilra_app::{ScrollDriver, ScrollFeed};
use stilra_wlclient::{Output, monotonic_ns};
use wayland_client::{Proxy, QueueHandle};

#[path = "previews/events.rs"]
mod events;
#[path = "previews/input.rs"]
mod input;
#[path = "previews/peek.rs"]
mod peek;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    Activate(u32),
    Close(u32),
    Scrollbar,
}

pub struct Previews {
    app: String,
    windows: Vec<WindowInfo>,
    sources: Vec<(WindowHandle, Thumbnail)>,
    source_size: (u32, u32),
    layout: WindowPreviews,
    selected: Option<usize>,
    pointer: Option<(i32, i32)>,
    pub(crate) feedback: PointerFeedback<Target>,
    scrolling: ScrollDriver,
    animate: bool,
    /// Window handle the compositor should peek (hovered or keyboard-selected card).
    peek: peek::Peek,
    /// Monotonic expiry while the pointer is outside the tile corridor and popup.
    pub(crate) dismiss_at_monotonic_ns: Option<u64>,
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
            feedback: PointerFeedback::default(),
            scrolling: ScrollDriver::default(),
            animate: ScrollFeed::session_animates(),
            peek: peek::Peek::default(),
            dismiss_at_monotonic_ns: None,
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
            // perf-ok: small bounded list; a set would cost more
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

        if self.peek.keyboard
            && let Some(index) = self.selected
        {
            self.layout.reveal(index);
        }

        self.feedback.track(self.target(), monotonic_ns());
    }

    fn select(&mut self, step: Step) {
        let index = self.selected.map_or_else(
            || self.layout.visible().start,
            |index| self.layout.step(index, step),
        );
        self.selected = Some(index);
        let layout = &self.layout;
        let (mut offset, max) = (layout.offset(), layout.max_offset());
        self.scrolling
            .reveal(&mut offset, max, self.animate, monotonic_ns(), |goal| {
                layout.reveal_from(index, goal)
            });
        self.layout.set_offset(offset);
    }

    pub(crate) fn scrolling_active(&self) -> bool {
        self.scrolling.animating()
    }

    /// Animates to `target` (a scrollbar press).
    fn scroll_to(&mut self, target: i32, now: u64) {
        let (mut offset, max) = (self.layout.offset(), self.layout.max_offset());
        self.scrolling
            .reveal(&mut offset, max, self.animate, now, |_| target);
        self.layout.set_offset(offset);
    }

    /// Feeds a wheel or touchpad frame; returns whether the cards moved at once.
    fn scroll_input(&mut self, event: stilra_wlclient::PointerEvent) -> bool {
        let (mut offset, max) = (self.layout.offset(), self.layout.max_offset());
        let moved = self.scrolling.input(&mut offset, max, self.animate, event);
        self.layout.set_offset(offset);

        moved
    }

    /// Advances the scroll animation to `now`. Returns whether the cards moved and whether more
    /// frames are due.
    pub fn scroll_tick(&mut self, now: u64) -> (bool, bool) {
        let mut offset = self.layout.offset();
        let max = self.layout.max_offset();
        let (moved, more) = self.scrolling.tick(&mut offset, max, self.animate, now);
        self.layout.set_offset(offset);

        if moved {
            let target = self.target();
            self.feedback.track(target, now);
            self.peek.scrolled(target);
        }

        (moved, more)
    }

    fn target(&self) -> Option<Target> {
        let (x, y) = self.pointer?;

        if self.layout.scrollbar_hit(x, y) {
            return Some(Target::Scrollbar);
        }

        match self.layout.hit_action(x, y)? {
            PreviewAction::Activate(index) => {
                Some(Target::Activate(self.window_at(index)?.id().protocol_id()))
            }
            PreviewAction::Close(index) => {
                Some(Target::Close(self.window_at(index)?.id().protocol_id()))
            }
        }
    }

    /// Measurement of the painted card, excluding a placeholder or the close button.
    pub(crate) fn hovering_image(&self) -> bool {
        matches!(self.target(), Some(Target::Activate(id)) if self.sources.iter().any(
            |(handle, source)| handle.id().protocol_id() == id && source.image().is_some()
        ))
    }

    fn window_at(&self, index: usize) -> Option<&WindowHandle> {
        self.windows.get(index)?.handle.as_ref()
    }

    fn window(&self, id: u32) -> Option<&WindowHandle> {
        self.windows
            .iter()
            .filter_map(|window| window.handle.as_ref())
            .find(|handle| handle.id().protocol_id() == id)
    }

    pub fn paint(&self, brush: &mut Brush, icons: &mut stilra_icons::Icons, now: u64) {
        self.layout
            .paint(brush, self.feedback.amount(Target::Scrollbar, now));

        let clip = brush.painter.clip();
        brush
            .painter
            .set_clip(clip.intersection(self.layout.viewport().inset(-4)));

        for index in self.layout.visible() {
            let window = &self.windows[index];
            // perf-ok: small bounded `sources`; linear scan beats building an index
            let image = self
                // perf-ok: small bounded `sources`; linear scan beats building an index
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
            let (hover, tint) = window
                .handle
                .as_ref()
                .map_or((false, (0.0, 0.0)), |handle| {
                    let id = handle.id().protocol_id();
                    let card = Target::Activate(id);
                    let close = Target::Close(id);
                    let hover = self
                        .feedback
                        .hovered()
                        .is_some_and(|hit| hit == card || hit == close);
                    let close_tint = self.feedback.amount(close, now);
                    (
                        hover,
                        (self.feedback.amount(card, now).max(close_tint), close_tint),
                    )
                });
            self.layout.paint_card(
                brush,
                (icons, &self.app),
                title,
                image,
                (index, hover, self.selected == Some(index), tint),
            );
        }

        brush.painter.set_clip(clip);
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
        self.sync_peek(panel);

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

            if previews.peek.keyboard
                && !previews.scrolling_active()
                && let Some(index) = previews.selected
            {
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
        if let Some(popup) = self.preview_popup() {
            popup.dirty = true;
        }
    }

    fn preview_popup(&mut self) -> Option<&mut crate::popup::Popup> {
        self.popup
            .as_mut()
            .filter(|popup| matches!(popup.detail, Detail::Previews(_)))
    }
}
