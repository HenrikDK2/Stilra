//! When a monitor that is no longer connected counts as unplugged.
//!
//! Many DisplayPort monitors drop off the bus in standby and come back seconds after the
//! wake. Their windows, workspaces and positions must not move meanwhile, so a monitor
//! that vanished while the screens were off gets time to return.

#[cfg(test)]
mod tests;

/// Time a monitor has to come back once the screens are on again.
const RETURN_NS: u64 = 5_000_000_000;

struct Missing {
    monitor: u32,
    /// Unplugged from this time on; `None` while the screens are off.
    until: Option<u64>,
}

#[derive(Default)]
pub struct Absence(Vec<Missing>);

impl Absence {
    /// The monitors of `shown` that are unplugged now. `connected` lists the monitors the
    /// card reports; `asleep` says that the screens are off or another console has them.
    pub fn unplugged(
        &mut self,
        shown: &[u32],
        connected: &[u32],
        (asleep, now): (bool, u64),
    ) -> Vec<u32> {
        self.0.retain(|missing| {
            shown.contains(&missing.monitor) && !connected.contains(&missing.monitor)
        });

        let mut unplugged = Vec::new();

        for &monitor in shown.iter().filter(|monitor| !connected.contains(monitor)) {
            let known = self.0.iter_mut().find(|missing| missing.monitor == monitor);

            match known {
                Some(missing) if asleep => missing.until = None,
                Some(missing) => {
                    let until = *missing.until.get_or_insert(now.saturating_add(RETURN_NS));

                    if until <= now {
                        unplugged.push(monitor);
                    }
                }
                None if asleep => self.0.push(Missing {
                    monitor,
                    until: None,
                }),
                None => unplugged.push(monitor),
            }
        }

        self.0
            .retain(|missing| !unplugged.contains(&missing.monitor));
        unplugged
    }

    /// The next time a missing monitor becomes unplugged.
    pub fn due(&self) -> Option<u64> {
        self.0.iter().filter_map(|missing| missing.until).min()
    }
}
