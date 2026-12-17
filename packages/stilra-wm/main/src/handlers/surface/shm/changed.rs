use super::*;
use std::os::unix::fs::FileExt;
use stilra_sys::memory::seal_size;

#[stilra_unit::test]
fn packed_and_pitched_damage_keep_offsets_bands_and_solid_rows() {
    let (_display, state, _client) = crate::backend::kms::cursor_state();
    let client = state.surfaces[1].obj.client().unwrap();
    for sealed in [false, true] {
        for pitch in [0, 8] {
            let mut buffer = Buffer::test_shm(&client, 8, 40);
            buffer.alpha = true;
            buffer.offset = 4;
            buffer.stride += pitch;
            let len = buffer.offset + 39 * buffer.stride + 32;
            buffer.file.set_len(len as u64).unwrap();
            if sealed {
                seal_size(&buffer.file).unwrap();
            }
            let map = Mapping::new(&buffer.file, len).unwrap();
            let mut pixels = vec![0; 40 * 32];
            let mut colors = vec![None; 40];
            let mut scratch = vec![17; 3 * 32];
            let rect = Rect::new(0, 2, 8, 38);
            for y in [0, 2, 6, 39] {
                let start = (buffer.offset + y * buffer.stride) as u64;
                buffer.file.write_all_at(&[9; 32], start).unwrap();
            }
            buffer.file.write_all_at(&[8], len as u64 - 1).unwrap();
            let bands = buffer
                .copy_changed(&map, rect, (8, &mut pixels), &mut colors, &mut scratch)
                .unwrap();
            assert_eq!(bands, [Rect::new(0, 2, 8, 5), Rect::new(0, 39, 8, 1)]);
            assert_eq!(colors[2], Some([9; 4]));
            assert_eq!(colors[39], None);
            assert_eq!(pixels[0], 0);
            assert_eq!(pixels[40 * 32 - 1], 8);
            assert_eq!(scratch == vec![17; 3 * 32], pitch == 0);
            colors.fill(None);
            assert!(
                buffer
                    .copy_changed(&map, rect, (8, &mut pixels), &mut colors, &mut scratch)
                    .unwrap()
                    .is_empty()
            );
        }
    }
}

#[stilra_unit::test]
fn packed_damage_rejects_truncation_and_old_view_after_regrowth() {
    let (_display, state, _client) = crate::backend::kms::cursor_state();
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = Buffer::test_shm(&client, 128, 128);
    let read = |map| {
        buffer.copy_changed(
            map,
            Rect::new(0, 0, 128, 128),
            (128, &mut vec![0; 65536]),
            &mut [],
            &mut [0; 512],
        )
    };
    buffer.file.set_len(0).unwrap();
    assert!(read(&buffer.map).is_none());
    buffer.file.set_len(65536).unwrap();
    assert!(read(&buffer.map).is_none());
    assert_eq!(read(&buffer.read_mapping().unwrap()), Some(vec![]));
}
