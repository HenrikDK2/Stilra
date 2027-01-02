//! Copies of client memory: pools kept warm, copies off the event loop, reused rows.
use crate::warm::WarmPools;
use wm_core_api::pixels::PixelStorage;

#[derive(Default)]
pub struct ShmState {
    pub retirement: wm_buffer::shm::ShmRetirement,
    pub warm: WarmPools,
    /// Large shm commit copies running off the event loop (`commit/shm_copy.rs`).
    pub copies: wm_buffer::shm::copies::ShmCopies<stilra_sys_vulkan_canvas::Canvas>,
    /// The deferred commit being applied and its copy: surface id and ticket.
    pub applying: Option<(u32, wm_buffer::shm::copies::Ticket)>,
    pub row_scratch: PixelStorage,
    pub row_scratch_used: bool,
    /// Damage rects of the CPU import, kept so a changed-row commit does not allocate.
    pub row_bands: Vec<wm_core_api::layout::Rect>,
    pub pool: Option<stilra_sys_dmabuf::pool::Pool>,
}
