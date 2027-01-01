//! Per-toplevel icons as clients set them: the stored images and each client's pixel budget.

mod pixels;

pub use pixels::read;

use std::{
    collections::HashMap,
    fs::File,
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use wayland_server::backend::ClientId;
use wm_trace_model::{Event, Trace, protocol::ProtocolEvent};

/// Stored icon side and per-client budget.
pub const MAX_STORED_SIDE: i32 = 64;
pub const MAX_CLIENT_ICON_BYTES: usize = 1024 * 1024;

/// One square image: premultiplied ARGB8888 rows, `size * size` long.
pub struct IconImage {
    pub size: i32,
    /// Side of the client's buffer, larger than `size` when it was shrunk for storage.
    pub buffer_size: i32,
    pub scale: i32,
    pub pixels: Vec<u32>,
}

/// An icon as the client set it. Releases its pixel charge back to its client's
/// budget when the last `Arc<ToplevelIcon>` (both draft and toplevel) drops.
#[derive(Default)]
pub struct ToplevelIcon {
    pub name: Option<String>,
    pub images: Vec<IconImage>,
    pub budget: Option<Arc<AtomicUsize>>,
    pub charged_bytes: usize,
}

impl ToplevelIcon {
    /// Adds a charged image; it replaces the one of the same buffer size and scale.
    pub fn add(&mut self, image: IconImage) {
        let same =
            |old: &IconImage| (old.buffer_size, old.scale) == (image.buffer_size, image.scale);

        let Some(old) = self.images.iter().position(same) else {
            self.images.push(image);
            return;
        };

        let replaced = std::mem::replace(&mut self.images[old], image);
        let freed = replaced.pixels.len() * 4;
        self.charged_bytes -= freed;

        if let Some(budget) = &self.budget {
            budget.fetch_sub(freed, Ordering::Relaxed);
        }
    }
}

impl Drop for ToplevelIcon {
    fn drop(&mut self) {
        if let Some(budget) = &self.budget {
            budget.fetch_sub(self.charged_bytes, Ordering::Relaxed);
        }
    }
}

/// Icon under construction; frozen once a toplevel uses it.
#[derive(Default)]
pub struct IconDraft {
    pub icon: Arc<ToplevelIcon>,
    pub used: bool,
    pub skipped_image: bool,
    pub copy_attempts: usize,
}

/// Icons per toplevel surface id, plus per-client icon pixel byte counters.
#[derive(Default)]
pub struct ToplevelIcons {
    pub icons: Vec<(u32, Arc<ToplevelIcon>)>,
    pub client_bytes: HashMap<ClientId, Arc<AtomicUsize>>,
}

impl ToplevelIcons {
    pub fn client_budget(&mut self, client: ClientId) -> Arc<AtomicUsize> {
        self.client_bytes.retain(|_, counter| {
            Arc::strong_count(counter) > 1 || counter.load(Ordering::Relaxed) > 0
        });
        self.client_bytes
            .entry(client)
            .or_insert_with(|| Arc::new(AtomicUsize::new(0)))
            .clone()
    }

    pub fn remove(&mut self, surface: u32) -> bool {
        let Some(index) = self.icons.iter().position(|(id, _)| *id == surface) else {
            return false;
        };

        self.icons.swap_remove(index);

        true
    }

    pub fn forget(&mut self, surface: u32, trace: &mut Trace) {
        if self.remove(surface) {
            trace.push(Event::Protocol(ProtocolEvent::ToplevelIcon {
                surface,
                name: None,
                sizes: Vec::new(),
            }));
        }
    }
}

impl ToplevelIcons {
    /// Pixel bytes of every client-set toplevel icon, for the memory gauges.
    pub fn retained_bytes(&self) -> usize {
        self.icons
            .iter()
            .flat_map(|(_, icon)| &icon.images)
            .map(|image| image.pixels.capacity() * 4)
            .sum()
    }

    pub fn get(&self, surface: u32) -> Option<&Arc<ToplevelIcon>> {
        self.icons
            .iter()
            .find(|(id, _)| *id == surface)
            .map(|(_, icon)| icon)
    }
}

/// The stored image closest to the panel's size, as a sealed file and its side.
pub fn pixel_file(icon: &ToplevelIcon) -> Option<(u32, File)> {
    let image = icon
        .images
        .iter()
        .min_by_key(|image| (image.size.abs_diff(64), image.scale.abs_diff(2)))?;
    let mut file = stilra_sys::memory::anonymous_file().ok()?;
    let bytes: Vec<_> = image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_ne_bytes())
        .collect();
    file.write_all(&bytes).ok()?;
    stilra_sys::memory::seal(&file).ok()?;

    Some((image.size as u32, file))
}
