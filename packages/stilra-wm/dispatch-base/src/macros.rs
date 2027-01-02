//! Dispatch macros shared by the request handlers. They name `Data`, the expanding crate's own user
//! data wrapper, which must be in scope: declare it with [`crate::user_data!`].

/// Declares the expanding crate's user data wrapper. A `Dispatch` impl for `State` outside
/// `State`'s crate is legal only when its user data is a type of the implementing crate (orphan
/// rule), and a generic wrapper from a lower crate is still foreign. Looking an object up with the
/// wrong type compiles and returns `None`: read wrapped data through this type.
#[macro_export]
macro_rules! user_data {
    () => {
        $crate::user_data!(pub(crate));
    };
    ($vis:vis) => {
        /// User data `T`, as a type of this crate.
        #[derive(Debug, Default)]
        $vis struct Data<T>($vis T);

        impl<T> std::ops::Deref for Data<T> {
            type Target = T;

            #[inline]
            fn deref(&self) -> &T {
                &self.0
            }
        }

        impl<T: $crate::pending::BoundSurface<Data<()>>> $crate::pending::BoundSurface<Data<()>>
            for Data<T>
        {
            #[inline]
            fn bound_surface(&self) -> Option<::wayland_server::protocol::wl_surface::WlSurface> {
                self.0.bound_surface()
            }
        }
    };
}

/// Declares that requests on objects carrying these user data types leave no surface with
/// pending state ([`crate::pending::BoundSurface`]).
#[macro_export]
macro_rules! unbound {
    ($($data:ty),+ $(,)?) => {
        $(impl $crate::pending::BoundSurface<Data<()>> for $data {
            #[inline]
            fn bound_surface(&self) -> Option<::wayland_server::protocol::wl_surface::WlSurface> {
                None
            }
        })+
    };
}

/// Bind a unit-data global for `State`, with an optional visibility function and a bind
/// hook that runs after the resource is initialized.
#[macro_export]
macro_rules! global_impl {
    ($interface:ty, |$server:ident, $object:ident| $body:block $(, visible = $visible:path)? $(,)?) => {
        impl ::wayland_server::GlobalDispatch<$interface, Data<()>>
            for $crate::State
        {
            fn bind(
                $server: &mut Self,
                _: &::wayland_server::DisplayHandle,
                _: &::wayland_server::Client,
                new: ::wayland_server::New<$interface>,
                _: &Data<()>,
                init: &mut ::wayland_server::DataInit<'_, Self>,
            ) {
                let $object = init.init(new, Data(()));
                $body
            }

            $(
                fn can_view(client: ::wayland_server::Client, _: &Data<()>) -> bool {
                    $visible(&client)
                }
            )?
        }
    };
}

#[macro_export]
macro_rules! global {
    ($interface:ty, |$state:ident, $object:ident| $body:block) => {
        $crate::global_impl!($interface, |$state, $object| $body);
    };
    ($interface:ty) => {
        $crate::global_impl!($interface, |_state, _object| {});
    };
}

/// Hide session-wide globals from sandboxed clients.
#[macro_export]
macro_rules! restricted {
    ($interface:ty, |$state:ident, $object:ident| $body:block) => {
        $crate::global_impl!(
            $interface,
            |$state, $object| $body,
            visible = $crate::security_context::unrestricted,
        );
    };
    ($interface:ty) => {
        $crate::global_impl!(
            $interface,
            |_state, _object| {},
            visible = $crate::security_context::unrestricted,
        );
    };
}

/// Request dispatch; every request first marks the surface it leaves with pending state
/// (`pending::note`).
#[macro_export]
macro_rules! requests {
    ($interface:ty) => {
        $crate::requests!(
            $interface,
            Data<()>,
            |_state, _object, _request, _data, _init| {}
        );
    };
    ($interface:ty, $data:ty,
        |$state:ident, $object:ident, $request:ident, $user_data:ident, $init:ident| $body:block
        $(, on_destroy = $destroy:ident)?
    ) => {
        impl ::wayland_server::Dispatch<$interface, $data> for $crate::State {
            fn request(
                $state: &mut Self,
                _: &::wayland_server::Client,
                $object: &$interface,
                $request: <$interface as ::wayland_server::Resource>::Request,
                $user_data: &$data,
                _: &::wayland_server::DisplayHandle,
                $init: &mut ::wayland_server::DataInit<'_, Self>,
            ) {
                $crate::pending::note($state, $object, $user_data, $request.opcode());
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
#[macro_export]
macro_rules! tracked_requests {
    ($interface:ty) => {
        $crate::requests!(
            $interface,
            Data<()>,
            |_state, _object, _request, _data, _init| {},
            on_destroy = note_resource_loss
        );
    };
    ($($tokens:tt)*) => {
        $crate::requests!($($tokens)*, on_destroy = note_resource_loss);
    };
}

/// Declare a manager request that creates one child per surface.
/// For example, `surface_extension!(manager::WpContentTypeManagerV1,
/// GetSurfaceContentType, |surface| surface.content_type.claim(),
/// manager::Error::AlreadyConstructed, "duplicate content type");` initializes
/// the child and posts the error if the surface already has that extension.
#[macro_export]
macro_rules! surface_extension {
    ($module:ident::$iface:ident, $get:ident, |$surface:ident| $claim:expr,
     $duplicate:path, $message:literal $(,)?) => {
        $crate::requests!(
            $module::$iface,
            Data<()>,
            |state, object, request, _data, init| {
                if let $module::Request::$get { id, surface } = request {
                    init.init(id, Data(surface.clone()));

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
