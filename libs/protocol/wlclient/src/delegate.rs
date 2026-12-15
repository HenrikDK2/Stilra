//! Macros routing an app's protocol objects to this crate's handlers.
//!
//! `wayland-client` dispatches every event to the app state type, so the app
//! must name each interface this crate handles. Each macro expands to
//! `wayland_client::delegate_dispatch!` lines; for example
//! `delegate_layer!(App)` expands to:
//!
//! ```ignore
//! wayland_client::delegate_dispatch!(App: [ZwlrLayerShellV1: ()] => LayerSurface);
//! wayland_client::delegate_dispatch!(
//!     App: [ZwlrLayerSurfaceV1: LayerData<<App as LayerHandler>::Key>] => LayerSurface
//! );
//! ```

/// Surfaces, regions, shared-memory buffers and frame callbacks.
///
/// Every app needs it. Pair it with [`delegate_registry!`] or
/// [`delegate_outputs!`].
///
/// ```no_run
/// struct App;
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// ```
#[macro_export]
macro_rules! delegate_core {
    ($app:ty) => {
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_compositor::WlCompositor: ()] => $crate::Globals);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_surface::WlSurface: ()] => $crate::Globals);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_region::WlRegion: ()] => $crate::Globals);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_shm::WlShm: ()] => $crate::SlotRing);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_shm_pool::WlShmPool: ()] => $crate::SlotRing);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_buffer::WlBuffer:
                ::std::sync::Arc<$crate::BufferData>] => $crate::SlotRing);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_callback::WlCallback:
                $crate::FrameTicket] => $crate::FrameClock);
    };
}

/// Registry events after connect, ignored: for apps that bind globals once.
///
/// ```no_run
/// struct App;
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// ```
#[macro_export]
macro_rules! delegate_registry {
    ($app:ty) => {
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_registry::WlRegistry:
                $crate::wayland_client::globals::GlobalListContents] => $crate::Globals);
    };
}

/// Registry and `wl_output` events to the app's [`Outputs`](crate::Outputs);
/// requires [`OutputHandler`](crate::OutputHandler). Replaces [`delegate_registry!`].
///
/// ```no_run
/// use stilra_wlclient::{OutputHandler, OutputId, Outputs};
///
/// struct App {
///     outputs: Outputs,
/// }
///
/// impl OutputHandler for App {
///     fn outputs(&mut self) -> &mut Outputs {
///         &mut self.outputs
///     }
///
///     fn output_changed(&mut self, _: OutputId) {}
///
///     fn output_removed(&mut self, _: OutputId) {}
/// }
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_outputs!(App);
/// ```
#[macro_export]
macro_rules! delegate_outputs {
    ($app:ty) => {
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_registry::WlRegistry:
                $crate::wayland_client::globals::GlobalListContents] => $crate::Outputs);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_output::WlOutput: $crate::OutputId]
                => $crate::Outputs);
    };
}

/// Seat, pointer and keyboard; requires [`SeatHandler`](crate::SeatHandler).
///
/// ```no_run
/// use stilra_wlclient::wayland_client::protocol::wl_surface::WlSurface;
/// use stilra_wlclient::{Seat, SeatHandler};
///
/// #[derive(Default)]
/// struct App {
///     seat: Seat<()>,
/// }
///
/// impl SeatHandler for App {
///     type Key = ();
///
///     fn seat(&mut self) -> &mut Seat<()> {
///         &mut self.seat
///     }
///
///     fn focus_key(&self, _: &WlSurface) -> Option<()> {
///         Some(())
///     }
/// }
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// stilra_wlclient::delegate_seat!(App);
/// ```
#[macro_export]
macro_rules! delegate_seat {
    ($app:ty) => {
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_seat::WlSeat: ()]
                => $crate::Seat<<$app as $crate::SeatHandler>::Key>);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_pointer::WlPointer: ()]
                => $crate::Seat<<$app as $crate::SeatHandler>::Key>);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_client::protocol::wl_keyboard::WlKeyboard: ()]
                => $crate::Seat<<$app as $crate::SeatHandler>::Key>);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gestures_v1::ZwpPointerGesturesV1: ()]
                => $crate::Seat<<$app as $crate::SeatHandler>::Key>);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1: ()]
                => $crate::Seat<<$app as $crate::SeatHandler>::Key>);
    };
}

