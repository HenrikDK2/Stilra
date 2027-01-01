use super::PixelStorage;

/// Copies of client memory: pools kept warm, copies off the event loop, reused rows.
#[derive(Default)]
pub(crate) struct ShmState {
    pub(crate) retirement: wm_buffer::shm::ShmRetirement,
    pub(crate) warm: crate::commit::shm_warm::WarmPools,
    /// Large shm commit copies running off the event loop (`commit/shm_copy.rs`).
    pub(crate) copies: wm_buffer::shm::copies::ShmCopies<stilra_sys_vulkan::vk::Canvas>,
    /// The deferred commit being applied and its copy: surface id and ticket.
    pub(crate) applying: Option<(u32, wm_buffer::shm::copies::Ticket)>,
    pub(crate) row_scratch: PixelStorage,
    pub(crate) row_scratch_used: bool,
    pub(crate) pool: Option<stilra_sys_dmabuf::pool::Pool>,
}
