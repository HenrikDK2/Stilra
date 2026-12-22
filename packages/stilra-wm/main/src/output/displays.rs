use super::{outputs::Output, settings::MonitorSettings};
use wayland_server::protocol::wl_output::WlOutput;
use wm_core::focus::WORKSPACES;

/// Outputs that are away, their scale policy, and the protocol objects describing outputs.
#[derive(Default)]
pub(crate) struct Displays {
    /// Outputs turned off or unplugged, kept to come back with their id.
    pub(crate) unplugged: Vec<Output>,
    /// Scale policy of the loaded config: X11 scale mode, transforms, primary
    /// scale. Live KMS scanout uses native orientation; rotation there is
    /// planned offline, so `output_transforms` is off on KMS.
    pub(crate) scaling: wm_output::apply::ScalePolicy,
    pub(crate) monitors: MonitorSettings,
    /// The last monitor is gone and off: the output that stays shows nothing.
    pub(crate) unlit: bool,
    /// Names of connected outputs that no workspace is left for.
    pub(super) dark: Vec<String>,
    pub(crate) wl: Vec<WlOutput>,
    pub(crate) xdg: Vec<crate::handlers::output::XdgOutput>,
    pub(crate) leases: crate::handlers::drm_lease::FakeLeases,
    pub(crate) color: crate::handlers::color_management::OutputColor,
}

impl Displays {
    /// What to tell the user about outputs that stay off for lack of a workspace.
    pub(crate) fn dark_outputs(&self) -> Option<String> {
        (!self.dark.is_empty()).then(|| {
            format!(
                "No workspace is left for {}: {WORKSPACES} other monitors show one each.",
                self.dark.join(", ")
            )
        })
    }
}
