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

#[stilra_unit::test]
fn mapped_rgba_images_can_be_retained_for_direct_present() {
    use crate::{handlers::staged::Update, state::State};
    use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

    let (display, mut state, _connection) = crate::backend::kms::cursor_state();
    let client = state.surfaces[1].obj.client().unwrap();
    let bounds = state.bounds();
    state.surfaces[1].opaque.add(bounds);
    state.direct_dmabuf = true;

    for format in [*b"XB24", *b"AB24"] {
        let mut image = Image::unmapped_for_test();
        image.format = format;
        image.width = bounds.w;
        image.height = bounds.h;
        image.stride = bounds.w as usize * 4;
        let size = image.stride * bounds.h as usize;
        image.fd.set_len(size as u64).unwrap();
        image.map = Some(stilra_sys::memory::Mapping::new(&image.fd, size).unwrap());
        let buffer = client
            .create_resource::<WlBuffer, _, State>(&display.handle(), 1, image)
            .unwrap();
        state.surfaces[1].pending = Update::Set(buffer);
        assert!(state.retain_candidate(1));
    }
}

#[stilra_unit::test]
fn copied_rgb_preserves_alpha_padding_and_uncopied_pixels() {
    let source = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let expected = [3, 2, 1, 4, 5, 6, 7, 8, 11, 10, 9, 12, 13, 14, 15, 16];
    let mut image = Image::unmapped_for_test();
    for format in [*b"XB24", *b"AB24", *b"XR24", *b"AR24", *b"XR30", *b"AR30"] {
        image.format = format;
        let mut pixels = source;
        image.normalize_channels(&mut pixels[..12], 8, 4, 2);
        let swapped = format[1] == b'B';
        assert_eq!(pixels, if swapped { expected } else { source });

        let mut packed = source;
        image.normalize_channels(&mut packed, 8, 8, 1);
        assert_eq!(
            &packed[..8],
            if swapped {
                &[3, 2, 1, 4, 7, 6, 5, 8]
            } else {
                &source[..8]
            }
        );
        assert_eq!(&packed[8..], &source[8..]);
    }
}

#[stilra_unit::test]
fn abgr_ten_bit_words_exchange_red_and_blue() {
    for format in [*b"XB30", *b"AB30"] {
        let mut image = Image::unmapped_for_test();
        image.format = format;
        let word = 3u32 << 30 | 0x155 << 20 | 0x2aa << 10 | 0x0f3;
        let mut pixels = [word.to_le_bytes(), word.to_le_bytes()].concat();
        image.normalize_channels(&mut pixels, 8, 4, 1);
        let swapped = 3u32 << 30 | 0x0f3 << 20 | 0x2aa << 10 | 0x155;
        assert_eq!(u32::from_le_bytes(pixels[..4].try_into().unwrap()), swapped);
        assert_eq!(u32::from_le_bytes(pixels[4..].try_into().unwrap()), word);
    }
}
