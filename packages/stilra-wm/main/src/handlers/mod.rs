use crate::state::State;
use crate::user_data::Data;
use wayland_protocols::xdg::decoration::zv1::server::*;
use wayland_protocols::xdg::shell::server::*;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::*;
use wayland_protocols_wlr::layer_shell::v1::server::*;
use wayland_server::Client;
use wayland_server::DataInit;
use wayland_server::Dispatch;
use wayland_server::DisplayHandle;
use wayland_server::GlobalDispatch;
use wayland_server::New;
use wayland_server::Resource;
use wayland_server::WEnum;
use wayland_server::protocol::*;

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
            visible = $crate::handlers::security_context::unrestricted,
        );
    };
    ($interface:ty) => {
        global_impl!(
            $interface,
            |_state, _object| {},
            visible = $crate::handlers::security_context::unrestricted,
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

mod capture;
pub(crate) use capture::SharePools;
pub(crate) use capture::SharePreviews;
pub(crate) use capture::ShareSessionEnds;
pub(crate) use capture::ShareSessions;
pub(crate) mod desktop;
pub(crate) mod output;
pub(crate) mod pending;
mod seat;
pub(crate) mod selection;
pub(crate) mod session;
pub(crate) mod shell;
pub(crate) mod surface;
#[cfg(feature = "testing")]
pub(crate) mod test_control;

pub(crate) use desktop::panel;
pub(crate) use seat::input_lock;
pub(crate) use seat::input_method;
pub(crate) use seat::tablet;
pub(crate) use selection::data_control::OwnerData;
pub(crate) use selection::data_device::ClipboardData;
pub(crate) use selection::dnd_grab;
pub(crate) use session::security_context;
pub(crate) use session::session_lock;
pub(crate) use session::system_bell;
pub(crate) use shell::ShellState;
pub(crate) use shell::xdg_dialog::ModalBlocks;
pub(crate) use wm_shell_model::selection::Selection;

pub fn register(display: &DisplayHandle, headless: bool, fake_kms: bool) -> std::io::Result<()> {
    if headless && fake_kms {
        output::drm_lease::register(display);
    }

    seat::pointer_gestures::register(display);
    seat::tablet::register(display);

    if headless {
        seat::virtual_pointer::register(display);
    }

    shell::activation::register(display);
    surface::alpha_modifier::register(display);
    surface::background_effect::register(display);
    surface::content_type::register(display);
    surface::color_management::register(display);
    surface::linux_dmabuf::register(display)?;
    surface::linux_drm_syncobj::register(display);
    surface::color_representation::register(display);
    surface::presentation::register(display);
    surface::commit_timing::register(display);
    surface::tearing_control::register(display);

    surface::viewporter::register(display);
    surface::single_pixel_buffer::register(display);
    seat::cursor_shape::register(display);
    seat::input_lock::register(display);
    seat::input_method::register(display);
    selection::toplevel_drag::register(display);
    selection::ext_data_control::register(display);
    selection::wlr_data_control::register(display);
    selection::primary_selection::register(display);

    session::idle_notify::register(display);
    session::idle_inhibit::register(display);
    session::session_lock::register(display);
    session::security_context::register(display);
    session::system_bell::register(display);
    output::output_power::register(display);
    desktop::panel::register(display);
    desktop::panel::primary::register(display);
    desktop::workspace::register(display);

    shell::toplevel_icon::register(display);
    shell::xdg_dialog::register(display);
    shell::xdg_foreign::register(display);
    shell::xwayland_shell::register(display);
    shell::foreign_toplevel::register(display);
    shell::foreign_toplevel_list::register(display);
    shell::toplevel_tag::register(display);

    capture::image_capture_source::register(display);
    capture::image_copy_capture::register(display);
    capture::wlr_screencopy::register(display);
    capture::share::register(display);
    capture::share_launcher::register(display);

    #[cfg(feature = "testing")]
    test_control::register(display);
    macro_rules! add{($($t:ty=>$v:expr),*)=>{$(display.create_global::<State,$t,_>($v,Data(()));)*}}
    add!(wl_subcompositor::WlSubcompositor=>1,wl_compositor::WlCompositor=>6,wl_shm::WlShm=>1,wl_seat::WlSeat=>5,wl_data_device_manager::WlDataDeviceManager=>3,xdg_wm_base::XdgWmBase=>6,zxdg_decoration_manager_v1::ZxdgDecorationManagerV1=>1,zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1=>1,zwlr_layer_shell_v1::ZwlrLayerShellV1=>4);

    Ok(())
}

pub use shell::xdg_shell::Popup;

#[cfg(feature = "unit-tests")]
mod permission_tests;
