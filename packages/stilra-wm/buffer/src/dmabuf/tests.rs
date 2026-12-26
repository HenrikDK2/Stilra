use super::mapping::{LinearMap, linear_map_mode};
use super::*;
use std::io::Write;
use std::os::fd::OwnedFd;

fn temp_plane(len: usize, offset: u32, stride: u32, modifier: u64) -> Plane {
    let mut file = stilra_sys::memory::anonymous_file().unwrap();
    if len > 0 {
        file.write_all(&vec![0u8; len]).unwrap();
    }
    Plane {
        permit: Descriptor::charge(&Account::default()).unwrap(),
        fd: OwnedFd::from(file),
        offset,
        stride,
        modifier,
    }
}

#[test]
fn yuv_attach_rejects_short_chroma_fd_even_when_unmapped() {
    let format = stilra_color::YuvFormat::from_fourcc(*b"NV12").unwrap();
    // 4x4 NV12 chroma plane needs 2 rows * 4 bytes = 8 bytes; provide only 4.
    let chroma = temp_plane(4, 0, 4, 0);
    let mut luma = None;

    let result = yuv::Yuv::attach(format, (4, 4), &[chroma], &mut luma);
    assert!(matches!(result, Err(Error::OutOfBounds)));
}

#[test]
fn yuv_attach_accepts_valid_linear_chroma_bounds() {
    let format = stilra_color::YuvFormat::from_fourcc(*b"NV12").unwrap();
    let chroma = temp_plane(16, 4, 4, 0);
    let mut luma = None;

    let result = yuv::Yuv::attach(format, (4, 4), &[chroma], &mut luma);
    assert!(matches!(result, Ok(Ok(_))));
}

#[test]
fn host_yuv_decode_reports_a_refused_conversion_without_copying_scratch_pixels() {
    use stilra_color::YuvFormat;

    let luma = temp_plane(16, 0, 4, 0);
    let metadata = vec![temp_plane(8, 0, 4, 0)];
    let yuv = yuv::Yuv::attach(YuvFormat::Nv12, (4, 4), &metadata, &mut None)
        .unwrap()
        .unwrap();
    let image = Image {
        metadata,
        _permit: luma.permit,
        fd: luma.fd.into(),
        map: None,
        exporter: "test".into(),
        format: *b"NV12",
        modifier: 0,
        offset: 0,
        stride: 4,
        width: 4,
        height: 4,
        inverted: true,
        yuv: Some(yuv),
    };
    let mut decoding = yuv::Decoding::default();
    let key = image.key(None).unwrap();
    decoding.prepare(yuv::conversion::Key {
        format: YuvFormat::Yuyv,
        ..key
    });
    for width in [2, 4] {
        let mut pixels = [17; 64];
        let source = [128; 24];
        assert!(!image.decode_yuv(
            &mut decoding,
            std::iter::once(0..1),
            Some(&source),
            (&mut pixels, width),
        ));
        assert_eq!(pixels, [17; 64]);
    }

    decoding.prepare(key);
    assert!(image.decode_yuv(
        &mut decoding,
        std::iter::once(0..1),
        Some(&[128; 24]),
        (&mut [0; 16], 4),
    ));
}

#[test]
fn linear_half_float_never_maps_on_udmabuf_or_cpu_fallback() {
    for format in [b"AB4H", b"XB4H"] {
        assert_eq!(
            linear_map_mode(format, "udmabuf", 0, false, false, false),
            LinearMap::None
        );
        assert_eq!(
            linear_map_mode(format, "other", 0, false, true, false),
            LinearMap::None
        );
    }

    assert_eq!(
        linear_map_mode(b"AR24", "udmabuf", 0, false, false, false),
        LinearMap::Udmabuf
    );
    assert_eq!(
        linear_map_mode(b"AR24", "other", 0, false, true, false),
        LinearMap::CpuFallback
    );
}
