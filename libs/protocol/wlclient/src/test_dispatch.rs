//! Macros for the small Wayland test clients in `wm` and `wm-bench`. They
//! replace the dispatch boilerplate every client repeats; handlers that do
//! something interesting stay written out in the client.

/// Ignore every event of the listed interfaces: `noop_core!(Client: WlShm, WlSeat)`.
#[macro_export]
macro_rules! noop_core {
    ($client:ty: $($interface:ty),+ $(,)?) => {
        $($crate::wayland_client::delegate_noop!($client: ignore $interface);)+
    };
}

/// Ignore registry events for a client that binds through `GlobalList`.
#[macro_export]
macro_rules! ignore_registry {
    ($client:ty) => {
        impl
            $crate::wayland_client::Dispatch<
                $crate::wayland_client::protocol::wl_registry::WlRegistry,
                $crate::wayland_client::globals::GlobalListContents,
            > for $client
        {
            fn event(
                _: &mut Self,
                _: &$crate::wayland_client::protocol::wl_registry::WlRegistry,
                _: $crate::wayland_client::protocol::wl_registry::Event,
                _: &$crate::wayland_client::globals::GlobalListContents,
                _: &$crate::wayland_client::Connection,
                _: &$crate::wayland_client::QueueHandle<Self>,
            ) {
            }
        }
    };
}

/// Run `body` for every global the registry announces:
/// `on_global!(Client: |state, registry, name, interface, version, qh| { .. })`.
#[macro_export]
macro_rules! on_global {
    ($client:ty: |$state:ident, $registry:ident, $name:ident, $interface:ident, $version:ident,
        $qh:ident| $body:block) => {
        impl
            $crate::wayland_client::Dispatch<
                $crate::wayland_client::protocol::wl_registry::WlRegistry,
                (),
            > for $client
        {
            fn event(
                $state: &mut Self,
                $registry: &$crate::wayland_client::protocol::wl_registry::WlRegistry,
                event: $crate::wayland_client::protocol::wl_registry::Event,
                _: &(),
                _: &$crate::wayland_client::Connection,
                $qh: &$crate::wayland_client::QueueHandle<Self>,
            ) {
                if let $crate::wayland_client::protocol::wl_registry::Event::Global {
                    name: $name,
                    interface: $interface,
                    version: $version,
                } = event
                    $body
            }
        }
    };
}

/// Answer every `xdg_wm_base` ping with a pong.
#[macro_export]
macro_rules! xdg_ping {
    ($client:ty) => {
        impl
            $crate::wayland_client::Dispatch<
                $crate::wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase,
                (),
            > for $client
        {
            fn event(
                _: &mut Self,
                base: &$crate::wayland_protocols::xdg::shell::client::xdg_wm_base::XdgWmBase,
                event: $crate::wayland_protocols::xdg::shell::client::xdg_wm_base::Event,
                _: &(),
                _: &$crate::wayland_client::Connection,
                _: &$crate::wayland_client::QueueHandle<Self>,
            ) {
                if let $crate::wayland_protocols::xdg::shell::client::xdg_wm_base::Event::Ping {
                    serial,
                } = event
                {
                    base.pong(serial);
                }
            }
        }
    };
}

/// Acknowledge every `xdg_surface` configure without recording it.
#[macro_export]
macro_rules! xdg_ack {
    ($client:ty) => {
        impl $crate::wayland_client::Dispatch<
            $crate::wayland_protocols::xdg::shell::client::xdg_surface::XdgSurface,
            (),
        > for $client
        {
            fn event(
                _: &mut Self,
                surface: &$crate::wayland_protocols::xdg::shell::client::xdg_surface::XdgSurface,
                event: $crate::wayland_protocols::xdg::shell::client::xdg_surface::Event,
                _: &(),
                _: &$crate::wayland_client::Connection,
                _: &$crate::wayland_client::QueueHandle<Self>,
            ) {
                if let $crate::wayland_protocols::xdg::shell::client::xdg_surface::Event::Configure {
                    serial,
                } = event
                {
                    surface.ack_configure(serial);
                }
            }
        }
    };
}
