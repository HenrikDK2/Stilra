use super::*;

#[test]
fn check_constraints_rejects_empty_short_stride_and_overflow_without_mapping() {
    let file = stilra_sys::memory::anonymous_file().unwrap();
    let make = |width, height, offset, stride| {
        ClientBuffer::Shm(Shm {
            file: &file,
            offset,
            stride,
            width,
            height,
            alpha: false,
            ten_bit: false,
        })
    };

    assert!(
        Target::check_constraints(make(0, 10, 0, 40), Rect::new(0, 0, 0, 10), XRGB8888, false)
            .is_err()
    );
    assert!(
        Target::check_constraints(make(10, 0, 0, 40), Rect::new(0, 0, 10, 0), XRGB8888, false)
            .is_err()
    );
    assert!(
        Target::check_constraints(
            make(10, 10, 0, 36),
            Rect::new(0, 0, 10, 10),
            XRGB8888,
            false,
        )
        .is_err()
    );
    assert!(
        Target::check_constraints(
            make(10, 10, usize::MAX, 40),
            Rect::new(0, 0, 10, 10),
            XRGB8888,
            false,
        )
        .is_err()
    );
    assert!(
        Target::check_constraints(
            make(10, 10, 0, 40),
            Rect::new(0, 0, 10, 10),
            XRGB8888,
            false,
        )
        .is_ok()
    );
}
