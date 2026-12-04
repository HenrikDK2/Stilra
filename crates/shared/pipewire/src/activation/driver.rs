//! Driver cycle of a node with `node.driver = true`.
//!
//! Mirrors libpipewire 1.6.11 as run by the client side of an exported
//! node: the clock update of a timer-driven SPA driver
//! (`spa/plugins/support/null-audio-sink.c`), `node_ready`,
//! `check_updates`, `update_position`, `process_node` and
//! `do_node_prepare`/`do_node_unprepare` (`src/pipewire/impl-node.c`) and
//! `trigger_target_v1` (`src/pipewire/private.h`).
//!
//! Differences, all irrelevant for a video source: reposition and segment
//! owner updates are consumed but not applied; a `START` command with a
//! zero clock period sets `sync_left` to 1 instead of dividing by zero;
//! CAS retry loops are bounded and fail with [`Error::State`] when a peer
//! keeps changing a status word.

use super::{Activation, CLOCK, Fraction};
use crate::abi::{activation, clock, position};
use crate::shm::SharedWords;
use crate::{Error, Result};

/// Retries of a status compare-and-swap before giving up on a peer.
const MAX_STATUS_RETRIES: u32 = 64;

const NSEC_PER_SEC: u64 = 1_000_000_000;

const NSEC_PER_USEC: u64 = 1_000;

/// Clock values the driver publishes for the cycle it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockUpdate {
    /// Start of this cycle in ns (CLOCK_MONOTONIC); also the trigger time.
    pub nsec: u64,
    /// Expected start of the next cycle in ns.
    pub next_nsec: u64,
    /// Length of this cycle in `rate` units.
    pub duration: u64,
    pub rate: Fraction,
}

/// Outcome of [`Driver::begin_cycle`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CycleStart {
    /// The previous cycle had not completed: own status that was found
    /// instead of `FINISHED`. The previous cycle was completed in place.
    /// `STATUS_TRIGGERED` means the wakeup was pending but not yet handled,
    /// which libpipewire does not count as an error.
    pub recovered_from: Option<u32>,
}

/// What [`Driver::prepare_target`] did with one target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetState {
    /// Reset to `NOT_TRIGGERED` for this cycle. `xrun` is set when the
    /// target had not finished the previous cycle (its xrun stats were
    /// updated).
    Scheduled { xrun: bool },
    /// The target has not switched to this driver yet; left untouched
    /// except for `driver_id` and `pending`.
    WaitingForDriver,
    /// The target is inactive and is never triggered.
    Inactive,
}

/// Transport sync requested by the last `command`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SyncType {
    #[default]
    Check,
    Start,
    Stop,
}

/// Driver state that libpipewire keeps in `struct pw_impl_node` rather
/// than in shared memory.
///
/// A cycle, without allocation:
/// 1. [`begin_cycle`](Self::begin_cycle) on the own activation;
/// 2. [`prepare_target`](Self::prepare_target) for every activation
///    received with `SetActivation` (including the own one when the daemon
///    sent it);
/// 3. [`commit`](Self::commit) on the own activation;
/// 4. [`Activation::trigger`] on every target with [`ClockUpdate::nsec`];
///    write 1 to the eventfd of each target that returns `true`.
///
/// When the graph completes, the own eventfd fires: call
/// [`complete_cycle`](Self::complete_cycle).
#[derive(Clone, Debug, Default)]
pub struct Driver {
    /// Duration accumulated while `RUNNING` (`pw_impl_node.elapsed`).
    elapsed: u64,
    /// Start of the current cycle (`pw_impl_node.driver_start`).
    start_nsec: u64,
    /// Own node id, read from the own clock id at cycle start.
    driver_id: u32,
    /// Non-async targets scheduled this cycle.
    pending: u32,
    sync: SyncType,
    /// No scheduled target still has a transport sync pending.
    all_ready: bool,
    /// Smallest `sync_timeout` of the scheduled targets.
    min_timeout: u64,
}

