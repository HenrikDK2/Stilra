//! Chooses the CRTC and the planes of every connector that is to show a picture.
//!
//! A monitor that already runs keeps its route. The others get theirs together, in order
//! of importance: a connector that can use many CRTCs makes way for one that can use few,
//! and one that finds no CRTC never takes the CRTC of an earlier one.

#[cfg(test)]
mod tests;

/// What the choice needs to know about a card.
#[derive(Default)]
pub struct Topology {
    /// In pipe order: the masks below count bits in this order.
    pub crtcs: Vec<Crtc>,
    /// The connectors that want a picture, the most important first.
    pub connectors: Vec<Connector>,
    pub planes: Vec<Plane>,
}

pub struct Crtc {
    pub id: u32,
    /// It drives a display now, ours or the console's.
    pub active: bool,
}

pub struct Connector {
    pub id: u32,
    /// The CRTC that drives it now, or 0.
    pub crtc: u32,
    /// The CRTCs each of its encoders can use, the current encoder first.
    pub encoders: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Primary,
    Overlay,
    Cursor,
}

pub struct Plane {
    pub id: u32,
    pub kind: Kind,
    pub possible_crtcs: u32,
    /// The CRTC that shows it now, or 0. No driver moves a plane between CRTCs at once.
    pub crtc: u32,
}

impl Plane {
    fn usable(&self, pipe: usize, crtc: u32) -> bool {
        self.possible_crtcs & bit(pipe) != 0 && (self.crtc == 0 || self.crtc == crtc)
    }
}

/// The hardware that drives one connector.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Route {
    pub connector: u32,
    pub crtc: u32,
    /// Index of `crtc` on the card.
    pub pipe: u32,
    pub primary: u32,
    pub cursor: Option<u32>,
    pub overlays: Vec<u32>,
}

/// Why a connector gets no picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NoRoute {
    Crtc,
    Primary,
}

impl std::fmt::Display for NoRoute {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(match self {
            Self::Crtc => "no available CRTC",
            Self::Primary => "no usable primary plane format",
        })
    }
}

impl std::error::Error for NoRoute {}

fn bit(index: usize) -> u32 {
    u32::try_from(index)
        .ok()
        .and_then(|shift| 1u32.checked_shl(shift))
        .unwrap_or(0)
}

/// Gives each asker one of the slots it accepts, listed by preference. An asker is served
/// before those after it: a later one can move it to another slot, never leave it without.
fn matching(wishes: &[Vec<usize>], slots: usize) -> Vec<Option<usize>> {
    fn place(
        asker: usize,
        wishes: &[Vec<usize>],
        owners: &mut [Option<usize>],
        visited: &mut [bool],
    ) -> bool {
        // A free slot first: nobody has to move for it.
        for free_only in [true, false] {
            for &slot in &wishes[asker] {
                if visited[slot] || free_only != owners[slot].is_none() {
                    continue;
                }

                visited[slot] = true;

                if owners[slot].is_none_or(|owner| place(owner, wishes, owners, visited)) {
                    owners[slot] = Some(asker);
                    return true;
                }
            }
        }

        false
    }

    let mut owners = vec![None; slots];

    for asker in 0..wishes.len() {
        place(asker, wishes, &mut owners, &mut vec![false; slots]);
    }

    let mut given = vec![None; wishes.len()];

    for (slot, owner) in owners.into_iter().enumerate() {
        if let Some(asker) = owner {
            given[asker] = Some(slot);
        }
    }

    given
}

/// Routes for the connectors of `topology`, beside the `held` ones of running monitors.
///
/// `suits` ranks a primary plane for a connector, higher is better; `None` means that the
/// plane cannot show it. Of equal planes the last one wins.
pub fn routes(
    topology: &Topology,
    held: &[Route],
    suits: impl Fn(&Connector, &Plane) -> Option<u8>,
) -> Vec<Result<Route, NoRoute>> {
    let crtcs = choose_crtcs(topology, held);
    let primaries = choose_primaries(topology, held, &crtcs, suits);
    let cursors = choose_cursors(topology, held, &crtcs);
    let mut routes: Vec<_> = topology
        .connectors
        .iter()
        .enumerate()
        .map(|(index, connector)| {
            let pipe = crtcs[index].ok_or(NoRoute::Crtc)?;
            let primary = primaries[index].ok_or(NoRoute::Primary)?;

            Ok(Route {
                connector: connector.id,
                crtc: topology.crtcs[pipe].id,
                pipe: pipe as u32,
                primary: topology.planes[primary].id,
                cursor: cursors[index].map(|plane| topology.planes[plane].id),
                overlays: Vec::new(),
            })
        })
        .collect();

    share_overlays(topology, held, &mut routes);
    routes
}

