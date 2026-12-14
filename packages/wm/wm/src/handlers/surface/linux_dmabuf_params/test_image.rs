//! Unmapped image metadata for owner tests; its file is never submitted to Vulkan.
use super::{Descriptor, Image};

impl Image {
    pub(in crate::handlers::surface::linux_dmabuf) fn unmapped_for_test() -> Self {
        Self {
            metadata: Vec::new(),
            _permit: Descriptor(std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(1))),
            fd: stilra_sys::memory::anonymous_file().unwrap(),
            map: None,
            exporter: "test-owner".into(),
            format: *b"XR24",
            modifier: 0,
            offset: 0,
            stride: 32,
            width: 8,
            height: 4,
            inverted: false,
            yuv: None,
        }
    }
}
