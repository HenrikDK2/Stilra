//! Bounded owner observations. Never snapshots trace lanes or sampled heap call sites.
use super::{
    Window,
    gauges::{Gauge, SurfaceIdentity},
};
use crate::{memory::write_allocator, offload, private};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};
use stilra_sys::time::monotonic_ns;
use stilra_sys_profiling::heap_profile::{self, AllocatorStats};
use stilra_trace::profile;
use wm_ops_base::profile::surfaces;
use wm_state::State;

const MAX_GAUGES: usize = 4096;
const ROW_CHUNK: usize = 256;

#[derive(Default)]
struct Rows {
    gauges: Vec<Gauge>,
    truncated: bool,
}

impl Rows {
    fn push(&mut self, gauge: Gauge) {
        if self.gauges.len() == MAX_GAUGES {
            self.truncated = true;
            return;
        }
        if self.gauges.len() == self.gauges.capacity() {
            self.gauges
                .reserve_exact(ROW_CHUNK.min(MAX_GAUGES - self.gauges.len()));
        }
        self.gauges.push(gauge);
    }
}

struct Observation {
    id: u64,
    pid: u32,
    process_start_ticks: u64,
    window: Window,
    rows: Rows,
    allocator: Option<AllocatorStats>,
    rings: (usize, usize, usize),
    sampler: (usize, usize),
    identity_capacity: usize,
}

impl Observation {
    fn read(id: u64, state: &State) -> io::Result<Self> {
        let pid = std::process::id();
        let process_start_ticks = surfaces::owner_start_ticks(pid)
            .ok_or_else(|| io::Error::other("cannot identify compositor process generation"))?;
        let start = monotonic_ns();
        // Read profiler/allocator scalars before allocating the export's own rows.
        let allocator = heap_profile::allocator_stats();
        let rings = profile::ring_bytes();
        let sampler = profile::resources::overhead();
        let sampler = (sampler.ring_reserved, sampler.ring_resident);
        let mut identities: Vec<_> = state
            .surfaces
            .iter()
            .take(MAX_GAUGES)
            .map(|surface| (surface.id, SurfaceIdentity::from(surface)))
            .collect();
        identities.sort_unstable_by_key(|(id, _)| *id);
        let identity_capacity = identities.capacity() * size_of::<(u32, SurfaceIdentity)>();
        let mut rows = Rows {
            truncated: state.surfaces.len() > identities.len(),
            ..Rows::default()
        };
        super::visit(state, &mut |mut gauge| {
            if rows.gauges.len() < MAX_GAUGES {
                gauge.identify(&identities);
            }
            rows.push(gauge);
        });
        Ok(Self {
            id,
            pid,
            process_start_ticks,
            window: Window::since(start),
            rows,
            allocator,
            rings,
            sampler,
            identity_capacity,
        })
    }

    fn write(&self, out: &mut impl Write) -> io::Result<()> {
        write!(
            out,
            concat!(
                r#"{{"schema_version":1,"id":{},"pid":{},"process_start_ticks":{},"#,
                r#""clock_domain":"linux-clock-monotonic","sample_start_ns":{},"sample_end_ns":{},"#,
                r#""coverage":{{"status":"{}","emitted_rows":{},"truncated":{}}},"gauges":["#
            ),
            self.id,
            self.pid,
            self.process_start_ticks,
            self.window.start_ns,
            self.window.end_ns,
            if self.rows.truncated {
                "partial"
            } else {
                "complete"
            },
            self.rows.gauges.len(),
            self.rows.truncated
        )?;
        for (index, gauge) in self.rows.gauges.iter().enumerate() {
            if index != 0 {
                out.write_all(b",")?;
            }
            gauge.write(out)?;
        }
        out.write_all(br#"],"allocator":"#)?;
        write_allocator(out, self.allocator)?;
        write!(
            out,
            concat!(
                r#", "profiler":{{"trace_reserved_bytes":{},"trace_allocated_bytes":{},"#,
                r#""trace_occupied_bytes":{},"resource_sampler_reserved_bytes":{},"#,
                r#""resource_sampler_occupied_bytes":{},"checkpoint_capacity_bytes":{},"#,
                r#""checkpoint_identity_capacity_bytes":{}}}}}"#
            ),
            self.rings.0,
            self.rings.1,
            self.rings.2,
            self.sampler.0,
            self.sampler.1,
            self.rows.gauges.capacity() * size_of::<Gauge>(),
            self.identity_capacity,
        )?;
        out.write_all(b"\n")
    }
}

fn destination(command: &str) -> io::Result<(u64, PathBuf)> {
    let (id, directory) = command
        .strip_prefix("memory-stats ")
        .and_then(|tail| tail.split_once(' '))
        .ok_or_else(|| io::Error::other("expected memory-stats id absolute-directory"))?;
    let id: u64 = id.parse().map_err(io::Error::other)?;
    let directory = Path::new(directory);
    if !directory.is_absolute() {
        return Err(io::Error::other("memory-stats directory must be absolute"));
    }
    Ok((id, directory.join(format!("memory-stats-{id}.json"))))
}

pub(crate) fn start(command: &str, state: &State, replier: profile::Replier) -> io::Result<()> {
    if !profile::enabled() {
        return Err(io::Error::other("profiling is off"));
    }
    let (id, path) = destination(command)?;
    let observation = Observation::read(id, state)?;
    private::create_private_dir(
        path.parent()
            .expect("absolute checkpoint path has a parent"),
    )?;
    let writer = offload::Writer::start()?;
    let reply = format!("ok {}", path.display());
    writer.file(path, move |out| observation.write(out));
    writer.finish_async(move |result| {
        replier.send(&match result {
            Ok(()) => reply,
            Err(error) => format!("error {error}"),
        });
    });
    Ok(())
}

/// The parts of one observation the compositor fixture test checks.
#[cfg(feature = "unit-tests")]
pub struct Observed {
    pub pid: u32,
    pub process_start_ticks: u64,
    pub truncated: bool,
    pub window_ns: (u64, u64),
}

#[cfg(feature = "unit-tests")]
pub fn observe(state: &State) -> io::Result<Observed> {
    let observation = Observation::read(1, state)?;
    Ok(Observed {
        pid: observation.pid,
        process_start_ticks: observation.process_start_ticks,
        truncated: observation.rows.truncated,
        window_ns: (observation.window.start_ns, observation.window.end_ns),
    })
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
mod tests;
