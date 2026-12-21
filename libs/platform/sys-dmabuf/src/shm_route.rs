//! Why a shm buffer could not be imported for the GPU copy: the failing step and its errno.
//!
//! The wm's `shm-route` trace carries `arg2 = code | step << 8 | errno << 16`: `code` is
//! the wm's `Miss` reason (0 held), `step` a [`Step`], `errno` the OS error (or the errno
//! a Vulkan result maps to) of that step, 0 when none. Traces written before the step
//! existed hold the bare code, which decodes as step 0 and errno 0.
use std::io;

pub mod fault;
pub mod latch;
pub use latch::{Counters, Latches};

/// One sub-step of importing a client buffer; the value is the `arg2` byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Step {
    /// No step: the commit was held or failed before any import step.
    None = 0,
    /// A failed system call of the pool checks, or, in older traces, any refusal by them.
    Populated = 1,
    /// `cachestat(2)` of the pool pages.
    Cachestat = 2,
    /// The second open of the pool through `/proc/self/fd`.
    Reopen = 3,
    /// `UDMABUF_CREATE`.
    UdmabufCreate = 4,
    /// Vulkan external-buffer capabilities.
    VkCaps = 5,
    /// `vkCreateBuffer` of the imported buffer.
    ImageCreate = 6,
    /// `vkGetMemoryFdPropertiesKHR`.
    FdProps = 7,
    /// No memory type fits the buffer and the dma-buf.
    MemoryType = 8,
    /// `vkAllocateMemory` importing the dma-buf.
    Allocate = 9,
    /// `vkBindBufferMemory`.
    Bind = 10,
    /// The renderer copies on the CPU for the whole session (probe failed or off).
    CopyRoute = 11,
    /// The image's layout cannot be copied or is past the udmabuf size limit.
    Layout = 12,
    /// The pool is not a regular shmem file.
    PoolKind = 13,
    /// The pool lacks `F_SEAL_SHRINK`.
    ShrinkSeal = 14,
    /// The pool is sealed against writing.
    WriteSeal = 15,
    /// The buffer's pages reach past the end of the pool.
    PoolSize = 16,
}

const STEPS: [Step; 17] = [
    Step::None,
    Step::Populated,
    Step::Cachestat,
    Step::Reopen,
    Step::UdmabufCreate,
    Step::VkCaps,
    Step::ImageCreate,
    Step::FdProps,
    Step::MemoryType,
    Step::Allocate,
    Step::Bind,
    Step::CopyRoute,
    Step::Layout,
    Step::PoolKind,
    Step::ShrinkSeal,
    Step::WriteSeal,
    Step::PoolSize,
];

impl Step {
    pub fn from_code(code: u64) -> Option<Self> {
        STEPS.get(usize::try_from(code).ok()?).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Populated => "populated",
            Self::Cachestat => "cachestat",
            Self::Reopen => "reopen",
            Self::UdmabufCreate => "udmabuf-create",
            Self::VkCaps => "vk-caps",
            Self::ImageCreate => "image-create",
            Self::FdProps => "fd-props",
            Self::MemoryType => "memory-type",
            Self::Allocate => "allocate",
            Self::Bind => "bind",
            Self::CopyRoute => "copy-route",
            Self::Layout => "layout",
            Self::PoolKind => "pool-kind",
            Self::ShrinkSeal => "shrink-seal",
            Self::WriteSeal => "write-seal",
            Self::PoolSize => "pool-size",
        }
    }

    /// Whether the step refuses a buffer by a check of its layout or pool, without a system
    /// call failing.
    pub fn pool_check(self) -> bool {
        matches!(
            self,
            Self::Populated
                | Self::Layout
                | Self::PoolKind
                | Self::ShrinkSeal
                | Self::WriteSeal
                | Self::PoolSize
        )
    }

    /// Whether the step depends on the device only, so one failure speaks for every
    /// buffer. Every other step, the Vulkan ones that take a client's size or its
    /// dma-buf included, judges one buffer and never blocks another client.
    pub fn device_wide(self) -> bool {
        matches!(self, Self::VkCaps)
    }
}

