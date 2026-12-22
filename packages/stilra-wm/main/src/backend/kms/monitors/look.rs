//! Compares the monitors that are connected with the ones that are lit.
use super::light::Ready;
use crate::{
    backend::kms::{Head, Options, Plan, Session, devices::Devices, plan::Result},
    output::hotplug::Connected,
    state::State,
};
use std::cell::RefCell;
use stilra_sys::time::monotonic_ns;
use stilra_sys_display::drm;
use wm_core::focus::WORKSPACES;
use wm_kms::heads::{absence, lid, routes::Route};
use wm_kms::plan::{Wanted, rotation};
use wm_output::outputs::built_in;

/// `drmModeConnection`: nothing is plugged in.
const DISCONNECTED: u32 = 2;

/// `link-status`: the monitor needs a modeset, perhaps in a smaller mode.
const LINK_BAD: u64 = 1;

/// What a look says about a monitor that is lit.
enum Line {
    Up,
    /// Connected, but the driver lost the link: it shows nothing.
    Broken,
    /// Down, but it may return until then.
    Down(u64),
    /// Unplugged, or another monitor is there now.
    Gone,
}

fn line(head: &Head<'_>, now: u64) -> Line {
    let plan = &head.plan;
    let connector = match plan.card.connector(plan.connector) {
        Ok(connector) => connector,
        // A dock took the connector away with the monitor.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Line::Gone,
        Err(error) => {
            stilra_log::warn!("kms", output = plan.name, "connector state: {error}");
            return Line::Up;
        }
    };

    if connector.connection != DISCONNECTED {
        let link = connector.properties.get(drm::LINK_STATUS);

        return if replaced(plan, &connector) {
            Line::Gone
        } else if link.is_some_and(|link| link.value == LINK_BAD) {
            Line::Broken
        } else {
            Line::Up
        };
    }

    match absence::verdict(head.lit_since, now) {
        absence::Verdict::Unplugged => Line::Gone,
        absence::Verdict::Wait(until) => Line::Down(until),
        absence::Verdict::Asleep => Line::Up,
    }
}

/// Whether the EDID is that of another monitor. One that cannot be read says nothing.
fn replaced(plan: &Plan, connector: &drm::Connector) -> bool {
    let now = connector
        .edid
        .as_deref()
        .and_then(|bytes| stilra_display::parse(bytes).ok())
        .map(|caps| stilra_display::EdidIdentity::of(&caps));

    match (&plan.identity, now) {
        (Some(known), Some(now)) => *known != now,
        _ => false,
    }
}

fn connected(output: u32, plan: &Plan) -> Connected {
    Connected {
        id: output,
        name: plan.name.clone(),
        description: plan.description.clone(),
        size: (plan.mode.hdisplay.into(), plan.mode.vdisplay.into()),
        refresh_mhz: plan.refresh_mhz(),
    }
}

