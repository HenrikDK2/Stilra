use super::outputs::{self, Output};
use wayland_server::protocol::wl_output::WlOutput;
use wm_core::config::{Config, NamedOutput, WorkspaceMode};
use wm_core::focus::{WORKSPACES, WorkspaceRules, WorkspaceSet};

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

/// The `output` blocks of the loaded config, for monitors that connect later.
#[derive(Default)]
pub(crate) struct MonitorSettings {
    named: Vec<NamedOutput>,
    workspaces: WorkspaceMode,
}

impl MonitorSettings {
    /// Takes the settings of `config`; returns whether they changed.
    pub(crate) fn configure(&mut self, config: &Config) -> bool {
        let changed = self.named != config.named_outputs || self.workspaces != config.workspaces;

        if changed {
            self.named.clone_from(&config.named_outputs);
            self.workspaces = config.workspaces;
        }

        changed
    }

    pub(crate) fn of(&self, output: &Output) -> Option<NamedOutput> {
        output.settings(&self.named)
    }

    /// How the connected `outputs` divide the workspaces.
    pub(crate) fn rules(&self, outputs: &[Output]) -> WorkspaceRules {
        let primary = outputs.get(outputs::primary(outputs, &self.named));
        let mut listed = WorkspaceSet::default();

        for workspace in self
            .named
            .iter()
            .flat_map(|output| output.workspaces.iter())
        {
            listed.insert(workspace);
        }

        WorkspaceRules {
            mode: self.workspaces,
            primary: primary.map_or(0, |output| output.id),
            primary_chosen: primary
                .and_then(|output| self.of(output))
                .is_some_and(|settings| settings.primary),
            listed,
        }
    }
}
