use dependency_bench::run;
use xkbcommon::xkb;

const TEXT: &str = include_str!("../../../../libs/platform/keymap/src/us-de.xkb");

fn main() {
    let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    run("lib xkbcommon-0.9.0 keymap-parse-us-de", || {
        xkb::Keymap::new_from_string(
            &ctx,
            TEXT.to_string(),
            xkb::KEYMAP_FORMAT_TEXT_V1,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .unwrap()
        .num_layouts()
    });
    let map = xkb::Keymap::new_from_string(
        &ctx,
        TEXT.to_string(),
        xkb::KEYMAP_FORMAT_TEXT_V1,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .unwrap();
    let mut plain = xkb::State::new(&map);
    let mut shift = xkb::State::new(&map);
    shift.update_mask(1, 0, 0, 0, 0, 0);
    plain.update_mask(0, 0, 0, 0, 0, 0);
    run("lib xkbcommon-0.9.0 keymap-lookup-1M", || {
        let mut sum = 0u64;
        for i in 0..1_000_000u32 {
            let state = if i & 1 == 0 { &plain } else { &shift };
            sum += u64::from(state.key_get_one_sym(xkb::Keycode::new(9 + i % 120)).raw());
        }
        sum
    });
}
