//! Single-surface shell clients with an optional raw keyboard.
//! The app owns its model and may add protocol dispatch to its local driver.

mod command_socket;
#[cfg(feature = "config")]
mod config;
#[cfg(feature = "config")]
mod schema;
pub use command_socket::CommandSocket;
#[cfg(feature = "config")]
#[doc(hidden)]
pub use schema::parse_setting;
#[cfg(feature = "config")]
#[doc(hidden)]
pub use stilra_config::uncomment_color_value as config_line;
#[cfg(feature = "audio")]
mod audio;
#[cfg(feature = "audio")]
pub use stilra_pulse as pulse;
mod driver;
#[cfg(feature = "ui")]
pub use stilra_ui as ui;
mod deadline;
mod instance;
mod layer_dispatch;
mod layers;
pub use instance::{cli, command_cli};
mod lock_loop;
#[cfg(feature = "lock-screen")]
pub mod lock_screen;
mod lock_views;
#[cfg(feature = "lock-watch")]
pub mod lock_watch;
mod named;
#[cfg(feature = "ui")]
pub mod overlay;
#[cfg(feature = "ui")]
pub mod timed_overlay;
#[cfg(feature = "config")]
pub use config::{Config, ConfigModel};
pub use layers::{LayerViews, OutputModel, ViewFrame};
pub use lock_views::LockViews;
pub use named::{NamedView, ViewRole};
mod mailbox;
pub use mailbox::Mailbox;
mod runtime;
mod services;
mod subscription;
#[cfg(feature = "system-services")]
pub mod system_bus;
pub use subscription::{EventService, Interest, ServiceHandle};

pub use runtime::{Runtime, Timeout, worker};

pub use services::Service;
#[doc(hidden)]
pub use services::{Events, Services};

pub use stilra_sys::memory::OutputMemory;
#[doc(hidden)]
pub use stilra_wlclient as wl;
pub use wl::{Size, layer::Layer};

/// Reusable native pixel array for painters that require a mutable slice.
///
/// ```
/// # use stilra_app::{PixelCanvas, Size, OutputMemory};
/// # fn draw(memory: &mut OutputMemory) {
/// PixelCanvas::default().paint(Size::new(1, 1), memory, |pixels| pixels.fill(0xffffff));
/// # }
/// ```
#[derive(Default)]
pub struct PixelCanvas(Vec<u32>);

impl PixelCanvas {
    pub fn paint(&mut self, size: Size, target: &mut OutputMemory, paint: impl FnOnce(&mut [u32])) {
        self.0.resize(size.area(), 0);
        paint(&mut self.0);
        target.copy_pixels(0, &self.0);
    }

    /// Paint a packed rectangle in physical pixels and fill its surroundings.
    ///
    /// ```
    /// # use stilra_app::{PixelCanvas, Size, OutputMemory};
    /// # fn draw(memory: &mut OutputMemory) {
    /// use stilra_ui::Rect;
    /// PixelCanvas::default().paint_region(Size::new(8, 8), memory,
    ///     Rect::new(1, 1, 2, 2), 0, |pixels| pixels.fill(0xffffffff));
    /// # }
    /// ```
    #[cfg(feature = "ui")]
    pub fn paint_region(
        &mut self,
        size: Size,
        target: &mut OutputMemory,
        region: stilra_ui::Rect,
        backdrop: u32,
        paint: impl FnOnce(&mut [u32]),
    ) {
        assert!(region.x >= 0 && region.y >= 0);
        assert!(region.right() <= size.width as i32 && region.bottom() <= size.height as i32);

        if region.is_empty() {
            target.fill_pixels(0, size.area(), backdrop);
            return;
        }

        let stride = size.width as usize;
        let left = region.x as usize;
        let top = region.y as usize;
        let width = region.width as usize;
        let len = width * region.height as usize;
        self.0.truncate(len);
        self.0.fill(backdrop);
        self.0.resize(len, backdrop);
        paint(&mut self.0);

        if width == stride {
            target.fill_pixels(0, top * stride, backdrop);
            target.copy_pixels(top * stride, &self.0);
            let end = top * stride + len;
            target.fill_pixels(end, size.area() - end, backdrop);
            return;
        }

        let mut end = 0;

        for (row, pixels) in self.0.chunks_exact(width).enumerate() {
            let start = (top + row) * stride + left;
            target.fill_pixels(end, start - end, backdrop);
            target.copy_pixels(start, pixels);
            end = start + width;
        }

        target.fill_pixels(end, size.area() - end, backdrop);
    }
}

/// Write a diagnostic on stderr with the same prefix as CLI failures.
pub fn log(name: &str, message: impl std::fmt::Display) {
    eprintln!("{name}: {message}");
}

/// Report a command failure with the program name and exit with status one.
pub fn command(name: &str, run: impl FnOnce() -> Result<(), Box<dyn std::error::Error>>) {
    if let Err(error) = run() {
        log(name, error);
        std::process::exit(1);
    }
}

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
    /// Fullscreen window with raw key input for keyboard-driven tools.
    pub fn fullscreen_keyboard(id: &'a str, title: &'a str, fallback: Size) -> Self {
        let window = Window::builder().app_id(id).title(title).fullscreen();
        Self::window(window, fallback).raw_keyboard()
    }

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
