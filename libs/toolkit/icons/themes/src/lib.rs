//! App icons from freedesktop icon themes, shared by every component that shows them.
//!
//! Drawing only reads the cache. A miss queues a request; the caller advances the oldest
//! queued icon by one bounded step per idle turn (no threads, no blocking IO on the draw
//! path, no long stalls) and then repaints what shows it.

#![forbid(unsafe_code)]

mod cache;
pub use stilra_icons_api::{AppIcons, Desktop};
mod dirs;
mod disk;
mod file_art;
mod file_symbols;
mod hold;
mod index;
pub use stilra_icons_api::keyfile;
use stilra_icons_pixels as load;
mod lookup;

mod resolver;
mod root;
mod spread;
mod theme;
mod theme_cache;
mod themes;
mod window;

use cache::{Cache, Key, Lookup};
use resolver::{Load, Resolver};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use stilra_raster::Canvas;

pub use file_art::{FileArt, FileArtCache};
pub use file_symbols::{ALL_SIDES, FileSymbols, LIST_SIDES, TILE_SIDES};
pub use hold::{FIRST_FRAME_LIMIT_NS, Hold};
pub use load::{Raster, decode as decode_icon};
pub use resolver::IconLookup;
pub use stilra_icons_pixels::PixelIcon;
pub use window::{ProcessIcons, WindowIcon};

/// Theme used when the config names none; its fallbacks follow.
pub const DEFAULT_THEME: &str = "Papirus-Dark";

/// A theme stamp cannot observe changes deep in the directory tree.
const MISS_TTL: std::time::Duration = std::time::Duration::from_secs(30);
const FALLBACK_THEMES: [&str; 1] = ["Papirus"];
/// Roughly this many `stat`s run in one `load_next` step, about 0.15 ms.
const STEP_BUDGET: u32 = 100;

/// Retained icon theme cache with deferred loading.
///
/// ```
/// use stilra_icons_themes::Icons;
/// use stilra_raster::Canvas;
///
/// let mut icons = Icons::default();
/// let mut pixels = [0; 32 * 32];
/// let mut canvas = Canvas::new(&mut pixels, 32, 32, 32);
/// let ready = icons.paint(&mut canvas, "firefox", 32, 1, (0, 0));
/// ```
pub struct Icons {
    theme: String,
    desktop: Desktop,
    catalog: Option<Arc<HashMap<String, String>>>,
    /// Built when the first icon is loaded, never during startup or paint.
    resolver: Option<Resolver>,
    cache: Cache,
    requests: VecDeque<Key>,
    /// The request being loaded, which a few steps may span.
    loading: Option<(Key, Load)>,
    windows: HashMap<String, WindowIcon>,
    processes: HashMap<u32, window::ProcessArtwork>,
    app_images: VecDeque<(PathBuf, window::AppImageIcon)>,
}

impl Default for Icons {
    fn default() -> Self {
        Self::new(DEFAULT_THEME)
    }
}

impl Icons {
    /// Discard theme lookups while retaining artwork from running windows and processes.
    pub fn set_theme(&mut self, theme: &str) {
        let mut replacement = Self::with_desktop(theme, self.desktop);
        replacement.catalog = self.catalog.take();
        std::mem::swap(&mut self.windows, &mut replacement.windows);
        std::mem::swap(&mut self.processes, &mut replacement.processes);
        std::mem::swap(&mut self.app_images, &mut replacement.app_images);
        *self = replacement;
    }

    pub fn new(theme: &str) -> Self {
        Self::with_desktop(theme, Desktop::NONE)
    }

    /// Reuse trusted desktop IDs and their `Icon=` values from a caller's
    /// existing launcher scan. As with desktop entries, values may be absolute
    /// paths. Never use client-provided window or process names as values.
    pub fn with_catalog(theme: &str, catalog: Arc<HashMap<String, String>>) -> Self {
        Self {
            catalog: Some(catalog),
            ..Self::new(theme)
        }
    }

