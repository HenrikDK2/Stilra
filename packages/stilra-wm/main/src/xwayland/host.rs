//! The compositor side of the X11 window manager: [`XwmHost`] on [`XwmState`].

use crate::commit::cursor_surface::CursorSurfaceStateOps as _;
use crate::handlers::selection::data_device::upkeep::DataDeviceState as _;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::window::WindowState as _;
use crate::xwayland::finish::XKeyFocusState as _;
use crate::xwayland::reconcile::XReconcileState as _;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::sync::Arc;

use super::visibility::x_window_gone;
use stilra_x11::Event;
use stilra_x11::wm::Atoms;
use wm_xwayland::{CursorImage, Launch, Placement, Reconcile, XState, XwmHost};

use crate::cursor_theme::Theme;
use crate::handlers::selection::data_control::OwnerData;
use crate::handlers::selection::data_control::focus::ClipboardData;
use crate::scale::Scale;
use crate::state::State;

/// Xcursor names of the default arrow, as for Wayland clients' `default` shape.
const ARROW: &[&str] = &["default", "left_ptr"];

/// Inputs of the next Xwayland start: client data, binary, render node, cursor theme.
pub fn launch() -> Launch {
    Launch {
        peer: Arc::new(wm_seat_model::peer::Peer),
        program: program(),
        render_node: render_node(),
        cursor: Theme::selection(),
    }
}

/// A case's `Xwayland` replacement for later starts in this process (a glamor that fails).
#[cfg(feature = "testing")]
pub(crate) static GLAMOR_STUB: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// The Xwayland binary; in-process cases may replace it with a glamor that fails to start.
fn program() -> &'static std::path::Path {
    #[cfg(feature = "testing")]
    if let Some(stub) = GLAMOR_STUB.get() {
        return stub;
    }

    std::path::Path::new("Xwayland")
}

/// Xwayland needs the render node Wayland clients already get from linux-dmabuf feedback.
fn render_node() -> bool {
    #[cfg(feature = "testing")]
    if GLAMOR_STUB.get().is_some() {
        return true;
    }

    // Journeys without a render node force the glamor path to test the shm retry.
    stilra_sys::fixture_var!("WM_TEST_XWAYLAND_GLAMOR").is_some()
        || wm_gpu::options::device_number().is_ok_and(|device| device != 0)
}

/// The compositor as the window manager's host: a type of this crate, as an impl of the
/// foreign trait needs one once `State` lives below.
pub(crate) struct XwmState<'a>(pub(crate) &'a mut State);

