//! `xdg_toplevel_icon_v1`: per-toplevel icons, by theme name and/or pixels.
//!
//! Pixels are copied out of the client's shm buffers at `add_buffer`, so the
//! client may release them at once.

use crate::handlers::protocol_trace::ProtocolEvent;
use crate::handlers::*;
use crate::trace::Event;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};
use wayland_protocols::xdg::toplevel_icon::v1::server::{
    xdg_toplevel_icon_manager_v1 as manager, xdg_toplevel_icon_v1 as icon,
};
use wayland_server::backend::ClientId;
use wm_buffer::shm::Buffer;

/// Icon sizes advertised to clients: the panel draws 32 px icons at scale 1 and 2.
const PREFERRED_SIZES: [i32; 2] = [32, 64];

/// Largest accepted image side, stored icon side, per-icon copy attempts, and per-client budget.
const MAX_SIDE: i32 = 512;
const MAX_STORED_SIDE: i32 = 64;
const MAX_COPY_ATTEMPTS: usize = 8;
const MAX_CLIENT_ICON_BYTES: usize = 1024 * 1024;

/// One square image: premultiplied ARGB8888 rows, `size * size` long.
pub struct IconImage {
    pub size: i32,
    pub scale: i32,
    pub pixels: Vec<u32>,
}

/// An icon as the client set it. Releases its pixel charge back to its client's
/// budget when the last `Arc<ToplevelIcon>` (both draft and toplevel) drops.
#[derive(Default)]
pub struct ToplevelIcon {
    pub name: Option<String>,
    pub images: Vec<IconImage>,
    budget: Option<Arc<AtomicUsize>>,
    charged_bytes: usize,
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
    icon: Arc<ToplevelIcon>,
    used: bool,
    skipped_image: bool,
    copy_attempts: usize,
}

/// Icons per toplevel surface id, plus per-client icon pixel byte counters.
#[derive(Default)]
pub struct ToplevelIcons {
    icons: Vec<(u32, Arc<ToplevelIcon>)>,
    client_bytes: HashMap<ClientId, Arc<AtomicUsize>>,
}

impl ToplevelIcons {
    fn client_budget(&mut self, client: ClientId) -> Arc<AtomicUsize> {
        self.client_bytes.retain(|_, counter| {
            Arc::strong_count(counter) > 1 || counter.load(Ordering::Relaxed) > 0
        });
        self.client_bytes
            .entry(client)
            .or_insert_with(|| Arc::new(AtomicUsize::new(0)))
            .clone()
    }

    fn remove(&mut self, surface: u32) -> bool {
        let Some(index) = self.icons.iter().position(|(id, _)| *id == surface) else {
            return false;
        };

        self.icons.swap_remove(index);

        true
    }

    pub(crate) fn forget(&mut self, surface: u32, trace: &mut crate::trace::Trace) {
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

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::XdgToplevelIconManagerV1, _>(1, ());
}

global!(manager::XdgToplevelIconManagerV1, |_state, object| {
    for size in PREFERRED_SIZES {
        object.icon_size(size);
    }

    object.done();
});

requests!(
    manager::XdgToplevelIconManagerV1,
    (),
    |state, _object, req, _data, init| {
        match req {
            manager::Request::CreateIcon { id } => {
                init.init(id, Mutex::new(IconDraft::default()));
            }
            manager::Request::SetIcon { toplevel, icon } => {
                let Some(icon) = icon else {
                    state.set_toplevel_icon(&toplevel, None);
                    return;
                };
                let Some(mut draft) = icon.data::<Mutex<IconDraft>>().and_then(|d| d.lock().ok())
                else {
                    return;
                };
                draft.used = true;

                // An unsupported-only update keeps the current icon. An explicitly
                // empty icon resets it, just like a null request.
                let empty = draft.icon.name.is_none() && draft.icon.images.is_empty();
                if empty && draft.skipped_image {
                    return;
                }

                let chosen = (!empty).then(|| draft.icon.clone());

                state.set_toplevel_icon(&toplevel, chosen);
            }
            _ => {}
        }
    }
);

impl Dispatch<icon::XdgToplevelIconV1, Mutex<IconDraft>> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        object: &icon::XdgToplevelIconV1,
        req: icon::Request,
        data: &Mutex<IconDraft>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Ok(mut guard) = data.lock() else {
            return;
        };
        let draft = &mut *guard;

        let changes = matches!(
            req,
            icon::Request::SetName { .. } | icon::Request::AddBuffer { .. }
        );

        if changes && draft.used {
            object.post_error(icon::Error::Immutable, "icon already in use");
            return;
        }

        // Unused drafts have no other owner, so the icon is still exclusive here.
        let Some(icon) = Arc::get_mut(&mut draft.icon) else {
            return;
        };

