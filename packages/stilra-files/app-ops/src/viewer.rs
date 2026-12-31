use std::path::Path;

pub use files_app_state::viewer::{Embedded, paint};
use files_app_state::{App, Host};
use files_core::Kind;
use stilra_app::{
    image_view::{supported_path, view_input},
    overlay::Input,
    ui::widgets::{ImageControl as Control, ImageLayout as Layout, ImageView},
    wl::PointerEvent,
};

pub trait ViewerImpl {
    fn show_viewer(&mut self, path: &Path) -> bool;
    fn advance_viewer(&mut self, now: u64);
    fn viewer_input(&mut self, input: Input) -> bool;
}

impl<D: Host> ViewerImpl for App<D> {
    fn show_viewer(&mut self, path: &Path) -> bool {
        if !supported_path(path)
            || self.viewer.is_none()
            || stilra_desktop_entries::executable("stilra-image-viewer").is_none()
        {
            return false;
        }

        let entries = &self.list.entries;
        let mut paths: Vec<_> = entries
            .visible()
            .iter()
            .copied()
            .filter(|&id| matches!(entries.kind(id), Some(Kind::File | Kind::Link)))
            .filter_map(|id| entries.path(self.current(), id))
            .filter(|path| supported_path(path))
            .collect();
        let index = paths
            .iter()
            .position(|candidate| candidate == path)
            .unwrap_or_else(|| {
                paths.push(path.to_owned());
                paths.len() - 1
            });
        let Some(viewer) = self.viewer.as_mut() else {
            return false;
        };
        viewer.view = Some(ImageView::embedded(paths, index, &mut viewer.loader));
        self.hide_menu();
        self.refresh_main_feedback();
        self.invalidate();

        true
    }

    /// Run the preview's zoom and pan glides, keeping frames coming while they move.
    fn advance_viewer(&mut self, now: u64) {
        let Some(view) = self.viewer.as_mut().and_then(|viewer| viewer.view.as_mut()) else {
            return;
        };
        let moving = view.animating();
        view.advance(now);

        if moving || view.animating() {
            self.damage.add(self.layout.full);
        }
    }

    fn viewer_input(&mut self, input: Input) -> bool {
        let Some(viewer) = &mut self.viewer else {
            return false;
        };

        let Some(view) = &mut viewer.view else {
            return false;
        };

        let layout = Layout::new(self.layout.full, false);
        if view_input(input).and_then(|event| view.input(&layout, &mut viewer.loader, event))
            == Some(Control::Close)
        {
            viewer.view = None;
            viewer.loader.cancel();
            self.trace.emit(format_args!("files-viewer-closed"));
            self.refresh_main_feedback();
            self.invalidate();
            return true;
        }

        let changed = view.take_changed();
        if !matches!(input, Input::Pointer(PointerEvent::Leave))
            && self.seat.pointer_focus() == Some(files_app_state::window::Role::Main)
        {
            let (x, y) = self.seat.position();
            self.seat.set_pointer_cursor(
                self.window.cursor_shapes.as_ref(),
                &self.window.shell.queue,
                stilra_app::pointer::shape(view.pointer_hit(&layout, x, y)),
            );
        }

        if changed {
            self.invalidate();
        }

        true
    }
}
