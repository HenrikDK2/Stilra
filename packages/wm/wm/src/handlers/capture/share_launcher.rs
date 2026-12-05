use crate::handlers::*;
use ::wayland_server;

// Rebuild the bindings when the XML changes (the scanner does not track it).
const _: &[u8] = include_bytes!("../../../protocols/wm-share-launcher-v1.xml");

mod __interfaces {
    wayland_scanner::generate_interfaces!("protocols/wm-share-launcher-v1.xml");
}

use __interfaces::*;
wayland_scanner::generate_server_code!("protocols/wm-share-launcher-v1.xml");
use wm_share_launcher_v1::WmShareLauncherV1;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, WmShareLauncherV1, _>(1, ());
}

restricted!(WmShareLauncherV1);

impl Dispatch<WmShareLauncherV1, ()> for State {
    fn request(
        state: &mut State,
        _: &Client,
        _: &WmShareLauncherV1,
        request: wm_share_launcher_v1::Request,
        _: &(),
        handle: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let wm_share_launcher_v1::Request::EnsurePortal = request
            && let Err(e) = state.programs.ensure_portal(&mut handle.clone())
        {
            stilra_log::warn!("app", "wm-portal start failed: {e}");
        }
    }
}
