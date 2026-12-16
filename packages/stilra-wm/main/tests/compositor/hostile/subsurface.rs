//! Subsurface chains are bounded: every commit walks the whole tree.

use super::*;
use std::time::Instant;
use stilra_test::Watchdog;

const MAX_DEPTH: usize = 64;

/// A chain of `depth` subsurfaces under a mapped window; the result of the last roundtrip.
fn chain(
    depth: usize,
) -> (
    Compositor,
    Result<usize, wayland_client::DispatchError>,
    Duration,
) {
    let comp = Compositor::start("subsurface-chain");
    let ca = comp.connect();
    let (ga, mut qa) = registry_queue_init::<St>(&ca).unwrap();
    let mut sa = St::default();
    let win = map(&ga, &mut qa, &mut sa);
    let h = qa.handle();
    let compositor: WlCompositor = ga.bind(&h, 1..=4, ()).unwrap();
    let subcompositor: WlSubcompositor = ga.bind(&h, 1..=1, ()).unwrap();
    let mut parent = win.surface.clone();
    let mut keep = Vec::new();

    for i in 0..depth {
        let surface = compositor.create_surface(&h, ());
        let sub = subcompositor.get_subsurface(&surface, &parent, &h, ());
        keep.push((surface.clone(), sub));
        parent = surface;

        if i % 16 == 0 {
            flush(&ca);
        }
    }

    let start = Instant::now();

    for _ in 0..20 {
        win.surface.commit();
    }

    let result = qa.roundtrip(&mut sa);
    (comp, result, start.elapsed())
}

#[test]
fn a_chain_of_the_maximum_depth_commits() {
    let _w = Watchdog::start("chain_ok", Duration::from_secs(120));
    let (mut comp, result, took) = chain(MAX_DEPTH);
    assert!(result.is_ok(), "{result:?}");
    assert!(took < Duration::from_secs(5), "20 commits took {took:?}");
    comp.assert_alive();
}

#[test]
fn a_deeper_chain_is_a_protocol_error() {
    let _w = Watchdog::start("chain_deep", Duration::from_secs(120));
    let (mut comp, result, _) = chain(MAX_DEPTH + 1);
    assert!(
        matches!(result, Err(wayland_client::DispatchError::Backend(_))),
        "{result:?}"
    );
    comp.assert_alive();
}