    /// Icons that also resolve application entries and AppImage artwork through `desktop`.
    pub fn with_desktop(theme: &str, desktop: Desktop) -> Self {
        Self {
            theme: theme.to_owned(),
            desktop,
            catalog: None,
            resolver: None,
            cache: Cache::default(),
            requests: VecDeque::new(),
            loading: None,
            windows: HashMap::new(),
            processes: HashMap::new(),
            app_images: VecDeque::new(),
        }
    }

    /// Blend the icon at a buffer-pixel origin. Returns false if pending or missing.
    pub fn paint(
        &mut self,
        canvas: &mut Canvas<'_>,
        app_id: &str,
        size: u32,
        scale: u32,
        (x, y): (i32, i32),
    ) -> bool {
        if let Some(icon) = self
            .windows
            .get(app_id)
            .and_then(|source| source.pixels.as_ref())
        {
            let extent = size.saturating_mul(scale).clamp(1, 512);
            icon.with_raster(extent, |pixels| {
                canvas.draw_premultiplied(pixels, extent as usize, extent as usize, x, y);
            });
            return true;
        }

        let Some(raster) = self.get(app_id, size, scale, true) else {
            return false;
        };

        let extent = raster.side as usize;
        canvas.draw_premultiplied(&raster.pixels, extent, extent, x, y);

        true
    }

    /// Paint a cached app icon at a changing size without creating new cache entries.
    /// ```ignore
    /// icons.paint_scaled(&mut canvas, "firefox", 32, bounds);
    /// ```
    pub fn paint_scaled(
        &mut self,
        canvas: &mut Canvas<'_>,
        app_id: &str,
        source_side: u32,
        bounds: stilra_raster::Rect,
    ) -> bool {
        let source_side = source_side.clamp(1, 512);
        let side = source_side as usize;

        if let Some(icon) = self
            .windows
            .get(app_id)
            .and_then(|source| source.pixels.as_ref())
        {
            icon.with_raster(source_side, |pixels| {
                canvas.blit_premultiplied(pixels, (side, side), bounds);
            });
            return true;
        }

        let Some(raster) = self.get(app_id, source_side, 1, true) else {
            return false;
        };

        let side = raster.side as usize;
        canvas.blit_premultiplied(&raster.pixels, (side, side), bounds);

        true
    }

    /// Paint a symbolic icon using its alpha as coverage for `ink`.
    ///
    /// ```ignore
    /// icons.paint_symbolic(&mut canvas, "network-wired-symbolic", 20, (0, 0), ink);
    /// ```
    pub fn paint_symbolic(
        &mut self,
        canvas: &mut Canvas<'_>,
        name: &str,
        size: u32,
        (x, y): (i32, i32),
        ink: stilra_raster::Color,
    ) -> bool {
        let Some(raster) = self.get(name, size, 1, true) else {
            return false;
        };

        let bounds = stilra_raster::Rect::new(x, y, raster.side, raster.side);
        canvas.draw_alpha(&raster.pixels, bounds, ink);

        true
    }

    /// Whether paint can draw this icon now. Only queue a miss on a new layout,
    /// never when remeasuring after a cache completion (which can evict other icons).
    pub fn ready(&mut self, app_id: &str, side: u32, request: bool) -> bool {
        if app_id.is_empty() {
            return false;
        }

        if self
            .windows
            .get(app_id)
            .is_some_and(|icon| icon.pixels.is_some())
        {
            return true;
        }

        self.get(app_id, side, 1, request).is_some()
    }

    fn get(&mut self, app_id: &str, size: u32, scale: u32, request: bool) -> Option<&Raster> {
        match self.cache.get(app_id, size, scale) {
            Lookup::Hit(raster) => return Some(raster),
            Lookup::Unknown if request => {}
            _ => return None,
        }

        let queued = self
            .requests
            .iter()
            .chain(self.loading.iter().map(|(key, _)| key))
            .any(|key| key.size == size && key.scale == scale && key.app_id == app_id);

        if !queued {
            self.requests.push_back(Key {
                app_id: app_id.to_owned(),
                size,
                scale,
            });
        }

        None
    }

