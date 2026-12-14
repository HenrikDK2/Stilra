use super::*;

fn measure_control(
    propagation: &mut Propagation,
    caches: &mut BlurCaches,
    state: &mut State,
    case: Case,
    count: usize,
    iterations: u32,
) -> (u64, u128) {
    let mut elapsed = (0, 0);
    for _ in 0..iterations {
        state.dirty.clear();
        cache::clear_stale(caches);
        seed(propagation, state, case, count);
        let wall = Instant::now();
        let cpu = stilra_sys::scheduling::thread_cpu_ns();
        propagation.apply(state, caches);
        elapsed.0 += stilra_sys::scheduling::thread_cpu_ns() - cpu;
        elapsed.1 += wall.elapsed().as_nanos();
        black_box(&propagation);
    }
    elapsed
}

#[test]
#[ignore = "isolated full-coverage guard controls; run optimized with --ignored --nocapture --test-threads=1"]
fn completion_guard_controls() {
    for count in [4, 64, 1024, 4096] {
        for case in [
            Case::Quiet,
            Case::Full,
            Case::DuplicateFull,
            Case::Partial,
            Case::ManyPartial,
            Case::LateFull,
            Case::CachedFull,
            Case::Disabled,
            Case::Opacity,
        ] {
            with_sparse(count, case, |state| {
                let (mut propagation, mut caches) = warm(state);
                let iterations = (32_768 / count as u32).clamp(1, 1024);
                for sample in 0..6 {
                    let (cpu, wall) = measure_control(
                        &mut propagation,
                        &mut caches,
                        state,
                        case,
                        count,
                        iterations,
                    );
                    println!(
                        "{{\"completion_control\":\"{case:?}\",\"surfaces\":{count},\"sample\":{sample},\"iterations\":{iterations},\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"queue_capacity\":{},\"full_tile_capacity\":{}}}",
                        propagation.changes.capacity(),
                        propagation.full_tiles.capacity()
                    );
                }
            });
        }
    }
}
