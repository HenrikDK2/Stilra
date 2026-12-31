use std::{os::fd::AsFd, time::Duration};

use stilra_app::text_field;
use stilra_ui::{FieldPointer, TextEdit};

use crate::{
    host::Host,
    model::Tab,
    surface::Kind,
    ui::input::{Key, Pointer},
};

impl Host {
    pub(super) fn watch_clipboard(&mut self) {
        if !self.clipboard_watched
            && let Some(poll) = &self.field_wake
            && let Some(clipboard) = self
                .link
                .as_ref()
                .and_then(|link| link.state.clipboard.as_ref())
        {
            self.clipboard_watched = poll.watch(clipboard.readiness().as_fd(), 1).is_ok();
        }
    }

    pub(super) fn field_frame(&mut self) -> bool {
        if let Some(poll) = &self.field_wake
            && let Err(error) = poll.try_wait()
        {
            stilra_log::warn!("portal-picker", error = error, "wake poll failed");
        }

        let focused = self
            .link
            .as_ref()
            .and_then(|link| link.state.seat.keyboard_focus());
        let mut redraw = self.field_focus != focused;
        self.field_focus = focused;

        while let Some(paste) = self.link.as_mut().and_then(|link| {
            link.state
                .clipboard
                .as_mut()?
                .receive()
                .inspect_err(|error| {
                    stilra_log::warn!("portal-picker", error = error, "paste failed");
                })
                .ok()
                .flatten()
        }) {
            if focused == Some(Kind::Picker)
                && let Some(active) = &mut self.active
                && active.model.filtering
                && paste.apply_if(&mut active.model.filter, |_| true, 256)
            {
                if let Some(link) = &self.link {
                    active.model.first_source(&link.state.feed.catalog);
                }

                redraw = true;
            } else if focused == Some(Kind::Bind)
                && let Some(bind) = &mut self.bind
            {
                let (edit, focused) = bind.ui.search_field();

                if focused && paste.apply_if(edit, |_| true, 256) {
                    bind.ui.refresh_search();
                    redraw = true;
                }
            }
        }

        let instant = stilra_sys::time::instant();
        let now = stilra_wlclient::monotonic_ns();
        self.field_due = None;

        if let Some(active) = &mut self.active {
            let editing = focused == Some(Kind::Picker) && active.model.filtering;
            let (due, damage) = text_field::advance(&mut active.model.filter, editing, now);

            if let Some(rect) = damage
                && let Some(surface) = &mut active.surface
            {
                surface.invalidate_rect(rect);
            }

            self.field_due = due.map(|due| instant + Duration::from_nanos(due.saturating_sub(now)));
        }

        if let Some(bind) = &mut self.bind {
            let (edit, editing) = bind.ui.search_field();
            let (due, damage) =
                text_field::advance(edit, focused == Some(Kind::Bind) && editing, now);
            if let Some(rect) = damage {
                bind.surface.invalidate_rect(rect);
            }

            if let Some(due) = due {
                self.field_due = Some(instant + Duration::from_nanos(due.saturating_sub(now)));
            }
        }

        redraw
    }

    pub(super) fn field_clipboard_key(&mut self, kind: Kind, key: Key) -> bool {
        let Some(link) = &mut self.link else {
            return false;
        };

        let Some(clipboard) = &mut link.state.clipboard else {
            return false;
        };

        let mut apply = |edit: &mut TextEdit| {
            clipboard.key_parts(
                &link.queue.handle(),
                link.state.seat.serial(),
                edit,
                (key.sym, key.mods),
                true,
            )
        };

        match kind {
            Kind::Picker
                if let Some(active) = &mut self.active
                    && active.model.filtering =>
            {
                let handled = apply(&mut active.model.filter);

                if handled && key.sym == 0x78 {
                    active.model.first_source(&link.state.feed.catalog);
                }

                handled
            }

            Kind::Bind if let Some(bind) = &mut self.bind => {
                let (edit, focused) = bind.ui.search_field();
                let handled = focused && apply(edit);

                if handled && key.sym == 0x78 {
                    bind.ui.refresh_search();
                }

                handled
            }
            _ => false,
        }
    }

    pub(super) fn field_pointer(&mut self, kind: Kind, event: Pointer) -> bool {
        let Some(text) = &mut self.text else {
            return false;
        };

        let pointer = match event {
            Pointer::Down(x, y) => FieldPointer::Press { x, y },
            Pointer::Move(x, _) => FieldPointer::Drag { x },
            Pointer::Up(..) => FieldPointer::Release,
            Pointer::Leave => FieldPointer::Leave,
            Pointer::Scroll(_) => return false,
        };

        let now = stilra_wlclient::monotonic_ns();

        match kind {
            Kind::Picker
                if let Some(active) = &mut self.active
                    && active.model.tab == Tab::Windows
                    && !active.model.options_open
                    && active.model.scrollbar_drag.is_none()
                    && self
                        .link
                        .as_ref()
                        .is_some_and(|link| active.model.has_filter(&link.state.feed.catalog)) =>
            {
                let handled = active.model.filter.pointer(text, pointer, now);

                if handled {
                    if matches!(event, Pointer::Down(..)) {
                        active.model.navigation = crate::ui::input::Navigation::Pointer;
                    }

                    active.pointer.cancel();
                    active.pointer.hover = Some(crate::hit::Hit::Filter);
                    active.model.filtering = true;
                    active.model.zone = crate::model::Zone::Grid;
                }

                handled && !matches!(event, Pointer::Up(..) | Pointer::Leave)
            }

            Kind::Bind if let Some(bind) = &mut self.bind => {
                if bind.ui.editing_modifiers() {
                    return false;
                }
                let (edit, _) = bind.ui.search_field();
                let handled = edit.pointer(text, pointer, now);

                if handled {
                    bind.ui.focus_search();
                }

                handled && !matches!(event, Pointer::Up(..) | Pointer::Leave)
            }
            _ => false,
        }
    }
}
