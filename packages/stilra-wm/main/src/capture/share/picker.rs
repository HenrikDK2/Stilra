//! `wm_share_picker_v1`: outputs, toplevels and the last region for the portal picker.
//!
//! Data flows only while a picker object exists. Each loop pass with a picker
//! compares the toplevels with what was sent and sends only the changes.

use crate::{
    capture::{OUTPUT_NAME, Purpose, source::ShareSource},
    state::{State, Surface},
};

use stilra_protocols::server::share::wm_share_picker_v1::{
    EVT_FOCUSED_OUTPUT_SINCE, ToplevelState, WmSharePickerV1,
};
use stilra_share_protocol::picker::Outputs;
use wayland_server::Resource;
use wm_core::layout::Rect;

mod output;
use wm_capture_model::share::picker::{Toplevel, View};

/// Toplevels the picker lists: mapped xdg toplevels and managed X11 windows.
pub(crate) fn listed(surface: &Surface) -> bool {
    surface.mapped
        && (surface.window.toplevel.is_some()
            || surface.x.window.is_some() && !surface.x.override_redirect)
}

pub(crate) trait PickerFeed {
    fn open_picker(&mut self, object: WmSharePickerV1);

    /// Track focus serials and send picker changes. Runs once per loop pass.
    fn flush_share(&mut self);

    fn track_focus(&mut self);

    fn view<'a>(&'a self, surface: &'a Surface) -> View<'a>;

    /// Thumbnails end with the picker: stop them once the client has none left.
    fn close_picker(
        &mut self,
        client: &wayland_server::backend::ClientId,
        object: &WmSharePickerV1,
    );

    /// Remember the region of a new region session for the picker's `R` key.
    fn remember_region(&mut self, source: &ShareSource);
}

impl PickerFeed for State {
    fn open_picker(&mut self, object: WmSharePickerV1) {
        let mut outputs = Outputs::default();
        output::sync(&mut outputs, self, std::slice::from_ref(&object));
        let region = &self.consent.share.picker.last_region;

        for surface in self.surfaces.iter().filter(|s| listed(s)) {
            send_toplevel(&object, &self.view(surface));
        }

        send_region(&object, region.as_ref());
        if object.version() >= EVT_FOCUSED_OUTPUT_SINCE
            && let Some(focused) = self.outputs.get(self.model.focused_monitor())
        {
            object.focused_output(focused.name.clone());
        }
        object.done();

        // The first picker starts the change baseline; later ones may see a change twice.
        if self.consent.share.picker.objects.is_empty() {
            let current = self
                .surfaces
                .iter()
                .filter(|s| listed(s))
                .map(|surface| Toplevel::from(self.view(surface)))
                .collect();

            self.consent.share.picker.sent = current;
            self.consent.share.picker.sent_outputs = outputs;
            self.consent.share.picker.sent_region = region.clone();
        }

        self.consent.share.picker.objects.push(object);
    }

    fn flush_share(&mut self) {
        if self.consent.share.picker.focused != self.focused {
            self.track_focus();
        }

        if self.consent.share.picker.objects.is_empty() {
            return;
        }

        let mut sent = std::mem::take(&mut self.consent.share.picker.sent);
        let mut outputs = std::mem::take(&mut self.consent.share.picker.sent_outputs);
        let mut listed_ids = std::mem::take(&mut self.consent.share.picker.listed_ids);
        let mut slots = std::mem::take(&mut self.consent.share.picker.slots);
        let objects = &self.consent.share.picker.objects;
        let mut changed = output::sync(&mut outputs, self, objects);

        listed_ids.clear();
        listed_ids.extend(
            self.surfaces
                .iter()
                .filter(|surface| listed(surface))
                .map(|surface| surface.id),
        );

        sent.retain(|held| {
            let alive = listed_ids.contains(&held.handle);

            if !alive {
                changed = true;

                for object in objects {
                    object.toplevel_removed(held.handle);
                }
            }

            alive
        });

        // Slot of each sent handle, the first one winning as a front-to-back scan would.
        slots.clear();

        for (slot, held) in sent.iter().enumerate() {
            slots.entry(held.handle).or_insert(slot);
        }

        for surface in self.surfaces.iter().filter(|s| listed(s)) {
            let view = self.view(surface);

            match slots.get(&view.handle).map(|&slot| &mut sent[slot]) {
                Some(held) if held.matches(&view) => continue,
                Some(held) => *held = Toplevel::from(view),
                None => {
                    slots.insert(view.handle, sent.len());
                    sent.push(Toplevel::from(view));
                }
            }

            changed = true;

            for object in objects {
                send_toplevel(object, &view);
            }
        }

        if self.consent.share.picker.last_region != self.consent.share.picker.sent_region {
            changed = true;

            for object in objects {
                send_region(object, self.consent.share.picker.last_region.as_ref());
            }

            self.consent.share.picker.sent_region = self.consent.share.picker.last_region.clone();
        }

        if changed {
            for object in objects {
                object.done();
            }
        }

        self.consent.share.picker.sent = sent;
        self.consent.share.picker.sent_outputs = outputs;
        self.consent.share.picker.listed_ids = listed_ids;
        self.consent.share.picker.slots = slots;
    }

