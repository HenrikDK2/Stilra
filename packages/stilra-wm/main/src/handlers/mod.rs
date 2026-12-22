use crate::state::State;
use wayland_protocols::xdg::{decoration::zv1::server::*, shell::server::*};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::*;
use wayland_protocols_wlr::layer_shell::v1::server::*;
use wayland_server::protocol::*;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
};

/// Bind a unit-data global for `State`, with an optional visibility function and a bind
/// hook that runs after the resource is initialized.
macro_rules! global_impl {
    ($interface:ty, |$server:ident, $object:ident| $body:block $(, visible = $visible:path)? $(,)?) => {
        impl ::wayland_server::GlobalDispatch<$interface, ()> for crate::state::State {
            fn bind(
                $server: &mut Self,
                _: &::wayland_server::DisplayHandle,
                _: &::wayland_server::Client,
                new: ::wayland_server::New<$interface>,
                _: &(),
                init: &mut ::wayland_server::DataInit<'_, Self>,
            ) {
                let $object = init.init(new, ());
                $body
            }

            $(
                fn can_view(client: ::wayland_server::Client, _: &()) -> bool {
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
            visible = crate::handlers::security_context::unrestricted,
        );
    };
    ($interface:ty) => {
        global_impl!(
            $interface,
            |_state, _object| {},
            visible = crate::handlers::security_context::unrestricted,
        );
    };
}

/// Request dispatch; every request first marks the surface it leaves with pending state
/// (`pending::note`).
macro_rules! requests {
    ($interface:ty) => {
        requests!($interface, (), |_state, _object, _request, _data, _init| {});
    };
    ($interface:ty, $data:ty,
        |$state:ident, $object:ident, $request:ident, $user_data:ident, $init:ident| $body:block
        $(, on_destroy = $destroy:ident)?
    ) => {
        impl ::wayland_server::Dispatch<$interface, $data> for crate::state::State {
            fn request(
                $state: &mut Self,
                _: &::wayland_server::Client,
                $object: &$interface,
                $request: <$interface as ::wayland_server::Resource>::Request,
                $user_data: &$data,
                _: &::wayland_server::DisplayHandle,
                $init: &mut ::wayland_server::DataInit<'_, Self>,
            ) {
                crate::handlers::pending::note($state, $object, $request.opcode());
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
        requests!($module::$iface, (), |state,
                                        object,
                                        request,
                                        _data,
                                        init| {
            if let $module::Request::$get { id, surface } = request {
                init.init(id, surface.clone());

                if let Some($surface) = state.surface_mut(&surface)
                    && !$claim
                {
                    object.post_error($duplicate, $message);
                }
            }
        });
    };
}

mod capture;
mod desktop;
pub(crate) mod output;
pub(crate) mod pending;
pub(crate) mod protocol_trace;
mod seat;
mod selection;
mod session;
mod shell;
pub mod staged;
mod surface;
#[cfg(feature = "testing")]
pub(crate) mod test_control;

pub(crate) use capture::share;
pub(crate) use desktop::panel;
pub(crate) use output::drm_lease;
pub(crate) use seat::cursor_shape;
pub(crate) use seat::cursor_surface;
pub(crate) use seat::input_lock;
pub(crate) use seat::input_method;
pub(crate) use seat::pointer_gestures;
pub(crate) use seat::tablet;
pub(crate) use seat::virtual_input::{Refresh as VirtualRefresh, VirtualInput};
pub(crate) use selection::dnd;
pub(crate) use selection::dnd_grab;
pub(crate) use session::security_context;
pub(crate) use session::session_lock;
pub(crate) use session::system_bell;
pub(crate) use shell::activation;
pub(crate) use shell::foreign_toplevel;
pub(crate) use shell::toplevel_icon;
pub(crate) use shell::xdg_dialog::ModalBlocks;
pub(crate) use shell::xdg_foreign;
pub(crate) use surface::alpha_modifier;
pub(crate) use surface::color_management;
pub(crate) use surface::color_representation;
pub(crate) use surface::commit_timing;
pub(crate) use surface::content_type;
pub(crate) use surface::linux_dmabuf;
pub(crate) use surface::linux_drm_syncobj;
pub(crate) use surface::presentation;
pub(crate) use surface::single_pixel_buffer;
pub(crate) use surface::subsurface_commit;
pub(crate) use surface::tearing_control;
pub(crate) use surface::viewporter;

pub fn register(d: &DisplayHandle, headless: bool, fake_kms: bool) -> std::io::Result<()> {
    if headless && fake_kms {
        output::drm_lease::register(d);
    }

    seat::pointer_gestures::register(d);
    seat::tablet::register(d);

    if headless {
        seat::virtual_pointer::register(d);
    }

    shell::activation::register(d);
    surface::alpha_modifier::register(d);
    surface::background_effect::register(d);
    surface::content_type::register(d);
    surface::color_management::register(d);
    surface::linux_dmabuf::register(d)?;
    surface::linux_drm_syncobj::register(d);
    surface::color_representation::register(d);
    seat::cursor_shape::register(d);
    surface::presentation::register(d);
    surface::commit_timing::register(d);
    selection::toplevel_drag::register(d);
    surface::tearing_control::register(d);
    session::idle_notify::register(d);
    session::idle_inhibit::register(d);
    output::output_power::register(d);
    surface::viewporter::register(d);
    shell::toplevel_icon::register(d);
    desktop::panel::register(d);
    desktop::workspace::register(d);
    shell::xdg_dialog::register(d);
    shell::xdg_foreign::register(d);
    shell::xwayland_shell::register(d);
    shell::foreign_toplevel::register(d);
    capture::image_capture_source::register(d);
    seat::input_lock::register(d);
    seat::input_method::register(d);
    shell::foreign_toplevel_list::register(d);
    capture::image_copy_capture::register(d);
    capture::wlr_screencopy::register(d);
    selection::ext_data_control::register(d);
    selection::wlr_data_control::register(d);
    selection::primary_selection::register(d);
    capture::share::register(d);
    capture::share_launcher::register(d);
    session::session_lock::register(d);
    surface::single_pixel_buffer::register(d);
    session::security_context::register(d);
    session::system_bell::register(d);
    shell::toplevel_tag::register(d);
    #[cfg(feature = "testing")]
    test_control::register(d);
    macro_rules! add{($($t:ty=>$v:expr),*)=>{$(d.create_global::<State,$t,_>($v,());)*}}
    add!(wl_subcompositor::WlSubcompositor=>1,wl_compositor::WlCompositor=>6,wl_shm::WlShm=>1,wl_seat::WlSeat=>5,wl_data_device_manager::WlDataDeviceManager=>3,xdg_wm_base::XdgWmBase=>6,zxdg_decoration_manager_v1::ZxdgDecorationManagerV1=>1,zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1=>1,zwlr_layer_shell_v1::ZwlrLayerShellV1=>4);

    Ok(())
}

pub(crate) use surface::shm::DIFF_MIN_ROWS;
pub(crate) use surface::shm::ShmRetirement;
pub(crate) use surface::shm::warm as shm_warm;
pub use surface::shm::{Buffer, Image};

pub use surface::subcompositor::Subsurface;

pub use selection::data_device::Clipboard;
pub use shell::xdg_shell::Popup;

#[cfg(feature = "unit-tests")]
mod permission_tests;
