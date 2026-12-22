use super::{PixelStorage, shm_copy};

/// Copies of client memory: pools kept warm, copies off the event loop, reused rows.
#[derive(Default)]
pub(crate) struct ShmState {
    pub(crate) retirement: crate::handlers::ShmRetirement,
    pub(crate) warm: crate::handlers::shm_warm::WarmPools,
    /// Large shm commit copies running off the event loop (`state/shm_copy.rs`).
    pub(crate) copies: shm_copy::ShmCopies,
    /// The deferred commit being applied and its copy: surface id and ticket.
    pub(crate) applying: Option<(u32, shm_copy::Ticket)>,
    pub(super) row_scratch: PixelStorage,
    pub(crate) pool: Option<stilra_sys_dmabuf::pool::Pool>,
}
