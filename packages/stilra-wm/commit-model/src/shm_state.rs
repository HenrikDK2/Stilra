//! Copies of client memory: pools kept warm, copies off the event loop, reused rows.

use crate::warm::WarmPools;
use stilra_sys_vulkan_api::vk::CopyPool;
use wm_core_api::pixels::PixelStorage;

pub struct ShmState<C: CopyPool> {
    pub retirement: wm_buffer::shm::ShmRetirement,
    pub warm: WarmPools,
    /// Large shm commit copies running off the event loop (`commit/shm_copy.rs`).
    pub copies: wm_buffer::shm::copies::ShmCopies<C>,
    /// The deferred commit being applied and its copy: surface id and ticket.
    pub applying: Option<(u32, wm_buffer::shm::copies::Ticket)>,
    pub row_scratch: PixelStorage,
    pub row_scratch_used: bool,
    pub pool: Option<stilra_sys_dmabuf::pool::Pool>,
}

impl<C: CopyPool> Default for ShmState<C> {
    fn default() -> Self {
        Self {
            retirement: Default::default(),
            warm: Default::default(),
            copies: Default::default(),
            applying: None,
            row_scratch: Default::default(),
            row_scratch_used: false,
            pool: None,
        }
    }
}
