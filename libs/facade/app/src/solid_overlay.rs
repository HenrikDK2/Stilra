//! A bounded SHM image surrounded by synchronized single-pixel subsurfaces.
use crate::{OutputMemory, named::RegionBackdrop, wl::*};
use pixel::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1;
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};

use stilra_ui::Rect;
use wayland_client::{
    Dispatch, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_region::WlRegion,
        wl_registry::WlRegistry,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface,
        wl_surface::WlSurface,
    },
};

use wayland_protocols::wp::{
    single_pixel_buffer::v1::client as pixel,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

mod piece;

use piece::{Child, Piece};

/// Optional globals for a view with a solid backdrop. Missing protocols leave
/// the view on the normal single-buffer path.
/// ```ignore
/// let protocols = SolidProtocols::bind(&globals, &queue);
/// let view = view.with_solid_backdrop(&protocols, &compositor, 0x66000000, &queue);
/// ```
#[derive(Default)]
pub struct SolidProtocols {
    subcompositor: Option<WlSubcompositor>,
    pixels: Option<WpSinglePixelBufferManagerV1>,
    viewporter: Option<WpViewporter>,
    cache: Option<Rc<BufferCache>>,
}

impl SolidProtocols {
    pub fn bind<D>(globals: &Globals, queue: &QueueHandle<D>) -> Self
    where
        D: Dispatch<WlSubcompositor, ()>
            + Dispatch<WpSinglePixelBufferManagerV1, ()>
            + Dispatch<WpViewporter, ()>
            + 'static,
    {
        Self {
            subcompositor: globals.try_bind(queue, 1),
            pixels: globals.try_bind(queue, 1),
            viewporter: globals.try_bind(queue, 1),
            cache: None,
        }
    }

    /// Keep one released SHM buffer between views on the same event queue.
    /// Use the retention deadline to drop idle storage even if no view reopens.
    pub fn retain_released_buffer(&mut self, max_bytes: usize, idle: Duration) {
        self.cache = Some(Rc::new(BufferCache {
            max_bytes,
            idle,
            canvas: RefCell::new(None),
        }));
    }

    /// When the cached buffer should be released, if one is retained.
    pub fn retained_buffer_deadline(&self) -> Option<Instant> {
        self.cache
            .as_ref()?
            .canvas
            .borrow()
            .as_ref()
            .map(|(at, _)| *at)
    }

    /// Drop the cached buffer and queue its Wayland destroy request.
    pub fn release_retained_buffer(&self) {
        if let Some(cache) = &self.cache {
            cache.canvas.take();
        }
    }

    /// Handle globals when the caller uses its own registry dispatch.
    pub fn announced<D>(
        &mut self,
        registry: &WlRegistry,
        name: u32,
        interface: &str,
        queue: &QueueHandle<D>,
    ) where
        D: Dispatch<WlSubcompositor, ()> + Dispatch<WpSinglePixelBufferManagerV1, ()> + 'static,
    {
        match interface {
            "wl_subcompositor" => self.subcompositor = Some(registry.bind(name, 1, queue, ())),
            "wp_single_pixel_buffer_manager_v1" => {
                self.pixels = Some(registry.bind(name, 1, queue, ()))
            }
            _ => {}
        }
    }

    pub fn set_viewporter(&mut self, viewporter: WpViewporter) {
        self.viewporter = Some(viewporter);
    }

    pub(crate) fn viewporter(&self) -> Option<&WpViewporter> {
        self.viewporter.as_ref()
    }

    pub(crate) fn create<D>(
        &self,
        compositor: &WlCompositor,
        root: &WlSurface,
        color: u32,
        queue: &QueueHandle<D>,
    ) -> Option<SolidOverlay>
    where
        D: Dispatch<WlBuffer, ()>
            + Dispatch<WlRegion, ()>
            + Dispatch<WlSubsurface, ()>
            + Dispatch<WlSurface, ()>
            + Dispatch<WpViewport, ()>
            + 'static,
    {
        let manager = self.pixels.as_ref()?;
        let subcompositor = self.subcompositor.as_ref()?;
        let viewporter = self.viewporter.as_ref()?;
        let input = compositor.create_region(queue, ());

        let child = || {
            let surface = compositor.create_surface(queue, ());
            surface.set_input_region(Some(&input));
            let role = subcompositor.get_subsurface(&surface, root, queue, ());

            Child { role, surface }
        };

        let content = child();
        let pieces = std::array::from_fn(|_| {
            let child = child();
            let viewport = viewporter.get_viewport(&child.surface, queue, ());
            Piece {
                child,
                viewport,
                rect: None,
            }
        });
        input.destroy();

        let [alpha, red, green, blue] = color
            .to_be_bytes()
            .map(|value| u32::from(value) * 0x0101_0101);

        Some(SolidOverlay {
            content,
            pieces,
            canvas: self
                .cache
                .as_ref()
                .and_then(|cache| cache.canvas.take())
                .filter(|(at, _)| *at > Instant::now())
                .map(|(_, canvas)| canvas)
                .unwrap_or_else(new_canvas),
            cache: self.cache.as_ref().map_or_else(Weak::new, Rc::downgrade),
            bytes: 0,
            blank: manager.create_u32_rgba_buffer(0, 0, 0, 0, queue, ()),
            background: manager.create_u32_rgba_buffer(red, green, blue, alpha, queue, ()),
            color,
            committed: None,
        })
    }
}

struct BufferCache {
    max_bytes: usize,
    idle: Duration,
    canvas: RefCell<Option<(Instant, BufferedSurface)>>,
}

fn new_canvas() -> BufferedSurface {
    BufferedSurface::builder()
        .format(Format::Argb8888)
        .slots(1)
        .build()
}

/// Dispatch objects used by `SolidProtocols`. Pair with `delegate_core!` and
/// `delegate_scaling!`.
#[macro_export]
macro_rules! delegate_solid_overlay {
    ($app:ty) => {
        $crate::wl::wayland_client::delegate_noop!($app: ignore
            $crate::wl::wayland_client::protocol::wl_buffer::WlBuffer);
        $crate::wl::wayland_client::delegate_noop!($app: ignore
            $crate::wl::wayland_client::protocol::wl_subcompositor::WlSubcompositor);
        $crate::wl::wayland_client::delegate_noop!($app: ignore
            $crate::wl::wayland_client::protocol::wl_subsurface::WlSubsurface);
        $crate::wl::wayland_client::delegate_noop!($app: ignore
            $crate::wl::wayland_protocols::wp::single_pixel_buffer::v1::client
                ::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1);
    };
}

pub(crate) struct SolidOverlay {
    content: Child,
    pieces: [Piece; 4],
    canvas: BufferedSurface,
    cache: Weak<BufferCache>,
    bytes: usize,
    blank: WlBuffer,
    background: WlBuffer,
    color: u32,
    committed: Option<(Size, Rect)>,
}

impl SolidOverlay {
    pub(crate) fn content_surface(&self) -> &WlSurface {
        &self.content.surface
    }

    pub(crate) fn supports(&self, logical: Size, scale: Scale, backdrop: RegionBackdrop) -> bool {
        let output = Rect::new(0, 0, logical.width as i32, logical.height as i32);

        backdrop.color == self.color
            && !backdrop.region.is_empty()
            && backdrop.region.intersection(output) == backdrop.region
            && scale == Scale::from_integer(scale.ceil())
    }

    pub(crate) fn available(&self) -> bool {
        self.canvas.available()
    }

    pub(crate) fn paint<D>(
        &mut self,
        (logical, region, damage): (Size, Rect, Option<Rect>),
        scale: Scale,
        shm: &WlShm,
        queue: &QueueHandle<D>,
        draw: impl FnOnce(Size, &mut OutputMemory),
    ) -> Result<bool, Error>
    where
        D: Dispatch<WlShmPool, ()>
            + Dispatch<WlBuffer, Arc<BufferData>>
            + Dispatch<wayland_client::protocol::wl_callback::WlCallback, FrameTicket>
            + 'static,
    {
        let size = Size::new(region.width as u32, region.height as u32);
        self.canvas.set_integer_scale(scale.ceil());
        let Some(mut slot) = self
            .canvas
            .acquire(&self.content.surface, size, shm, queue)?
        else {
            return Ok(false);
        };
        let size = slot.size();
        self.bytes = size.area() * size_of::<u32>();
        draw(size, slot.pixels().0);

        if self.committed.map(|(_, rect)| (rect.x, rect.y)) != Some((region.x, region.y)) {
            self.content.role.set_position(region.x, region.y);
        }

        let damage = damage.map_or(SurfaceDamage::Full, |rect| {
            let local = Rect {
                x: rect.x - region.x,
                y: rect.y - region.y,
                ..rect
            };

            crate::named::buffer_damage(local, Scale::from_integer(scale.ceil()))
        });
        slot.present(damage);

        let width = logical.width as i32;
        let height = logical.height as i32;

        for (piece, rect) in self.pieces.iter_mut().zip([
            Rect::new(0, 0, width, region.y),
            Rect::new(0, region.bottom(), width, height - region.bottom()),
            Rect::new(0, region.y, region.x, region.height),
            Rect::new(
                region.right(),
                region.y,
                width - region.right(),
                region.height,
            ),
        ]) {
            piece.place(rect, &self.background);
        }

        Ok(true)
    }

    pub(crate) fn commit(
        &mut self,
        root: &WlSurface,
        logical: Size,
        region: Rect,
        place: impl FnOnce(),
    ) {
        if self.committed.map(|(size, _)| size) != Some(logical) {
            place();
            root.attach(Some(&self.blank), 0, 0);
            root.damage(0, 0, logical.width as i32, logical.height as i32);
        }

        root.commit();
        self.committed = Some((logical, region));
    }

    pub(crate) fn detach(&mut self) {
        if self.committed.take().is_none() {
            return;
        }

        self.content.surface.attach(None, 0, 0);
        self.content.surface.commit();

        for piece in &mut self.pieces {
            piece.place(Rect::new(0, 0, 0, 0), &self.background);
        }
    }
}

impl Drop for SolidOverlay {
    fn drop(&mut self) {
        self.blank.destroy();
        self.background.destroy();

        if let Some(cache) = self.cache.upgrade()
            && self.bytes > 0
            && self.bytes <= cache.max_bytes
            && self.canvas.available()
        {
            cache.canvas.replace(Some((
                Instant::now() + cache.idle,
                std::mem::replace(&mut self.canvas, new_canvas()),
            )));
        }
    }
}