impl Driver {
    /// A driver that has not run a cycle yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a cycle: publishes the clock, completes an unfinished
    /// previous cycle and applies a pending `command`.
    pub fn begin_cycle<M: SharedWords + ?Sized>(
        &mut self,
        own: &mut Activation<'_, M>,
        update: &ClockUpdate,
    ) -> Result<CycleStart> {
        write_clock(own, update)?;
        let recovered_from = self.recover_previous_cycle(own, update.nsec)?;

        self.start_nsec = update.nsec;
        self.sync = check_updates(own)?;
        self.driver_id = own.load_u32(CLOCK + clock::ID)?;
        self.pending = 0;
        self.all_ready = self.sync == SyncType::Check;
        self.min_timeout = u64::MAX;

        Ok(CycleStart { recovered_from })
    }

    /// Resets one target for this cycle: `driver_id`, `pending =
    /// required`, status `NOT_TRIGGERED`, transport sync flags and the
    /// previous signal/awake/finish times.
    pub fn prepare_target<M: SharedWords + ?Sized>(
        &mut self,
        target: &mut Activation<'_, M>,
    ) -> Result<TargetState> {
        target.store_u32(activation::DRIVER_ID, self.driver_id)?;

        for _ in 0..MAX_STATUS_RETRIES {
            let required = target.load_i32(activation::STATE0_REQUIRED)?;
            target.store_i32(activation::STATE0_PENDING, required)?;

            if target.active_driver_id()? != target.driver_id()? {
                return Ok(TargetState::WaitingForDriver);
            }

            let old_status = target.status()?;

            if old_status == activation::STATUS_INACTIVE {
                return Ok(TargetState::Inactive);
            }

            let reset = target.compare_exchange_u32(
                activation::STATUS,
                old_status,
                activation::STATUS_NOT_TRIGGERED,
            )?;

            if reset {
                return self.schedule_target(target, old_status);
            }
        }

        Err(Error::State("target activation status contended"))
    }

    /// Finishes preparation: own `sync_timeout`, own `pending`, position
    /// state and offset, and `clock.cycle += 1`.
    pub fn commit<M: SharedWords + ?Sized>(&mut self, own: &mut Activation<'_, M>) -> Result<()> {
        let timeout = self.min_timeout.min(activation::DEFAULT_SYNC_TIMEOUT);
        own.store_u64(activation::SYNC_TIMEOUT, timeout)?;

        let pending = i32::try_from(self.pending).unwrap_or(i32::MAX);
        own.store_i32(activation::STATE0_PENDING, pending)?;

        self.update_position(own)?;

        let cycle = own.load_u32(CLOCK + clock::CYCLE)?;

        own.store_u32(CLOCK + clock::CYCLE, cycle.wrapping_add(1))
    }

    /// Handles a wakeup of the own eventfd (graph complete): `TRIGGERED ->
    /// AWAKE -> FINISHED`, awake/finish/signal times and CPU load.
    /// `process_status` is the node's `SPA_STATUS_*` result. Returns
    /// `false` for a spurious wakeup. Afterwards, if the own flags contain
    /// `FLAG_PROFILER`, libpipewire also signals the transport write fd.
    pub fn complete_cycle<M: SharedWords + ?Sized>(
        &mut self,
        own: &mut Activation<'_, M>,
        awake_nsec: u64,
        finish_nsec: u64,
        process_status: i32,
    ) -> Result<bool> {
        let woke = own.compare_exchange_u32(
            activation::STATUS,
            activation::STATUS_TRIGGERED,
            activation::STATUS_AWAKE,
        )?;

        if !woke {
            return Ok(false);
        }

        own.store_u64(activation::AWAKE_TIME, awake_nsec)?;

        // Without `node.transport.sync` libpipewire clears pending_sync.
        let bits = own.load_u32(activation::BITS)?;
        own.store_u32(activation::BITS, bits & !activation::BIT_PENDING_SYNC)?;

        own.store_i32(activation::STATE0_STATUS, process_status)?;
        own.compare_exchange_u32(
            activation::STATUS,
            activation::STATUS_AWAKE,
            activation::STATUS_FINISHED,
        )?;
        own.store_u64(activation::FINISH_TIME, finish_nsec)?;
        own.store_u64(activation::SIGNAL_TIME, self.start_nsec)?;

        update_cpu_load(own)?;
        Ok(true)
    }

