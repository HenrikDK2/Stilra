//! When client buffers are ready to be read and when they go back to their client.
pub(crate) type BufferSync = wm_commit_model::sync::BufferSync<super::dmabuf::Readback>;
