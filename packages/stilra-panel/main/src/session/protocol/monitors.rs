//! Which monitors have a panel.

use crate::State;
use stilra_config::MonitorChoice;
use stilra_wlclient::{Output, OutputId};

impl State {
    /// Keeps panels on the monitors `choice` names. Without any of them connected, the
    /// primary one has the panel, so that there always is one.
    pub(crate) fn choose_outputs(&mut self, choice: &MonitorChoice) {
        if *choice == MonitorChoice::All {
            // Also after a reload: outputs that had no panel get theirs.
            self.screens.choose(|_| true);
            return;
        }

        let primary = self.primary_output();
        let named = |output: &Output| {
            choice.includes(
                output.name(),
                output.description(),
                Some(output.id()) == primary,
            )
        };
        let found = self
            .screens
            .outputs()
            .iter()
            .any(|output| output.announced() && named(output));
        let unwanted = self
            .screens
            .choose(|output| named(output) || !found && Some(output.id()) == primary);

        for id in unwanted {
            self.remove_view(id);
        }
    }

    /// The output the compositor calls primary, else the first one.
    fn primary_output(&mut self) -> Option<OutputId> {
        let primary = self.primary.as_str();
        let outputs = self.screens.outputs();

        outputs
            .iter()
            .find(|output| output.name() == primary)
            .or_else(|| outputs.iter().find(|output| output.announced()))
            .map(Output::id)
    }
}
