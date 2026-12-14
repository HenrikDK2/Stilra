use super::equivalence::resize;
use super::*;

#[derive(Clone, Copy)]
enum Seeds {
    Quiet,
    Hidden,
    Visible,
}

fn queue(
    propagation: &mut Propagation,
    state: &mut State,
    count: usize,
    reverse: bool,
    repeats: u32,
) {
    for offset in 0..count {
        let index = if reverse { count - offset - 1 } else { offset };
        let source = &mut state.surfaces[index];
        let tile = source.rect.take();
        source.damage.add(Rect::new(1, 1, 1, 1));
        for _ in 0..repeats {
            propagation.commit(source);
        }
        source.damage.clear();
        source.rect = tile;
    }
}

fn timed(run: impl FnOnce()) -> (u64, u128) {
    let wall = Instant::now();
    let cpu = stilra_sys::scheduling::thread_cpu_ns();
    run();
    (
        stilra_sys::scheduling::thread_cpu_ns() - cpu,
        wall.elapsed().as_nanos(),
    )
}

fn storage(state: &mut State, count: usize, reverse: bool, repeats: u32) {
    let mut propagation = Propagation::default();
    let (cpu, wall) = timed(|| queue(&mut propagation, state, count, reverse, repeats));
    println!(
        "{{\"hidden_phase\":\"cold_commit\",\"sources\":{count},\"reverse\":{reverse},\"repeats\":{repeats},\"iterations\":1,\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"pending_len\":{},\"pending_capacity\":{}}}",
        propagation.unplaced.len(),
        propagation.unplaced.capacity()
    );
    let iterations = (65_536 / count as u32 / repeats).max(1);
    for sample in 0..6 {
        let (cpu, wall) = timed(|| {
            for _ in 0..iterations {
                propagation.clear();
                queue(&mut propagation, state, count, reverse, repeats);
                black_box(&propagation);
            }
        });
        assert_eq!(propagation.unplaced.len(), count);
        assert!(propagation.unplaced.windows(2).all(|ids| ids[0] < ids[1]));
        println!(
            "{{\"hidden_phase\":\"steady_commit\",\"sources\":{count},\"reverse\":{reverse},\"repeats\":{repeats},\"sample\":{sample},\"iterations\":{iterations},\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"pending_len\":{},\"pending_capacity\":{}}}",
            propagation.unplaced.len(),
            propagation.unplaced.capacity()
        );
    }
    let (cpu, wall) = timed(|| {
        for source in &state.surfaces[..count] {
            propagation.forget(source.id);
        }
    });
    assert!(propagation.unplaced.is_empty());
    println!(
        "{{\"hidden_phase\":\"forget_all\",\"sources\":{count},\"reverse\":{reverse},\"repeats\":{repeats},\"iterations\":1,\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"pending_len\":0,\"pending_capacity\":{}}}",
        propagation.unplaced.capacity()
    );
}

fn resolution(state: &mut State, count: usize) {
    let mut propagation = Propagation::default();
    queue(&mut propagation, state, count, false, 1);
    let pending = propagation.unplaced.clone();
    propagation.unplaced.clear();
    let iterations = (65_536 / count as u32).max(1);
    for sample in 0..6 {
        let (cpu, wall) = timed(|| {
            for _ in 0..iterations {
                propagation.changes.clear();
                propagation.unplaced.extend_from_slice(&pending);
                propagation.resolve_unplaced(state, GeometryMode::Animated);
                black_box(&propagation);
            }
        });
        assert_eq!(propagation.changes.len(), count);
        assert!(propagation.unplaced.is_empty());
        assert!(propagation.full_tiles.is_empty());
        println!(
            "{{\"hidden_phase\":\"resolve_with_seed_copy\",\"sources\":{count},\"sample\":{sample},\"iterations\":{iterations},\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"pending_len\":0,\"pending_capacity\":{},\"queue_capacity\":{}}}",
            propagation.unplaced.capacity(),
            propagation.changes.capacity()
        );
    }
    propagation.clear();
    queue(&mut propagation, state, 1, false, 1);
    propagation.resolve_unplaced(state, GeometryMode::Animated);
    assert_eq!(propagation.changes.len(), 1);
    propagation.clear();
    println!(
        "{{\"hidden_phase\":\"quiet_after_burst\",\"sources\":{count},\"pending_len\":0,\"pending_capacity\":{},\"pending_bytes\":{},\"queue_capacity\":{}}}",
        propagation.unplaced.capacity(),
        propagation.unplaced.capacity() * size_of::<u32>(),
        propagation.changes.capacity()
    );
}

