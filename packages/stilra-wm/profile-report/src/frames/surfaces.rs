use super::{json_string, optional};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{self, Write},
};

use stilra_trace::profile::{Sample, Snapshot};
use visibility::Visibility;

#[derive(Default)]
pub(super) struct Commits {
    pub first_applied: Option<u64>,
    pub last_applied: Option<u64>,
    pub last_received: Option<u64>,
    pub buffer_ready: Option<u64>,
    pub input: Option<u64>,
    pub input_dispatch_delay: Option<u64>,
    pub device_delay: Option<u64>,
    pub longest_ready: Option<u64>,
    pub oldest_received: Option<u64>,
    pub oldest_surface: Option<u64>,
    /// Commits received while their surface was absent from the frames.
    pub hidden: u64,
}

pub(super) struct Surfaces<'a> {
    frames: HashMap<(u64, u64), Vec<&'a Sample>>,
    inputs: HashMap<u64, Vec<Input>>,
    dispatch_delays: HashMap<u64, u64>,
    ready: HashMap<(u64, u64), u64>,
    commits: HashMap<(u64, u64), (u64, u64, u64)>,
    rendered: HashSet<(u64, u64, u64)>,
    presented: HashSet<(u64, u64, u64)>,
    first_receipts: HashMap<u64, u64>,
    first_presents: HashMap<u64, (u64, u64, u64)>,
    owners: HashMap<u64, (u64, u64)>,
    xwayland: HashMap<u64, [u64; 4]>,
    visibility: Visibility,
    app_ids: &'a BTreeMap<u64, String>,
}

struct Input {
    delivery: u64,
    arrival: Option<u64>,
    dispatch: u64,
}

/// Maps each frame to the time it was presented.
fn page_flips(samples: &[Sample]) -> HashMap<u64, u64> {
    samples
        .iter()
        .filter(|sample| sample.name == "page-flip")
        .map(|sample| (sample.args[0], sample.args[1]))
        .collect()
}

/// For an enabled dispatch sample, the kernel arrival time if it is plausible.
fn dispatch_arrival(sample: &Sample) -> Option<Option<u64>> {
    let enabled = if sample.name == "pointer-dispatch" {
        sample.args[1] != 0
    } else {
        sample.args[2] != 0
    };
    enabled.then(|| {
        let time = sample.args[3];
        (time != 0 && time <= sample.timestamp_ns).then_some(time)
    })
}

impl<'a> Surfaces<'a> {
    pub(super) fn new(snapshot: &'a Snapshot, app_ids: &'a BTreeMap<u64, String>) -> Self {
        Self::from_samples(
            snapshot.samples(),
            snapshot.dropped() == 0 && snapshot.overwritten() == 0,
            app_ids,
        )
    }

    fn from_samples(
        samples: &'a [Sample],
        complete: bool,
        app_ids: &'a BTreeMap<u64, String>,
    ) -> Self {
        let mut frames = HashMap::<_, Vec<_>>::new();
        let mut commits = HashMap::new();
        let mut applied = HashMap::new();

        let mut inputs = HashMap::<_, Vec<_>>::new();
        let mut dispatch_delays = HashMap::new();
        let mut kernel_input = HashMap::new();
        let mut ready = HashMap::new();
        let mut previous_receipts = HashMap::new();
        let mut first_receipts = HashMap::new();
        let mut first_presents = HashMap::new();
        let mut owners = HashMap::new();
        let mut xwayland = HashMap::new();
        let mut visibility = Visibility::default();
        let presents = page_flips(samples);

        for sample in samples {
            visibility.observe(sample);

            match sample.name {
                "key-dispatch" | "pointer-button-dispatch" | "pointer-dispatch" => {
                    if let Some(arrival) = dispatch_arrival(sample) {
                        kernel_input.insert(sample.timestamp_ns, arrival);
                    }
                }
                "key-delivery-surface" | "pointer-delivery-surface" if sample.args[3] != 0 => {
                    let [surface, _, _, dispatch] = sample.args;
                    let Some(&arrival) = kernel_input.get(&dispatch) else {
                        continue;
                    };
                    inputs.entry(surface).or_default().push(Input {
                        delivery: sample.timestamp_ns,
                        arrival,
                        dispatch,
                    });
                }
                "input-dispatch-delay" => {
                    if let Some(duration) = sample.duration_ns {
                        dispatch_delays.insert(sample.args[0], duration);
                    }
                }
                "buffer-ready" => {
                    ready.insert((sample.args[0], sample.args[1]), sample.timestamp_ns);
                }
                "surface-xwayland" => {
                    xwayland.insert(sample.args[0], sample.args);
                }
                "surface-owner" => {
                    let [surface, pid, ticks, _] = sample.args;
                    owners.insert(surface, (pid, ticks));
                }
                "frame-surface" => {
                    let [frame, output, surface, _] = sample.args;
                    frames.entry((frame, output)).or_default().push(sample);

                    if let Some(&presented) = presents.get(&frame) {
                        let identity = (presented, frame, output);
                        let first = first_presents.entry(surface).or_insert(identity);
                        *first = (*first).min(identity);
                    }
                }
                "client-commit" => {
                    // Even a superseded commit consumed the delivery. Keep its
                    // receipt in order, independently of when commits get applied.
                    let surface = sample.args[0];
                    let previous = previous_receipts.insert(surface, sample.timestamp_ns);
                    commits.insert((surface, sample.timestamp_ns), previous.unwrap_or(0));

                    if sample.args[2] == 0 && complete {
                        first_receipts
                            .entry(sample.args[0])
                            .or_insert(sample.timestamp_ns);
                    }
                }
                "surface-applied" => {
                    let [id, generation, receipt, _] = sample.args;

                    if let Some(&previous) = commits.get(&(id, receipt)) {
                        applied.insert((id, generation), (receipt, sample.timestamp_ns, previous));
                    }
                }
                _ => {}
            }
        }

        Self {
            frames,
            inputs,
            dispatch_delays,
            ready,
            commits: applied,
            rendered: HashSet::new(),
            presented: HashSet::new(),
            first_receipts,
            first_presents,
            owners,
            xwayland,
            visibility,
            app_ids,
        }
    }

