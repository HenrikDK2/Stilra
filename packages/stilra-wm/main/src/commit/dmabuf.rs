//! Client dma-bufs: which formats are offered, and commits waiting for their buffer's fence.

#[cfg(feature = "testing")]
use wm_commit_dmabuf::commit;
pub(crate) mod fence;

/// Queues a commit on `surface` that attaches `buffer`, so the surface holds it.
#[cfg(feature = "testing")]
pub fn queue_held(
    surface: &mut crate::state::Surface,
    buffer: &wayland_server::protocol::wl_buffer::WlBuffer,
) {
    let mut commit = commit::snapshot_commit(surface, None, None, false, false);
    commit.buffer = wm_buffer::staged::Update::Set(buffer.clone());
    surface.dma.queue.push_back(commit);
}
