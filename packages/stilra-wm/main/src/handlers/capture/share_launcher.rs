use crate::handlers::user_data::Data;
use crate::handlers::*;

use stilra_protocols::server::share_launcher::*;
use wm_share_launcher_v1::WmShareLauncherV1;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, WmShareLauncherV1, _>(1, Data(()));
}

restricted!(WmShareLauncherV1);

impl Dispatch<WmShareLauncherV1, Data<()>> for State {
    fn request(
        state: &mut State,
        _: &Client,
        _: &WmShareLauncherV1,
        request: wm_share_launcher_v1::Request,
        _: &Data<()>,
        handle: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let wm_share_launcher_v1::Request::EnsurePortal = request
            && let Err(e) = state.session.programs.ensure_portal(&mut handle.clone())
        {
            stilra_log::warn!("app", "wm-portal start failed: {e}");
        }
    }
}