impl XwmHost for XwmState<'_> {
    fn x(&mut self) -> &mut XState {
        &mut self.0.x
    }

    /// X pixels per nominal cursor pixel, in 120ths: what `Xcursor.size` is scaled by.
    fn cursor_units(&self) -> u32 {
        if self.0.displays.scaling.xnative {
            self.0.scale.units_120()
        } else {
            120
        }
    }

    fn xscale(&self) -> Scale {
        self.0.xscale()
    }

    fn apply_client_cursor(&mut self) {
        State::apply_client_cursor(self.0);
    }

    fn primary_monitor(&self) -> Option<&str> {
        if self.0.outputs.len() < 2 {
            return None;
        }

        let primary = self.0.displays.monitors.primary(&self.0.outputs);
        self.0
            .outputs
            .get(primary)
            .map(|output| output.name.as_str())
    }

    fn cursor_theme(&self) -> (String, u32) {
        Theme::selection()
    }

    fn arrow_cursor(&self, units: u32) -> Option<CursorImage> {
        let image = Theme::from_env().scaled(units).load(ARROW)?;

        Some(CursorImage {
            width: image.width,
            height: image.height,
            hotspot: image.hotspot,
            pixels: image.pixels,
        })
    }

    fn clipboard_writes(&mut self) -> Vec<(File, Arc<[u8]>)> {
        std::mem::take(&mut self.0.selection.clipboard.writes)
    }

    fn take_native_changed(&mut self) -> bool {
        std::mem::take(&mut self.0.selection.clipboard.native_changed)
    }

    fn locked(&self) -> bool {
        self.0.session.lock.locked()
    }

    fn x_clipboard_allowed(&self) -> bool {
        !self.0.session.lock.locked()
            && self.0.focused.as_ref().is_some_and(|focused| {
                self.0
                    .surfaces
                    .iter()
                    .any(|surface| &surface.obj == focused && surface.x.window.is_some())
            })
    }

    fn has_native_text(&self) -> bool {
        self.0.selection.clipboard.native_text().is_some()
    }

    fn announce_native_text(&mut self) {
        if self.0.selection.clipboard.native_text().is_some() {
            self.0.selection.clipboard.native_changed = true;
        }
    }

    fn send_native_text(&mut self, fd: OwnedFd) -> bool {
        if !self.x_clipboard_allowed() {
            return false;
        }

        let Some((owner, mime)) = self.0.selection.clipboard.native_text() else {
            return false;
        };

        owner.send(&mime, fd, &mut self.0.selection.clipboard.writes);

        true
    }

    fn clear_x_text(&mut self) {
        if self.0.selection.clipboard.x_text().is_some() {
            State::set_x_text(self.0, None);
        }
    }

    fn set_x_text(&mut self, text: Option<Arc<[u8]>>) {
        if !self.x_clipboard_allowed() {
            return;
        }

        match text {
            Some(text) => State::set_x_text(self.0, Some(text)),
            None if self.0.selection.clipboard.x_text().is_some() => {
                State::set_x_text(self.0, None)
            }
            None => {}
        }
    }

    fn finish_focus(&mut self, window: u32) {
        self.0.finish_xfocus(window);
    }

    fn trace(&mut self, name: &'static str, value: u64) {
        self.0.trace.push(crate::trace::Event::Number(name, value));
    }

    fn reconcile(&mut self, view: Reconcile<'_>) -> Placement {
        self.0.reconcile_x(view)
    }

    fn window_gone(&mut self, window: u32, unmap: bool) {
        x_window_gone(self.0, window, unmap);
    }

    fn visibility_request(&mut self, atoms: &Atoms, window: u32, kind: u32, event: Event) -> bool {
        super::visibility::handle_visibility_request(self.0, atoms, window, kind, event)
    }

    fn tiled_surface(&self, window: u32) -> Option<u32> {
        self.0
            .surfaces
            .iter()
            .find(|surf| surf.x.window == Some(window) && surf.mapped && !surf.x.floating)
            .map(|surf| surf.id)
    }

    fn move_resize(&mut self, id: u32, direction: u32, button: u32) {
        super::interactive::request(self.0, id, direction, button);
    }

    fn floating(&self, id: u32) -> bool {
        self.0.model.floating(id)
    }

    fn set_floating(&mut self, id: u32, on: bool) {
        if !self.0.session.lock.locked() {
            self.0.client_set_floating(id, on);
        }
    }

    fn pid_changed(&mut self, window: u32, pid: u32) {
        if let Some(surface) = self
            .0
            .surfaces
            .iter_mut()
            .find(|surface| surface.x.window == Some(window))
            && surface.x.pid != pid
        {
            surface.x.pid = pid;
            crate::profile::surfaces::xwayland_identity(surface);
            self.0.panel.icons_dirty = true;
        }
    }

    fn title_changed(&mut self, window: u32, title: &str) {
        if let Some(surface) = self
            .0
            .surfaces
            .iter_mut()
            .find(|surface| surface.x.window == Some(window))
            && surface.window.title != title
        {
            title.clone_into(&mut surface.window.title);
            self.0.shell.foreign.changed();
        }
    }

    fn xwayland_lost(&mut self) {
        self.clear_x_text();

        self.0.x.passed_keys.fill(0);
        self.0.x.buttons = 0;
        self.0.selection.clipboard.writes.clear();
        let mut changed = false;

        for surf in &mut self.0.surfaces {
            if surf.x.window.take().is_some() {
                self.0.model.remove(surf.id);

                if let Some(r) = surf.rect.take() {
                    self.0.dirty.add(r);
                }

                surf.mapped = false;
                changed = true;
            }
        }

        if changed {
            self.0.arrange();
        }
    }
}
