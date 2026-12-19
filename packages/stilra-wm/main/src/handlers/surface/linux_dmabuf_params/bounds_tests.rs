use super::*;
use std::io::Write;
use std::os::fd::OwnedFd;

fn temp_plane(len: usize, offset: u32, stride: u32, modifier: u64) -> Plane {
    let mut file = stilra_sys::memory::anonymous_file().unwrap();
    if len > 0 {
        file.write_all(&vec![0u8; len]).unwrap();
    }
    let account = Account::default();
    account.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Plane {
        permit: Descriptor(account),
        fd: OwnedFd::from(file),
        offset,
        stride,
        modifier,
    }
}

#[stilra_unit::test]
fn yuv_attach_rejects_short_chroma_fd_even_when_unmapped() {
    let format = stilra_color::YuvFormat::from_fourcc(*b"NV12").unwrap();
    // 4x4 NV12 chroma plane needs 2 rows * 4 bytes = 8 bytes; provide only 4.
    let chroma = temp_plane(4, 0, 4, 0);
    let mut luma = None;

    let result = super::super::yuv::Yuv::attach(format, (4, 4), &[chroma], &mut luma);
    assert!(matches!(result, Err(Error::OutOfBounds)));
}

#[stilra_unit::test]
fn yuv_attach_accepts_valid_linear_chroma_bounds() {
    let format = stilra_color::YuvFormat::from_fourcc(*b"NV12").unwrap();
    let chroma = temp_plane(16, 4, 4, 0);
    let mut luma = None;

    let result = super::super::yuv::Yuv::attach(format, (4, 4), &[chroma], &mut luma);
    assert!(matches!(result, Ok(Ok(_))));
}

#[stilra_unit::test]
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
