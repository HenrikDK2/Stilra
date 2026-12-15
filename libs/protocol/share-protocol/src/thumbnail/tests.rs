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
