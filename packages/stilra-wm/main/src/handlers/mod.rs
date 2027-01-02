use crate::state::State;
use crate::user_data::Data;
use wayland_protocols::xdg::decoration::zv1::server::*;
use wayland_protocols::xdg::shell::server::*;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::*;
use wayland_protocols_wlr::layer_shell::v1::server::*;
use wayland_server::protocol::*;
use wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
};

#[cfg(feature = "unit-tests")]
mod capture;
pub(crate) mod cleanup;
pub(crate) mod desktop;
pub(crate) mod output;
pub(crate) mod pass;
pub(crate) mod pending;
pub(crate) mod role;
pub(crate) mod seat;
pub(crate) mod selection;
pub(crate) mod session;
pub(crate) mod shell;
pub(crate) mod surface;
#[cfg(feature = "testing")]
pub(crate) mod test_control;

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
    seat::register(display);
    selection::toplevel_drag::register(display);
    selection::ext_data_control::register(display);
    selection::wlr_data_control::register(display);
    selection::primary_selection::register(display);

    session::register(display);
    output::output_power::register(display);
    desktop::panel::requests::register(display);
    desktop::panel::primary::register(display);
    desktop::workspace::register(display);

    shell::toplevel_icon::register(display);
    shell::xdg_dialog::register(display);
    shell::xdg_foreign::register(display);
    shell::xwayland_shell::register(display);
    shell::foreign_toplevel::register(display);
    shell::foreign_toplevel_list::register(display);
    shell::toplevel_tag::register(display);

    wm_capture_proto::register(display);

    #[cfg(feature = "testing")]
    test_control::register(display);
    macro_rules! add{($($t:ty=>$v:expr),*)=>{$(display.create_global::<State,$t,_>($v,Data(()));)*}}
    add!(wl_subcompositor::WlSubcompositor=>1,wl_compositor::WlCompositor=>6);
    surface::shm::register(display);
    add!(wl_seat::WlSeat=>5);
    display.create_global::<State, wl_data_device_manager::WlDataDeviceManager, _>(
        3,
        wm_dnd::Data(()),
    );
    add!(xdg_wm_base::XdgWmBase=>6);
    display.create_global::<State, zxdg_decoration_manager_v1::ZxdgDecorationManagerV1, _>(
        1,
        wm_shell_proto::Data(()),
    );
    add!(zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1=>1,zwlr_layer_shell_v1::ZwlrLayerShellV1=>4);

    Ok(())
}

pub use wm_shell_model::popup::Popup;

#[cfg(feature = "unit-tests")]
mod permission_tests;
