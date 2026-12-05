//! One layer-shell overlay surface with a single shm buffer.
use std::os::fd::AsFd;
use wayland_client::{
    QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_output::WlOutput,
        wl_shm::{Format, WlShm},
        wl_surface::WlSurface,
    },
};

use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

use stilra_sys::memory::OutputMemory;
use stilra_wlclient::{Scale, Scaling, Size, SurfaceScale};

use super::session::State;

/// Which overlay a surface, buffer or input event belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Picker,
    Region,
    Color,
    Consent,
    Bind,
}

struct Slot {
    buffer: WlBuffer,
    memory: OutputMemory,
    width: i32,
    height: i32,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

pub struct Surface {
    pub kind: Kind,
    pub surface: WlSurface,
    role: ZwlrLayerSurfaceV1,
    scale: SurfaceScale,
    /// Logical size from the last configure; zero until mapped.
    pub size: (i32, i32),
    slot: Option<Slot>,
    /// The compositor still reads the buffer.
    busy: bool,
    /// A paint arrived while busy; paint again on release.
    pub stale: bool,
}

impl Surface {
    /// Full-output overlay with exclusive keyboard focus.
    pub fn new(
        kind: Kind,
        compositor: &WlCompositor,
        shell: &ZwlrLayerShellV1,
        output: Option<&WlOutput>,
        scaling: &Scaling,
        queue: &QueueHandle<State>,
    ) -> Self {
        let surface = compositor.create_surface(queue, kind);
        let scale = SurfaceScale::new(scaling, &surface, queue, kind);
        let role = shell.get_layer_surface(
            &surface,
            output,
            Layer::Overlay,
            "wm-share".into(),
            queue,
            kind,
        );

        role.set_anchor(Anchor::Left | Anchor::Right | Anchor::Top | Anchor::Bottom);
        role.set_exclusive_zone(-1);
        role.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        surface.commit();

        Self {
            kind,
            surface,
            role,
            scale,
            size: (0, 0),
            slot: None,
            busy: false,
            stale: false,
        }
    }

    pub fn configure(&mut self, width: i32, height: i32, serial: u32) {
        self.size = (width, height);
        self.role.ack_configure(serial);
    }

    pub fn mapped(&self) -> bool {
        self.size.0 > 0 && self.size.1 > 0
    }

    pub fn released(&mut self) -> bool {
        self.busy = false;

        std::mem::take(&mut self.stale)
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Scale the overlay is drawn at.
    pub fn scale(&self) -> Scale {
        self.scale.scale()
    }

    /// Buffer size in pixels at the current scale.
    fn buffer_size(&self) -> (i32, i32) {
        let scale = self.scale();

        (scale.physical(self.size.0), scale.physical(self.size.1))
    }

    pub fn preferred_buffer_scale(&self, factor: i32) -> bool {
        let before = self.scale();
        self.scale.set_fallback(Scale::from_integer(factor.max(1)));

        self.scale() != before
    }

    /// Pixels a frame for this surface holds.
    pub fn pixel_count(&self) -> usize {
        let (width, height) = self.buffer_size();

        width.max(0) as usize * height.max(0) as usize
    }

    /// Copies `pixels` (premultiplied ARGB, `pixel_count` of them) into the buffer and commits.
    pub fn present(&mut self, pixels: &[u32], shm: &WlShm, queue: &QueueHandle<State>) {
        let (width, height) = self.buffer_size();

        if self
            .slot
            .as_ref()
            .is_none_or(|slot| (slot.width, slot.height) != (width, height))
        {
            let bytes = width as usize * height as usize * 4;
            let Ok((memory, file)) = OutputMemory::wayland_pool(bytes) else {
                return;
            };

            let pool = shm.create_pool(file.as_fd(), bytes as i32, queue, ());
            let buffer = pool.create_buffer(
                0,
                width,
                height,
                width * 4,
                Format::Argb8888,
                queue,
                self.kind,
            );

            pool.destroy();
            self.slot = Some(Slot {
                buffer,
                memory,
                width,
                height,
            });
        }

        let Some(slot) = &mut self.slot else {
            return;
        };

        slot.memory.copy_pixels(0, pixels);
        self.scale.place(
            &self.surface,
            Size::new(self.size.0 as u32, self.size.1 as u32),
        );
        self.surface.attach(Some(&slot.buffer), 0, 0);
        self.surface.damage_buffer(0, 0, width, height);
        self.surface.commit();
        self.busy = true;
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.role.destroy();
        self.surface.destroy();
    }
}
