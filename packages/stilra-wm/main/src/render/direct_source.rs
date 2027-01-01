//! Pixels behind a direct-present lease: a shm pool or a CPU-mappable dma-buf.
//!
//! Direct present keeps the client buffer instead of copying it, so readers that
//! still need pixels (frame dumps, window capture, leaving direct present) read
//! them here, at their own cost, never on the commit path. GPU dma-bufs, leased only
//! while a KMS plane shows them, have no CPU view: leaving the plane imports them
//! through the Vulkan copier (`State::restore_lease`).
use crate::{render::views::frame::ViewsFrameState as _, state::State};
use wm_buffer::shm::Buffer;
pub(crate) use wm_commit_model::direct::BufferInfo;
#[cfg(feature = "unit-tests")]
use wm_commit_model::direct::{DirectPresent, Pixel, Source};
use wm_trace_model::PresentPath;

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

/// Direct source behaviour of the compositor.
pub(crate) trait DirectSourceState {
    /// Path the backend would take for `buffer`. Dma-bufs present directly only on
    /// backends that read them without a copy on the frame path (headless, KMS planes).
    fn lease_path(&self, buffer: &WlBuffer) -> PresentPath;
}

impl DirectSourceState for State {
    fn lease_path(&self, buffer: &WlBuffer) -> PresentPath {
        if self.drawn_output().transform != stilra_scale::Transform::Normal {
            PresentPath::Compose
        } else if buffer.data::<Buffer>().is_some() {
            self.direct.shm_path
        } else if self.direct.cpu_dmabuf {
            PresentPath::Direct
        } else {
            PresentPath::Compose
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::{hint::black_box, os::unix::fs::FileExt};

    #[stilra_unit::test]
    fn a_source_keeps_its_view_until_a_later_read_attempt() {
        let (display, state, _client) = crate::backend::kms::cursor_state();
        let client = state.surfaces[1].obj.client().unwrap();
        let resource = client
            .create_resource::<WlBuffer, _, State>(
                &display.handle(),
                1,
                Buffer::test_shm(&client, 4, 2),
            )
            .unwrap();
        let buffer = resource.data::<Buffer>().unwrap();
        let attachment = DirectPresent::from_resource(&resource).unwrap();
        let metadata = || {
            let info = BufferInfo::of(&resource).unwrap();
            (
                info.width,
                info.height,
                info.alpha,
                info.ten_bit,
                info.readable,
                attachment.is_gpu(),
            )
        };
        let expected = (4, 2, false, false, true, false);
        assert_eq!(metadata(), expected);
        let original = Source::of(&resource).unwrap();
        assert!(original.recovery.as_ref().unwrap().is_none());
        buffer.file.set_len(0).unwrap();
        assert!(!buffer.map.read_image(0, 16, 16, 2, |bytes| {
            black_box(bytes[0]);
        }));
        buffer.file.write_all_at(&[83; 32], 0).unwrap();
        assert_eq!(metadata(), expected);
        assert!(!original.copy_rows(Pixel::default(), &mut [19; 32], 16, 16, 2));

        let recovered = Source::of(&resource).unwrap();
        let map = recovered.recovery.as_ref().unwrap().as_ref().unwrap();
        assert!(map.read_image(0, 16, 16, 2, |bytes| assert_eq!(bytes, [83; 32])));
        buffer.file.set_len(0).unwrap();
        assert!(!map.read_image(0, 16, 16, 2, |bytes| {
            black_box(bytes[0]);
        }));
        buffer.file.write_all_at(&[61; 32], 0).unwrap();
        assert_eq!(metadata(), expected);
        assert!(!recovered.copy_rows(Pixel::default(), &mut [19; 32], 16, 16, 2));
        let later = Source::of(&resource).unwrap();
        let map = later.recovery.as_ref().unwrap().as_ref().unwrap();
        assert!(map.read_image(0, 16, 16, 2, |bytes| assert_eq!(bytes, [61; 32])));
    }
}