    /// Infer a response only from the last delivery between successive receipts.
    fn link_input(&self, commits: &mut Commits, id: u64, previous: u64, received: u64) {
        let Some(inputs) = self.inputs.get(&id) else {
            return;
        };
        let before = inputs.partition_point(|input| input.delivery < received);
        let Some(input) = inputs[..before]
            .last()
            .filter(|input| input.delivery >= previous && received - input.delivery <= 250_000_000)
        else {
            return;
        };
        commits.input = commits
            .input
            .max(Some(input.arrival.unwrap_or(input.dispatch)));
        commits.device_delay = commits
            .device_delay
            .max(input.arrival.map(|time| input.dispatch - time));
        commits.input_dispatch_delay = commits
            .input_dispatch_delay
            .max(self.dispatch_delays.get(&input.dispatch).copied());
    }

    /// Folds a visible commit into the frame's response times.
    fn note_commit(
        &self,
        commits: &mut Commits,
        id: u64,
        (received, applied, previous): (u64, u64, u64),
    ) {
        commits.first_applied = Some(
            commits
                .first_applied
                .map_or(applied, |first| first.min(applied)),
        );
        commits.last_applied = commits.last_applied.max(Some(applied));
        commits.last_received = commits.last_received.max(Some(received));
        commits.buffer_ready = commits
            .buffer_ready
            .max(self.ready.get(&(id, received)).copied());
        commits.longest_ready = commits.longest_ready.max(applied.checked_sub(received));

        if commits
            .oldest_received
            .is_none_or(|oldest| received < oldest)
        {
            commits.oldest_received = Some(received);
            commits.oldest_surface = Some(id);
        }

        self.link_input(commits, id, previous, received);
    }

    pub(super) fn write(
        &mut self,
        out: &mut impl Write,
        frame: u64,
        output: u64,
        presented_ns: Option<u64>,
    ) -> io::Result<Commits> {
        out.write_all(br#","surfaces":["#)?;
        let mut longest = None;
        let mut commits = Commits::default();

        for (index, surface) in self
            .frames
            .get(&(frame, output))
            .into_iter()
            .flatten()
            .enumerate()
        {
            let [_, _, id, generation] = surface.args;

            if index != 0 {
                out.write_all(b",")?;
            }

            write!(
                out,
                r#"{{"surface_id":{id},"commit_sequence":{generation},"app_id":"#
            )?;

            match self.app_ids.get(&id) {
                Some(app_id) => json_string(out, app_id)?,
                None => out.write_all(b"null")?,
            }

            let first_visible = presented_ns
                .filter(|_| self.first_receipts.contains_key(&id))
                .map(|time| self.first_presents.get(&id) == Some(&(time, frame, output)));
            write!(
                out,
                r#","surface_generation":{id},"output_id":{output},"frame_id":{frame}"#
            )?;
            out.write_all(br#","first_visible":"#)?;

            match first_visible {
                Some(visible) => write!(out, "{visible}")?,
                None => out.write_all(b"null")?,
            }

            let (pid, ticks) = self.owners.get(&id).copied().unwrap_or((0, u64::MAX));
            out.write_all(br#","owner_pid":"#)?;
            optional(out, (pid != 0).then_some(pid))?;
            out.write_all(br#","owner_process_start_ticks":"#)?;
            optional(out, (ticks != u64::MAX).then_some(ticks))?;

            if let Some(&[_, xid, pid, owner]) = self.xwayland.get(&id) {
                write!(out, r#","xwayland":{{"xid":{xid},"resource_owner":{owner}"#)?;
                out.write_all(br#","producer_pid":"#)?;
                optional(out, (pid != 0).then_some(pid))?;
                out.write_all(b"}")?;
            }

            let commit = self.commits.get(&(id, generation));
            out.write_all(br#","commit_received_ns":"#)?;
            optional(out, commit.map(|&(received, _, _)| received))?;
            out.write_all(br#","commit_applied_ns":"#)?;
            optional(out, commit.map(|&(_, applied, _)| applied))?;
            let hidden = commit
                .is_some_and(|&(received, _, _)| self.visibility.hidden(id, output, received));
            let timing = presented_ns
                .filter(|_| self.presented.insert((id, generation, output)))
                .zip(commit)
                .filter(|_| !hidden);
            let latency =
                timing.and_then(|(presented, &(received, _, _))| presented.checked_sub(received));
            if let Some(&(received, applied, previous)) =
                commit.filter(|_| self.rendered.insert((id, generation, output)))
            {
                if hidden {
                    commits.hidden += 1;
                } else {
                    self.note_commit(&mut commits, id, (received, applied, previous));
                }
            }

            longest = longest.max(latency);
            write!(out, r#","commit_while_hidden":{hidden}"#)?;
            out.write_all(br#","commit_to_photon_ns":"#)?;
            optional(out, latency)?;
            out.write_all(b"}")?;
        }

        out.write_all(br#"],"commit_to_photon_ns":"#)?;
        optional(out, longest)?;
        write!(out, r#","hidden_commits":{}"#, commits.hidden)?;
        Ok(commits)
    }
}

mod visibility;

#[cfg(test)]
mod tests;
