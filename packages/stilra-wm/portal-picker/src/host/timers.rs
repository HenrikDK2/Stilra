//! Thumbnail subscriptions and deadlines for thumbnail pacing, consent arming,
//! and releasing idle overlay buffers.
use crate::{
    host::Host,
    images::Subject,
    layout::Layout,
    model::Tab,
    surface::{Kind, flush},
    thumbs,
    ui::input::Pointer,
};

use std::time::{Duration, Instant};
use stilra_app::PixelCanvas;
use stilra_sys::time::instant;

impl Host {
    /// Subjects whose thumbnails the current tab shows.
    pub(super) fn sync_thumbs(&mut self) {
        let (Some(link), Some(active)) = (&mut self.link, &self.active) else {
            return;
        };

        let catalog = &link.state.feed.catalog;

        let wanted = active.surface.as_ref().map_or_else(Vec::new, |surface| {
            let size = surface.size();
            let model = &active.model;
            let layout = Layout::new(size.width as i32, size.height as i32, model, catalog);
            let visible = layout
                .grid
                .visible(model.item_count(catalog), layout.scroll);

            match model.tab {
                Tab::Windows => {
                    let cards = model.cards(catalog);
                    cards
                        .iter()
                        .skip(visible.start)
                        .take(visible.len())
                        .filter(|top| !top.excluded())
                        .map(|top| Subject::Window(top.handle))
                        .collect()
                }
                Tab::Screens => catalog.outputs[visible]
                    .iter()
                    .map(|output| Subject::Output(output.name.clone()))
                    .collect(),
                Tab::Region => Vec::new(),
            }
        });

        let queue = link.queue.handle();

        link.state.thumbs.sync(&link.share, &wanted, &queue);
        flush(&link.connection);
    }

    pub(super) fn tick_thumbs(&mut self) {
        let due = self.next_tick.is_some_and(|at| instant() >= at);

        if let (true, Some(link)) = (due, &mut self.link) {
            link.state.thumbs.tick();
            self.next_tick = None;
            flush(&link.connection);
        }
    }

    /// Steps the grid scroll animation to now; true when the grid moved. Arms the next frame
    /// only while the scroll is still moving, so a resting grid costs no wakeups.
    pub(super) fn scroll_frame(&mut self) -> bool {
        self.scroll_due = None;

        let (Some(link), Some(active)) = (&self.link, &mut self.active) else {
            return false;
        };

        if !active.model.scrolling.animating() {
            return false;
        }

        let Some(size) = active.surface.as_ref().map(|surface| surface.size()) else {
            return false;
        };

        let catalog = &link.state.feed.catalog;
        let model = &mut active.model;
        let layout = Layout::new(size.width as i32, size.height as i32, model, catalog);
        let mut offset = layout.scroll;
        let (moved, more) = model.scrolling.tick(
            &mut offset,
            layout.max_scroll,
            model.glide.smooth(),
            stilra_wlclient::monotonic_ns(),
        );
        model.scroll = offset;

        if more {
            self.scroll_due = Some(instant() + Duration::from_nanos(stilra_app::SCROLL_FRAME_NS));
        }

        moved
    }

    /// Arms the single timer for the earliest pending deadline.
    pub(super) fn schedule(&mut self) {
        let now = instant();
        let thumbs_active = self
            .link
            .as_ref()
            .is_some_and(|link| link.state.thumbs.active());

        if thumbs_active && self.next_tick.is_none() {
            self.next_tick = Some(
                now + Duration::from_millis(thumbs::INTERVAL_MS) / crate::host::wm::time_scale(),
            );
        }

        let next = [
            self.next_tick.filter(|_| thumbs_active),
            self.arm_at,
            self.field_due,
            self.scroll_due,
            self.buffer_deadline(now),
        ]
        .into_iter()
        .flatten()
        .min();

        if let Some(timer) = &self.timer
            && self.timer_at != next
        {
            let wait = next.map_or(0, |at| {
                at.saturating_duration_since(now).as_nanos().max(1) as u64
            });

            match timer.set(wait) {
                Ok(()) => self.timer_at = next,
                Err(error) => {
                    stilra_log::warn!("portal-picker", error = error, "timer not armed");
                }
            }
        }
    }

    fn buffer_deadline(&mut self, now: Instant) -> Option<Instant> {
        let link = self.link.as_ref()?;
        let solid = &link.state.globals.solid;
        let at = solid.retained_buffer_deadline()?;

        if at <= now {
            solid.release_retained_buffer();

            if self.active.is_none() && self.consent.is_none() && self.bind.is_none() {
                self.canvas = PixelCanvas::default();
            }

            flush(&link.connection);
            return None;
        }

        Some(at)
    }

    pub(super) fn arm_consent(&mut self) {
        let due = self.arm_at.is_some_and(|at| instant() >= at);

        if let (true, Some(consent)) = (due, &mut self.consent) {
            consent.consent.arm();
            self.arm_at = None;
            consent.surface.invalidate();

            if let Some(link) = &self.link
                && link.state.seat.pointer_focus() == Some(Kind::Consent)
            {
                let (x, y) = link.state.seat.position();
                let pointer = Pointer::Move(x as i32, y as i32);
                let size = consent.surface.size();
                consent
                    .consent
                    .pointer(size.width as i32, size.height as i32, pointer);
                self.update_pointer_cursor(Kind::Consent, pointer);
            }

            self.paint_all(false);
        }
    }
}
