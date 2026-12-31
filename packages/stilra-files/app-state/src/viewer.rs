//! Embedded image preview state and painting.

use stilra_app::{
    image_view::ImageLoader,
    ui::{
        Brush, Rect,
        widgets::{ImageLayout as Layout, ImageView},
    },
};
use stilra_sys::time::monotonic_ns;

pub struct Embedded {
    pub loader: ImageLoader,
    pub view: Option<ImageView>,
}

impl Embedded {
    pub fn set_hidden(&mut self, hidden: bool) {
        self.loader.set_hidden(hidden, self.view.as_ref());
    }
}

pub fn paint(viewer: Option<&Embedded>, brush: &mut Brush, bounds: Rect) {
    if let Some(view) = viewer.and_then(|viewer| viewer.view.as_ref()) {
        view.paint(brush, &Layout::new(bounds, false), monotonic_ns());
    }
}