    fn track_focus(&mut self) {
        let pickers = &mut self.consent.share.picker;
        pickers.focused = self.focused.clone();

        let Some(surface) = self
            .focused
            .as_ref()
            .and_then(|focused| self.surfaces.iter_mut().find(|s| s.obj == *focused))
        else {
            return;
        };

        pickers.focus_counter += 1;
        surface.window.focus_serial = pickers.focus_counter;
    }

    fn view<'a>(&'a self, surface: &'a Surface) -> View<'a> {
        let workspace = self.model.workspace_of(surface.id);
        let monitor = workspace.and_then(|w| self.model.monitor_of_workspace(w));
        let visible = workspace.is_none() || monitor.is_some();
        let output = monitor
            .and_then(|index| self.outputs.get(index))
            .or_else(|| self.outputs.first());
        let scale = output.map_or(surface.scale, |output| output.scale);
        let origin = output.map_or((0, 0), |output| (output.canvas.x, output.canvas.y));
        let rect = surface.rect.filter(|_| visible).map_or_else(
            || {
                let (w, h) = scale.size_to_logical((surface.image.w, surface.image.h));
                Rect::new(0, 0, w, h)
            },
            |rect| {
                let (x, y, w, h) =
                    scale.rect_to_logical((rect.x - origin.0, rect.y - origin.1, rect.w, rect.h));
                Rect::new(x, y, w, h)
            },
        );

        View {
            handle: surface.id,
            focus_serial: surface.window.focus_serial,
            app_id: surface.window.app_id.as_deref().unwrap_or_default(),
            title: &surface.window.title,
            workspace: workspace.map_or(0, |w| w as u32 + 1),
            visible,
            output: output.map_or("", |output| output.name.as_str()),
            rect,
        }
    }

    fn close_picker(
        &mut self,
        client: &wayland_server::backend::ClientId,
        object: &WmSharePickerV1,
    ) {
        self.consent
            .share
            .picker
            .objects
            .retain(|held| held != object);

        let open = self
            .consent
            .share
            .picker
            .objects
            .iter()
            .any(|held| held.client().is_some_and(|c| c.id() == *client));

        if !open {
            self.stop_client_streams(client, |stream| stream.purpose == Purpose::Thumbnail);
        }
    }

    fn remember_region(&mut self, source: &ShareSource) {
        if let ShareSource::Region { output, rect, .. } = source.content() {
            self.consent.share.picker.last_region = Some((output.clone(), *rect));
        }
    }
}

fn send_region(object: &WmSharePickerV1, region: Option<&(String, Rect)>) {
    let (name, region) = region.map_or((OUTPUT_NAME, Rect::default()), |(name, rect)| {
        (name.as_str(), *rect)
    });
    object.last_region(
        name.into(),
        region.x,
        region.y,
        region.w as u32,
        region.h as u32,
    );
}

fn send_toplevel(object: &WmSharePickerV1, toplevel: &View<'_>) {
    let state = if toplevel.visible {
        ToplevelState::Visible
    } else {
        ToplevelState::OtherWorkspace
    };

    object.toplevel(
        toplevel.handle,
        toplevel.focus_serial,
        toplevel.app_id.to_owned(),
        toplevel.title.to_owned(),
        toplevel.workspace,
        state,
        toplevel.output.to_owned(),
        toplevel.rect.x,
        toplevel.rect.y,
        toplevel.rect.w as u32,
        toplevel.rect.h as u32,
        String::new(),
    );
}

#[cfg(feature = "unit-tests")]
mod tests;
