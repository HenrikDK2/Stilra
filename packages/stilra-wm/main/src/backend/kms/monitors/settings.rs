//! Follows what the user sets for a monitor while it runs: its mode, and on or off.
use super::light::same_mode;
use crate::{
    backend::kms::{
        Head, Options, Plan, Session, devices::Devices, plan, prepared::Prepared,
        start::PreparedPlanes,
    },
    state::State,
};
use std::cell::RefCell;
use stilra_sys_display::drm::Mode;
use wm_core::config;
use wm_kms::heads::routes::Route;
use wm_kms::plan::{Wanted, configured};

impl Session<'_> {
    /// Brings the lit monitors in line with the outputs the desktop has and their settings.
    pub(super) fn follow_settings(
        &mut self,
        devices: &RefCell<Devices>,
        options: &mut Options,
        state: &mut State,
    ) {
        // The last output stays for the windows when nothing is connected.
        let on = |output| {
            let mut outputs = state.outputs.iter();
            outputs.any(|known| known.id == output && known.connected)
        };
        let off: Vec<u32> = self
            .heads()
            .map(|head| head.output)
            .filter(|output| !on(*output))
            .collect();
        let lit = self.others.len() + 1 - off.len();

        for output in off {
            if !self.others.is_empty() {
                self.take_down(output, state);
            }
        }

        // One that was turned on again.
        if state
            .outputs
            .iter()
            .filter(|output| output.connected)
            .count()
            > lit
        {
            self.monitors.look = true;
        }

        let named = state.displays.monitors.named();

        if self.monitors.applied.as_deref() != Some(named) {
            options.named = named.to_vec();
            let started = self.monitors.applied.replace(named.to_vec()).is_none();

            self.monitors.look = true;
            // A session starts with the modes of its settings.
            if !started && let Err(error) = self.follow_modes(devices, options, state) {
                stilra_log::warn!("kms", "modes stay as they are: {error}");
            }
        }
    }

    /// Whether the monitor of `output` has a mode like `asked`. One that is off may have it.
    pub(crate) fn offers(&self, output: u32, asked: config::Mode) -> Result<(), String> {
        let Some(head) = self.head_of(output) else {
            return Ok(());
        };
        let plan = &head.plan;
        let connector = plan.card.connector(plan.connector);
        let modes = connector.map_err(|error| error.to_string())?.modes;

        match configured::matching(&modes, asked) {
            Some(_) => Ok(()),
            None => Err(format!("{} has no such mode", plan.name)),
        }
    }

    fn follow_modes(
        &mut self,
        devices: &RefCell<Devices>,
        options: &Options,
        state: &mut State,
    ) -> plan::Result<()> {
        let mut changes = Vec::new();

        for head in self.heads() {
            let (_, mode) = self.wanted_mode(head, options)?;

            if !same_mode(&mode, &head.plan.mode) {
                changes.push((head.output, mode));
            }
        }

        for (output, mode) in changes {
            if let Err(error) = self.switch_mode((output, mode), devices, options, state) {
                let name = self.head_of(output);
                let name = name.map_or("", |head| &head.plan.name);
                state.show_notice(&format!("{name}: the mode stays as it is ({error})"));
            }
        }

        Ok(())
    }

    /// The monitor of `output` takes `mode` with its next frame. A refusal changes nothing.
    fn switch_mode(
        &mut self,
        (output, mode): (u32, Mode),
        devices: &RefCell<Devices>,
        options: &Options,
        state: &mut State,
    ) -> plan::Result<()> {
        let plan = self.replan((output, mode), devices, options, state)?;
        let taken = self.overlays_beside(output, state);
        let planes = PreparedPlanes::beside(options, state.render.gpu.is_some(), &plan, &taken)?;
        let prepared = Prepared::new(plan)?;
        prepared.test_modeset()?;

        let head = self.head_of_mut(output);
        let head = head.ok_or("the monitor is gone")?;
        head.disarm_for_replacement()?;
        state.in_view(output, |state| {
            head.install(prepared, state);
            planes.install(state);
        });

        self.tell_desktop(&[], false, state);
        Ok(())
    }

    /// Has the next frame of `output` set its mode again, which trains the link. The driver
    /// takes modes off the list that the link cannot carry any more.
    pub(super) fn train_link(
        &mut self,
        output: u32,
        devices: &RefCell<Devices>,
        options: &Options,
        state: &mut State,
    ) {
        let Some(head) = self.head_of(output) else {
            return;
        };
        let (name, running) = (head.plan.name.clone(), head.plan.mode);
        stilra_log::warn!("kms", output = name, "the link to the monitor is lost");

        let smaller = self.wanted_mode(head, options).and_then(|(modes, mode)| {
            let listed = modes.iter().any(|mode| same_mode(mode, &running));
            (!listed)
                .then(|| self.switch_mode((output, mode), devices, options, state))
                .transpose()
        });

        if let Err(error) = smaller {
            stilra_log::warn!("kms", output = name, "a mode for the link: {error}");
        }

        if let Some(head) = self.head_of_mut(output) {
            head.power.lost_link();
        }
    }

    /// The modes of a monitor now, and the one the settings choose.
    fn wanted_mode(&self, head: &Head<'_>, options: &Options) -> plan::Result<(Vec<Mode>, Mode)> {
        let plan = &head.plan;
        let connector = plan.card.connector(plan.connector)?;
        let caps = connector.edid.as_deref();
        let caps = caps.and_then(|bytes| stilra_display::parse(bytes).ok());
        let mode = options.mode_of(&plan.name, caps.as_ref(), &connector.modes)?;

        Ok((connector.modes, mode))
    }

    /// A new plan for the running monitor of `output`, without the hardware of the others.
    pub(in crate::backend::kms) fn replan(
        &self,
        (output, mode): (u32, Mode),
        devices: &RefCell<Devices>,
        options: &Options,
        state: &mut State,
    ) -> plan::Result<Plan> {
        let beside = self.routes_beside(output, state);
        let head = self.head_of(output).ok_or("the monitor is gone")?;
        let wanted = Wanted {
            held: &beside,
            only: Some((head.plan.connector, mode)),
            ..Wanted::ONE
        };
        let found = devices.borrow().find(options, &head.plan.card, &wanted)?;
        let mut plan = found
            .and_then(|mut found| found.lit.pop())
            .ok_or("the monitor cannot show it")?;
        plan.inherit_restore(&head.plan);

        Ok(plan)
    }

    /// The overlay planes the monitors beside that of `output` use.
    pub(in crate::backend::kms) fn overlays_beside(
        &self,
        output: u32,
        state: &mut State,
    ) -> Vec<u32> {
        let routes = self.routes_beside(output, state);
        routes
            .into_iter()
            .flat_map(|route| route.overlays)
            .collect()
    }

    fn routes_beside(&self, output: u32, state: &mut State) -> Vec<Route> {
        self.routes(state)
            .into_iter()
            .zip(self.heads())
            .filter_map(|(route, head)| (head.output != output).then_some(route))
            .collect()
    }
}
