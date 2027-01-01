//! Outputs that are away, their scale policy, and the protocol objects describing them.
use crate::{
    color_protocol::OutputColor, fake_leases::FakeLeases, monitor_settings::MonitorSettings,
};
use wayland_protocols::xdg::xdg_output::zv1::server::zxdg_output_v1::ZxdgOutputV1;
use wayland_server::protocol::wl_output::WlOutput;
use wm_desktop_model::focus::WORKSPACES;
use wm_output::outputs::Output;

#[derive(Default)]
pub struct Displays {
    /// Outputs turned off or unplugged, kept to come back with their id.
    pub unplugged: Vec<Output>,
    /// Scale policy of the loaded config: X11 scale mode, transforms, primary
    /// scale. Live KMS scanout uses native orientation; rotation there is
    /// planned offline, so `output_transforms` is off on KMS.
    pub scaling: wm_output::apply::ScalePolicy,
    pub monitors: MonitorSettings,
    /// The last monitor is gone and off: the output that stays shows nothing.
    pub unlit: bool,
    /// Names of connected outputs that no workspace is left for.
    pub dark: Vec<String>,
    pub wl: Vec<WlOutput>,
    pub xdg: Vec<ZxdgOutputV1>,
    pub leases: FakeLeases,
    pub color: OutputColor,
}

impl Displays {
    /// What to tell the user about outputs that stay off for lack of a workspace.
    pub fn dark_outputs(&self) -> Option<String> {
        (!self.dark.is_empty()).then(|| {
            format!(
                "No workspace is left for {}: {WORKSPACES} other monitors show one each.",
                self.dark.join(", ")
            )
        })
    }
}
