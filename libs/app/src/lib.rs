//! Single-surface shell clients with an optional raw keyboard.
//! The app owns its model and may add protocol dispatch to its local driver.

mod driver;
mod services;

pub use services::Service;
#[doc(hidden)]
pub use services::{Events, Services};

pub use stilra_sys::memory::OutputMemory;
#[doc(hidden)]
pub use stilra_wlclient as wl;
pub use wl::{Size, layer::Layer};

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
            services: (),
        }
    }

    pub fn layer(namespace: &'a str, layer: Layer, size: Size) -> Self {
        let builder = LayerSurface::builder(layer).namespace(namespace).size(size);
        Self {
            role: RoleBuilder::Layer(builder),
            size,
            keyboard: false,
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
            services: (self.services, service),
        }
    }

    pub fn raw_keyboard(mut self) -> Self {
        self.keyboard = true;
        self
    }

    #[doc(hidden)]
    pub fn into_parts(self) -> (RoleBuilder<'a>, Size, bool, S) {
        (self.role, self.size, self.keyboard, self.services)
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
