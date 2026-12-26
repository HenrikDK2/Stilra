//! Fractional surface scale: `wp_fractional_scale_v1` with `wp_viewporter`.
//!
//! A surface at scale 1.5 and logical size 100x40 carries a 150x60 buffer; the viewport
//! destination tells the compositor the logical size. Apps paint at the physical size
//! ([`SurfaceScale::physical`]) and keep layout, hit testing and regions in logical pixels.
//!
//! Without the two protocols the surface falls back to an integer buffer scale taken from
//! [`SurfaceScale::set_fallback`] (the app feeds it the output's `wl_output` scale).
//!
//! ```no_run
//! use stilra_wlclient::scale::{Scale, ScaleHandler, Scaling, SurfaceScale};
//! use stilra_wlclient::{Size, Source};
//!
//! struct App;
//!
//! impl ScaleHandler for App {
//!     type Key = u32;
//!
//!     /// Re-layout and repaint surface `key` at the new scale.
//!     fn scale_changed(&mut self, key: u32, scale: Scale) {}
//! }
//!
//! stilra_wlclient::delegate_core!(App);
//! stilra_wlclient::delegate_registry!(App);
//! stilra_wlclient::delegate_scaling!(App);
//!
//! # fn main() -> Result<(), stilra_wlclient::Error> {
//! let (source, globals) = Source::<App>::connect()?;
//! let queue = source.handle();
//! let compositor: stilra_wlclient::wayland_client::protocol::wl_compositor::WlCompositor =
//!     globals.bind(&queue, 4)?;
//! let scaling = Scaling::bind(&globals, &queue);
//! let surface = compositor.create_surface(&queue, ());
//! let scale = SurfaceScale::new(&scaling, &surface, &queue, 7);
//!
//! let logical = Size::new(200, 40);
//! let buffer = scale.physical(logical);
//! // ... draw a `buffer` sized frame, attach it, then:
//! scale.place(&surface, logical);
//! surface.commit();
//! # Ok(())
//! # }
//! ```

use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, protocol::wl_surface::WlSurface};

use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::{self, WpFractionalScaleManagerV1},
        wp_fractional_scale_v1::{self, WpFractionalScaleV1},
    },
    viewporter::client::{
        wp_viewport::{self, WpViewport},
        wp_viewporter::{self, WpViewporter},
    },
};

use crate::{Globals, Size};

pub use stilra_scale::Scale;

/// Surface version that has `set_buffer_scale`.
const SURFACE_VERSION_BUFFER_SCALE: u32 = 3;

/// The scale protocols the compositor offers; either may be absent.
#[derive(Clone, Default)]
pub struct Scaling {
    fractional: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
}

impl Scaling {
    /// Bind what the compositor advertises. Never fails: absent protocols
    /// leave surfaces on the integer fallback.
    pub fn bind<D>(globals: &Globals, queue: &QueueHandle<D>) -> Self
    where
        D: Dispatch<WpFractionalScaleManagerV1, ()> + Dispatch<WpViewporter, ()> + 'static,
    {
        Self {
            fractional: globals.try_bind(queue, 1),
            viewporter: globals.try_bind(queue, 1),
        }
    }

    /// Keep a manager the app bound itself from the registry.
    pub fn set_fractional_manager(&mut self, manager: WpFractionalScaleManagerV1) {
        self.fractional = Some(manager);
    }

    /// Keep a `wp_viewporter` the app bound itself from the registry.
    pub fn set_viewporter(&mut self, viewporter: WpViewporter) {
        self.viewporter = Some(viewporter);
    }

    /// Both protocols are present: surfaces render at the exact fractional scale.
    pub fn is_fractional(&self) -> bool {
        self.fractional.is_some() && self.viewporter.is_some()
    }
}

/// App side of scale changes.
pub trait ScaleHandler: Sized + 'static {
    /// Tells the app's surfaces apart, for example an output id.
    type Key: Copy + Send + Sync + 'static;

    /// The compositor prefers a new scale for surface `key`. Repaint at
    /// [`SurfaceScale::physical`] and call [`SurfaceScale::place`] before the commit.
    fn scale_changed(&mut self, key: Self::Key, scale: Scale);
}

/// Scale numerators shared by a [`SurfaceScale`] and its event handler.
///
/// User data of the fractional-scale object; allocated once. Named only by
/// `delegate_scaling!`.
#[doc(hidden)]
pub struct ScaleData<K> {
    key: K,
    state: Arc<ScaleState>,
}

/// Zero means not reported.
#[derive(Default)]
struct ScaleState {
    preferred: AtomicU32,
    fallback: AtomicU32,
}

/// Scale of one surface: the compositor's preferred scale, the viewport and the
/// buffer scale fallback. Destroys its protocol objects on drop.
pub struct SurfaceScale {
    state: Arc<ScaleState>,
    fractional: Option<WpFractionalScaleV1>,
    viewport: Option<WpViewport>,
    ceil_buffer: bool,
}