/// The failing step of an import and its errno.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cause {
    pub step: Step,
    pub errno: u16,
}

impl Cause {
    pub const NONE: Self = Self {
        step: Step::None,
        errno: 0,
    };

    pub fn new(step: Step, errno: i32) -> Self {
        Self {
            step,
            errno: u16::try_from(errno).unwrap_or(0),
        }
    }

    /// The cause of `error`, which failed in `step` unless it names its own step
    /// ([`tag`]); its errno is the OS error when it has one.
    pub fn of(error: &io::Error, step: Step) -> Self {
        match error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<Tagged>())
        {
            Some(tagged) => Self::new(tagged.step, tagged.errno.into()),
            None => Self::new(step, error.raw_os_error().unwrap_or(0)),
        }
    }

    /// Encodes `code` with this cause as the `shm-route` `arg2`.
    pub fn encode(self, code: u64) -> u64 {
        code & 0xff | (self.step as u64) << 8 | u64::from(self.errno) << 16
    }

    /// Splits an `arg2` into its code and cause; unknown steps read as none.
    pub fn decode(arg2: u64) -> (u64, Self) {
        let step = Step::from_code(arg2 >> 8 & 0xff).unwrap_or(Step::None);

        (
            arg2 & 0xff,
            Self {
                step,
                errno: (arg2 >> 16 & 0xffff) as u16,
            },
        )
    }
}

/// Errors that pass: a retry later can succeed.
pub fn transient(errno: u16) -> bool {
    const EINTR: u16 = 4;
    const EAGAIN: u16 = 11;
    const ENOMEM: u16 = 12;
    const EBUSY: u16 = 16;

    matches!(errno, EINTR | EAGAIN | ENOMEM | EBUSY)
}

/// An error that names the step that raised it and keeps its errno.
#[derive(Debug)]
struct Tagged {
    step: Step,
    errno: u16,
}

impl std::fmt::Display for Tagged {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{} failed (errno {})",
            self.step.name(),
            self.errno
        )
    }
}

impl std::error::Error for Tagged {}

/// `error` marked as failing in `step`; its kind and errno stay readable ([`Cause::of`]).
pub fn tag(error: io::Error, step: Step) -> io::Error {
    let errno = error.raw_os_error().unwrap_or(0);

    io::Error::new(
        error.kind(),
        Tagged {
            step,
            errno: u16::try_from(errno).unwrap_or(0),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arg2_round_trips_and_old_traces_decode() {
        let cause = Cause::new(Step::Allocate, 12);
        let arg2 = cause.encode(5);

        assert_eq!(arg2, 5 | 9 << 8 | 12 << 16);
        assert_eq!(Cause::decode(arg2), (5, cause));
        // A trace from before steps: the bare code.
        assert_eq!(Cause::decode(6), (6, Cause::NONE));
        // An unknown step reads as none; the code survives.
        assert_eq!(Cause::decode(5 | 200 << 8), (5, Cause::NONE));
        assert_eq!(Cause::NONE.encode(0), 0);
    }

    #[test]
    fn every_step_round_trips() {
        for step in STEPS {
            assert_eq!(Step::from_code(step as u64), Some(step));
        }

        assert_eq!(Step::from_code(STEPS.len() as u64), None);
    }

    #[test]
    fn tagging_keeps_errno_and_names_the_step() {
        let error = tag(io::Error::from_raw_os_error(1), Step::Cachestat);

        assert_eq!(
            Cause::of(&error, Step::Populated),
            Cause::new(Step::Cachestat, 1)
        );
        // An untagged error takes the caller's step and its own errno.
        let plain = io::Error::from_raw_os_error(22);
        assert_eq!(
            Cause::of(&plain, Step::UdmabufCreate),
            Cause::new(Step::UdmabufCreate, 22)
        );
        assert_eq!(Cause::of(&io::Error::other("x"), Step::Bind).errno, 0);
    }

    #[test]
    fn only_passing_errors_are_transient() {
        for errno in [4, 11, 12, 16] {
            assert!(transient(errno));
        }

        for errno in [0, 1, 13, 22, 95] {
            assert!(!transient(errno));
        }
    }
}
