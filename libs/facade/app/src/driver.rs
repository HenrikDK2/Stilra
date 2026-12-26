/// Paint a stateless window or layer directly into an acquired slot.
///
/// ```no_run
/// use stilra_app::{App, Layer, Size, paint};
///
/// fn main() -> Result<(), stilra_app::wl::Error> {
///     let layer = App::layer("hello", Layer::Top, Size::new(240, 40));
///     paint!(layer, |size, memory| {
///         for offset in (0..size.area()).step_by(64) {
///             memory.copy_pixels(offset, &[0x223344; 64][..64.min(size.area() - offset)]);
///         }
///     })
/// }
/// ```
#[macro_export]
macro_rules! paint {
    ($app:expr, |$size:ident, $memory:ident| $body:block) => {{
        struct Paint;
        impl $crate::Model for Paint {
            fn paint(&mut self, $size: $crate::Size, $memory: &mut $crate::OutputMemory) $body
        }
        $crate::run!($app, Paint, Paint).map(|_| ())
    }};
}

/// Run a single-surface model without defining a protocol dispatch type.
///
/// ```no_run
/// use stilra_app::{App, Layer, Model, OutputMemory, Size, run};
///
/// struct Hello;
/// impl Model for Hello {
///     fn paint(&mut self, size: Size, memory: &mut OutputMemory) {
///         for offset in (0..size.area()).step_by(64) {
///             memory.copy_pixels(offset, &[0x223344; 64][..64.min(size.area() - offset)]);
///         }
///     }
/// }
/// fn main() -> Result<(), stilra_app::wl::Error> {
///     run!(App::layer("hello", Layer::Top, Size::new(240, 40)), Hello, Hello)?;
///     Ok(())
/// }
/// ```
#[macro_export]
macro_rules! run {
    ($app:expr, $model:ty, $initial:expr) => {{
        use $crate::wl::wayland_client;
        $crate::shell_client!(Driver, $model);
        Driver::run($app, |_, _, _| $initial)
    }};
}