/// Pipe index per connector: the CRTC it runs on, else the first idle one an encoder can
/// use. An active CRTC stays with the monitor that has it.
fn choose_crtcs(topology: &Topology, held: &[Route]) -> Vec<Option<usize>> {
    let taken = |crtc: u32| held.iter().any(|route| route.crtc == crtc);
    let wishes: Vec<Vec<usize>> = topology
        .connectors
        .iter()
        .map(|connector| {
            let own = topology
                .crtcs
                .iter()
                .position(|crtc| crtc.id == connector.crtc);
            let idle = connector.encoders.iter().flat_map(|&possible| {
                topology
                    .crtcs
                    .iter()
                    .enumerate()
                    .filter(move |(pipe, crtc)| possible & bit(*pipe) != 0 && !crtc.active)
                    .map(|(pipe, _)| pipe)
            });

            own.into_iter()
                .chain(idle)
                .filter(|&pipe| !taken(topology.crtcs[pipe].id))
                .collect()
        })
        .collect();

    matching(&wishes, topology.crtcs.len())
}

fn choose_primaries(
    topology: &Topology,
    held: &[Route],
    crtcs: &[Option<usize>],
    suits: impl Fn(&Connector, &Plane) -> Option<u8>,
) -> Vec<Option<usize>> {
    let wishes: Vec<Vec<usize>> = topology
        .connectors
        .iter()
        .zip(crtcs)
        .map(|(connector, &pipe)| {
            let mut ranked: Vec<(u8, usize)> = planes(topology, Kind::Primary, pipe)
                .filter(|&index| {
                    held.iter()
                        .all(|route| route.primary != topology.planes[index].id)
                })
                .filter_map(|index| Some((suits(connector, &topology.planes[index])?, index)))
                .collect();
            // Plane indices are unique, so the order is total.
            ranked.sort_unstable_by(|a, b| b.cmp(a));
            ranked.into_iter().map(|(_, index)| index).collect()
        })
        .collect();

    matching(&wishes, topology.planes.len())
}

fn choose_cursors(
    topology: &Topology,
    held: &[Route],
    crtcs: &[Option<usize>],
) -> Vec<Option<usize>> {
    let wishes: Vec<Vec<usize>> = crtcs
        .iter()
        .map(|&pipe| {
            let mut usable: Vec<usize> = planes(topology, Kind::Cursor, pipe)
                .filter(|&index| {
                    held.iter()
                        .all(|route| route.cursor != Some(topology.planes[index].id))
                })
                .collect();
            usable.reverse();
            usable
        })
        .collect();

    matching(&wishes, topology.planes.len())
}

/// Indices of the planes of `kind` that the CRTC at `pipe` can show now.
fn planes(topology: &Topology, kind: Kind, pipe: Option<usize>) -> impl Iterator<Item = usize> {
    topology
        .planes
        .iter()
        .enumerate()
        .filter(move |(_, plane)| {
            plane.kind == kind
                && pipe.is_some_and(|pipe| plane.usable(pipe, topology.crtcs[pipe].id))
        })
        .map(|(index, _)| index)
}

/// Deals out the overlay planes nobody holds, one per monitor and round.
fn share_overlays(topology: &Topology, held: &[Route], routes: &mut [Result<Route, NoRoute>]) {
    let held_overlays: std::collections::HashSet<u32> = held
        .iter()
        .flat_map(|route| route.overlays.iter().copied())
        .collect();
    let mut free: Vec<&Plane> = topology
        .planes
        .iter()
        .filter(|plane| plane.kind == Kind::Overlay && !held_overlays.contains(&plane.id))
        .collect();

    loop {
        let before = free.len();

        for route in routes.iter_mut().flatten() {
            let next = free
                .iter()
                .position(|plane| plane.possible_crtcs & bit(route.pipe as usize) != 0);

            if let Some(index) = next {
                route.overlays.push(free.remove(index).id);
            }
        }

        if free.len() == before {
            return;
        }
    }
}
