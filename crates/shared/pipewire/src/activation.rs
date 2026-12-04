//! Typed view over a `struct pw_node_activation` in shared memory, and the
//! driver cycle that writes it (see [`Driver`]).
//!
//! Layout: [`crate::abi::activation`], [`crate::abi::position`],
//! [`crate::abi::clock`].

mod driver;
mod trigger;

pub use driver::{ClockUpdate, CycleStart, Driver, TargetState};

use crate::abi::{self, activation, clock, position};
use crate::shm::{SharedWords, word_range};
use crate::{Error, Result};

/// `struct spa_fraction`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fraction {
    pub num: u32,
    pub denom: u32,
}

/// Snapshot of the `struct spa_io_clock` inside an activation's position.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClockState {
    /// `SPA_IO_CLOCK_FLAG_*`.
    pub flags: u32,
    /// Node id of the driver owning this clock.
    pub id: u32,
    /// Time of the current cycle in ns (CLOCK_MONOTONIC).
    pub nsec: u64,
    pub rate: Fraction,
    /// Position in `rate` units at `nsec`.
    pub position: u64,
    /// Cycle length in `rate` units.
    pub duration: u64,
    pub delay: i64,
    pub rate_diff: f64,
    /// Estimated time of the next cycle in ns.
    pub next_nsec: u64,
    pub target_rate: Fraction,
    pub target_duration: u64,
    pub target_seq: u32,
    /// Cycle counter, incremented by the driver each cycle.
    pub cycle: u32,
    pub xrun: u64,
}

/// One `pw_node_activation` at `base` inside a [`SharedWords`] region.
///
/// Construction checks that the whole struct lies inside the region and
/// that `base` is 8-byte aligned, so field accessors only fail if the
/// implementation of [`SharedWords`] does.
pub struct Activation<'a, M: SharedWords + ?Sized> {
    words: &'a mut M,
    base: usize,
}

impl<'a, M: SharedWords + ?Sized> Activation<'a, M> {
    /// Views the activation starting at byte `base` of `words`.
    pub fn new(words: &'a mut M, base: usize) -> Result<Self> {
        word_range(words.byte_len(), base, 8)?;
        let end = base.checked_add(activation::SIZE);

        if end.is_none_or(|end| end > words.byte_len()) {
            return Err(Error::OutOfBounds {
                offset: base,
                size: activation::SIZE,
            });
        }

        Ok(Self { words, base })
    }

    /// Fails with [`Error::VersionMismatch`] unless the daemon wrote the
    /// pinned [`abi::NODE_ACTIVATION_VERSION`] into `server_version`.
    /// Gate every activation (own and peers) once when it is mapped.
    pub fn check_version(&self) -> Result<()> {
        let found = self.server_version()?;

        if found != abi::NODE_ACTIVATION_VERSION {
            return Err(Error::VersionMismatch {
                what: "pw_node_activation server_version",
                expected: abi::NODE_ACTIVATION_VERSION,
                found,
            });
        }

        Ok(())
    }

    /// Announces this client's activation version, as libpipewire's
    /// `remote-node.c` does when it receives `Transport`.
    pub fn set_client_version(&mut self) -> Result<()> {
        self.store_u32(activation::CLIENT_VERSION, abi::NODE_ACTIVATION_VERSION)
    }

    /// Records the driver this node follows, as `pw_impl_node_set_io`
    /// (`src/pipewire/impl-node.c`) does on the client for a new position
    /// IO. Drivers only schedule targets whose `active_driver_id` equals
    /// their own id.
    pub fn set_active_driver_id(&mut self, driver_id: u32) -> Result<()> {
        self.store_u32(activation::ACTIVE_DRIVER_ID, driver_id)
    }

    /// `PW_NODE_ACTIVATION_*` status.
    pub fn status(&self) -> Result<u32> {
        self.load_u32(activation::STATUS)
    }

    /// `state[0].status`: result of the node's last process call.
    pub fn process_status(&self) -> Result<i32> {
        self.load_i32(activation::STATE0_STATUS)
    }

    /// `state[0].required`: signals needed before the node runs.
    pub fn required(&self) -> Result<i32> {
        self.load_i32(activation::STATE0_REQUIRED)
    }

    /// `state[0].pending`: signals still outstanding this cycle.
    pub fn pending(&self) -> Result<i32> {
        self.load_i32(activation::STATE0_PENDING)
    }

    pub fn signal_time(&self) -> Result<u64> {
        self.load_u64(activation::SIGNAL_TIME)
    }

    pub fn awake_time(&self) -> Result<u64> {
        self.load_u64(activation::AWAKE_TIME)
    }

    pub fn finish_time(&self) -> Result<u64> {
        self.load_u64(activation::FINISH_TIME)
    }

    pub fn prev_signal_time(&self) -> Result<u64> {
        self.load_u64(activation::PREV_SIGNAL_TIME)
    }

    pub fn client_version(&self) -> Result<u32> {
        self.load_u32(activation::CLIENT_VERSION)
    }

    pub fn server_version(&self) -> Result<u32> {
        self.load_u32(activation::SERVER_VERSION)
    }

