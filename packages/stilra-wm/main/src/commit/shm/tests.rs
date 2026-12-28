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
fn large_mapped_shm_commit_discards_on_first_and_post_cooldown_commits() {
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
    file.write_all_at(&vec![0x5a_u8; LEN], 0).unwrap();

    let resource = client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, buffer)
        .unwrap();
    let attachment = DirectPresent::from_resource(&resource).unwrap();

    // First mapped commit has no prior timestamp: drops compositor PTEs immediately.
    state.surfaces[1].mapped = true;
    state.surfaces[1].damage.add(Rect::new(0, 0, W, H));
    assert!(state.import_shm(1, &attachment, false));

    assert_eq!(
        resident_kib(LEN),
        0,
        "first large mapped SHM commit must drop compositor PTEs immediately"
    );
    assert_eq!(state.surfaces[1].image.pixels[0], 0x5a);
    assert_eq!(state.surfaces[1].image.pixels[LEN - 1], 0x5a);

    // An immediate back-to-back commit (<250 ms) stays readable and warm (no refault storm).
    file.write_all_at(&vec![0xa5_u8; row_bytes], 0).unwrap();
    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(Rect::new(0, 0, W, 1));
    assert!(state.import_shm(1, &attachment, false));

    assert!(
        resident_kib(LEN) > 0,
        "rapid back-to-back large SHM commit must stay warm within cooldown"
    );
    assert_eq!(state.surfaces[1].image.pixels[0], 0xa5);
    assert_eq!(state.surfaces[1].image.pixels[row_bytes - 1], 0xa5);
    assert_eq!(state.surfaces[1].image.pixels[row_bytes], 0x5a);

    // Once the cooldown elapses, the next large mapped commit drops PTEs back to 0 immediately.
    let last = state.surfaces[1]
        .image
        .upload
        .last_large_shm_ns
        .expect("large commit must record last_large_shm_ns");
    state.surfaces[1].image.upload.last_large_shm_ns =
        Some(last.saturating_sub(LARGE_DISCARD_COOLDOWN_NS));

    file.write_all_at(&vec![0x3c_u8; row_bytes], 0).unwrap();
    state.surfaces[1].damage.clear();
    state.surfaces[1].damage.add(Rect::new(0, 0, W, 1));
    assert!(state.import_shm(1, &attachment, false));

    assert_eq!(
        resident_kib(LEN),
        0,
        "post-cooldown large mapped SHM commit must drop compositor PTEs immediately"
    );
    assert_eq!(state.surfaces[1].image.pixels[0], 0x3c);
    assert_eq!(state.surfaces[1].image.pixels[row_bytes], 0x5a);
}

#[stilra_unit::test]
fn discard_large_shm_at_respects_cooldown_deterministically() {
    // Distinct page-aligned size >= LARGE_DISCARD_BYTES so /proc/self/smaps lookup is unique.
    const W: i32 = 1024;
    const H: i32 = 2057;
    const LEN: usize = W as usize * H as usize * 4;
    const {
        assert!(LEN >= LARGE_DISCARD_BYTES && LEN.is_multiple_of(4096));
    }

    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, W, H);
    buffer.file.write_all_at(&vec![0x77_u8; LEN], 0).unwrap();

    let mut copy = vec![0_u8; LEN];
    let fault_all = |copy: &mut [u8]| assert!(buffer.map.copy_rows(0, LEN, copy, LEN, LEN, 1));

    // First large read at t0 discards immediately.
    let t0 = 10_000_000_000_u64;
    fault_all(&mut copy);
    assert_eq!(resident_kib(LEN), LEN / 1024);
    state.discard_large_shm_at(1, &buffer, t0);
    assert_eq!(resident_kib(LEN), 0);

    // Rapid 60 Hz commits (<250 ms apart) stay warm without per-frame discards.
    let t1 = t0 + 16_000_000;
    fault_all(&mut copy);
    state.discard_large_shm_at(1, &buffer, t1);
    assert_eq!(resident_kib(LEN), LEN / 1024);

    // Still 1 ns shy of cooldown since t1: stays warm and slides last_large_shm_ns to t2.
    let t2 = t1 + LARGE_DISCARD_COOLDOWN_NS - 1;
    fault_all(&mut copy);
    state.discard_large_shm_at(1, &buffer, t2);
    assert_eq!(resident_kib(LEN), LEN / 1024);

    // Exactly at cooldown since t2: discards immediately back to 0 KiB.
    let t3 = t2 + LARGE_DISCARD_COOLDOWN_NS;
    fault_all(&mut copy);
    state.discard_large_shm_at(1, &buffer, t3);
    assert_eq!(resident_kib(LEN), 0);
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
