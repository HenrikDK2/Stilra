//! Source holds, independent of the client that receives their edges.

struct Hold<S, L> {
    code: u32,
    source: S,
    lane: L,
}

pub struct Owners<S, L> {
    held: Vec<Hold<S, L>>,
}

impl<S, L> Default for Owners<S, L> {
    fn default() -> Self {
        Self { held: Vec::new() }
    }
}

pub struct Change<L> {
    /// Lane chosen by the first press from this source, retained until release.
    pub lane: L,
    /// First press or last release in this delivery lane.
    pub edge: bool,
    /// At least one source still holds the code, in either lane.
    pub pressed: bool,
}

impl<S: Clone + Eq, L: Copy + Eq> Owners<S, L> {
    pub fn update(&mut self, source: S, code: u32, down: bool, lane: L) -> Option<Change<L>> {
        if code >= 768 {
            return None;
        }
        let existing = self
            .held
            .iter()
            .position(|held| held.code == code && held.source == source);
        let lane = if down {
            if existing.is_some() {
                return None;
            }
            lane
        } else {
            self.held.swap_remove(existing?).lane
        };
        let edge = !self
            .held
            .iter()
            .any(|held| held.code == code && held.lane == lane);
        if down {
            self.held.push(Hold { code, source, lane });
        }
        Some(Change {
            lane,
            edge,
            pressed: self.held.iter().any(|held| held.code == code),
        })
    }

    /// Snapshot sources before retiring them through the normal delivery paths.
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    pub fn matching(&self, mut matches: impl FnMut(&S) -> bool) -> Vec<(u32, S)> {
        self.held
            .iter()
            .filter(|held| matches(&held.source))
            .map(|held| (held.code, held.source.clone()))
            .collect()
    }
}
