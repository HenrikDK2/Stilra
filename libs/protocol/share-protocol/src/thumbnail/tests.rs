use super::*;

#[test]
fn crop_wider_than_row_buffer_is_rejected_even_inside_a_large_maximum() {
    assert!(!crop_fits((4096, 4096), (0, 0), (MAX_WIDTH + 1, 1)));
    assert!(!crop_fits((4096, 4096), (0, 0), (1, MAX_HEIGHT + 1)));
    assert!(!crop_fits((u32::MAX, u32::MAX), (0, u32::MAX), (1, 1)));
    assert!(!crop_fits((u32::MAX, u32::MAX), (u32::MAX, 0), (1, 1)));
    assert!(crop_fits((4096, 4096), (0, 0), (MAX_WIDTH, MAX_HEIGHT)));
    assert!(!crop_fits((320, 200), (1, 0), (320, 1)));
    assert!(!crop_fits((320, 200), (0, 0), (0, 1)));
}

fn thumbnail(width: u32, height: u32) -> Thumbnail {
    use std::os::unix::net::UnixStream;
    use wayland_client::{Connection, Proxy};

    let (client, _server) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(client).unwrap();
    let session = WmShareSessionV1::inert(connection.backend().downgrade());
    let mut thumbnail = Thumbnail::new(session);
    let stride = width as usize * 4;
    let size = stride * height as usize;
    let file = stilra_sys::memory::anonymous_file().unwrap();
    file.set_len(size as u64).unwrap();
    thumbnail.maximum = (width, height);
    thumbnail.slots[0] = Some(Slot {
        memory: SharedMapping::read_only(file, size).unwrap(),
        offset: 0,
        stride,
    });
    thumbnail
}

#[test]
fn full_frame_stays_within_the_pool_at_each_scale() {
    for (width, height) in [(160, 100), (184, 115), (214, 134), (320, 200)] {
        let mut preview = thumbnail(width, height);
        assert!(preview.read(0, (0, 0), (width, height)));
        assert_eq!(preview.image.pixels.capacity(), (width * height) as usize);
        assert_eq!(
            preview.image().unwrap().pixels,
            vec![0xff00_0000; (width * height) as usize]
        );
    }
}

#[test]
fn growing_crop_reuses_storage_and_stop_releases_it() {
    let mut preview = thumbnail(320, 200);
    for height in 110..=112 {
        assert!(preview.read(0, (0, 0), (320, height)));
        assert!(preview.image.pixels.capacity() <= 320 * 128);
    }
    assert!(preview.read(0, (0, 0), (300, 150)));
    assert!(preview.read(0, (0, 0), (319, 200)));
    let capacity = preview.image.pixels.capacity();
    assert!(capacity <= 320 * 200);
    assert!(preview.read(0, (0, 0), (160, 100)));
    assert_eq!(preview.image.pixels.capacity(), capacity);
    assert_eq!(preview.image().unwrap().pixels.len(), 160 * 100);
    assert!(preview.stopped());
    assert!(preview.image().is_none());
    assert!(preview.slots.iter().all(Option::is_none));
    assert_eq!(preview.image.pixels.capacity(), 0);
    assert!(!preview.stopped());
}

#[test]
fn slot_memfd_validation_rejects_oversized_unaligned_and_overflowing_layouts() {
    use slot::MAX_SLOT_BYTES;

    let dims = (320, 200);
    let min_stride = 320 * 4;
    let min_size = min_stride * 200;

    // Exact valid fit and cap boundary are accepted.
    assert_eq!(
        validate_slot(dims, 0, min_stride, min_size),
        Some((0, min_stride as usize, min_size as usize))
    );
    assert!(validate_slot(dims, 0, min_stride, MAX_SLOT_BYTES as u32).is_some());

    // Zero size, cap + 1, and u32::MAX (4 GiB) are rejected before mmap.
    assert_eq!(validate_slot(dims, 0, min_stride, 0), None);
    assert_eq!(
        validate_slot(dims, 0, min_stride, MAX_SLOT_BYTES as u32 + 1),
        None
    );
    assert_eq!(validate_slot(dims, 0, min_stride, u32::MAX), None);

    // Zero stride and stride < width * 4 are rejected.
    assert_eq!(validate_slot(dims, 0, 0, min_size), None);
    assert_eq!(validate_slot(dims, 0, min_stride - 1, min_size), None);

    // Offset >= size, offset + required > size, and arithmetic overflow are rejected.
    assert_eq!(validate_slot(dims, min_size, min_stride, min_size), None);
    assert_eq!(validate_slot(dims, 1, min_stride, min_size), None);
    assert_eq!(validate_slot(dims, u32::MAX, min_stride, min_size), None);
    assert_eq!(
        validate_slot(dims, 0, u32::MAX, MAX_SLOT_BYTES as u32),
        None
    );
}

#[test]
fn read_rejects_slot_whose_stride_is_smaller_than_crop_row() {
    let mut preview = thumbnail(100, 100);
    let slot = preview.slots[0].as_ref().unwrap();
    assert!(!crop_in_slot(slot, (0, 0), (0, 1)));
    assert!(!crop_in_slot(slot, (0, 0), (1, 0)));
    // Tamper stride to be smaller than width * 4; read must reject without modifying image.
    preview.slots[0].as_mut().unwrap().stride = 100 * 4 - 4;
    assert!(!preview.read(0, (0, 0), (100, 100)));
    assert!(preview.image().is_none());
}

#[test]
fn only_a_new_image_holds_back_the_next_capture() {
    use wayland_client::Proxy;

    let ready = |width| pool::Event::Ready {
        slot: 0,
        crop_x: 0,
        crop_y: 0,
        crop_width: width,
        crop_height: 100,
        pts_hi: 0,
        pts_lo: 0,
        seq: 1,
    };
    let mut preview = thumbnail(160, 100);
    let backend = preview.session.backend().clone();
    let object = WmSharePoolV1::inert(backend);
    preview.pool = Some(object.clone());

    assert!(preview.pool_event(&object, ready(160)));
    assert_eq!(preview.next, Some(0), "waits until the image was painted");
    preview.capture_next();
    assert_eq!(preview.next, None);

    // Nothing will be painted for these, so waiting for that would stop the preview.
    assert!(!preview.pool_event(&object, ready(161)));
    assert_eq!(preview.next, None);
    preview.private = true;
    assert!(!preview.pool_event(&object, ready(160)));
    assert_eq!(preview.next, None);
}