    fn recover_previous_cycle<M: SharedWords + ?Sized>(
        &mut self,
        own: &mut Activation<'_, M>,
        nsec: u64,
    ) -> Result<Option<u32>> {
        for _ in 0..MAX_STATUS_RETRIES {
            let old_status = own.status()?;

            if old_status == activation::STATUS_FINISHED {
                return Ok(None);
            }

            let triggered = own.compare_exchange_u32(
                activation::STATUS,
                old_status,
                activation::STATUS_TRIGGERED,
            )?;

            if triggered {
                // The node keeps its last process status during recovery.
                let process_status = own.process_status()?;
                self.complete_cycle(own, nsec, nsec, process_status)?;
                return Ok(Some(old_status));
            }
        }

        Err(Error::State("own activation status contended"))
    }

    fn schedule_target<M: SharedWords + ?Sized>(
        &mut self,
        target: &mut Activation<'_, M>,
        old_status: u32,
    ) -> Result<TargetState> {
        if target.flags()? & activation::FLAG_ASYNC == 0 {
            self.pending = self.pending.saturating_add(1);
        }

        let xrun =
            old_status == activation::STATUS_TRIGGERED || old_status == activation::STATUS_AWAKE;

        if xrun {
            let count = target.xrun_count()?;
            target.store_u32(activation::XRUN_COUNT, count.wrapping_add(1))?;
            target.store_u64(activation::XRUN_TIME, self.start_nsec / NSEC_PER_USEC)?;
            target.store_u64(activation::XRUN_DELAY, 0)?;
        }

        let timeout = target.load_u64(activation::SYNC_TIMEOUT)?;
        self.min_timeout = self.min_timeout.min(timeout);

        let bits = target.load_u32(activation::BITS)?;

        if self.sync == SyncType::Check {
            self.all_ready &= bits & activation::BIT_PENDING_SYNC == 0;
        } else {
            let sync_bits = activation::BIT_PENDING_SYNC | activation::BIT_PENDING_NEW_POS;
            let cleared = bits & !sync_bits;

            let start = if self.sync == SyncType::Start {
                sync_bits
            } else {
                0
            };
            target.store_u32(activation::BITS, cleared | start)?;
        }

        let signal_time = target.signal_time()?;
        let awake_time = target.awake_time()?;
        let finish_time = target.finish_time()?;
        target.store_u64(activation::PREV_SIGNAL_TIME, signal_time)?;
        target.store_u64(activation::PREV_AWAKE_TIME, awake_time)?;
        target.store_u64(activation::PREV_FINISH_TIME, finish_time)?;

        Ok(TargetState::Scheduled { xrun })
    }

    fn update_position<M: SharedWords + ?Sized>(
        &mut self,
        own: &mut Activation<'_, M>,
    ) -> Result<()> {
        let mut all_ready = self.all_ready;
        let mut state = own.position_state()?;

        if state == position::STATE_STARTING {
            if !all_ready {
                let left = own.load_u64(activation::SYNC_LEFT)?.wrapping_sub(1);
                own.store_u64(activation::SYNC_LEFT, left)?;
                all_ready = left == 0;
            }

            if all_ready {
                state = position::STATE_RUNNING;
                own.store_u32(activation::POSITION + position::STATE, state)?;
            }
        }

        if state == position::STATE_RUNNING {
            let duration = own.load_u64(CLOCK + clock::DURATION)?;
            self.elapsed = self.elapsed.wrapping_add(duration);
        }

        let clock_position = own.load_u64(CLOCK + clock::POSITION)?;
        let offset = clock_position.wrapping_sub(self.elapsed);
        own.store_i64(activation::POSITION + position::OFFSET, offset as i64)
    }
}

