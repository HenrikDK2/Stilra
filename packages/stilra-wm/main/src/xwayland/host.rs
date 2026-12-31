//! The compositor side of the X11 window manager: [`XwmHost`] on [`State`].

use std::{fs::File, os::fd::OwnedFd, sync::Arc};

use stilra_x11::{Event, wm::Atoms};
use wm_xwayland::{CursorImage, Launch, Placement, Reconcile, XState, XwmHost};

use crate::{cursor_theme::Theme, scale::Scale, state::State};

/// Xcursor names of the default arrow, as for Wayland clients' `default` shape.
const ARROW: &[&str] = &["default", "left_ptr"];

/// Inputs of the next Xwayland start: client data, binary, render node, cursor theme.
pub fn launch() -> Launch {
    Launch {
        peer: Arc::new(super::Peer),
        program: program(),
        render_node: render_node(),
        cursor: Theme::selection(),
    }
}

/// `Xwayland` replacement for every later start in this process (a glamor that fails),
/// set by an in-process case.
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

impl XwmHost for State {
    fn x(&mut self) -> &mut XState {
        &mut self.x
    }

    /// X pixels per nominal cursor pixel, in 120ths: what `Xcursor.size` is scaled by.
    fn cursor_units(&self) -> u32 {
        if self.displays.scaling.xnative {
            self.scale.units_120()
        } else {
            120
        }
    }

    fn xscale(&self) -> Scale {
        State::xscale(self)
    }

    fn apply_client_cursor(&mut self) {
        State::apply_client_cursor(self);
    }

    fn primary_monitor(&self) -> Option<&str> {
        if self.outputs.len() < 2 {
            return None;
        }

        let primary = self.displays.monitors.primary(&self.outputs);
        self.outputs.get(primary).map(|output| output.name.as_str())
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
        std::mem::take(&mut self.selection.clipboard.writes)
    }

    fn take_native_changed(&mut self) -> bool {
        std::mem::take(&mut self.selection.clipboard.native_changed)
    }

    fn locked(&self) -> bool {
        self.session.lock.locked()
    }

    fn x_clipboard_allowed(&self) -> bool {
        !self.session.lock.locked()
            && self.focused.as_ref().is_some_and(|focused| {
                self.surfaces
                    .iter()
                    .any(|surface| &surface.obj == focused && surface.x.window.is_some())
            })
    }

    fn has_native_text(&self) -> bool {
        self.selection.clipboard.native_text().is_some()
    }

    fn announce_native_text(&mut self) {
        if self.selection.clipboard.native_text().is_some() {
            self.selection.clipboard.native_changed = true;
        }
    }

    fn send_native_text(&mut self, fd: OwnedFd) -> bool {
        if !self.x_clipboard_allowed() {
            return false;
        }

        let Some((owner, mime)) = self.selection.clipboard.native_text() else {
            return false;
        };

        owner.send(&mime, fd, &mut self.selection.clipboard.writes);

        true
    }

    fn clear_x_text(&mut self) {
        if self.selection.clipboard.x_text.is_some() {
            State::set_x_text(self, None);
        }
    }

    fn set_x_text(&mut self, text: Option<Arc<[u8]>>) {
        if !self.x_clipboard_allowed() {
            return;
        }

        match text {
            Some(text) => State::set_x_text(self, Some(text)),
            None if self.selection.clipboard.x_text.is_some() => State::set_x_text(self, None),
            None => {}
        }
    }

    fn finish_focus(&mut self, window: u32) {
        self.finish_xfocus(window);
    }

    fn trace(&mut self, name: &'static str, value: u64) {
        self.trace.push(crate::trace::Event::Number(name, value));
    }

    fn reconcile(&mut self, view: Reconcile<'_>) -> Placement {
        self.reconcile_x(view)
    }

    fn window_gone(&mut self, window: u32, unmap: bool) {
        self.x_window_gone(window, unmap);
    }

    fn visibility_request(&mut self, atoms: &Atoms, window: u32, kind: u32, event: Event) -> bool {
        super::visibility::handle_visibility_request(self, atoms, window, kind, event)
    }

    fn tiled_surface(&self, window: u32) -> Option<u32> {
        self.surfaces
            .iter()
            .find(|surf| surf.x.window == Some(window) && surf.mapped && !surf.x.floating)
            .map(|surf| surf.id)
    }

    fn move_resize(&mut self, id: u32, direction: u32, button: u32) {
        super::interactive::request(self, id, direction, button);
    }

    fn floating(&self, id: u32) -> bool {
        self.model.floating(id)
    }

    fn set_floating(&mut self, id: u32, on: bool) {
        if !self.session.lock.locked() {
            self.client_set_floating(id, on);
        }
    }

    fn pid_changed(&mut self, window: u32, pid: u32) {
        if let Some(surface) = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.x.window == Some(window))
            && surface.x.pid != pid
        {
            surface.x.pid = pid;
            crate::profile::surfaces::xwayland_identity(surface);
            self.panel.icons_dirty = true;
        }
    }

    fn title_changed(&mut self, window: u32, title: &str) {
        if let Some(surface) = self
            .surfaces
            .iter_mut()
            .find(|surface| surface.x.window == Some(window))
            && surface.window.title != title
        {
            title.clone_into(&mut surface.window.title);
            self.shell.foreign.changed();
        }
    }

    fn xwayland_lost(&mut self) {
        self.clear_x_text();

        self.x.passed_keys.fill(0);
        self.x.buttons = 0;
        self.selection.clipboard.writes.clear();
        let mut changed = false;

        for surf in &mut self.surfaces {
            if surf.x.window.take().is_some() {
                self.model.remove(surf.id);

                if let Some(r) = surf.rect.take() {
                    self.dirty.add(r);
                }

                surf.mapped = false;
                changed = true;
            }
        }

        if changed {
            self.arrange();
        }
    }
}
