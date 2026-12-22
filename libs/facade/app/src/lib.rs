//! Single-surface shell clients with an optional raw keyboard.
//! The app owns its model and may add protocol dispatch to its local driver.

#[cfg(feature = "ui")]
pub mod animations;
mod command_socket;
mod desktop_shell;
pub use desktop_shell::DesktopShell;
#[cfg(feature = "clock")]
mod minute_clock;
#[cfg(feature = "clock")]
pub use minute_clock::{ClockReading, MinuteClock};
#[cfg(feature = "ui")]
mod cropped_surface;
#[cfg(feature = "ui")]
mod damage_surface;
#[cfg(feature = "ui")]
mod drag_icon;
#[cfg(feature = "ui")]
mod frost;
#[cfg(feature = "ui")]
pub use frost::{Frost, FrostRegion};
#[cfg(feature = "image-view")]
pub mod image_view;
pub mod keymap;
mod lane;
pub mod priority_lanes;
#[cfg(feature = "result-artwork")]
pub mod program_artwork;
#[cfg(feature = "result-artwork")]
pub mod result_artwork;
#[cfg(feature = "ui")]
mod scroll_viewport;
#[cfg(feature = "ui")]
pub mod text_field;

#[cfg(feature = "ui")]
pub mod motion;
mod watch_file;
#[cfg(feature = "ui")]
mod widget_surface;
#[cfg(feature = "ui")]
pub use cropped_surface::CroppedSurface;
#[cfg(feature = "ui")]
pub use damage_surface::{DamageSurface, bench_scroll, scroll_step};
#[cfg(feature = "ui")]
pub use drag_icon::DragIcon;
pub use lane::{Completions, Lane, WorkerPool};
#[cfg(feature = "ui")]
pub use scroll_viewport::{SCROLL_FRAME_NS, ScrollDriver, ScrollFeed, ScrollView, ScrollViewport};

#[cfg(feature = "config")]
mod config;
pub use command_socket::CommandSocket;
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
pub use instance::{cli, command_cli, log};
mod lock_loop;
mod lock_views;
#[cfg(feature = "lock-watch")]
pub mod lock_watch;
mod named;
#[cfg(feature = "ui")]
pub use named::buffer_damage;
#[cfg(feature = "ui")]
pub mod overlay;
#[cfg(feature = "ui")]
pub mod pointer;
#[cfg(feature = "ui")]
mod solid_overlay;
#[cfg(feature = "ui")]
pub mod timed_overlay;
#[cfg(feature = "config")]
pub use config::Config;
pub use layers::{LayerViews, OutputModel, ViewFrame};
pub use lock_views::{LockViews, LockViewsOutputs, PrimaryHandler};
#[cfg(feature = "ui")]
pub use named::RegionBackdrop;
pub use named::{NamedView, ViewRole};
#[cfg(feature = "ui")]
pub use solid_overlay::SolidProtocols;
mod mailbox;
pub use mailbox::Mailbox;
pub mod profiling;
mod runtime;
mod services;
mod subscription;
#[cfg(feature = "dbus")]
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

    /// Paint one rectangle of a buffer `stride` pixels wide.
    #[cfg(feature = "ui")]
    fn paint_band(
        &mut self,
        (area, stride): (ui::Rect, usize),
        target: &mut OutputMemory,
        paint: impl FnOnce(&mut [u32]),
    ) {
        self.0.resize(area.width as usize * area.height as usize, 0);
        paint(&mut self.0);
        damage_surface::write_band(area, stride, &self.0, |offset, pixels| {
            target.copy_pixels(offset, pixels);
        });
    }

    #[cfg(feature = "ui")]
    fn fill_region(&mut self, len: usize, color: u32) {
        self.0.truncate(len);
        self.0.fill(color);
        self.0.resize(len, color);
    }

    #[cfg(feature = "ui")]
    fn write_region(
        &mut self,
        size: Size,
        target: &mut OutputMemory,
        backdrop: RegionBackdrop,
        fill_surroundings: bool,
        paint: impl FnOnce(&mut [u32]),
    ) {
        let RegionBackdrop { region, color } = backdrop;
        assert!(region.x >= 0 && region.y >= 0);
        assert!(region.right() <= size.width as i32 && region.bottom() <= size.height as i32);

        if region.is_empty() {
            if fill_surroundings {
                target.fill_pixels(0, size.area(), color);
            }

            return;
        }

        let stride = size.width as usize;
        let left = region.x as usize;
        let top = region.y as usize;
        let width = region.width as usize;
        let len = width * region.height as usize;
        self.fill_region(len, color);
        paint(&mut self.0);

        if width == stride {
            target.copy_pixels(top * stride, &self.0);

            if fill_surroundings {
                target.fill_pixels(0, top * stride, color);
                let end = top * stride + len;
                target.fill_pixels(end, size.area() - end, color);
            }

            return;
        }

        let mut end = 0;

        for (row, pixels) in self.0.chunks_exact(width).enumerate() {
            let start = (top + row) * stride + left;

            if fill_surroundings {
                target.fill_pixels(end, start - end, color);
            }

            target.copy_pixels(start, pixels);
            end = start + width;
        }

        if fill_surroundings {
            target.fill_pixels(end, size.area() - end, color);
        }
    }
}

/// Report a command failure with the program name and exit with status one.
pub fn command(name: &str, run: impl FnOnce() -> Result<(), std::io::Error>) {
    profiling::phase("startup:main");
    profiling::start_heap_sampler();

    if let Err(error) = run() {
        stilra_log::fatal(format_args!("{name}: {error}"));
        std::process::exit(1);
    }
}

/// Run a command that determines its own process exit status.
pub fn command_status(name: &str, run: impl FnOnce() -> Result<i32, std::io::Error>) -> ! {
    profiling::phase("startup:main");
    profiling::start_heap_sampler();

    match run() {
        Ok(status) => {
            stilra_log::flush();
            std::process::exit(status)
        }
        Err(error) => {
            stilra_log::fatal(format_args!("{name}: {error}"));
            std::process::exit(1);
        }
    }
}

/// Read a parsed command or print the supplied usage and exit with status two.
pub fn usage_or_exit<T>(name: &str, usage: &str, options: Result<T, impl std::fmt::Display>) -> T {
    options.unwrap_or_else(|error| {
        log(name, format_args!("{error}\n{usage}"));
        stilra_log::flush();
        std::process::exit(2)
    })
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
