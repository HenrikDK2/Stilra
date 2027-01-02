//! Isolated process proving the per-frame indicator and fade helpers allocate nothing.

use stilra_sys::bench_host::{CountingAlloc, allocation_totals, count_allocations};
use wm_settings::config::IndicatorMode;
use wm_state::anim::{
    indicator::{Cause, HOLD_NS, Machine},
    overview::Fade,
};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

#[test]
fn indicator_and_fade_steps_do_not_allocate() {
    let mut machine = Machine::default();
    machine.config.mode = IndicatorMode::ContextAware;
    let mut fade = Fade::default();
    let mut frame = |window: u32| {
        let now = u64::from(window) * 1_000_000;
        machine.arranged(now, Some(window), 2, Cause::Keyboard);
        assert!(machine.visible());
        machine.expire(now + HOLD_NS);
        assert!(machine.deadline().is_none());
        fade.target((window % 2) as f32, now, 100);
        std::hint::black_box(fade.value(std::hint::black_box(now + 50)));
    };

    let before = allocation_totals();
    count_allocations(true);
    (1..=100).for_each(&mut frame);
    count_allocations(false);
    assert_eq!(allocation_totals(), before);
}