/// Declare the local Wayland dispatch type. Its `run` returns the final model.
/// The initializer runs once after role creation, before the first dispatch.
#[macro_export]
macro_rules! shell_client {
    ($driver:ident, $model:ty) => {
        struct $driver {
            model: $model,
            role: $crate::Role,
            seat: $crate::wl::Seat<()>,
            size: $crate::Size,
            configured: bool,
            dirty: bool,
            closed: bool,
        }

        impl $driver {
            fn run<S: $crate::Services<$model>>(
                app: $crate::App<'_, S>,
                init: impl FnOnce(
                    &$crate::wl::Globals,
                    &wayland_client::protocol::wl_surface::WlSurface,
                    &wayland_client::QueueHandle<Self>,
                ) -> $model,
            ) -> ::std::result::Result<$model, $crate::wl::Error> {
                use $crate::Model as _;
                use $crate::wl::{
                    BufferedSurface, Scaling, Seat, Source, SurfaceDamage, SurfaceScale,
                };

                let (source, globals) = Source::<Self>::connect()?;
                let queue = source.handle();
                let compositor = globals.bind(&queue, 1)?;
                let mut seat = Seat::<()>::builder().raw_keyboard().build();

                let (builder, size, keyboard, animated, mut services) = app.into_parts();

                if keyboard {
                    seat.attach(globals.bind_range(&queue, 3..=8)?);
                }

                let shm = globals.bind(&queue, 1)?;
                let scaling = Scaling::bind(&globals, &queue);

                let role = match builder {
                    $crate::RoleBuilder::Window(builder) => {
                        let shell = globals.bind(&queue, 1)?;
                        $crate::Role::Window(builder.build(&compositor, &shell, &queue, ()))
                    }
                    $crate::RoleBuilder::Layer(builder) => {
                        let shell = globals.bind(&queue, 1)?;
                        $crate::Role::Layer(builder.build(&compositor, &shell, &queue, ()))
                    }
                };

                let model = init(&globals, role.surface(), &queue);
                let scale = SurfaceScale::new(&scaling, role.surface(), &queue, ());
                let mut target = BufferedSurface::<()>::builder().scale(scale).build();
                let mut driver = Self {
                    model,
                    role,
                    seat,
                    size,
                    configured: false,
                    dirty: true,
                    closed: false,
                };

                let mut events = $crate::Events::new(source, &services)?;
                services.start(&mut driver.model)?;

                loop {
                    if let Some(token) = events.next(&mut driver)? {
                        let action = services.ready(token, &mut driver.model)?;
                        driver.apply(action);
                    }

                    if driver.closed {
                        return Ok(driver.model);
                    }

                    if driver.dirty && driver.configured && target.ready() {
                        if let Some(mut frame) =
                            target.acquire(driver.role.surface(), driver.size, &shm, &queue)?
                        {
                            let next = animated && driver.model.animate();
                            driver.model.paint(frame.size(), frame.pixels().0);
                            $crate::profiling::first_commit();
                            frame.present_with(SurfaceDamage::Full, next, |_| {});
                            driver.dirty = next;
                        }
                    }
                }
            }

            fn configure(&mut self, size: $crate::Size) {
                self.dirty |= Self::configure_size(
                    &mut self.size,
                    size,
                    self.configured,
                    matches!(self.role, $crate::Role::Layer(_)),
                );
                self.configured = true;
            }

            fn configure_size(
                current: &mut $crate::Size,
                size: $crate::Size,
                configured: bool,
                layer: bool,
            ) -> bool {
                let previous = *current;
                if size.width > 0 {
                    current.width = size.width;
                }
                if size.height > 0 {
                    current.height = size.height;
                }
                // A repeated layer configure requests a fresh copy. Windows
                // also configure on activation alone.
                layer || !configured || previous != *current
            }

            fn apply(&mut self, action: $crate::Action) {
                match action {
                    $crate::Action::Keep => {}
                    $crate::Action::Redraw => self.dirty = true,
                    $crate::Action::Close => self.closed = true,
                }
            }
        }

        $crate::wl::delegate_core!($driver);
        $crate::wl::delegate_registry!($driver);
        $crate::wl::delegate_xdg!($driver);
        $crate::wl::delegate_layer!($driver);
        $crate::wl::delegate_scaling!($driver);
        $crate::wl::delegate_seat!($driver);

        impl $crate::wl::XdgHandler for $driver {
            type Key = ();
            fn xdg_configure(&mut self, _: (), configure: $crate::wl::Configure) {
                self.configure(configure.size);
            }
            fn xdg_close(&mut self, _: ()) {
                $crate::Model::closed(&mut self.model);
                self.closed = true;
            }
        }

        impl $crate::wl::LayerHandler for $driver {
            type Key = ();
            fn layer_configure(&mut self, _: (), size: $crate::Size) {
                self.configure(size);
            }
            fn layer_closed(&mut self, _: ()) {
                $crate::Model::closed(&mut self.model);
                self.closed = true;
            }
        }

        impl $crate::wl::ScaleHandler for $driver {
            type Key = ();
            fn scale_changed(&mut self, _: (), _: $crate::wl::Scale) {
                self.dirty = true;
            }
        }

        impl $crate::wl::SeatHandler for $driver {
            type Key = ();
            fn seat(&mut self) -> &mut $crate::wl::Seat<()> {
                &mut self.seat
            }
            fn focus_key(
                &self,
                surface: &wayland_client::protocol::wl_surface::WlSurface,
            ) -> Option<()> {
                (surface == self.role.surface()).then_some(())
            }
            fn key_event(&mut self, _: (), event: $crate::wl::KeyEvent) {
                if self.closed {
                    return;
                }

                let action = $crate::Model::key(&mut self.model, event.key);
                self.apply(action);
            }
        }
    };
}
