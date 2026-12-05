use crate::state::State;
use wayland_protocols::xdg::{decoration::zv1::server::*, shell::server::*};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::*;
use wayland_protocols_wlr::layer_shell::v1::server::*;
use wayland_server::protocol::*;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
};

macro_rules! global {
    ($iface:ty,|$s:ident,$obj:ident|$body:block) => {
        impl GlobalDispatch<$iface, ()> for State {
            fn bind(
                $s: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                new: New<$iface>,
                _: &(),
                init: &mut DataInit<'_, Self>,
            ) {
                let $obj = init.init(new, ());
                $body
            }
        }
    };
    ($iface:ty) => {
        global!($iface, |_s, _obj| {});
    };
}

/// Like `global!`, for globals that act on the whole session (capture, input
/// injection, window control, shell roles): hidden from sandboxed clients
/// that connected through `wp_security_context_v1`.
macro_rules! restricted {
    ($iface:ty,|$s:ident,$obj:ident|$body:block) => {
        impl GlobalDispatch<$iface, ()> for State {
            fn bind(
                $s: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                new: New<$iface>,
                _: &(),
                init: &mut DataInit<'_, Self>,
            ) {
                let $obj = init.init(new, ());
                $body
            }

            fn can_view(client: Client, _: &()) -> bool {
                security_context::unrestricted(&client)
            }
        }
    };
    ($iface:ty) => {
        restricted!($iface, |_s, _obj| {});
    };
}

macro_rules! requests {
 ($module:ident::$iface:ident,$data:ty,|$s:ident,$obj:ident,$req:ident,$ud:ident,$init:ident|$body:block)=>{
 impl Dispatch<$module::$iface,$data> for State{
 fn request($s:&mut Self,_:&Client,$obj:&$module::$iface,$req:$module::Request,$ud:&$data,_:&DisplayHandle,$init:&mut DataInit<'_,Self>)$body
 }};
 ($module:ident::$iface:ident)=>{requests!($module::$iface,(),|_s,_obj,_req,_ud,_init|{});};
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

pub(crate) mod activation;
pub mod alpha_modifier;
pub mod background_effect;
pub mod color_management;
pub mod color_representation;
pub(crate) mod commit_timing;
mod compositor;
pub mod content_type;
pub(crate) mod cursor_shape;
pub(crate) mod cursor_surface;
mod data_control;
mod data_device;
mod decoration;
pub(crate) mod dnd;
pub(crate) mod dnd_grab;
mod dnd_offer;
pub(crate) mod drm_lease;
mod ext_data_control;
pub mod foreign_toplevel;
mod foreign_toplevel_list;
mod idle_inhibit;
mod idle_notify;
mod image_capture_source;
pub(crate) mod image_copy_capture;
pub(crate) mod input_lock;
pub(crate) mod input_method;
mod layer_shell;
pub(crate) mod linux_dmabuf;
pub(crate) mod linux_drm_syncobj;
pub mod output;
mod output_power;
pub mod panel;
pub(crate) mod pointer_gestures;
mod positioner;
pub mod presentation;
mod primary_selection;
pub(crate) mod protocol_trace;
mod seat;
pub(crate) mod security_context;
pub(crate) mod session_lock;
pub(crate) mod share;
mod share_launcher;
mod shell;
mod shm;
pub(crate) mod single_pixel_buffer;
pub mod staged;
mod subcompositor;
pub(crate) mod subsurface_commit;
pub(crate) mod system_bell;
pub(crate) mod tablet;
pub mod tearing_control;
mod toplevel;
mod toplevel_drag;
pub(crate) mod toplevel_icon;
mod toplevel_tag;
pub(crate) mod viewporter;
mod virtual_keyboard;
pub mod virtual_pointer;
mod wlr_data_control;
mod wlr_screencopy;
mod workspace;
mod xdg_dialog;
pub(crate) mod xdg_foreign;
mod xwayland_shell;
pub fn register(d: &DisplayHandle, headless: bool, fake_kms: bool) -> std::io::Result<()> {
    if headless && fake_kms {
        drm_lease::register(d);
    }

    pointer_gestures::register(d);
    tablet::register(d);

    if headless {
        virtual_pointer::register(d);
    }

    activation::register(d);
    alpha_modifier::register(d);
    background_effect::register(d);
    content_type::register(d);
    color_management::register(d);
    linux_dmabuf::register(d)?;
    linux_drm_syncobj::register(d);
    color_representation::register(d);
    cursor_shape::register(d);
    presentation::register(d);
    commit_timing::register(d);
    toplevel_drag::register(d);
    tearing_control::register(d);
    idle_notify::register(d);
    idle_inhibit::register(d);
    output_power::register(d);
    viewporter::register(d);
    toplevel_icon::register(d);
    panel::register(d);
    workspace::register(d);
    xdg_dialog::register(d);
    xdg_foreign::register(d);
    xwayland_shell::register(d);
    foreign_toplevel::register(d);
    image_capture_source::register(d);
    input_lock::register(d);
    input_method::register(d);
    foreign_toplevel_list::register(d);
    image_copy_capture::register(d);
    wlr_screencopy::register(d);
    ext_data_control::register(d);
    wlr_data_control::register(d);
    primary_selection::register(d);
    share::register(d);
    share_launcher::register(d);
    session_lock::register(d);
    single_pixel_buffer::register(d);
    security_context::register(d);
    system_bell::register(d);
    toplevel_tag::register(d);
    macro_rules! add{($($t:ty=>$v:expr),*)=>{$(d.create_global::<State,$t,_>($v,());)*}}
    add!(wl_subcompositor::WlSubcompositor=>1,wl_compositor::WlCompositor=>6,wl_shm::WlShm=>1,wl_seat::WlSeat=>5,wl_data_device_manager::WlDataDeviceManager=>3,xdg_wm_base::XdgWmBase=>3,zxdg_decoration_manager_v1::ZxdgDecorationManagerV1=>1,zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1=>1,zwlr_layer_shell_v1::ZwlrLayerShellV1=>4);

    Ok(())
}

pub use shm::Buffer;

pub use subcompositor::Subsurface;

pub use data_device::Clipboard;
pub use shell::Popup;
