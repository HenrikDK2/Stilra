//! Phase timing excludes boundary observations; CPU retains work from exited threads.

use super::Phase;
use crate::common::Result;
use crate::proc::{process_cpu_time, sample};
use crate::stage::trace::clock_ns;
use crate::stress::{Input, memory};

pub(in crate::stress) fn measure(
    name: &'static str,
    pid: u32,
    input: &mut Input,
    body: impl FnOnce(&mut Input) -> Result<()>,
) -> Result<Phase> {
    let before = input.memory.as_mut().map(memory::Context::checkpoint);
    let (cpu, start) = (process_cpu_time(pid)?, clock_ns()?);
    body(input)?;
    let end = clock_ns()?;
    let cpu_ns = process_cpu_time(pid)?.checked_sub(cpu);
    let after = input.memory.as_mut().map(memory::Context::checkpoint);
    let pss_kib = after.as_ref().map_or_else(
        || sample(pid).ok().map(|sample| sample.pss_kib),
        |sample| sample.pss_kib(),
    );
    if let (Some(memory), Some(before), Some(after)) = (&mut input.memory, before, after) {
        memory.record(name, start, end, before, after)?;
    }
    Ok(Phase {
        name,
        window: start..end,
        cpu_ns,
        pss_kib,
        lags: std::mem::take(&mut input.lags),
        sent: std::mem::take(&mut input.sent),
    })
}
