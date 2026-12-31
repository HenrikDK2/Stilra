//! The monitors seen since the session started, and which of them a connector shows.
//!
//! A monitor keeps its number for the whole session, also across unplugging, so whatever
//! is remembered about it (workspace, position, settings) hangs on that number. EDID
//! make, model and serial decide. The connector decides only between monitors that the
//! EDID cannot tell apart: a dock can give new connector names on each plug.

use std::collections::HashSet;
use stilra_display::EdidIdentity;

#[cfg(test)]
mod tests;

/// Most monitors remembered. Outputs are bits of a 32-bit mask elsewhere.
const MAX_KNOWN: usize = 32;

/// A connected monitor as the card reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// DRM connector name, e.g. `DP-1`.
    pub connector: String,
    /// `None` without a readable EDID.
    pub edid: Option<EdidIdentity>,
}

struct Known {
    number: u32,
    monitor: Seen,
    last_seen: u64,
}

/// Monitors by their number, oldest first.
#[derive(Default)]
pub struct Monitors {
    registered: Vec<Known>,
    observation: u64,
}

/// How sure it is that a remembered monitor is the one just seen, the surest first.
const RULES: [fn(&Seen, &Seen) -> bool; 4] = [
    |known, seen| known == seen,
    |known, seen| known.edid == seen.edid && seen.edid.as_ref().is_some_and(has_serial),
    |known, seen| known.edid == seen.edid && seen.edid.is_some(),
    // Reading the EDID can fail while a monitor wakes up.
    |known, seen| known.connector == seen.connector && seen.edid.is_none(),
];

fn has_serial(edid: &EdidIdentity) -> bool {
    edid.serial.is_some_and(|serial| serial != 0)
        || edid
            .serial_text
            .as_ref()
            .is_some_and(|text| !text.trim().is_empty())
}

impl Monitors {
    /// The number of each monitor in `connected`, which lists all that are connected now.
    /// A monitor never seen before gets a new number.
    pub fn numbers(&mut self, connected: &[Seen]) -> Vec<u32> {
        self.observation += 1;
        let mut found: Vec<Option<usize>> = vec![None; connected.len()];
        let mut claimed = vec![false; self.registered.len()];

        for rule in RULES {
            for (index, seen) in connected.iter().enumerate() {
                if found[index].is_some() {
                    continue;
                }

                if let Some(at) = self
                    .registered
                    .iter()
                    .enumerate()
                    .position(|(at, known)| !claimed[at] && rule(&known.monitor, seen))
                {
                    claimed[at] = true;
                    found[index] = Some(at);
                }
            }
        }

        let numbers: Vec<Option<u32>> = found
            .iter()
            .map(|at| at.map(|at| self.registered[at].number))
            .collect();

        for (at, seen) in found.iter().zip(connected) {
            if let Some(at) = at {
                let known = &mut self.registered[*at];
                known.monitor.connector.clone_from(&seen.connector);
                known.last_seen = self.observation;
            }
        }

        let mut present: HashSet<u32> = numbers.iter().flatten().copied().collect();
        let mut occupied: HashSet<u32> = self.registered.iter().map(|known| known.number).collect();

        numbers
            .into_iter()
            .zip(connected)
            .map(|(number, seen)| {
                number.unwrap_or_else(|| {
                    let number = self.add(seen, &present, &mut occupied);
                    present.insert(number);
                    number
                })
            })
            .collect()
    }

    fn add(&mut self, seen: &Seen, present: &HashSet<u32>, occupied: &mut HashSet<u32>) -> u32 {
        // The monitor that has been away longest gives up its number.
        if self.registered.len() >= MAX_KNOWN
            && let Some((at, _)) = self
                .registered
                .iter()
                .enumerate()
                .filter(|(_, known)| !present.contains(&known.number))
                .min_by_key(|(_, known)| known.last_seen)
        {
            occupied.remove(&self.registered.remove(at).number);
        }

        let number = (1..)
            .find(|number| !occupied.contains(number))
            .expect("fewer monitors than numbers");
        occupied.insert(number);
        self.registered.push(Known {
            number,
            monitor: seen.clone(),
            last_seen: self.observation,
        });

        number
    }
}
