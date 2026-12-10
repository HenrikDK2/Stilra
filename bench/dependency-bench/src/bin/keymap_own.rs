use dependency_bench::run;
use stilra_keymap::{Keymap, ModifierState, US_DE_XKB};

fn main() {
    run("own keymap-parse-us-de", || {
        Keymap::parse(US_DE_XKB).unwrap().group_count()
    });
    let map = Keymap::parse(US_DE_XKB).unwrap();
    let shift = ModifierState {
        depressed: 1,
        ..ModifierState::default()
    };
    let plain = ModifierState::default();
    run("own keymap-lookup-1M", || {
        let mut sum = 0u64;
        for i in 0..1_000_000u32 {
            let state = if i & 1 == 0 { &plain } else { &shift };
            if let Some(l) = map.lookup(1 + i % 120, state) {
                sum += u64::from(l.keysym);
            }
        }
        sum
    });
}
