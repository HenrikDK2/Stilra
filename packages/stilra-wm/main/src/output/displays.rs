use super::outputs::Output;
use wayland_server::protocol::wl_output::WlOutput;

/// Outputs that are away, their scale policy, and the protocol objects describing outputs.
#[derive(Default)]
pub(crate) struct Displays {
    /// Outputs turned off or unplugged, kept to come back with their id.
    pub(crate) unplugged: Vec<Output>,
    /// Scale policy of the loaded config: X11 scale mode, transforms, primary
    /// scale. Live KMS scanout uses native orientation; rotation there is
    /// planned offline, so `output_transforms` is off on KMS.
    pub(crate) scaling: wm_output::apply::ScalePolicy,
    pub(crate) wl: Vec<WlOutput>,
    pub(crate) xdg: Vec<crate::handlers::output::XdgOutput>,
    pub(crate) leases: crate::handlers::drm_lease::FakeLeases,
    pub(crate) color: crate::handlers::color_management::OutputColor,
}
