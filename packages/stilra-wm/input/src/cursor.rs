//! The pointer's cursor: the image shown, from the theme or a client surface.

use crate::cursor_theme::{Image, Theme};
use std::sync::Arc;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_core_api::layout::Rect;
use wm_output::scale::Scale;

/// What the focused client asked the pointer to show.
#[derive(Clone)]
pub struct Source {
    /// The cursor surface; `None` hides the cursor.
    pub surface: Option<WlSurface>,
    /// Pointer position inside the surface, logical units.
    pub hotspot: (i32, i32),
}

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
    scale: Scale,
    /// `image` comes from a client cursor surface, not from `shape`.
    client: bool,
    /// The client cursor surface the pointer shows, if any.
    pub source: Option<Source>,
    /// Pointer the GPU output pass draws this frame (HDR outputs).
    pub pass: Option<Rect>,
    /// How the last frame drew the pointer: `gpu-pass`, `plane` or `cpu`.
    pub path: &'static str,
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
            scale: Scale::ONE,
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
    pub fn surface(&self) -> Option<&WlSurface> {
        self.source.as_ref()?.surface.as_ref()
    }

    /// The image to draw, hotspot included.
    #[inline]
    pub fn image(&self) -> &Image {
        &self.image
    }

    /// The image to draw, shareable with worker threads (capture copies).
    #[inline]
    pub fn shared(&self) -> Arc<Image> {
        self.image.clone()
    }

    /// Changes whenever `image` does.
    #[inline]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether a client surface supplies the image, not a shape.
    pub fn is_client(&self) -> bool {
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
    pub fn show_client(&mut self, image: Image) -> bool {
        if self.client && *self.image == image {
            return false;
        }

        self.client = true;
        self.image = Arc::new(image);
        self.generation += 1;

        true
    }

    /// Output scale cursor images are made for.
    #[inline]
    pub fn scale(&self) -> Scale {
        self.scale
    }

    /// Reloads the arrow and theme images for output `scale`.
    pub fn set_scale(&mut self, scale: Scale) {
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