        match req {
            icon::Request::SetName { icon_name } => {
                icon.name = Some(wm_core::text::clamp(&icon_name).to_owned());
            }
            icon::Request::AddBuffer { buffer, scale } => {
                let Some(shm) = buffer.data::<Buffer>().filter(|shm| shm.w == shm.h) else {
                    object.post_error(icon::Error::InvalidBuffer, "need a square shm buffer");
                    return;
                };

                let budget = icon
                    .budget
                    .get_or_insert_with(|| state.shell.icons.client_budget(client.id()))
                    .clone();
                let current = budget.load(Ordering::Relaxed);
                let fits = usize::try_from(shm.w.min(MAX_STORED_SIDE))
                    .ok()
                    .and_then(|side| side.checked_mul(side)?.checked_mul(4))
                    .and_then(|need| current.checked_add(need))
                    .is_some_and(|total| total <= MAX_CLIENT_ICON_BYTES);

                // Only the backing and shape are protocol requirements. Resource
                // limits, unsupported formats and failed reads skip one variant.
                match fits
                    .then(|| read_image(shm, scale, &mut draft.copy_attempts))
                    .flatten()
                {
                    Some(image) => {
                        let used = image.pixels.len() * 4;
                        budget.fetch_add(used, Ordering::Relaxed);
                        icon.charged_bytes += used;
                        icon.images.push(image);
                    }
                    None => draft.skipped_image = true,
                }
            }
            _ => {}
        }
    }
}

/// Copy a square shm buffer's pixels, downscaling accepted variants larger than `MAX_STORED_SIDE`.
fn read_image(shm: &Buffer, scale: i32, attempts: &mut usize) -> Option<IconImage> {
    let _tag = stilra_sys_profiling::heap_profile::Tag::new(
        stilra_sys_profiling::heap_profile::Subsystem::Icons,
    );

    let size = shm.w;

    if !(1..=MAX_SIDE).contains(&size) || shm.ten_bit || *attempts >= MAX_COPY_ATTEMPTS {
        return None;
    }

    // Charge before allocating, even if a truncated pool makes the copy fail.
    *attempts += 1;
    let map = shm.read_mapping().ok()?;
    let row_bytes = size as usize * 4;
    let mut bytes = vec![0; row_bytes * size as usize];

    // The pool fd is a local file (checked at CreatePool); the kernel-mediated copy
    // cannot SIGBUS if the client truncates it.
    if !map.copy_rows(
        shm.offset,
        shm.stride,
        &mut bytes,
        row_bytes,
        row_bytes,
        size as usize,
    ) {
        return None;
    }

    let opaque = if shm.alpha { 0 } else { 0xff00_0000 };
    let stored = size.min(MAX_STORED_SIDE);
    let pixels = if stored < size {
        downscale_square(&bytes, size as usize, stored as usize, opaque)
    } else {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| u32::from_le_bytes(*pixel) | opaque)
            .collect()
    };

    Some(IconImage {
        size: stored,
        scale: scale.max(1),
        pixels,
    })
}

fn downscale_square(source: &[u8], src_side: usize, dst_side: usize, opaque: u32) -> Vec<u32> {
    let mut out = Vec::with_capacity(dst_side * dst_side);
    for dy in 0..dst_side {
        let y0 = dy * src_side / dst_side;
        let y1 = ((dy + 1) * src_side / dst_side).max(y0 + 1).min(src_side);
        for dx in 0..dst_side {
            let x0 = dx * src_side / dst_side;
            let x1 = ((dx + 1) * src_side / dst_side).max(x0 + 1).min(src_side);
            let mut sum = [0u32; 4];
            let mut count = 0u32;
            for y in y0..y1 {
                for x in x0..x1 {
                    let off = (y * src_side + x) * 4;
                    for (acc, &byte) in sum.iter_mut().zip(&source[off..off + 4]) {
                        *acc += u32::from(byte);
                    }
                    count += 1;
                }
            }
            let pixel = sum.map(|channel| (channel / count) as u8);
            out.push(u32::from_le_bytes(pixel) | opaque);
        }
    }
    out
}

impl State {
    fn set_toplevel_icon(
        &mut self,
        toplevel: &xdg_toplevel::XdgToplevel,
        icon: Option<Arc<ToplevelIcon>>,
    ) {
        let surfaces = &self.surfaces;
        let Some(id) = surfaces
            .iter()
            .find(|s| s.window.toplevel.as_ref() == Some(toplevel))
            .map(|s| s.id)
        else {
            return;
        };

        self.shell.icons.remove(id);

        let event = ProtocolEvent::ToplevelIcon {
            surface: id,
            name: icon.as_ref().and_then(|icon| icon.name.clone()),
            sizes: icon
                .as_ref()
                .map(|icon| icon.images.iter().map(|image| image.size).collect())
                .unwrap_or_default(),
        };

        if let Some(icon) = icon {
            self.shell.icons.icons.push((id, icon));
        }

        self.trace.push(Event::Protocol(event));
        self.shell.foreign.changed();
        self.panel.icons_dirty = true;
    }
}
