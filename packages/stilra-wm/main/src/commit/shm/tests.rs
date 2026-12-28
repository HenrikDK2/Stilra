use super::*;
use std::os::unix::fs::FileExt;
use wayland_server::protocol::wl_buffer::WlBuffer;

fn resident_kib(map_len: usize) -> usize {
    let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap();
    let mut lines = smaps.lines();
    let wanted = format!(" {} kB", map_len / 1024);

    while let Some(line) = lines.next() {
        if line.contains("r--s") && lines.next().is_some_and(|size| size.ends_with(&wanted)) {
            let rss = lines.find(|line| line.starts_with("Rss:")).unwrap();
            return rss.split_whitespace().nth(1).unwrap().parse().unwrap();
        }
    }

    panic!("mapping of {map_len} bytes not found");
}

#[stilra_unit::test]
fn large_mapped_shm_commit_discards_resident_pages_immediately() {
    // Distinct page-aligned size >= LARGE_DISCARD_BYTES so /proc/self/smaps lookup is unique.
    const W: i32 = 1024;
    const H: i32 = 2053;
    const LEN: usize = W as usize * H as usize * 4;
    const {
        assert!(LEN >= LARGE_DISCARD_BYTES && LEN.is_multiple_of(4096));
    }

    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, W, H);
    let file = buffer.file.clone();
    let row_bytes = W as usize * 4;
    let first_fill = vec![0x5a_u8; LEN];
    file.write_all_at(&first_fill, 0).unwrap();

    let resource = client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, buffer)
        .unwrap();
    let attachment = DirectPresent::from_resource(&resource).unwrap();

    // Mark the surface already mapped so the initial-unmapped discard does not apply.
    state.surfaces[1].mapped = true;
    state.surfaces[1].damage.add(Rect::new(0, 0, W, H));
    assert!(state.import_shm(1, &attachment, false));

    assert_eq!(
        resident_kib(LEN),
        0,
        "large mapped SHM commit must drop compositor PTEs immediately"
    );
    assert_eq!(state.surfaces[1].image.pixels[0], 0x5a);
    assert_eq!(state.surfaces[1].image.pixels[LEN - 1], 0x5a);

    // Subsequent commits must still read updated client bytes cleanly and discard again.
    let updated_row = vec![0xa5_u8; row_bytes];
    file.write_all_at(&updated_row, 0).unwrap();
    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(Rect::new(0, 0, W, 1));
    assert!(state.import_shm(1, &attachment, false));

    assert_eq!(
        resident_kib(LEN),
        0,
        "subsequent large mapped SHM commit must also drop compositor PTEs immediately"
    );
    assert_eq!(state.surfaces[1].image.pixels[0], 0xa5);
    assert_eq!(state.surfaces[1].image.pixels[row_bytes - 1], 0xa5);
    assert_eq!(state.surfaces[1].image.pixels[row_bytes], 0x5a);
}

#[stilra_unit::test]
fn small_mapped_shm_commit_stays_resident_for_subsequent_commits() {
    // Distinct page-aligned size below LARGE_DISCARD_BYTES.
    const W: i32 = 1024;
    const H: i32 = 263;
    const LEN: usize = W as usize * H as usize * 4;
    const {
        assert!(LEN < LARGE_DISCARD_BYTES && LEN.is_multiple_of(4096));
    }

    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, W, H);
    buffer.file.write_all_at(&vec![0x33_u8; LEN], 0).unwrap();

    let resource = client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, buffer)
        .unwrap();
    let attachment = DirectPresent::from_resource(&resource).unwrap();

    state.surfaces[1].mapped = true;
    state.surfaces[1].damage.add(Rect::new(0, 0, W, H));
    assert!(state.import_shm(1, &attachment, false));

    assert_eq!(
        resident_kib(LEN),
        LEN / 1024,
        "normal-sized mapped SHM pools must stay warm until shm_warm evicts them"
    );
}
