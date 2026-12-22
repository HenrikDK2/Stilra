//! `wp_cursor_shape_v1`: clients name a cursor, the wm draws it from the cursor theme.

use crate::cursor_theme::{Image, Theme};
use crate::handlers::protocol_trace::ProtocolEvent;
use crate::handlers::*;
use crate::trace::Event;
use std::sync::Arc;
use wayland_protocols::wp::cursor_shape::v1::server::{
    wp_cursor_shape_device_v1 as device, wp_cursor_shape_manager_v1 as manager,
};

/// The `default` shape value.
pub const DEFAULT: u32 = 1;

/// Xcursor file names per shape value (1-based): the CSS name, then legacy X11 names.
const NAMES: [&[&str]; 36] = [
    &["default", "left_ptr"],
    &["context-menu"],
    &["help", "question_arrow"],
    &["pointer", "hand2", "hand1"],
    &["progress", "left_ptr_watch"],
    &["wait", "watch"],
    &["cell", "plus"],
    &["crosshair", "cross"],
    &["text", "xterm"],
    &["vertical-text"],
    &["alias", "link"],
    &["copy"],
    &["move", "fleur"],
    &["no-drop"],
    &["not-allowed", "crossed_circle"],
    &["grab", "openhand"],
    &["grabbing", "closedhand"],
    &["e-resize", "right_side"],
    &["n-resize", "top_side"],
    &["ne-resize", "top_right_corner"],
    &["nw-resize", "top_left_corner"],
    &["s-resize", "bottom_side"],
    &["se-resize", "bottom_right_corner"],
    &["sw-resize", "bottom_left_corner"],
    &["w-resize", "left_side"],
    &["ew-resize", "sb_h_double_arrow"],
    &["ns-resize", "sb_v_double_arrow"],
    &["nesw-resize", "fd_double_arrow"],
    &["nwse-resize", "bd_double_arrow"],
    &["col-resize", "sb_h_double_arrow"],
    &["row-resize", "sb_v_double_arrow"],
    &["all-scroll", "fleur"],
    &["zoom-in"],
    &["zoom-out"],
    &["dnd-ask", "copy"],
    &["all-resize", "fleur"],
];

/// CSS name of a valid shape value.
pub fn shape_name(shape: u32) -> &'static str {
    NAMES[shape as usize - 1][0]
}

/// The pointer cursor image the wm shows and the shape it came from.
///
/// Images load from the theme on the first request for a shape and stay cached
/// (36 shapes, one image each); misses are remembered. Pointer motion never
/// touches this state.
pub struct Cursor {
    shape: u32,
    generation: u64,
    image: Arc<Image>,
    arrow: Arc<Image>,
    theme: Option<Theme>,
    cache: [Option<Option<Arc<Image>>>; NAMES.len()],
    /// Output scale; theme images load at the nominal size times this.
    scale: crate::scale::Scale,
    /// `image` comes from a client cursor surface, not from `shape`.
    client: bool,
    /// The client cursor surface the pointer shows, if any (`cursor_surface.rs`).
    pub(crate) source: Option<super::cursor_surface::Source>,
    /// Pointer the GPU output pass draws this frame (HDR outputs); `render/gpu/cursor.rs`.
    pub(crate) pass: Option<wm_core::layout::Rect>,
    /// How the last frame drew the pointer: `gpu-pass`, `plane` or `cpu`.
    pub(crate) path: &'static str,
}

impl Default for Cursor {
    fn default() -> Self {
        let arrow = Arc::new(Image::arrow());

        let mut cursor = Self {
            shape: DEFAULT,
            generation: 0,
            image: arrow.clone(),
            arrow,
            theme: None,
            cache: std::array::from_fn(|_| None),
            scale: crate::scale::Scale::ONE,
            client: false,
            source: None,
            pass: None,
            path: "cpu",
        };

        if let Some(image) = cursor.themed(DEFAULT) {
            cursor.image = image;
            // The KMS plane starts with the built-in arrow at generation zero.
            cursor.generation = 1;
        }

        cursor
    }
}

impl Cursor {
    /// Xwayland waits for frame callbacks on this role-less surface before
    /// committing another cursor, even when no window needs repainting.
    pub(crate) fn surface(&self) -> Option<&wayland_server::protocol::wl_surface::WlSurface> {
        self.source.as_ref()?.surface.as_ref()
    }

    /// The image to draw, hotspot included.
    pub fn image(&self) -> &Image {
        &self.image
    }

    /// The image to draw, shareable with worker threads (capture copies).
    pub(crate) fn shared(&self) -> Arc<Image> {
        self.image.clone()
    }

    /// Changes whenever `image` does.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    #[cfg(feature = "unit-tests")]
    pub(crate) fn is_client(&self) -> bool {
        self.client
    }