impl Session<'_> {
    /// Turns off what is gone, lights what is new, and tells the desktop.
    pub(super) fn look(
        &mut self,
        devices: &RefCell<Devices>,
        options: &mut Options,
        state: &mut State,
    ) -> Result<()> {
        let (gone, broken) = self.lines(devices);
        let all_gone = gone.len() == self.others.len() + 1;

        for output in gone {
            stilra_log::info!("kms", output = output, "monitor gone");

            if self.others.is_empty() {
                break;
            }

            self.take_down(output, state);
        }

        for output in broken {
            self.train_link(output, devices, options, state);
        }

        let (ready, mut dark) = if all_gone {
            Default::default()
        } else {
            self.find_ready(devices, options, state)
        };
        let numbers = self.numbers(&ready, devices);
        let ready: Vec<_> = ready.into_iter().zip(numbers).collect();
        self.tell_desktop(&ready, all_gone, state);

        let mut failed = false;

        for monitor in ready {
            let name = monitor.0.plan().name.clone();

            if let Err(error) = self.add(monitor, options, state) {
                stilra_log::warn!("kms", output = name, "adding the monitor: {error}");
                dark.push(format!("{name}: {error}"));
                failed = true;
            }
        }

        if failed {
            self.tell_desktop(&[], all_gone, state);
            self.monitors.try_later(monotonic_ns());
        } else if self.monitors.returns.is_none() {
            self.monitors.failures = 0;
        }

        dark.extend(self.heads().filter_map(|head| {
            rotation::refused(&options.named, &head.plan.name, &head.plan.description)
        }));

        if dark != self.monitors.dark {
            if !dark.is_empty() {
                state.show_notice(&dark.join("\n"));
            }

            self.monitors.dark = dark;
        }

        if all_gone {
            self.lose_last(state)?;
        }

        self.monitors.strays = true;
        // A monitor that came on makes the screen behind a closed lid useless.
        self.monitors.look |= !self.behind_lid(&self.lit(), devices).is_empty();

        Ok(())
    }

    /// The outputs of lit monitors that are unplugged or behind the closed lid, and of those
    /// without a link.
    fn lines(&mut self, devices: &RefCell<Devices>) -> (Vec<u32>, Vec<u32>) {
        let now = monotonic_ns();
        let (mut gone, mut broken) = (Vec::new(), Vec::new());
        self.monitors.returns = None;

        for head in std::iter::once(&self.head).chain(&self.others) {
            match line(head, now) {
                Line::Up => {}
                Line::Broken => broken.push(head.output),
                Line::Down(until) => {
                    let returns = self.monitors.returns.unwrap_or(until);
                    self.monitors.returns = Some(returns.min(until));
                }
                Line::Gone => gone.push(head.output),
            }
        }

        let mut lit = self.lit();
        lit.retain(|(output, _)| !gone.contains(output));
        gone.extend(self.behind_lid(&lit, devices));
        broken.retain(|output| !gone.contains(output));
        (gone, broken)
    }

    fn lit(&self) -> Vec<(u32, String)> {
        self.heads()
            .map(|head| (head.output, head.plan.name.clone()))
            .collect()
    }

    /// Those of the `lit` monitors that a closed lid hides.
    fn behind_lid(&mut self, lit: &[(u32, String)], devices: &RefCell<Devices>) -> Vec<u32> {
        let names = || lit.iter().map(|(_, name)| name.as_str());
        let hidden: Vec<u32> = lit
            .iter()
            .filter(|(_, name)| lid::hidden(name, names()))
            .map(|(output, _)| *output)
            .collect();

        if hidden.is_empty() || !self.monitors.lid.closed(devices, self.poll) {
            return Vec::new();
        }

        hidden
    }

    /// The monitors that can come on, and why others stay dark.
    fn find_ready(
        &mut self,
        devices: &RefCell<Devices>,
        options: &mut Options,
        state: &mut State,
    ) -> (Vec<Ready>, Vec<String>) {
        // The desktop hears about the lit monitors in any case.
        let mut found = match self.find_more(devices, options) {
            Ok(found) => found.unwrap_or_default(),
            Err(error) => {
                stilra_log::warn!("kms", "looking for more monitors: {error}");
                self.monitors.try_later(monotonic_ns());
                Default::default()
            }
        };
        let (mut ready, mut dark) = (Vec::<Ready>::new(), Vec::new());
        found.lit.sort_by_key(|plan| built_in(&plan.name));

        for plan in found.lit {
            let name = plan.name.clone();
            let useless = {
                let lit = self.heads().map(|head| &head.plan);
                let lit = lit.chain(ready.iter().map(Ready::plan));
                lid::hidden(&name, lit.map(|plan| plan.name.as_str()))
            };

            if useless && self.monitors.lid.closed(devices, self.poll) {
                continue;
            }

            match self.ready(plan, devices, options, state) {
                Ok(monitor) => ready.push(monitor),
                Err(reason) => dark.push(format!("{name}: {reason}")),
            }
        }

        for refused in found.dark {
            dark.push(format!("{}: {}", refused.name, refused.reason));
        }

        (ready, dark)
    }

    /// Hardware of the lit monitors.
    pub(super) fn routes(&self, state: &mut State) -> Vec<Route> {
        self.heads()
            .map(|head| {
                let overlays = state.in_view(head.output, |state| state.overlay_planes());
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

    /// The output ids of the `ready` monitors.
    fn numbers(&self, ready: &[Ready], devices: &RefCell<Devices>) -> Vec<u32> {
        let lit = self.others.len() + 1;
        let plans: Vec<&Plan> = self
            .heads()
            .map(|head| &head.plan)
            .chain(ready.iter().map(Ready::plan))
            .collect();

        devices.borrow_mut().numbers(&plans).split_off(lit)
    }

    /// Hands the desktop the lit monitors and the `ready` ones; none when all are `gone`.
    pub(super) fn tell_desktop(&self, ready: &[(Ready, u32)], gone: bool, state: &mut State) {
        let lit = self.heads().map(|head| connected(head.output, &head.plan));
        let ready = ready
            .iter()
            .map(|(monitor, output)| connected(*output, monitor.plan()));
        let monitors: Vec<_> = lit.chain(ready).filter(|_| !gone).collect();

        state.monitors_connected(&monitors);
    }
}
