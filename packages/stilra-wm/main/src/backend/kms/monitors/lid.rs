//! Which monitors a closed lid hides.
use crate::backend::kms::session::Session;
use std::cell::RefCell;
use wm_backend_kms::devices::Devices;
use wm_kms::heads::lid::hidden;

impl Session<'_> {
    pub(super) fn lit(&self) -> Vec<(u32, String)> {
        self.heads()
            .map(|head| (head.output, head.plan.name.clone()))
            .collect()
    }

    /// Those of the `lit` monitors that a closed lid hides.
    pub(super) fn behind_lid(
        &mut self,
        lit: &[(u32, String)],
        devices: &RefCell<Devices>,
    ) -> Vec<u32> {
        let names = || lit.iter().map(|(_, name)| name.as_str());
        let outputs: Vec<u32> = lit
            .iter()
            .filter(|(_, name)| hidden(name, names()))
            .map(|(output, _)| *output)
            .collect();

        if outputs.is_empty() || !self.monitors.lid.closed(devices, self.poll) {
            return Vec::new();
        }

        outputs
    }
}
