//! Client dma-bufs: which formats are offered, and commits waiting for their buffer's fence.

#[cfg(feature = "testing")]
pub(crate) use wm_commit_dmabuf::commit;
pub(crate) mod fence;
pub(crate) mod lease;
pub(crate) use wm_commit_dmabuf::release;
pub(crate) use wm_commit_intake::sampled;

/// Queues a commit on `surface` that attaches `buffer`, so the surface holds it.
#[cfg(feature = "testing")]
pub(crate) fn queue_held(
    surface: &mut crate::state::Surface,
    buffer: &wayland_server::protocol::wl_buffer::WlBuffer,
) {
    let mut commit = commit::snapshot_commit(surface, None, None, false, false);
    commit.buffer = wm_buffer::staged::Update::Set(buffer.clone());
    surface.dma.queue.push_back(commit);
}
