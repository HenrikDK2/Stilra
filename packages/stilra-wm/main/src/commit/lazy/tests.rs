use super::*;
use crate::commit::shm_restore::ShmRestoreSurfaceOps as _;

#[stilra_unit::test]
fn prepared_rows_require_exact_clipped_damage_and_room_in_staging() {
    let bounds = Rect::new(0, 0, 100, 100);
    let mut current = Damage::new(200, 200);
    current.add(Rect::new(120, 0, 20, 20));
    current.add(Rect::new(50, 0, 80, 10));
    current.add(Rect::new(0, 20, 100, 10));
    let first = Rect::new(50, 0, 50, 10);
    let second = Rect::new(0, 20, 100, 10);
    let check = |damage, waiting, expected| {
        let mut prepared = Prepared::Copied {
            damage,
            regions: Vec::new(),
            diff: None,
        };
        let (rects, matches) = take_damage(&current, bounds, waiting, Some(&mut prepared));
        assert_eq!(rects, [first, second]);
        assert_eq!(matches, expected);
    };

    check(vec![first, second], COMMIT_LIMIT - 2, true);
    check(vec![first, second], COMMIT_LIMIT - 1, false);
    check(vec![second, first], 0, false);
    check(vec![first], 0, false);
    check(vec![bounds], 0, false);
    assert_eq!(
        take_damage(&current, bounds, 0, Some(&mut Prepared::Inline(Vec::new()))),
        (vec![first, second], false)
    );
}

#[stilra_unit::test]
fn clipped_import_drops_outside_damage_and_rejects_rows_for_the_full_buffer() {
    let source = Rect::new(0, 0, 83, 541);
    let extent = Rect::new(0, 0, 83, 540);
    let edge = Rect::new(0, 538, 8, 3);
    let outside = Rect::new(70, 540, 8, 1);
    let mut damage = Damage::new(source.w, source.h);
    damage.add(edge);
    damage.add(outside);
    let mut rows = Prepared::Copied {
        damage: vec![edge, outside],
        regions: Vec::new(),
        diff: None,
    };

    let (clipped, reusable) = take_damage(&damage, extent, 0, Some(&mut rows));
    assert!(!reusable);
    assert_eq!(clipped, [Rect::new(0, 538, 8, 2)]);
    assert_eq!(take_damage(&damage, source, 0, None).0, [edge, outside]);
}

#[stilra_unit::test]
fn texture_only_transition_invalidates_cpu_rows_once_and_keeps_later_hashes() {
    let (_display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    surface.image.upload.lazy = false;
    surface.image.pixels = PixelStorage::new(12);
    surface.image.solid_rows = vec![Some([18, 30, 45, 80]), None, Some([0; 4])];
    surface.image.upload.rows.seed(vec![7; 3]);
    surface.enter_lazy();
    assert!(surface.image.upload.lazy);
    assert!(surface.image.pixels.is_empty());
    assert_eq!(surface.image.solid_rows, [None; 3]);
    assert!(surface.image.upload.rows.hashes().is_empty());

    surface.image.upload.rows.seed(vec![9; 3]);
    let epoch = surface.image.upload.rows.epoch();
    surface.enter_lazy();
    assert_eq!(surface.image.upload.rows.epoch(), epoch);
    assert_eq!(surface.image.upload.rows.hashes(), [9; 3]);
    assert_eq!(surface.image.solid_rows, [None; 3]);
}

#[stilra_unit::test]
fn texture_loss_restores_padded_alpha_rows_without_old_solid_colors() {
    use std::os::unix::fs::FileExt;
    use wayland_server::protocol::wl_buffer::WlBuffer;

    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let surface = &mut state.surfaces[1];
    let client = surface.obj.client().unwrap();
    let mut buffer = Buffer::test_shm(&client, 5, 3);
    buffer.w = 4;
    buffer.alpha = true;
    let input: Vec<u8> = (0..60).collect();
    buffer.file.write_all_at(&input, 0).unwrap();
    surface.set_shm_image(Rect::new(0, 0, 4, 3), &buffer);
    surface.image.solid_rows.fill(Some([0, 0, 0, 255]));
    surface.enter_lazy();
    let resource = client
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, buffer)
        .unwrap();
    surface.note_shm_source(&resource);
    state.forget_lazy_pixels();

    let restored = &state.surfaces[1];
    assert!(!restored.image.upload.lazy && !restored.image.upload.lost && restored.image.alpha);
    assert_eq!(restored.image.solid_rows, [None; 3]);
    let expected = input
        .as_chunks::<20>()
        .0
        .iter()
        .flat_map(|row| &row[..16])
        .copied()
        .collect::<Vec<_>>();
    assert_eq!(&*restored.image.pixels, expected);
}