/// Layer shell and layer surfaces; requires [`LayerHandler`](crate::LayerHandler).
///
/// ```no_run
/// use stilra_wlclient::{LayerHandler, Size};
///
/// struct App;
///
/// impl LayerHandler for App {
///     type Key = ();
///
///     fn layer_configure(&mut self, _: (), _: Size) {}
///
///     fn layer_closed(&mut self, _: ()) {}
/// }
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// stilra_wlclient::delegate_layer!(App);
/// ```
#[macro_export]
macro_rules! delegate_layer {
    ($app:ty) => {
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::layer::ZwlrLayerShellV1: ()] => $crate::LayerSurface);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::layer::ZwlrLayerSurfaceV1:
                $crate::LayerData<<$app as $crate::LayerHandler>::Key>] => $crate::LayerSurface);
    };
}

/// Session lock and its surfaces; requires [`LockHandler`](crate::LockHandler).
///
/// ```no_run
/// use stilra_wlclient::{LockHandler, Size};
///
/// struct App;
///
/// impl LockHandler for App {
///     type Key = ();
///
///     fn lock_locked(&mut self) {}
///
///     fn lock_finished(&mut self) {}
///
///     fn lock_configure(&mut self, _: (), _: Size) {}
/// }
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// stilra_wlclient::delegate_session_lock!(App);
/// ```
#[macro_export]
macro_rules! delegate_session_lock {
    ($app:ty) => {
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::lock::ExtSessionLockManagerV1: ()] => $crate::SessionLock);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::lock::ExtSessionLockV1: ()] => $crate::SessionLock);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::lock::ExtSessionLockSurfaceV1:
                $crate::lock::LockSurfaceData<<$app as $crate::LockHandler>::Key>]
                => $crate::SessionLock);
    };
}

/// xdg-shell windows and popups; requires [`XdgHandler`](crate::XdgHandler).
///
/// ```no_run
/// use stilra_wlclient::{XdgHandler, xdg::Configure};
///
/// struct App;
///
/// impl XdgHandler for App {
///     type Key = ();
///
///     fn xdg_configure(&mut self, _: (), _: Configure) {}
///
///     fn xdg_close(&mut self, _: ()) {}
/// }
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// stilra_wlclient::delegate_xdg!(App);
/// ```
#[macro_export]
macro_rules! delegate_xdg {
    ($app:ty) => {
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::xdg::XdgWmBase: ()]
                => $crate::Window);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::xdg::XdgSurface:
                $crate::XdgData<<$app as $crate::XdgHandler>::Key>] => $crate::Window);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::xdg::XdgToplevel:
                $crate::XdgData<<$app as $crate::XdgHandler>::Key>] => $crate::Window);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::xdg::XdgPositioner: ()]
                => $crate::Popup);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::xdg::XdgPopup:
                $crate::XdgData<<$app as $crate::XdgHandler>::Key>] => $crate::Popup);
    };
}

/// Fractional scale and viewports; requires [`ScaleHandler`](crate::ScaleHandler).
///
/// ```no_run
/// use stilra_wlclient::{Scale, ScaleHandler};
///
/// struct App;
///
/// impl ScaleHandler for App {
///     type Key = ();
///
///     fn scale_changed(&mut self, _: (), _: Scale) {}
/// }
///
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
/// stilra_wlclient::delegate_scaling!(App);
/// ```
#[macro_export]
macro_rules! delegate_scaling {
    ($app:ty) => {
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_protocols::wp::fractional_scale::v1::client::
                wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1: ()]
                => $crate::SurfaceScale);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_protocols::wp::fractional_scale::v1::client::
                wp_fractional_scale_v1::WpFractionalScaleV1:
                $crate::scale::ScaleData<<$app as $crate::ScaleHandler>::Key>]
                => $crate::SurfaceScale);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter: ()]
                => $crate::SurfaceScale);
        $crate::wayland_client::delegate_dispatch!($app:
            [$crate::wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport: ()]
                => $crate::SurfaceScale);
    };
}