    /// Show `shape` from the theme, falling back to the built-in arrow.
    /// Returns whether the shape changed.
    pub fn set(&mut self, shape: u32) -> bool {
        // A requested client cursor never outlives a shape request, even when
        // it has not committed pixels yet.
        self.source = None;

        if shape == self.shape && !self.client {
            return false;
        }

        self.shape = shape;
        self.client = false;

        let image = self.themed(shape).unwrap_or_else(|| self.arrow.clone());

        if !Arc::ptr_eq(&image, &self.image) {
            self.image = image;
            self.generation += 1;
        }

        true
    }

    /// Show a client cursor surface's `image`; returns whether the picture changed.
    /// The next `set` goes back to a themed shape.
    pub(crate) fn show_client(&mut self, image: Image) -> bool {
        if self.client && *self.image == image {
            return false;
        }

        self.client = true;
        self.image = Arc::new(image);
        self.generation += 1;

        true
    }

    /// Output scale cursor images are made for.
    pub(crate) fn scale(&self) -> crate::scale::Scale {
        self.scale
    }

    /// Reloads the arrow and theme images for output `scale`.
    pub fn set_scale(&mut self, scale: crate::scale::Scale) {
        if scale == self.scale {
            return;
        }

        self.scale = scale;
        self.arrow = Arc::new(Image::arrow().scaled(scale.units_120()));
        self.theme = None;
        self.cache = std::array::from_fn(|_| None);

        // Show the current shape again at the new size.
        let shape = self.shape;
        self.shape = u32::MAX;
        self.set(shape);
    }

    fn themed(&mut self, shape: u32) -> Option<Arc<Image>> {
        let slot = shape as usize - 1;

        if let Some(cached) = &self.cache[slot] {
            return cached.clone();
        }

        let units = self.scale.units_120();
        let theme = self
            .theme
            .get_or_insert_with(|| Theme::from_env().scaled(units));
        let loaded = theme.load(NAMES[slot]).map(Arc::new);
        self.cache[slot] = Some(loaded.clone());

        loaded
    }
}

impl State {
    /// Show `shape` and record it; the next frame draws the new image.
    pub(crate) fn set_cursor_shape(&mut self, shape: u32) {
        if !self.pointer.cursor.set(shape) {
            return;
        }

        self.cursor_image_changed();
        let image = self.pointer.cursor.image();

        let event = ProtocolEvent::CursorShape {
            shape,
            size: (image.width, image.height),
            hotspot: image.hotspot,
        };

        self.trace.push(Event::Protocol(event));
    }

    /// The surface under the pointer is gone: show the default cursor until
    /// the pointer enters another surface.
    pub(crate) fn cursor_cleanup(&mut self) {
        if self
            .pointer
            .hover
            .over
            .as_ref()
            .is_some_and(|over| !over.is_alive())
        {
            self.set_cursor_shape(DEFAULT);
        }
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpCursorShapeManagerV1, _>(2, ());
}

global!(manager::WpCursorShapeManagerV1);

requests!(
    manager::WpCursorShapeManagerV1,
    (),
    |_state, _manager, req, _data, init| {
        match req {
            manager::Request::GetPointer {
                cursor_shape_device,
                pointer,
            } => {
                init.init(cursor_shape_device, Some(pointer));
            }
            manager::Request::GetTabletToolV2 {
                cursor_shape_device,
                ..
            } => {
                // No tablet support: the device exists but never has pointer focus.
                init.init(cursor_shape_device, Option::<wl_pointer::WlPointer>::None);
            }
            _ => {}
        }
    }
);

requests!(
    device::WpCursorShapeDeviceV1,
    Option<wl_pointer::WlPointer>,
    |state, object, req, pointer, _init| {
        if let device::Request::SetShape { shape, .. } = req {
            state.request_shape(object, pointer.as_ref(), shape);
        }
    }
);

impl State {
    fn request_shape(
        &mut self,
        object: &device::WpCursorShapeDeviceV1,
        pointer: Option<&wl_pointer::WlPointer>,
        shape: WEnum<device::Shape>,
    ) {
        let value = u32::from(shape);
        let newest = if object.version() >= 2 { 36 } else { 34 };

        if !(1..=newest).contains(&value) {
            object.post_error(device::Error::InvalidShape, "unknown cursor shape");
            return;
        }

        // Only the client under the pointer picks the cursor.
        if pointer.is_some_and(|pointer| self.pointer_focused(pointer)) {
            self.trace
                .push(Event::Protocol(ProtocolEvent::PointerCursor("shape")));
            self.set_cursor_shape(value);
        }
    }

    pub(super) fn pointer_focused(&self, pointer: &wl_pointer::WlPointer) -> bool {
        self.pointer
            .hover
            .over
            .as_ref()
            .is_some_and(|over| over.id().same_client_as(&pointer.id()))
    }
}