impl SurfaceScale {
    /// Track the preferred scale of `surface`; events carry `key`.
    pub fn new<D>(
        scaling: &Scaling,
        surface: &WlSurface,
        queue: &QueueHandle<D>,
        key: D::Key,
    ) -> Self
    where
        D: ScaleHandler
            + Dispatch<WpFractionalScaleV1, ScaleData<D::Key>>
            + Dispatch<WpViewport, ()>,
    {
        let state = Arc::new(ScaleState::default());

        let (fractional, viewport) = match (&scaling.fractional, &scaling.viewporter) {
            (Some(manager), Some(viewporter)) => {
                let data = ScaleData {
                    key,
                    state: state.clone(),
                };

                (
                    Some(manager.get_fractional_scale(surface, queue, data)),
                    Some(viewporter.get_viewport(surface, queue, ())),
                )
            }
            _ => (None, None),
        };

        Self {
            state,
            fractional,
            viewport,
            ceil_buffer: false,
        }
    }

    /// Scale to render at: the compositor's preferred scale once reported,
    /// else the fallback.
    pub fn scale(&self) -> Scale {
        let preferred = self.state.preferred.load(Ordering::Relaxed);

        if self.viewport.is_some() && preferred != 0 {
            return Scale::from_units(preferred);
        }

        self.fallback()
    }

    /// Integer scale used before the compositor reports one, and always without
    /// fractional scale support. Takes effect at the next [`place`](Self::place).
    pub fn set_fallback(&self, scale: Scale) {
        self.state.fallback.store(scale.units(), Ordering::Relaxed);
    }

    fn fallback(&self) -> Scale {
        match self.state.fallback.load(Ordering::Relaxed) {
            0 => Scale::ONE,
            units if self.viewport.is_some() => Scale::from_units(units),
            units => Scale::from_integer(Scale::from_units(units).ceil()),
        }
    }

    /// Buffer size for a surface of `logical` size at the current scale.
    pub fn physical(&self, logical: Size) -> Size {
        let scale = self.scale();
        let pixels = |length| {
            if self.ceil_buffer {
                scale.physical_ceil(length)
            } else {
                scale.physical(length)
            }
        };

        Size::new(
            pixels(logical.width as i32) as u32,
            pixels(logical.height as i32) as u32,
        )
    }

    /// Allocate whole pixels at the far edges of a fractional surface.
    pub fn ceil_buffer(&mut self) {
        self.ceil_buffer = true;
    }

    /// Use a viewport even without a fractional scale manager.
    pub fn enable_viewport<D>(
        &mut self,
        surface: &WlSurface,
        viewporter: &WpViewporter,
        queue: &QueueHandle<D>,
    ) where
        D: Dispatch<WpViewport, ()> + 'static,
    {
        if self.viewport.is_none() {
            self.viewport = Some(viewporter.get_viewport(surface, queue, ()));

            if surface.version() >= SURFACE_VERSION_BUFFER_SCALE {
                surface.set_buffer_scale(1);
            }
        }
    }

    /// Tell the compositor the surface is `logical` big: viewport destination,
    /// or the integer buffer scale without a viewport. Call before the commit
    /// that attaches a buffer of [`physical`](Self::physical) size.
    pub fn place(&self, surface: &WlSurface, logical: Size) {
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(logical.width as i32, logical.height as i32);
        } else if surface.version() >= SURFACE_VERSION_BUFFER_SCALE {
            surface.set_buffer_scale(self.scale().ceil());
        }
    }
}

impl Drop for SurfaceScale {
    fn drop(&mut self) {
        if let Some(fractional) = &self.fractional {
            fractional.destroy();
        }

        if let Some(viewport) = &self.viewport {
            viewport.destroy();
        }
    }
}

/// The managers send no events.
impl<D> Dispatch<WpFractionalScaleManagerV1, (), D> for SurfaceScale
where
    D: Dispatch<WpFractionalScaleManagerV1, ()>,
{
    fn event(
        _: &mut D,
        _: &WpFractionalScaleManagerV1,
        _: wp_fractional_scale_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl<D> Dispatch<WpViewporter, (), D> for SurfaceScale
where
    D: Dispatch<WpViewporter, ()>,
{
    fn event(
        _: &mut D,
        _: &WpViewporter,
        _: wp_viewporter::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

impl<D> Dispatch<WpViewport, (), D> for SurfaceScale
where
    D: Dispatch<WpViewport, ()>,
{
    fn event(
        _: &mut D,
        _: &WpViewport,
        _: wp_viewport::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
    }
}

/// Stores the preferred scale and tells the app when it changed.
impl<D> Dispatch<WpFractionalScaleV1, ScaleData<D::Key>, D> for SurfaceScale
where
    D: Dispatch<WpFractionalScaleV1, ScaleData<D::Key>> + ScaleHandler,
{
    fn event(
        state: &mut D,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        data: &ScaleData<D::Key>,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else {
            return;
        };

        let scale = Scale::from_units(scale);

        if data.state.preferred.swap(scale.units(), Ordering::Relaxed) != scale.units() {
            state.scale_changed(data.key, scale);
        }
    }
}
