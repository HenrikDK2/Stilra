//! Compositor CPU per animated frame, stepped at 60 Hz of virtual time with the product's
//! default animations: a workspace switch there and back, the overview opening and closing,
//! and a window opening then closing. The reported time covers the whole cycle, so divide by its frame
//! count for one frame. Each window cycle destroys its window and settles, so iterations
//! start from the same scene. Under the software Vulkan driver most of the time is the
//! driver's; profile `wm::backend::draw` for the compositor's own share. The simulated
//! `gpu.sim.*` counters are exact counts of the recorded GPU work, `vram_sim` the device
//! memory a cycle holds at peak.
//! Run with `just bench stilra-wm animation --counters`.

use std::time::Duration;
use stilra_journey::testing::{Control, Fixture, Input, Options};
use stilra_microbench::Bench;
use stilra_sys_vulkan::vk::{register_bench_probe, sim_counters};

const WINDOWS: usize = 6;
const FRAMES: u32 = 24;
const META: u32 = 125;
const KEY_1: u32 = 2;
const KEY_W: u32 = 17;
const SETTLE: Duration = Duration::from_millis(600);

fn steps(wm: &mut Fixture) {
    for _ in 0..FRAMES {
        wm.advance(Duration::from_micros(16_667));
    }
}

/// Simulated draw calls recorded so far. A bench whose scene went missing records none and
/// would otherwise report a large, false speedup.
fn draws() -> u64 {
    // `gpu.sim.draws`, second of `sim_counters::NAMES`.
    stilra_sys::bench_host::extra_totals()[1]
}

fn key(wm: &mut Fixture, code: u32, down: bool) {
    wm.input(Input::Key { code, down });
}

fn main() {
    let mut bench = Bench::from_args();
    sim_counters::register_bench();
    register_bench_probe();
    let mut wm = Fixture::with_options(Options {
        config: "animations {\n enabled = yes\n}\n".into(),
        ..Options::default()
    });
    let client = wm.add_client();

    for index in 0..WINDOWS {
        wm.client(client)
            .create_window(&format!("w{index}"), 0x20_60_c0 + index as u32);
    }

    wm.advance(SETTLE);

    // A window on the second workspace, so switching either way has something to draw.
    wm.chord(&[META], KEY_1 + 1);
    let other = wm.client(client).create_window("other", 0x40_80_40);
    wm.advance(SETTLE);
    wm.chord(&[META], KEY_1);
    wm.advance(SETTLE);
    let windows = wm.windows();
    let shown = windows
        .iter()
        .filter(|window| window.rect.is_some())
        .count();
    assert_eq!(
        (windows.len(), shown),
        (WINDOWS + 1, WINDOWS),
        "workspace scene not mapped: {windows:?}"
    );

    // Both directions in one iteration: they record different work, so a single direction
    // per iteration would report whichever one the warm-up happened to leave next.
    bench.run("animation/workspace-round-trip-48-frames", || {
        for workspace in [1, 0] {
            let before = draws();
            wm.chord(&[META], KEY_1 + workspace);
            steps(&mut wm);
            wm.advance(SETTLE);
            assert!(
                draws() > before,
                "switch to workspace {} drew nothing",
                workspace + 1
            );
        }
    });

    wm.client(client).destroy_window(other);
    wm.advance(SETTLE);

    bench.run("animation/overview-48-frames", || {
        key(&mut wm, META, true);
        key(&mut wm, KEY_W, true);
        key(&mut wm, KEY_W, false);
        steps(&mut wm);
        key(&mut wm, META, false);
        steps(&mut wm);
        wm.advance(SETTLE);
    });

    // The pointer enters and leaves a card of the open overview; only its feedback changes.
    key(&mut wm, META, true);
    key(&mut wm, KEY_W, true);
    key(&mut wm, KEY_W, false);
    wm.advance(SETTLE);
    let mut inside = false;

    bench.run("animation/overview-hover-24-frames", || {
        inside = !inside;
        let (x, y) = if inside { (960.0, 540.0) } else { (2.0, 2.0) };
        wm.input(Input::PointerTo { x, y });
        steps(&mut wm);
    });

    key(&mut wm, META, false);
    wm.advance(SETTLE);

    // With windows on another workspace, the overview also fades from one to the other.
    wm.chord(&[META], KEY_1 + 1);
    let other = wm.client(client).create_window("other", 0x40_80_40);
    wm.advance(SETTLE);

    bench.run("animation/overview-switch-48-frames", || {
        key(&mut wm, META, true);
        key(&mut wm, KEY_W, true);
        key(&mut wm, KEY_W, false);
        steps(&mut wm);
        key(&mut wm, META, false);
        steps(&mut wm);
        wm.advance(SETTLE);
    });

    wm.client(client).destroy_window(other);
    wm.chord(&[META], KEY_1);
    wm.advance(SETTLE);

    bench.run("animation/window-open-24-frames", || {
        let window = wm.client(client).create_window("extra", 0x80_40_40);
        steps(&mut wm);
        wm.advance(SETTLE);
        wm.client(client).destroy_window(window);
        wm.advance(SETTLE);
    });

    bench.run("animation/window-close-24-frames", || {
        let window = wm.client(client).create_window("extra", 0x80_40_40);
        wm.advance(SETTLE);
        wm.client(client).destroy_window(window);
        steps(&mut wm);
        wm.advance(SETTLE);
    });
}
