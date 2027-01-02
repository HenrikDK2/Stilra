//! Lives in `wm_render::direct_source`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_render::direct_source::BufferInfo;

#[cfg(feature = "unit-tests")]
use crate::state::State;
#[cfg(feature = "unit-tests")]
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
#[cfg(feature = "unit-tests")]
use wm_buffer::shm::Buffer;
#[cfg(feature = "unit-tests")]
use wm_commit_model::direct::{DirectPresent, Pixel, Source};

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
