//! App icons from freedesktop icon themes, shared by every component that shows them.
//!
//! Drawing only reads the cache. A miss queues a request; the caller loads one queued
//! icon per idle turn (no threads, no blocking IO on the draw path) and then repaints
//! what shows it. Rasters are premultiplied ARGB, ready for `Canvas::draw_premultiplied`.

#![forbid(unsafe_code)]

mod cache;
mod desktop;
mod dirs;
mod ini;
mod load;
mod lookup;
mod resolver;
mod theme;

use cache::{Cache, Key, Lookup};
pub use load::Raster;
use resolver::Resolver;

/// Theme used when the config names none; its fallbacks follow.
pub const DEFAULT_THEME: &str = "Papirus-Dark";
const FALLBACK_THEMES: [&str; 1] = ["Papirus"];

pub struct Icons {
    theme: String,
    /// Built when the first icon is loaded, never during startup or paint.
    resolver: Option<Resolver>,
    cache: Cache,
    requests: Vec<Key>,
}

impl Icons {
    pub fn new(theme: &str) -> Self {
        Self {
            theme: theme.to_owned(),
            resolver: None,
            cache: Cache::default(),
            requests: Vec::new(),
        }
    }

    /// The cached raster, or `None` while loading or when the app has no icon.
    pub fn get(&mut self, app_id: &str, size: u32, scale: u32) -> Option<&Raster> {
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
            .any(|key| key.size == size && key.scale == scale && key.app_id == app_id);

        if !queued {
            self.requests.push(Key {
                app_id: app_id.to_owned(),
                size,
                scale,
            });
        }
    }

    pub fn has_pending(&self) -> bool {
        !self.requests.is_empty()
    }

    /// Loads the oldest queued icon. Returns its app ID when a raster is now cached.
    pub fn load_next(&mut self) -> Option<String> {
        if self.requests.is_empty() {
            return None;
        }

        let key = self.requests.remove(0);
        let theme = self.theme.as_str();
        let resolver = self.resolver.get_or_insert_with(|| {
            let requested: Vec<&str> = std::iter::once(theme).chain(FALLBACK_THEMES).collect();

            Resolver::build(&requested)
        });

        let raster = resolver.raster(&key.app_id, key.size, key.scale);
        let loaded = raster.is_some().then(|| key.app_id.clone());
        self.cache.insert(key, raster);

        loaded
    }

    pub fn retained_bytes(&self) -> usize {
        self.cache.retained_bytes()
    }

    pub fn entries(&self) -> usize {
        self.cache.len()
    }
}