    /// Loads `wanted` icons (app ID and physical side) now, before an app's first frame,
    /// until the queue drains or [`FIRST_FRAME_LIMIT_NS`] passes. Returns false on the
    /// limit, leaving the rest queued for idle loading.
    ///
    /// The queue also holds what other views asked for: `loaded` gets the app ID of each icon
    /// that is now cached, as [`Self::load_next`] would have returned it.
    ///
    /// ```
    /// let mut icons = stilra_icons_themes::Icons::default();
    /// assert!(icons.preload([("", 32)], |id| println!("{id} is cached")));
    /// ```
    pub fn preload<'a>(
        &mut self,
        wanted: impl IntoIterator<Item = (&'a str, u32)>,
        mut loaded: impl FnMut(String),
    ) -> bool {
        let start = stilra_sys::time::monotonic_ns();
        let mut missing = false;

        for (app_id, side) in wanted {
            missing |= !app_id.is_empty() && !self.ready(app_id, side, true);
        }

        while missing && self.has_pending() {
            if stilra_sys::time::monotonic_ns().saturating_sub(start) >= FIRST_FRAME_LIMIT_NS {
                return false;
            }

            if let Some(Some(app_id)) = self.load_next() {
                loaded(app_id);
            }
        }

        true
    }

    pub fn has_pending(&self) -> bool {
        !self.requests.is_empty() || self.loading.is_some()
    }

    /// Advances the oldest queued icon by one bounded step. `None` while it is unfinished;
    /// `Some` when it is cached, with its app ID if a raster was found.
    pub fn load_next(&mut self) -> Option<Option<String>> {
        // Reading the application list is a step of its own; theme indexes are read only
        // when the shared disk cache cannot answer.
        let Some(resolver) = self.resolver.as_mut() else {
            let requested: Vec<&str> = std::iter::once(self.theme.as_str())
                .chain(FALLBACK_THEMES)
                .collect();
            let applications: Box<dyn AppIcons> = match &self.catalog {
                Some(catalog) => Box::new(Arc::clone(catalog)),
                None => (self.desktop.applications)(),
            };
            self.resolver = Some(Resolver::build(&requested, applications));

            return None;
        };

        if self.loading.is_none() {
            let Some(key) = self.requests.pop_front() else {
                resolver.flush(false);
                return None;
            };
            let source = self.windows.get(&key.app_id);
            let load = resolver.start(
                &key.app_id,
                source.map(|source| source.name.as_str()),
                key.size,
                key.scale,
            );
            self.loading = Some((key, load));
        }

        let (key, load) = self.loading.as_mut()?;
        let image = self
            .windows
            .get(&key.app_id)
            .and_then(|source| self.processes.get(&source.pid))
            .and_then(|process| process.icon.as_deref());
        let mut budget = STEP_BUDGET;

        let raster = match resolver.advance(load, image, &mut budget) {
            resolver::LoadStep::Pending => return None,
            resolver::LoadStep::Missing => None,
            resolver::LoadStep::Decoded(raster) => Some(raster),
        };

        let (key, _) = self.loading.take()?;
        let loaded = raster.is_some().then(|| key.app_id.clone());

        if raster.is_none() {
            stilra_log::debug!("icon", app_id = key.app_id, "using fallback icon");
        }

        self.cache.insert(key, raster);
        if self.requests.is_empty() {
            resolver.flush(false);
        }

        Some(loaded)
    }

    pub fn retained_bytes(&self) -> usize {
        self.cache.retained_bytes()
    }

    pub fn entries(&self) -> usize {
        self.cache.len()
    }
}
