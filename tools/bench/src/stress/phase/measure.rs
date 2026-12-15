//! Phase timing excludes boundary observations; CPU retains work from exited threads.

use super::Phase;
use crate::common::Result;
use crate::proc::checkpoint::Checkpoint;
use crate::proc::{process_cpu_time, sample};
use crate::stage::trace::clock_ns;
use crate::stress::{Input, memory, peers};

pub(in crate::stress) fn measure(
    name: &'static str,
    pid: u32,
    input: &mut Input,
    body: impl FnOnce(&mut Input) -> Result<()>,
) -> Result<Phase> {
    pending(name, pid, input, body)?.finish(input)
}

/// A state-checked workload can validate its boundary outside the timed interval,
/// then persist the phase. Dropping this value never claims that phase completed.
pub(in crate::stress) struct Pending {
    phase: Phase,
    before: Option<Checkpoint>,
    after: Option<Checkpoint>,
}

impl Pending {
    pub(in crate::stress) fn finish(self, input: &mut Input) -> Result<Phase> {
        if let (Some(memory), Some(before), Some(after)) =
            (&mut input.memory, self.before, self.after)
        {
            memory.record(
                self.phase.name,
                self.phase.window.start,
                self.phase.window.end,
                before,
                after,
            )?;
        }
        Ok(self.phase)
    }
}

pub(in crate::stress) fn pending(
    name: &'static str,
    pid: u32,
    input: &mut Input,
    body: impl FnOnce(&mut Input) -> Result<()>,
) -> Result<Pending> {
    let before = input.memory.as_mut().map(memory::Context::checkpoint);
    let edge = peers::read(&input.peers);
    let (cpu, start) = (process_cpu_time(pid)?, clock_ns()?);
    body(input)?;
    let end = clock_ns()?;
    let cpu_ns = process_cpu_time(pid)?.checked_sub(cpu);
    let peers = peers::used(&input.peers, &edge, &peers::read(&input.peers));
    let after = input.memory.as_mut().map(memory::Context::checkpoint);
    let pss_kib = after.as_ref().map_or_else(
        || sample(pid).ok().map(|sample| sample.pss_kib),
        |sample| sample.pss_kib(),
    );
    let phase = Phase {
        name,
        window: start..end,
        cpu_ns,
        peers,
        pss_kib,
        lags: std::mem::take(&mut input.lags),
        sent: std::mem::take(&mut input.sent),
    };
    Ok(Pending {
        phase,
        before,
        after,
    })
}
