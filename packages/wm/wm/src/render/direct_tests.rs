use super::*;
use crate::handlers::staged::Update;
use std::os::unix::fs::FileExt;
use wm_core::layout::Rect;

#[test]
fn leaving_direct_present_preserves_damage_for_the_next_commit() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let client = state.surfaces[1].obj.client().unwrap();
    let buffer = || {
        client
            .create_resource::<WlBuffer, _, State>(
                &display.handle(),
                1,
                Buffer::test_shm(&client, 8, 4),
            )
            .unwrap()
    };
    let current = buffer();
    let next = buffer();
    let pixels = [17u8, 43, 109, 255].repeat(32);
    current
        .data::<Buffer>()
        .unwrap()
        .file
        .write_all_at(&pixels, 0)
        .unwrap();

    for damage in [None, Some(Rect::new(1, 1, 4, 2))] {
        let surface = &mut state.surfaces[1];
        surface.image_w = 8;
        surface.image_h = 4;
        surface.held = DirectPresent::from_resource(&current);
        surface.pending = Update::Set(next.clone());
        surface.damage.clear();
        if let Some(rect) = damage {
            surface.damage.add(rect);
        }
        state.present_path = Some(PresentPath::Direct);
        state.prepare_present();

        let surface = &state.surfaces[1];
        assert!(surface.held.is_none());
        assert_eq!(&surface.pixels[..], &pixels);
        assert_eq!(surface.pending.as_set(), Some(&next));
        assert_eq!(
            surface.damage.iter().collect::<Vec<_>>(),
            damage.into_iter().collect::<Vec<_>>()
        );
    }
}
