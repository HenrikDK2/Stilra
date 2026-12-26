//! Single-surface shell clients with an optional raw keyboard.
//! The app owns its model and may add protocol dispatch to its local driver.

#[cfg(feature = "result-artwork")]
pub use stilra_app_artwork::{program_artwork, result_artwork};
#[cfg(feature = "config")]
pub use stilra_app_runtime::Config;
#[cfg(feature = "lock-watch")]
pub use stilra_app_runtime::lock_watch;
#[cfg(feature = "audio")]
pub use stilra_app_runtime::pulse;
#[cfg(feature = "dbus")]
pub use stilra_app_runtime::system_bus;
#[cfg(feature = "clock")]
pub use stilra_app_runtime::{ClockReading, MinuteClock};
pub use stilra_app_runtime::{
    CommandSocket, Completions, EventService, Interest, Lane, Mailbox, Runtime, ServiceHandle,
    Timeout, WorkerPool, cli, command, command_cli, command_status, log, priority_lanes, profiling,
    usage_or_exit, worker,
};
#[cfg(feature = "ui")]
pub use stilra_app_surfaces::{
    CroppedSurface, DamageSurface, DragIcon, Frost, FrostRegion, RegionBackdrop, SCROLL_FRAME_NS,
    ScrollDriver, ScrollFeed, ScrollView, ScrollViewport, SolidProtocols, animations, bench_scroll,
    buffer_damage, delegate_frost, delegate_solid_overlay, motion, pointer, scroll_step, ui,
};
pub use stilra_app_surfaces::{
    DesktopShell, Layer, LayerViews, LockViews, LockViewsOutputs, NamedView, OutputMemory,
    OutputModel, PixelCanvas, PrimaryHandler, Size, ViewFrame, ViewRole, layer_views, lock_views,
    wl,
};

mod deadline;
mod driver;
#[cfg(feature = "image-view")]
pub mod image_view;
pub use stilra_app_surfaces::keymap;
#[cfg(feature = "ui")]
pub mod overlay;
mod services;
mod shortcuts;
#[cfg(feature = "ui")]
pub mod text_field;
#[cfg(feature = "ui")]
pub mod timed_overlay;
pub use services::Service;
#[doc(hidden)]
pub use services::{Events, Services};

use wayland_client::protocol::wl_surface::WlSurface;
use wl::{LayerSurface, Window, layer::LayerBuilder, xdg::WindowBuilder};

/// Role settings for a shell client.
///
/// ```
/// use stilra_app::{App, Layer, Size};
/// let banner = App::layer("banner", Layer::Top, Size::new(240, 40));
/// ```
pub struct App<'a, S = ()> {
    role: RoleBuilder<'a>,
    size: Size,
    keyboard: bool,
    animated: bool,
    services: S,
}

#[doc(hidden)]
pub enum RoleBuilder<'a> {
    Window(WindowBuilder<'a>),
    Layer(LayerBuilder<'a>),
}

impl<'a> App<'a> {
    pub fn window(builder: WindowBuilder<'a>, size: Size) -> Self {
        Self {
            role: RoleBuilder::Window(builder),
            size,
            keyboard: false,
            animated: false,
            services: (),
        }
    }

    pub fn layer(namespace: &'a str, layer: Layer, size: Size) -> Self {
        let builder = LayerSurface::builder(layer).namespace(namespace).size(size);
        Self {
            role: RoleBuilder::Layer(builder),
            size,
            keyboard: false,
            animated: false,
            services: (),
        }
    }
}

impl<'a, S> App<'a, S> {
    pub fn attach<T>(self, service: T) -> App<'a, (S, T)> {
        App {
            role: self.role,
            size: self.size,
            keyboard: self.keyboard,
            animated: self.animated,
            services: (self.services, service),
        }
    }

    /// Pace redraws with compositor frame callbacks while the model animates.
    pub fn animate(mut self) -> Self {
        self.animated = true;
        self
    }

    pub fn raw_keyboard(mut self) -> Self {
        self.keyboard = true;
        self
    }

    #[doc(hidden)]
    pub fn into_parts(self) -> (RoleBuilder<'a>, Size, bool, bool, S) {
        (
            self.role,
            self.size,
            self.keyboard,
            self.animated,
            self.services,
        )
    }
}

/// Application response to an input event.
///
/// ```
/// use stilra_app::Action;
/// let dismiss = Action::Close;
/// ```
#[derive(Clone, Copy)]
pub enum Action {
    Keep,
    Redraw,
    Close,
}

/// Paint directly into the acquired shared-memory slot.
/// See [`run!`] for a complete layer client.
pub trait Model {
    fn paint(&mut self, size: Size, memory: &mut OutputMemory);

    /// Called before each paced paint. Return false to stop until the next redraw.
    fn animate(&mut self) -> bool {
        true
    }

    fn closed(&mut self) {}

    fn key(&mut self, _code: u32) -> Action {
        Action::Keep
    }
}

#[doc(hidden)]
pub enum Role {
    Window(Window),
    Layer(LayerSurface),
}

impl Role {
    pub fn surface(&self) -> &WlSurface {
        match self {
            Self::Window(window) => window.surface(),
            Self::Layer(layer) => layer.surface(),
        }
    }
}
