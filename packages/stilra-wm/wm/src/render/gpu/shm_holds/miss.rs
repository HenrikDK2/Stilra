//! Why a shm commit is not held for the GPU copy: the `shm-route` trace reason.

/// Reason a commit copies on the CPU although the renderer imports shm buffers.
/// The values are the `shm-route` arg2 codes `stilra-profile` names; 0 is "held".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Miss {
    /// Ten-bit, or smaller than the hold is worth.
    Small = 1,
    /// First commit of this buffer: imports start on its second.
    SeenOnce = 2,
    /// The client or all clients pin as much as allowed.
    Limits = 3,
    /// The client started too many imports this second.
    Rate = 4,
    /// The kernel or the device refused the buffer for good.
    Refused = 5,
    /// Some pages of the buffer were never written; tried again after a backoff.
    Unwritten = 6,
    /// Larger than the udmabuf driver's size limit, or a layout no copy addresses.
    Layout = 7,
    /// A directly presented frame, or no deadline timer.
    Direct = 8,
    /// Whole-image commit damaged nothing.
    NoDamage = 9,
    /// Outputs are off or a client buffer is scanned out: no frame will come.
    NoFrame = 10,
    /// The commit's copy was made off the event loop already.
    Prepared = 11,
}

impl Miss {
    pub(crate) fn code(self) -> u64 {
        self as u64
    }
}

/// First wait before an unwritten buffer is tried again; it doubles per refusal.
pub(super) const UNWRITTEN_RETRY_NS: u64 = 250_000_000;
/// Longest wait between tries of an unwritten buffer.
pub(super) const UNWRITTEN_RETRY_MAX_NS: u64 = 8_000_000_000;

/// The wait after one more refusal of a buffer last waited `backoff` for.
pub(super) fn next_backoff(backoff: u64) -> u64 {
    backoff
        .saturating_mul(2)
        .clamp(UNWRITTEN_RETRY_NS, UNWRITTEN_RETRY_MAX_NS)
}
