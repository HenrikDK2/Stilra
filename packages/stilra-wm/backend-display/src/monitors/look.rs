//! Compares the monitors that are connected with the ones that are lit.
use super::{find::New, light::Ready};
use crate::Display;
use std::cell::RefCell;
use stilra_sys::time::monotonic_ns;
use stilra_sys_display::drm;
use wm_backend_kms::devices::Devices;
use wm_backend_kms::head::Head;
use wm_dispatch_base::output_cycle::{
    OutputEffects,
    hotplug::{Connected, monitors_connected},
};
use wm_kms_heads::heads::absence;
use wm_kms_plan::plan::rotation;
use wm_kms_plan::plan::{Options, Plan, Result};
use wm_ops_base::session::notice::SessionNoticeState as _;
use wm_render::views::ViewsState as _;
use wm_state::State;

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

impl Display<'_> {
    /// Turns off what is gone, lights what is new, and tells the desktop.
    pub fn look<E: OutputEffects>(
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
            self.train_link::<E>(output, devices, options, state);
        }

        let new = if all_gone {
            New::default()
        } else {
            self.find_new(devices, options, state)
        };
        let New {
            ready,
            coming,
            off,
            mut dark,
            again,
        } = new;
        let ready_plan = ready.iter().map(Ready::plan);
        let plans: Vec<&Plan> = ready_plan.chain(&coming).chain(&off).collect();
        let numbers = self.numbers(&plans, devices);
        let mut waiting: Vec<_> = numbers
            .into_iter()
            .zip(plans)
            .map(|(output, plan)| connected(output, plan))
            .collect();
        let lit = self.others.len();
        let settled = self.settled();
        let next = ready.zip(waiting.first().map(|monitor| monitor.id));
        self.tell_desktop::<E>(waiting.clone(), all_gone, state);

        if let Some(monitor) = next {
            let name = monitor.0.plan().name.clone();
            waiting.remove(0);

            if let Err(error) = self.add(monitor, options, state) {
                stilra_log::warn!("kms", output = name, "adding the monitor: {error}");
                let reason = error.to_string();
                self.monitors.rests.failed(&name, &reason, monotonic_ns());
                self.monitors.look = true;
                dark.push((name, reason));
                self.tell_desktop::<E>(waiting, all_gone, state);
            }
        }

        // The next one follows this one, or the change that is still under way.
        let changing = self.others.len() > lit || !settled;
        self.monitors.coming = changing && again;

        dark.extend(self.heads().filter_map(|head| {
            let Plan {
                name, description, ..
            } = &head.plan;
            let reason = rotation::refused(&options.named, name, description)?;
            Some((name.clone(), reason.to_owned()))
        }));

        for head in self.heads() {
            options.note_monitor(&head.plan.name, &head.plan.description);
        }

        dark.sort_unstable();

        if dark != self.monitors.dark {
            if !dark.is_empty() {
                let lines = dark
                    .iter()
                    .map(|(name, reason)| format!("{name}: {reason}"));
                state.show_notice(&lines.collect::<Vec<_>>().join("\n"));
            }

            self.monitors.dark = dark;
        }

        if all_gone {
            self.lose_last(state)?;
            // Another one can be there already.
            self.wait.look_now();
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

    /// The output ids of the monitors `plans` are for.
    fn numbers(&self, plans: &[&Plan], devices: &RefCell<Devices>) -> Vec<u32> {
        let lit = self.others.len() + 1;
        let all: Vec<&Plan> = self
            .heads()
            .map(|head| &head.plan)
            .chain(plans.iter().copied())
            .collect();

        devices.borrow_mut().numbers(&all).split_off(lit)
    }

    /// Hands the desktop the lit monitors and the `waiting` ones; none when all are `gone`.
    pub fn tell_desktop<E: OutputEffects>(
        &self,
        waiting: Vec<Connected>,
        gone: bool,
        state: &mut State,
    ) {
        let lit = self.heads().map(|head| connected(head.output, &head.plan));
        let monitors: Vec<_> = lit.chain(waiting).filter(|_| !gone).collect();

        monitors_connected::<E>(state, &monitors);

        self.divide_desktop(state);
    }

    /// The first monitor draws only its part from the moment the desktop has more of them,
    /// lit or not.
    pub fn divide_desktop(&self, state: &mut State) {
        if !self.others.is_empty() {
            return;
        }

        if state.outputs.len() == 1 {
            state.join_views();
        } else if !state.views.several() {
            state.split_views(&[self.head.output]);
        }
    }
}
