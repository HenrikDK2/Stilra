//! Declarations for unit-data Wayland globals and resource request handlers.

#[doc(hidden)]
pub use wayland_server as wayland;

/// Bind a unit-data global, with an optional visibility function and bind hook.
/// The hook runs after the resource is initialized.
///
/// ```
/// use stilra_wlserver::{global, requests};
/// use wayland_server::protocol::wl_output::WlOutput;
///
/// struct Server;
/// global!(Server, WlOutput);
/// requests!(Server, WlOutput);
/// ```
#[macro_export]
macro_rules! global {
    ($state:ty, $interface:ty $(, visible = $visible:path)? $(,)?) => {
        $crate::global!($state, $interface, |_state, _object| {} $(, visible = $visible)?);
    };
    ($state:ty, $interface:ty, |$server:ident, $object:ident| $body:block
        $(, visible = $visible:path)? $(,)?) => {
        impl $crate::wayland::GlobalDispatch<$interface, ()> for $state {
            fn bind(
                $server: &mut Self,
                _: &$crate::wayland::DisplayHandle,
                _: &$crate::wayland::Client,
                new: $crate::wayland::New<$interface>,
                _: &(),
                init: &mut $crate::wayland::DataInit<'_, Self>,
            ) {
                let $object = init.init(new, ());
                $body
            }

            $(
                fn can_view(client: $crate::wayland::Client, _: &()) -> bool {
                    $visible(&client)
                }
            )?
        }
    };
}

/// Implement resource dispatch with a request hook. Use the short form for
/// unit-data objects whose requests need no handling.
///
/// ```
/// use stilra_wlserver::requests;
/// use wayland_server::protocol::wl_region::{Request, WlRegion};
///
/// struct Server;
/// requests!(Server, WlRegion, (), |_state, _region, request, _data, _init| {
///     if let Request::Add { x, y, width, height } = request {
///         // Apply a rectangle to the region.
///     }
/// });
/// ```
#[macro_export]
macro_rules! requests {
    ($state:ty, $interface:ty $(,)?) => {
        $crate::requests!($state, $interface, (), |_state, _object, _request, _data, _init| {});
    };
    ($state:ty, $interface:ty, $data:ty,
        |$server:ident, $object:ident, $request:ident, $user_data:ident, $init:ident|
        $body:block $(,)?) => {
        impl $crate::wayland::Dispatch<$interface, $data> for $state {
            fn request(
                $server: &mut Self,
                _: &$crate::wayland::Client,
                $object: &$interface,
                $request: <$interface as $crate::wayland::Resource>::Request,
                $user_data: &$data,
                _: &$crate::wayland::DisplayHandle,
                $init: &mut $crate::wayland::DataInit<'_, Self>,
            ) $body
        }
    };
}
