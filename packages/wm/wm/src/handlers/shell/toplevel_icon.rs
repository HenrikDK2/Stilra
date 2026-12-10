//! `xdg_toplevel_icon_v1`: per-toplevel icons, by theme name and/or pixels.
//!
//! Pixels are copied out of the client's shm buffers at `add_buffer`, so the
//! client may release them at once.

use crate::handlers::protocol_trace::ProtocolEvent;
use crate::handlers::*;
use crate::trace::Event;
use std::sync::{Arc, Mutex};
use wayland_protocols::xdg::toplevel_icon::v1::server::{
    xdg_toplevel_icon_manager_v1 as manager, xdg_toplevel_icon_v1 as icon,
};

/// Icon sizes advertised to clients: the panel draws 32 px icons at scale 1 and 2.
const PREFERRED_SIZES: [i32; 2] = [32, 64];

/// Largest accepted image side and image count per icon.
const MAX_SIDE: i32 = 512;
const MAX_IMAGES: usize = 8;

/// One square image: premultiplied ARGB8888 rows, `size * size` long.
pub struct IconImage {
    pub size: i32,
    pub scale: i32,
    pub pixels: Vec<u32>,
}

/// An icon as the client set it.
#[derive(Default)]
pub struct ToplevelIcon {
    pub name: Option<String>,
    pub images: Vec<IconImage>,
}

/// Icon under construction; frozen once a toplevel uses it.
#[derive(Default)]
pub struct IconDraft {
    icon: Arc<ToplevelIcon>,
    used: bool,
}

/// Icons per toplevel surface id.
#[derive(Default)]
pub struct ToplevelIcons {
    icons: Vec<(u32, Arc<ToplevelIcon>)>,
}

impl ToplevelIcons {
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
                let chosen = icon.and_then(|icon| {
                    let mut draft = icon.data::<Mutex<IconDraft>>()?.lock().ok()?;
                    draft.used = true;

                    Some(draft.icon.clone())
                });

                state.set_toplevel_icon(&toplevel, chosen);
            }
            _ => {}
        }
    }
);

requests!(
    icon::XdgToplevelIconV1,
    Mutex<IconDraft>,
    |_state, object, req, data, _init| {
        let Ok(mut draft) = data.lock() else {
            return;
        };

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
            icon::Request::SetName { icon_name } => icon.name = Some(icon_name),
            // Past the cap the buffer is not read at all.
            icon::Request::AddBuffer { .. } if icon.images.len() >= MAX_IMAGES => {}
            icon::Request::AddBuffer { buffer, scale } => match read_image(&buffer, scale) {
                Some(image) => icon.images.push(image),
                None => object.post_error(icon::Error::InvalidBuffer, "need a square shm buffer"),
            },
            _ => {}
        }
    }
);

/// Copy a square shm buffer's pixels.
fn read_image(buffer: &wl_buffer::WlBuffer, scale: i32) -> Option<IconImage> {
    let _tag = stilra_sys_profiling::heap_profile::Tag::new(
        stilra_sys_profiling::heap_profile::Subsystem::Icons,
    );

    let shm = buffer.data::<Buffer>()?;
    let size = shm.w;

    if shm.h != size || !(1..=MAX_SIDE).contains(&size) || shm.ten_bit {
        return None;
    }

    let row_bytes = size as usize * 4;
    let mut bytes = vec![0; row_bytes * size as usize];

    // The pool fd is a local file (checked at CreatePool); the kernel-mediated copy
    // cannot SIGBUS if the client truncates it.
    if !shm.map.copy_rows(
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

    let pixels = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| u32::from_le_bytes(*pixel) | opaque)
        .collect();

    Some(IconImage {
        size,
        scale: scale.max(1),
        pixels,
    })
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
            .find(|s| s.top.as_ref() == Some(toplevel))
            .map(|s| s.id)
        else {
            return;
        };

        self.toplevel_icons.remove(id);

        let event = ProtocolEvent::ToplevelIcon {
            surface: id,
            name: icon.as_ref().and_then(|icon| icon.name.clone()),
            sizes: icon
                .as_ref()
                .map(|icon| icon.images.iter().map(|image| image.size).collect())
                .unwrap_or_default(),
        };

        if let Some(icon) = icon {
            self.toplevel_icons.icons.push((id, icon));
        }

        self.trace.push(Event::Protocol(event));
        self.foreign.changed();
        self.panel.icons_dirty = true;
    }
}
