//! Copies of client memory: `wm_commit_model::shm_state` with the Vulkan canvas.
pub(crate) type ShmState = wm_commit_model::shm_state::ShmState<stilra_sys_vulkan::vk::Canvas>;