    /// Driver the node has switched to on its side.
    pub fn active_driver_id(&self) -> Result<u32> {
        self.load_u32(activation::ACTIVE_DRIVER_ID)
    }

    /// Driver currently scheduling the node.
    pub fn driver_id(&self) -> Result<u32> {
        self.load_u32(activation::DRIVER_ID)
    }

    /// `PW_NODE_ACTIVATION_FLAG_*`.
    pub fn flags(&self) -> Result<u32> {
        self.load_u32(activation::FLAGS)
    }

    /// Pending `PW_NODE_ACTIVATION_COMMAND_*`.
    pub fn command(&self) -> Result<u32> {
        self.load_u32(activation::COMMAND)
    }

    pub fn xrun_count(&self) -> Result<u32> {
        self.load_u32(activation::XRUN_COUNT)
    }

    /// `position.state`: `SPA_IO_POSITION_STATE_*`.
    pub fn position_state(&self) -> Result<u32> {
        self.load_u32(activation::POSITION + position::STATE)
    }

    /// `position.offset`.
    pub fn position_offset(&self) -> Result<i64> {
        self.load_i64(activation::POSITION + position::OFFSET)
    }

    /// Reads the whole `position.clock`.
    pub fn clock(&self) -> Result<ClockState> {
        Ok(ClockState {
            flags: self.load_u32(CLOCK + clock::FLAGS)?,
            id: self.load_u32(CLOCK + clock::ID)?,
            nsec: self.load_u64(CLOCK + clock::NSEC)?,
            rate: self.load_fraction(CLOCK + clock::RATE)?,
            position: self.load_u64(CLOCK + clock::POSITION)?,
            duration: self.load_u64(CLOCK + clock::DURATION)?,
            delay: self.load_i64(CLOCK + clock::DELAY)?,
            rate_diff: self.load_f64(CLOCK + clock::RATE_DIFF)?,
            next_nsec: self.load_u64(CLOCK + clock::NEXT_NSEC)?,
            target_rate: self.load_fraction(CLOCK + clock::TARGET_RATE)?,
            target_duration: self.load_u64(CLOCK + clock::TARGET_DURATION)?,
            target_seq: self.load_u32(CLOCK + clock::TARGET_SEQ)?,
            cycle: self.load_u32(CLOCK + clock::CYCLE)?,
            xrun: self.load_u64(CLOCK + clock::XRUN)?,
        })
    }

    fn load_fraction(&self, field: usize) -> Result<Fraction> {
        Ok(Fraction {
            num: self.load_u32(field)?,
            denom: self.load_u32(field + 4)?,
        })
    }

    fn store_fraction(&mut self, field: usize, value: Fraction) -> Result<()> {
        self.store_u32(field, value.num)?;
        self.store_u32(field + 4, value.denom)
    }

    // Field offsets passed below are constants smaller than
    // `activation::SIZE`, so `base + field` cannot overflow after `new`.

    fn load_u32(&self, field: usize) -> Result<u32> {
        self.words.load_u32(self.base + field)
    }

    fn load_i32(&self, field: usize) -> Result<i32> {
        self.words.load_i32(self.base + field)
    }

    fn load_u64(&self, field: usize) -> Result<u64> {
        self.words.load_u64(self.base + field)
    }

    fn load_i64(&self, field: usize) -> Result<i64> {
        self.words.load_i64(self.base + field)
    }

    fn load_f64(&self, field: usize) -> Result<f64> {
        self.words.load_f64(self.base + field)
    }

    fn store_u32(&mut self, field: usize, value: u32) -> Result<()> {
        self.words.store_u32(self.base + field, value)
    }

    fn store_i32(&mut self, field: usize, value: i32) -> Result<()> {
        self.words.store_i32(self.base + field, value)
    }

    fn store_u64(&mut self, field: usize, value: u64) -> Result<()> {
        self.words.store_u64(self.base + field, value)
    }

    fn store_i64(&mut self, field: usize, value: i64) -> Result<()> {
        self.words.store_i64(self.base + field, value)
    }

    fn store_f32(&mut self, field: usize, value: f32) -> Result<()> {
        self.words.store_f32(self.base + field, value)
    }

    fn load_f32(&self, field: usize) -> Result<f32> {
        self.words.load_f32(self.base + field)
    }

    fn store_f64(&mut self, field: usize, value: f64) -> Result<()> {
        self.words.store_f64(self.base + field, value)
    }

    fn compare_exchange_u32(&mut self, field: usize, current: u32, new: u32) -> Result<bool> {
        self.words
            .compare_exchange_u32(self.base + field, current, new)
    }

    fn swap_u32(&mut self, field: usize, value: u32) -> Result<u32> {
        self.words.swap_u32(self.base + field, value)
    }

    fn fetch_sub_u32(&mut self, field: usize, value: u32) -> Result<u32> {
        self.words.fetch_sub_u32(self.base + field, value)
    }
}

/// Offset of `position.clock` inside the activation.
const CLOCK: usize = activation::POSITION + position::CLOCK;
