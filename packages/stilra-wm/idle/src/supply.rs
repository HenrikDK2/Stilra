//! Power supply events: the idle deadlines follow the `on-battery` multiplier.

use crate::evaluate::IdleEvaluateState as _;
use wm_seat_model::idle::SUPPLY_TOKEN;
use wm_state::State;

/// Idle supply behaviour of the compositor.
pub trait IdleSupplyState {
    fn watch_supplies(&mut self);
    fn idle_supply_changed(&mut self);
}

impl IdleSupplyState for State {
    fn watch_supplies(&mut self) {
        use std::os::fd::AsFd;
        use stilra_sys_display::device::PowerSupplyMonitor;
        if self.session.idle.config.on_battery >= 1.0 {
            self.session.idle.supply = None;
        } else if self.session.idle.supply.is_none() {
            let supply = PowerSupplyMonitor::subscribe().and_then(|monitor| {
                self.sync.poll.watch(monitor.as_fd(), SUPPLY_TOKEN)?;
                Ok(monitor)
            });
            match supply {
                Ok(monitor) => self.session.idle.supply = Some(monitor),
                Err(error) => stilra_log::warn!("idle", "power supply events unavailable: {error}"),
            }
        }
    }

    fn idle_supply_changed(&mut self) {
        let Some(watch) = &self.session.idle.supply else {
            return;
        };
        match watch.changed() {
            Ok(false) => return,
            Ok(true) => {}
            Err(error) => {
                self.session.idle.supply = None;
                stilra_log::warn!("idle", "power supply events stopped: {error}");
            }
        }
        self.idle_evaluate(stilra_sys::time::monotonic_ns());
    }
}
