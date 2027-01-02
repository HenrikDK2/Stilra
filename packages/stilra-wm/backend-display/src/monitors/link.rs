//! A monitor whose link the driver lost: the next frame trains it with a new modeset.
use super::light::same_mode;
use crate::Display;
use std::cell::RefCell;
use stilra_sys::time::monotonic_ns;
use wm_backend_kms::devices::Devices;
use wm_dispatch_base::output_cycle::OutputEffects;
use wm_kms_plan::plan::Options;
use wm_state::State;

impl Display<'_> {
    /// Has the next frame of `output` set its mode again, which trains the link. The driver
    /// takes modes off the list that the link cannot carry any more.
    pub fn train_link<E: OutputEffects>(
        &mut self,
        output: u32,
        devices: &RefCell<Devices>,
        options: &Options,
        state: &mut State,
    ) {
        let now = monotonic_ns();
        let Some(head) = self.head_of_mut(output) else {
            return;
        };

        if let Some(at) = head.training.until(now) {
            return self.monitors.look_at(at);
        }

        head.training.failed(now);

        let Some(head) = self.head_of(output) else {
            return;
        };
        let (name, running) = (head.plan.name.clone(), head.plan.mode);
        stilra_log::warn!("kms", output = name, "the link to the monitor is lost");

        let smaller = self.wanted_mode(head, options).and_then(|(modes, mode)| {
            let listed = modes.iter().any(|mode| same_mode(mode, &running));
            (!listed)
                .then(|| self.switch_mode::<E>((output, mode), devices, options, state))
                .transpose()
        });

        if let Err(error) = smaller {
            stilra_log::warn!("kms", output = name, "a mode for the link: {error}");
        }

        if let Some(head) = self.head_of_mut(output) {
            head.power.lost_link();
        }
    }
}
