use crate::state::State;
use wayland_protocols::xdg::decoration::zv1::server::*;
use wayland_protocols::xdg::shell::server::*;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::server::*;
use wayland_protocols_wlr::layer_shell::v1::server::*;
use wayland_server::DisplayHandle;
use wayland_server::protocol::*;

pub(crate) mod pass;
pub(crate) mod seat;
pub(crate) mod session;
#[cfg(feature = "testing")]
pub(crate) mod test_control;

pub fn register(display: &DisplayHandle, headless: bool, fake_kms: bool) -> std::io::Result<()> {
    if headless && fake_kms {
        wm_proto_base::handlers::output::drm_lease::register(display);
    }

    wm_proto_base::handlers::seat::pointer_gestures::protocol::register(display);
    wm_proto_base::handlers::seat::tablet::register(display);

    if headless {
        wm_lifecycle::virtual_pointer::register(display);
    }

    wm_shell_proto::activation::register(display);
    wm_surface_proto::alpha_modifier::register(display);
    wm_surface_proto::background_effect::register(display);
    wm_surface_proto::content_type::register(display);
    wm_surface_proto::color_management::register(display);
    wm_surface_proto::linux_dmabuf::register(display)?;
    wm_surface_proto::linux_drm_syncobj::register(display);
    wm_surface_proto::color_representation::register(display);
    wm_surface_proto::presentation::register(display);
    wm_surface_proto::commit_timing::register(display);
    wm_surface_proto::tearing_control::register(display);

    wm_surface_proto::viewporter::register(display);
    wm_surface_proto::single_pixel_buffer::register(display);
    seat::register(display);
    wm_dnd::toplevel_drag::register(display);
    wm_selection::ext_data_control::register(display);
    wm_selection::wlr_data_control::register(display);
    wm_selection::primary_selection::register(display);

    session::register(display);
    wm_proto_base::handlers::output::output_power::register(display);
    wm_lifecycle::panel_requests::register(display);
    wm_proto_base::handlers::desktop::panel::primary::register(display);
    wm_lifecycle::workspace::register(display);

    wm_proto_base::handlers::shell::toplevel_icon::register(display);
    wm_shell_proto::xdg_dialog::register(display);
    wm_shell_proto::xdg_foreign::register(display);
    wm_proto_base::handlers::shell::xwayland_shell::register(display);
    wm_shell_proto::foreign_toplevel::register(display);
    wm_shell_proto::foreign_toplevel_list::register(display);
    wm_shell_proto::toplevel_tag::register(display);

    wm_capture_proto::register(display);

    #[cfg(feature = "testing")]
    test_control::register(display);
    macro_rules! add{($data:path; $($t:ty=>$v:expr),*)=>{$(display.create_global::<State,$t,_>($v,$data(()));)*}}
    add!(wm_lifecycle::Data; wl_subcompositor::WlSubcompositor=>1,wl_compositor::WlCompositor=>6);
    wm_surface_proto::shm::register(display);
    add!(wm_lifecycle::Data; wl_seat::WlSeat=>5);
    display.create_global::<State, wl_data_device_manager::WlDataDeviceManager, _>(
        3,
        wm_dnd::Data(()),
    );
    add!(wm_lifecycle::Data; xdg_wm_base::XdgWmBase=>6);
    display.create_global::<State, zxdg_decoration_manager_v1::ZxdgDecorationManagerV1, _>(
        1,
        wm_shell_proto::Data(()),
    );
    add!(wm_lifecycle::Data; zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1=>1,zwlr_layer_shell_v1::ZwlrLayerShellV1=>4);

    Ok(())
}
