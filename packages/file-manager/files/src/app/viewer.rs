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
    pub fn attach(
        runtime: &mut Runtime<'static, App>,
        motion: ImageMotion,
    ) -> std::io::Result<Option<Self>> {
        if stilra_desktop::executable("image-viewer").is_none() {
            return Ok(None);
        }

        let loader = ImageLoader::with_motion(motion)?;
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
}

impl App {
    pub(super) fn show_viewer(&mut self, path: &Path) -> bool {
        if !supported_path(path)
            || self.viewer.is_none()
            || stilra_desktop::executable("image-viewer").is_none()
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
        viewer.view = Some(ImageView::new(paths, index, &mut viewer.loader));
        self.hide_menu();
        self.invalidate();

        true
    }

    pub(super) fn set_viewer_motion(&mut self, motion: ImageMotion) {
        if let Some(viewer) = &mut self.viewer {
            viewer.loader.set_motion(motion);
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

        if view.closing() {
            if matches!(input, Input::Key(_)) {
                viewer.view = None;
                self.invalidate();
                return false;
            }

            return true;
        }

        if view_input(input).and_then(|event| {
            view.input(
                &Layout::new(self.layout.full, false),
                &mut viewer.loader,
                event,
            )
        }) == Some(Control::Close)
        {
            let now = monotonic_ns();
            view.begin_close(now);

            if view.closed(now) {
                viewer.view = None;
            }

            self.trace.emit(format_args!("files-viewer-closed"));
        }

        self.invalidate();

        true
    }

    pub(super) fn advance_viewer(&mut self, now: u64) {
        if self.window.awaiting_frame {
            return;
        }

        if let Some(viewer) = &mut self.viewer
            && let Some(view) = &mut viewer.view
            && view.animating()
        {
            if view.closed(now) {
                viewer.view = None;
            } else {
                view.advance(now);
            }

            self.invalidate();
        }
    }
}
