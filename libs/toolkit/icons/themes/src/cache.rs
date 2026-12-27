//! Bounded cache of scaled icon rasters, one entry per icon, size and scale.

use super::load::Raster;

/// Retained pixel bytes above which least recently used rasters are dropped.
const MAX_BYTES: usize = 4 << 20;
/// Entries, including icons known to be missing, above which old ones are dropped.
const MAX_ENTRIES: usize = 128;

/// What identifies a raster: application, logical size and output scale.
#[derive(Clone, PartialEq, Eq)]
pub struct Key {
    pub app_id: String,
    pub size: u32,
    pub scale: u32,
}

struct Entry {
    key: Key,
    /// `None` records that no icon was found, so the lookup is not repeated.
    raster: Option<Raster>,
    last_used: u64,
    missed: Option<std::time::Instant>,
}

#[derive(Default)]
pub struct Cache {
    entries: Vec<Entry>,
    bytes: usize,
    clock: u64,
}

pub enum Lookup<'a> {
    Hit(&'a Raster),
    Missing,
    Unknown,
}

impl Cache {
    pub fn remove(&mut self, app_id: &str) {
        self.entries.retain(|entry| {
            if entry.key.app_id != app_id {
                return true;
            }

            self.bytes -= entry.raster.as_ref().map_or(0, Raster::bytes);
            false
        });
    }

    pub fn get(&mut self, app_id: &str, size: u32, scale: u32) -> Lookup<'_> {
        self.clock += 1;
        let clock = self.clock;
        let found = self.entries.iter().position(|entry| {
            entry.key.size == size && entry.key.scale == scale && entry.key.app_id == app_id
        });

        match found {
            Some(index)
                if self.entries[index].missed.is_some_and(|time| {
                    stilra_sys::time::instant().duration_since(time) >= crate::MISS_TTL
                }) =>
            {
                self.entries.swap_remove(index);
                Lookup::Unknown
            }
            Some(index) => {
                let entry = &mut self.entries[index];
                entry.last_used = clock;

                entry.raster.as_ref().map_or(Lookup::Missing, Lookup::Hit)
            }
            None => Lookup::Unknown,
        }
    }

    pub fn insert(&mut self, key: Key, raster: Option<Raster>) {
        self.clock += 1;
        self.bytes += raster.as_ref().map_or(0, Raster::bytes);
        self.entries.push(Entry {
            key,
            missed: raster.is_none().then(stilra_sys::time::instant),
            raster,
            last_used: self.clock,
        });

        while (self.bytes > MAX_BYTES || self.entries.len() > MAX_ENTRIES) && self.entries.len() > 1
        {
            self.evict_oldest();
        }
    }

    fn evict_oldest(&mut self) {
        let Some(index) = self
            .entries
            .iter()
            .enumerate()
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(index, _)| index)
        else {
            return;
        };

        let entry = self.entries.swap_remove(index);
        self.bytes -= entry.raster.as_ref().map_or(0, Raster::bytes);
    }

    pub fn retained_bytes(&self) -> usize {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

#[test]
fn layout_only_reserves_space_for_a_ready_raster() {
    let mut icons = super::Icons::default();
    let key = |size| Key {
        app_id: "mail".into(),
        size,
        scale: 1,
    };

    assert!(!icons.ready("", 32, true));
    assert!(!icons.ready("mail", 32, false));
    assert!(!icons.has_pending());
    assert!(!icons.ready("mail", 32, true));
    assert!(!icons.ready("mail", 32, true));
    assert!(icons.requests.pop_front() == Some(key(32)));
    assert!(!icons.has_pending());

    icons.cache.insert(key(32), None);
    assert!(!icons.ready("mail", 32, true));
    assert!(!icons.has_pending());
    icons.cache.insert(
        key(48),
        Some(Raster {
            side: 48,
            pixels: vec![0; 48 * 48],
        }),
    );
    assert!(icons.ready("mail", 48, false));
    assert!(!icons.ready("mail", 32, false));

    let mut pixels = [0; 48 * 48];
    let mut canvas = stilra_raster::Canvas::new(&mut pixels, 48, 48, 48);
    assert!(icons.paint(&mut canvas, "mail", 48, 1, (0, 0)));
    assert!(!icons.paint(&mut canvas, "mail", 32, 1, (0, 0)));
    assert!(!icons.has_pending());
    assert!(!icons.paint(&mut canvas, "mail", 24, 1, (0, 0)));
    assert_eq!(icons.requests.len(), 1);
}
#[test]
fn scaled_paint_uses_effective_window_and_theme_dimensions() {
    use crate::{Icons, PixelIcon, WindowIcon};
    use stilra_raster::Canvas;
    let mut icons = Icons::default();
    let color = 0xff12_3456;
    icons.windows.insert(
        "window".into(),
        WindowIcon {
            pixels: PixelIcon::argb(1, 1, vec![color]),
            ..Default::default()
        },
    );
    icons.cache.insert(
        Key {
            app_id: "theme".into(),
            size: 512,
            scale: 1,
        },
        Some(Raster {
            side: 512,
            pixels: vec![color; 512 * 512],
        }),
    );
    for name in ["window", "theme"] {
        for side in [512, 513, u32::MAX] {
            let mut pixels = [0; 4];
            let mut canvas = Canvas::new(&mut pixels, 2, 2, 2);
            assert!(icons.paint_scaled(
                &mut canvas,
                name,
                side,
                stilra_raster::Rect::new(0, 0, 2, 2)
            ));
            assert_eq!(pixels, [color; 4]);
        }
    }
}
