//! Dispatch macros shared by the request handlers.

/// Declares that requests on objects carrying these user data types leave no surface with
/// pending state ([`pending::BoundSurface`]).
macro_rules! unbound {
    ($($data:ty),+ $(,)?) => {
        $(impl $crate::handlers::pending::BoundSurface for $data {
            #[inline]
            fn bound_surface(&self) -> Option<::wayland_server::protocol::wl_surface::WlSurface> {
                None
            }
        })+
    };
}

/// Bind a unit-data global for `State`, with an optional visibility function and a bind
/// hook that runs after the resource is initialized.
macro_rules! global_impl {
    ($interface:ty, |$server:ident, $object:ident| $body:block $(, visible = $visible:path)? $(,)?) => {
        impl ::wayland_server::GlobalDispatch<$interface, $crate::user_data::Data<()>>
            for $crate::state::State
        {
            fn bind(
                $server: &mut Self,
                _: &::wayland_server::DisplayHandle,
                _: &::wayland_server::Client,
                new: ::wayland_server::New<$interface>,
                _: &$crate::user_data::Data<()>,
                init: &mut ::wayland_server::DataInit<'_, Self>,
            ) {
                let $object = init.init(new, $crate::user_data::Data(()));
                $body
            }

            $(
                fn can_view(client: ::wayland_server::Client, _: &$crate::user_data::Data<()>) -> bool {
                    $visible(&client)
                }
            )?
        }
    };
}

macro_rules! global {
    ($interface:ty, |$state:ident, $object:ident| $body:block) => {
        global_impl!($interface, |$state, $object| $body);
    };
    ($interface:ty) => {
        global_impl!($interface, |_state, _object| {});
    };
}

/// Hide session-wide globals from sandboxed clients.
macro_rules! restricted {
    ($interface:ty, |$state:ident, $object:ident| $body:block) => {
        global_impl!(
            $interface,
            |$state, $object| $body,
            visible = $crate::handlers::session::security_context::unrestricted,
        );
    };
    ($interface:ty) => {
        global_impl!(
            $interface,
            |_state, _object| {},
            visible = $crate::handlers::session::security_context::unrestricted,
        );
    };
}

/// Request dispatch; every request first marks the surface it leaves with pending state
/// (`pending::note`).
macro_rules! requests {
    ($interface:ty) => {
        requests!(
            $interface,
            $crate::user_data::Data<()>,
            |_state, _object, _request, _data, _init| {}
        );
    };
    ($interface:ty, $data:ty,
        |$state:ident, $object:ident, $request:ident, $user_data:ident, $init:ident| $body:block
        $(, on_destroy = $destroy:ident)?
    ) => {
        impl ::wayland_server::Dispatch<$interface, $data> for $crate::state::State {
            fn request(
                $state: &mut Self,
                _: &::wayland_server::Client,
                $object: &$interface,
                $request: <$interface as ::wayland_server::Resource>::Request,
                $user_data: &$data,
                _: &::wayland_server::DisplayHandle,
                $init: &mut ::wayland_server::DataInit<'_, Self>,
            ) {
                $crate::handlers::pending::note($state, $object, $user_data, $request.opcode());
                $body
            }

            $(
                fn destroyed(
                    state: &mut Self,
                    _: ::wayland_server::backend::ClientId,
                    _: &$interface,
                    _: &$data,
                ) {
                    state.$destroy();
                }
            )?
        }
    };
}

/// These resources signal both explicit destruction and client disconnects,
/// allowing cleanup to skip liveness probes on ordinary dispatch passes.
macro_rules! tracked_requests {
    ($interface:ty) => {
        requests!(
            $interface,
            $crate::user_data::Data<()>,
            |_state, _object, _request, _data, _init| {},
            on_destroy = note_resource_loss
        );
    };
    ($($tokens:tt)*) => {
        requests!($($tokens)*, on_destroy = note_resource_loss);
    };
}

/// Declare a manager request that creates one child per surface.
/// For example, `surface_extension!(manager::WpContentTypeManagerV1,
/// GetSurfaceContentType, |surface| surface.content_type.claim(),
/// manager::Error::AlreadyConstructed, "duplicate content type");` initializes
/// the child and posts the error if the surface already has that extension.
macro_rules! surface_extension {
    ($module:ident::$iface:ident, $get:ident, |$surface:ident| $claim:expr,
     $duplicate:path, $message:literal $(,)?) => {
        requests!(
            $module::$iface,
            $crate::user_data::Data<()>,
            |state, object, request, _data, init| {
                if let $module::Request::$get { id, surface } = request {
                    init.init(id, $crate::user_data::Data(surface.clone()));

                    if let Some($surface) = state.surface_mut(&surface)
                        && !$claim
                    {
                        object.post_error($duplicate, $message);
                    }
                }
            }
        );
    };
}
