use std::path::Path;

use files_core::Kind;
use stilra_app::{
    Runtime,
    image_view::{ImageLoader, supported_path, view_input},
    overlay::Input,
    ui::{
        Brush, Rect,
        widgets::{ImageControl as Control, ImageLayout as Layout, ImageMotion, ImageView},
    },
    wl::PointerEvent,
};

use stilra_sys::time::monotonic_ns;

use super::App;

pub(super) struct Embedded {
    loader: ImageLoader,
    view: Option<ImageView>,
}

pub(super) fn paint(viewer: Option<&Embedded>, brush: &mut Brush, bounds: Rect) {
    if let Some(view) = viewer.and_then(|viewer| viewer.view.as_ref()) {
        view.paint(brush, &Layout::new(bounds, false), monotonic_ns());
    }
}

impl Embedded {
    /// `animate` lets zooming glide; the preview itself always switches in place.
    pub fn attach(
        runtime: &mut Runtime<'static, App>,
        animate: bool,
    ) -> std::io::Result<Option<Self>> {
        if stilra_desktop::executable("stilra-image-viewer").is_none() {
            return Ok(None);
        }

        let loader = ImageLoader::with_motion(ImageMotion::embedded(animate))?;
        runtime.on_readable(loader.readiness(), |app, _| {
            if let Some(viewer) = &mut app.viewer
                && viewer.loader.receive(viewer.view.as_mut())?
            {
                app.trace.emit(format_args!("files-viewer-image-ready"));
                app.invalidate();
            }

            Ok(true)
        })?;
        Ok(Some(Self { loader, view: None }))
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        self.loader.set_hidden(hidden, self.view.as_ref());
    }
}

impl App {
    pub(super) fn show_viewer(&mut self, path: &Path) -> bool {
        if !supported_path(path)
            || self.viewer.is_none()
            || stilra_desktop::executable("stilra-image-viewer").is_none()
        {
            return false;
        }

        let entries = &self.list.entries;
        let mut paths: Vec<_> = entries
            .visible()
            .iter()
            .copied()
            .filter(|&id| matches!(entries.kind(id), Some(Kind::File | Kind::Link)))
            .filter_map(|id| entries.name(id))
            .filter(|name| supported_path(Path::new(name)))
            .map(|name| self.current().join(name))
            .collect();
        let index = paths
            .iter()
            .position(|candidate| candidate == path)
            .unwrap_or_else(|| {
                paths.push(path.to_owned());
                paths.len() - 1
            });
        let viewer = self.viewer.as_mut().expect("installed viewer");
        viewer.view = Some(ImageView::embedded(paths, index, &mut viewer.loader));
        self.hide_menu();
        self.refresh_main_feedback();
        self.invalidate();

        true
    }

    /// Run the preview's zoom and pan glides, keeping frames coming while they move.
    pub(super) fn advance_viewer(&mut self, now: u64) {
        let Some(view) = self.viewer.as_mut().and_then(|viewer| viewer.view.as_mut()) else {
            return;
        };
        let moving = view.animating();
        view.advance(now);

        if moving || view.animating() {
            self.damage.add(self.layout.full);
        }
    }

    pub(super) fn viewer_open(&self) -> bool {
        self.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.view.is_some())
    }

    pub(super) fn viewer_input(&mut self, input: Input) -> bool {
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
            && self.seat.pointer_focus() == Some(super::window::Role::Main)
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