fn apply_batch(
    propagation: &mut Propagation,
    caches: &mut BlurCaches,
    state: &mut State,
    count: usize,
    seeds: Seeds,
    iterations: u32,
) -> (u64, u128) {
    let mut elapsed = (0, 0);
    for _ in 0..iterations {
        state.dirty.clear();
        cache::clear_stale(caches);
        match seeds {
            Seeds::Hidden => queue(propagation, state, count, false, 1),
            Seeds::Visible => {
                for source in &mut state.surfaces[..count] {
                    source
                        .damage
                        .add(Rect::new(0, 0, source.image_w, source.image_h));
                    propagation.commit(source);
                    source.damage.clear();
                }
            }
            Seeds::Quiet => {}
        }
        // Per-apply timers exclude commit preparation in both control arms.
        let (cpu, wall) = timed(|| propagation.apply(state, caches));
        elapsed.0 += cpu;
        elapsed.1 += wall;
        black_box(&propagation);
    }
    elapsed
}

fn apply(state: &mut State, count: usize, enabled: bool, filtered: bool) {
    for source in &mut state.surfaces {
        source.effects.blur = 0;
        source.effects.opacity = 100;
        source.alpha = true;
    }
    state.surfaces[count].effects.blur = u16::from(filtered);
    if enabled && !filtered {
        state.surfaces[count].effects.opacity = 75;
    }
    state.render.effects_enabled = enabled;
    let (mut propagation, mut caches) = warm(state);
    let iterations = (4096 / count as u32).clamp(1, 128);
    for sample in 0..6 {
        let variants = if filtered { 3 } else { 2 };
        for order in 0..variants {
            let seeds = [Seeds::Quiet, Seeds::Hidden, Seeds::Visible][(sample + order) % variants];
            let pending = matches!(seeds, Seeds::Hidden);
            let visible_commits = matches!(seeds, Seeds::Visible);
            let (cpu, wall) = apply_batch(
                &mut propagation,
                &mut caches,
                state,
                count,
                seeds,
                iterations,
            );
            assert!(propagation.unplaced.is_empty());
            if (pending || visible_commits) && filtered {
                assert_eq!(cache::snapshot(&caches)[0].1, [state.bounds()]);
            } else {
                assert!(state.dirty.is_empty());
            }
            println!(
                "{{\"hidden_phase\":\"apply\",\"enabled\":{enabled},\"filtered\":{filtered},\"pending\":{pending},\"visible_commits\":{visible_commits},\"sources\":{count},\"sample\":{sample},\"iterations\":{iterations},\"cpu_ns\":{cpu},\"wall_ns\":{wall},\"pending_len\":0,\"pending_capacity\":{},\"queue_capacity\":{}}}",
                propagation.unplaced.capacity(),
                propagation.changes.capacity()
            );
        }
    }
}

#[test]
#[ignore = "isolated pending-source storage/cost; run optimized with --ignored --nocapture --test-threads=1"]
fn pending_storage_and_cost() {
    println!(
        "{{\"hidden_layout_bytes\":{},\"pending_header_bytes\":{}}}",
        size_of::<Propagation>(),
        size_of::<Vec<u32>>()
    );
    for count in [1, 8, 64, 1024, 4096] {
        with_scene(count, |state| {
            resize(state, 128);
            storage(state, count, false, 1);
            storage(state, count, true, 1);
            if count == 1 {
                storage(state, count, false, 1024);
            }
            resolution(state, count);
            apply(state, count, false, false);
            apply(state, count, true, false);
            apply(state, count, true, true);
        });
    }
}