/// Publishes the cycle's clock like a timer-driven SPA driver: position
/// advances by the previous duration.
fn write_clock<M: SharedWords + ?Sized>(
    own: &mut Activation<'_, M>,
    update: &ClockUpdate,
) -> Result<()> {
    let previous_duration = own.load_u64(CLOCK + clock::DURATION)?;
    let previous_position = own.load_u64(CLOCK + clock::POSITION)?;
    let position = previous_position.wrapping_add(previous_duration);

    own.store_u64(CLOCK + clock::NSEC, update.nsec)?;
    own.store_fraction(CLOCK + clock::RATE, update.rate)?;
    own.store_u64(CLOCK + clock::POSITION, position)?;
    own.store_u64(CLOCK + clock::DURATION, update.duration)?;
    own.store_i64(CLOCK + clock::DELAY, 0)?;
    own.store_f64(CLOCK + clock::RATE_DIFF, 1.0)?;
    own.store_u64(CLOCK + clock::NEXT_NSEC, update.next_nsec)
}

/// `check_updates`: consumes `command` and `reposition_owner`.
fn check_updates<M: SharedWords + ?Sized>(own: &mut Activation<'_, M>) -> Result<SyncType> {
    let offset_field = activation::POSITION + position::OFFSET;

    if own.position_offset()? == i64::MIN {
        let clock_position = own.load_u64(CLOCK + clock::POSITION)?;
        own.store_i64(offset_field, clock_position as i64)?;
    }

    let command = own.swap_u32(activation::COMMAND, activation::COMMAND_NONE)?;
    own.swap_u32(activation::REPOSITION_OWNER, 0)?;

    let state_field = activation::POSITION + position::STATE;

    match command {
        activation::COMMAND_STOP => {
            own.store_u32(state_field, position::STATE_STOPPED)?;
            Ok(SyncType::Stop)
        }
        activation::COMMAND_START => {
            own.store_u32(state_field, position::STATE_STARTING)?;
            let sync_left = start_sync_left(own)?;
            own.store_u64(activation::SYNC_LEFT, sync_left)?;
            Ok(SyncType::Start)
        }
        _ => Ok(SyncType::Check),
    }
}

/// Cycles to wait for sync clients: `sync_timeout / cycle period`.
fn start_sync_left<M: SharedWords + ?Sized>(own: &Activation<'_, M>) -> Result<u64> {
    let timeout = own.load_u64(activation::SYNC_TIMEOUT)?;
    let duration = own.load_u64(CLOCK + clock::DURATION)?;
    let denom = u64::from(own.load_u32(CLOCK + clock::RATE + 4)?);

    let period = duration.wrapping_mul(NSEC_PER_SEC).checked_div(denom);
    let sync_left = period.and_then(|period| timeout.checked_div(period));

    Ok(sync_left.unwrap_or(1))
}

/// `calculate_stats`: running averages of busy time over period.
fn update_cpu_load<M: SharedWords + ?Sized>(own: &mut Activation<'_, M>) -> Result<()> {
    let signal_time = own.signal_time()?;
    let prev_signal_time = own.prev_signal_time()?;

    if signal_time <= prev_signal_time {
        return Ok(());
    }

    let process_time = own.finish_time()?.wrapping_sub(signal_time);
    let period_time = signal_time - prev_signal_time;
    let load = process_time as f32 / period_time as f32;

    let short = own.load_f32(activation::CPU_LOAD)?;
    let medium = own.load_f32(activation::CPU_LOAD + 4)?;
    let long = own.load_f32(activation::CPU_LOAD + 8)?;

    own.store_f32(activation::CPU_LOAD, (short + load) / 2.0)?;
    own.store_f32(activation::CPU_LOAD + 4, (medium * 7.0 + load) / 8.0)?;

    own.store_f32(activation::CPU_LOAD + 8, (long * 31.0 + load) / 32.0)
}
