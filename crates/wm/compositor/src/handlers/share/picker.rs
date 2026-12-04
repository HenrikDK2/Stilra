//! `wm_share_picker_v1`: outputs, toplevels and the last region for the portal picker.
//!
//! Data flows only while a picker object exists. Each loop pass with a picker
//! compares the toplevels with what was sent and sends only the changes.

use super::protocol::wm_share_picker_v1::{self as picker, ToplevelState, WmSharePickerV1};

use super::super::*;
use crate::{
    capture::{OUTPUT_NAME, Purpose, source::ShareSource},
    state::Surface,
};

use wm_core::layout::Rect;

/// Output scale in 1/120 units; the single output has scale 1.
const SCALE_120: u32 = 120;

/// One toplevel as last sent to the pickers.
#[derive(Clone, PartialEq, Eq)]
struct Toplevel {
    handle: u32,
    focus_serial: u32,
    app_id: String,
    title: String,
    workspace: u32,
    visible: bool,
    rect: Rect,
}

#[derive(Default)]
pub(crate) struct Pickers {
    objects: Vec<WmSharePickerV1>,
    sent: Vec<Toplevel>,
    /// Region of the newest region session, output-local logical pixels.
    pub(crate) last_region: Option<Rect>,
    /// Keyboard focus as last seen, and the wm-wide focus counter.
    focused: Option<wl_surface::WlSurface>,
    focus_counter: u32,
    /// Focus serial per window id; restores pick the most recent match.
    focus_serials: Vec<(u32, u32)>,
}

/// Toplevels the picker lists: mapped xdg toplevels and managed X11 windows.
fn listed(surface: &Surface) -> bool {
    surface.mapped && (surface.top.is_some() || surface.xwindow.is_some() && !surface.xoverride)
}

impl State {
    pub(super) fn open_picker(&mut self, object: WmSharePickerV1) {
        let output = OUTPUT_NAME;
        object.output(
            output.into(),
            0,
            0,
            self.w as u32,
            self.h as u32,
            SCALE_120,
            self.share.refresh_mhz,
            self.hdr_active.into(),
        );

        let current: Vec<Toplevel> = self
            .surfaces
            .iter()
            .filter(|s| listed(s))
            .map(|surface| self.toplevel(surface))
            .collect();

        for toplevel in &current {
            send_toplevel(&object, toplevel);
        }

        // The first picker starts the change baseline; later ones may see a change twice.
        if self.share.picker.objects.is_empty() {
            self.share.picker.sent = current;
        }

        let region = self.share.picker.last_region.unwrap_or_default();
        object.last_region(
            output.into(),
            region.x,
            region.y,
            region.w as u32,
            region.h as u32,
        );
        object.done();
        self.share.picker.objects.push(object);
    }

    /// Track focus serials and send picker changes. Runs once per loop pass.
    pub(crate) fn flush_share(&mut self) {
        if self.share.picker.focused != self.focused {
            self.track_focus();
        }

        if self.share.picker.objects.is_empty() {
            return;
        }

        let mut sent = std::mem::take(&mut self.share.picker.sent);
        let mut changed = false;

        sent.retain(|held| {
            let alive = self
                .surfaces
                .iter()
                .any(|surface| surface.id == held.handle && listed(surface));

            if !alive {
                changed = true;

                for object in &self.share.picker.objects {
                    object.toplevel_removed(held.handle);
                }
            }

            alive
        });

        for surface in self.surfaces.iter().filter(|s| listed(s)) {
            let current = self.toplevel(surface);

            match sent.iter_mut().find(|held| held.handle == current.handle) {
                Some(held) if *held == current => continue,
                Some(held) => *held = current.clone(),
                None => sent.push(current.clone()),
            }

            changed = true;

            for object in &self.share.picker.objects {
                send_toplevel(object, &current);
            }
        }

        if changed {
            for object in &self.share.picker.objects {
                object.done();
            }
        }

        self.share.picker.sent = sent;
    }

    fn track_focus(&mut self) {
        let pickers = &mut self.share.picker;
        pickers.focused = self.focused.clone();

        let Some(id) = self
            .focused
            .as_ref()
            .and_then(|focused| self.surfaces.iter().find(|s| s.obj == *focused))
            .map(|surface| surface.id)
        else {
            return;
        };

        pickers.focus_counter += 1;
        let serial = pickers.focus_counter;
        let surfaces = &self.surfaces;
        pickers
            .focus_serials
            .retain(|(held, _)| *held != id && surfaces.iter().any(|s| s.id == *held));
        pickers.focus_serials.push((id, serial));
    }

    fn toplevel(&self, surface: &Surface) -> Toplevel {
        let workspace = self.model.workspace_of(surface.id);
        let visible = workspace.is_none_or(|w| w == self.model.active_workspace());

        let focus_serial = self
            .share
            .picker
            .focus_serials
            .iter()
            .find(|(id, _)| *id == surface.id)
            .map_or(0, |(_, serial)| *serial);

        Toplevel {
            handle: surface.id,
            focus_serial,
            app_id: surface.app_id.clone().unwrap_or_default(),
            title: surface.title.clone(),
            workspace: workspace.map_or(0, |w| w as u32 + 1),
            visible,
            rect: if visible {
                surface.rect.unwrap_or_default()
            } else {
                Rect::default()
            },
        }
    }

    /// Thumbnails end with the picker: stop them once the client has none left.
    pub(super) fn close_picker(
        &mut self,
        client: &wayland_server::backend::ClientId,
        object: &WmSharePickerV1,
    ) {
        self.share.picker.objects.retain(|held| held != object);

        let open = self
            .share
            .picker
            .objects
            .iter()
            .any(|held| held.client().is_some_and(|c| c.id() == *client));

        if !open {
            self.stop_client_streams(client, |stream| stream.purpose == Purpose::Thumbnail);
        }
    }

    /// Remember the region of a new region session for the picker's `R` key.
    pub(crate) fn remember_region(&mut self, source: &ShareSource) {
        if let ShareSource::Region { rect, .. } = source.content() {
            self.share.picker.last_region = Some(*rect);
        }
    }
}

fn send_toplevel(object: &WmSharePickerV1, toplevel: &Toplevel) {
    let state = if toplevel.visible {
        ToplevelState::Visible
    } else {
        ToplevelState::OtherWorkspace
    };

    object.toplevel(
        toplevel.handle,
        toplevel.focus_serial,
        toplevel.app_id.clone(),
        toplevel.title.clone(),
        toplevel.workspace,
        state,
        OUTPUT_NAME.into(),
        toplevel.rect.x,
        toplevel.rect.y,
        toplevel.rect.w as u32,
        toplevel.rect.h as u32,
        String::new(),
    );
}

impl Dispatch<WmSharePickerV1, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &WmSharePickerV1,
        _: picker::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        client: wayland_server::backend::ClientId,
        object: &WmSharePickerV1,
        _: &(),
    ) {
        state.close_picker(&client, object);
    }
}
