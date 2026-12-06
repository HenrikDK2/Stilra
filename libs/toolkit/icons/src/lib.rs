//! App icons from freedesktop icon themes, shared by every component that shows them.
//!
//! Drawing only reads the cache. A miss queues a request; the caller advances the oldest
//! queued icon by one bounded step per idle turn (no threads, no blocking IO on the draw
//! path, no long stalls) and then repaints what shows it.

#![forbid(unsafe_code)]

mod cache;
mod dirs;
mod file_symbols;
mod index;
mod load;
mod lookup;
mod pixel_icon;
mod resolver;
mod root;
mod theme;
mod theme_cache;

use cache::{Cache, Key, Lookup};
use load::Raster;
use resolver::{Load, Resolver};
use std::collections::VecDeque;
use stilra_raster::Canvas;

pub use file_symbols::FileSymbols;
pub use pixel_icon::PixelIcon;

/// Theme used when the config names none; its fallbacks follow.
pub const DEFAULT_THEME: &str = "Papirus-Dark";
const FALLBACK_THEMES: [&str; 1] = ["Papirus"];
/// Roughly this many `stat`s run in one `load_next` step, about 0.15 ms.
const STEP_BUDGET: u32 = 100;

/// Retained icon theme cache with deferred loading.
///
/// ```
/// use stilra_icons::Icons;
/// use stilra_raster::Canvas;
///
/// let mut icons = Icons::default();
/// let mut pixels = [0; 32 * 32];
/// let mut canvas = Canvas::new(&mut pixels, 32, 32, 32);
/// let ready = icons.paint(&mut canvas, "firefox", 32, 1, (0, 0));
/// ```
pub struct Icons {
    theme: String,
    /// Built when the first icon is loaded, never during startup or paint.
    resolver: Option<Resolver>,
    cache: Cache,
    requests: VecDeque<Key>,
    /// The request being loaded, which a few steps may span.
    loading: Option<(Key, Load)>,
}

impl Default for Icons {
    fn default() -> Self {
        Self::new(DEFAULT_THEME)
    }
}

impl Icons {
    pub fn new(theme: &str) -> Self {
        Self {
            theme: theme.to_owned(),
            resolver: None,
            cache: Cache::default(),
            requests: VecDeque::new(),
            loading: None,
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
        let Some(raster) = self.get(app_id, size, scale) else {
            return false;
        };

        let extent = raster.side as usize;
        canvas.draw_premultiplied(&raster.pixels, extent, extent, x, y);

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
        let Some(raster) = self.get(name, size, 1) else {
            return false;
        };

        let bounds = stilra_raster::Rect::new(x, y, raster.side, raster.side);
        canvas.draw_alpha(&raster.pixels, bounds, ink);

        true
    }

    fn get(&mut self, app_id: &str, size: u32, scale: u32) -> Option<&Raster> {
        // Looked up twice so the miss path can borrow `self` mutably.
        match self.cache.get(app_id, size, scale) {
            Lookup::Hit(_) => {}
            Lookup::Missing => return None,
            Lookup::Unknown => {
                self.request(app_id, size, scale);

                return None;
            }
        }

        match self.cache.get(app_id, size, scale) {
            Lookup::Hit(raster) => Some(raster),
            _ => None,
        }
    }

    fn request(&mut self, app_id: &str, size: u32, scale: u32) {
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
    }

    pub fn has_pending(&self) -> bool {
        !self.requests.is_empty() || self.loading.is_some()
    }

    /// Advances the oldest queued icon by one bounded step. `None` while it is unfinished;
    /// `Some` when it is cached, with its app ID if a raster was found.
    pub fn load_next(&mut self) -> Option<Option<String>> {
        // Reading the theme indexes and application list is a step of its own.
        let Some(resolver) = self.resolver.as_mut() else {
            let requested: Vec<&str> = std::iter::once(self.theme.as_str())
                .chain(FALLBACK_THEMES)
                .collect();
            self.resolver = Some(Resolver::build(&requested));

            return None;
        };

        if self.loading.is_none() {
            let key = self.requests.pop_front()?;
            let load = resolver.start(&key.app_id, key.size, key.scale);
            self.loading = Some((key, load));
        }

        let (_, load) = self.loading.as_mut()?;
        let mut budget = STEP_BUDGET;
        let raster = resolver.advance(load, &mut budget)?;
        let (key, _) = self.loading.take()?;
        let loaded = raster.is_some().then(|| key.app_id.clone());

        if raster.is_none() {
            stilra_log::debug!("icon", app_id = key.app_id, "using fallback icon");
        }

        self.cache.insert(key, raster);

        Some(loaded)
    }

    pub fn retained_bytes(&self) -> usize {
        self.cache.retained_bytes()
    }

    pub fn entries(&self) -> usize {
        self.cache.len()
    }
}
