//! Finds the monitors that are connected but not lit, and the next one that can come on.
use super::light::Ready;
use crate::backend::kms::Options;
use crate::backend::kms::Plan;
use crate::backend::kms::Session;
use crate::backend::kms::devices::Devices;
use crate::backend::kms::plan::Result;
use crate::backend::kms::scanout::retirement::overlay_planes;
use crate::render::views::ViewsState as _;
use crate::state::State;
use std::cell::RefCell;
use stilra_sys::time::monotonic_ns;
use wm_core::config::monitor_settings;
use wm_core::focus::WORKSPACES;
use wm_kms::heads::lid;
use wm_kms::heads::routes::Route;
use wm_kms::plan::Wanted;
use wm_output::outputs::built_in;

/// Monitors that are not lit.
#[derive(Default)]
pub(super) struct New {
    /// The next one to come on.
    pub(super) ready: Option<Ready>,
    /// They follow once it runs.
    pub(super) coming: Vec<Plan>,
    /// Turned off by the user.
    pub(super) off: Vec<Plan>,
    /// The names of others, and why they stay dark.
    pub(super) dark: Vec<(String, String)>,
    /// One of them deserves another try once the driver is done.
    pub(super) again: bool,
}

impl Session<'_> {
    /// The monitors that are connected but not lit. One comes on at a time: only beside those
    /// that run already the driver can tell whether it has the hardware for it.
    pub(super) fn find_new(
        &mut self,
        devices: &RefCell<Devices>,
        options: &mut Options,
        state: &mut State,
    ) -> New {
        // The desktop hears about the lit monitors in any case.
        let mut found = match self.find_more(devices, options) {
            Ok(found) => {
                let found = found.unwrap_or_default();
                let lit = self.lit();
                self.monitors.rests.keep(|name| {
                    lit.iter().any(|(_, lit)| lit == name)
                        || found.lit.iter().any(|plan| plan.name == name)
                        || found.dark.iter().any(|dark| dark.name == name)
                });
                found
            }
            Err(error) => {
                stilra_log::warn!("kms", "looking for more monitors: {error}");
                self.monitors.try_later(monotonic_ns());
                Default::default()
            }
        };
        let rests = &self.monitors.rests;
        found
            .lit
            .sort_by_key(|plan| (rests.failed_before(&plan.name), built_in(&plan.name)));
        let mut new = New::default();
        let settled = self.settled();

        for plan in found.lit {
            let name = plan.name.clone();
            let useless = {
                let lit = self.heads().map(|head| &head.plan);
                let lit = lit.chain(new.ready.iter().map(Ready::plan));
                lid::hidden(&name, lit.map(|plan| plan.name.as_str()))
            };

            if useless && self.monitors.lid.closed(devices, self.poll) {
                continue;
            }

            let settings = monitor_settings(&options.named, &name, &plan.description);

            if settings.is_some_and(|settings| settings.enabled == Some(false)) {
                new.off.push(plan);
                continue;
            }

            let resting = self.monitors.rests.resting(&name, monotonic_ns());

            if let Some((reason, until)) = resting {
                new.dark.push((name, reason.to_owned()));
                self.monitors.look_at(until);
                continue;
            }

            if !settled || new.ready.is_some() {
                // One the driver refused before is not announced until it takes it.
                // perf-ok: small fixed list (the monitors that stay dark).
                match self.monitors.dark.iter().find(|(dark, _)| *dark == name) {
                    Some(refused) => new.dark.push(refused.clone()),
                    None => new.coming.push(plan),
                }

                new.again = true;
                continue;
            }

            match self.ready(plan, devices, options, state) {
                Ok(monitor) => new.ready = Some(monitor),
                Err(reason) => new.dark.push((name, reason.to_string())),
            }
        }

        for refused in found.dark {
            new.dark.push((refused.name, refused.reason.to_string()));
        }

        new
    }

    /// Whether the driver is done with the last change of every monitor.
    pub(super) fn settled(&self) -> bool {
        self.heads()
            .all(|head| !head.modeset && head.pending.is_none())
    }

    /// Hardware of the lit monitors.
    pub(super) fn routes(&self, state: &mut State) -> Vec<Route> {
        self.heads()
            .map(|head| {
                let overlays = state.in_view(head.output, |state| overlay_planes(state));
                head.plan.route(overlays)
            })
            .collect()
    }

    fn find_more(
        &mut self,
        devices: &RefCell<Devices>,
        options: &mut Options,
    ) -> Result<Option<wm_kms::plan::Found>> {
        self.monitors.check_fault("find")?;
        let held: Vec<Route> = self
            .heads()
            .map(|head| head.plan.route(Vec::new()))
            .collect();
        let wanted = Wanted {
            held: &held,
            limit: WORKSPACES.saturating_sub(held.len()),
            first: None,
            only: None,
        };

        if wanted.limit == 0 {
            return Ok(None);
        }

        // `--mode` is about the monitor the session started with.
        let mode = options.mode.take();
        let found = devices
            .borrow()
            .find(options, &self.head.plan.card, &wanted);
        options.mode = mode;
        found
    }
}
