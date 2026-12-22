use super::super::gauges::SurfaceIdentity;
use super::*;

fn gauge(id: u32) -> Gauge {
    Gauge::new("memory:test", "capacity", ("surface", id), 4096, (32, 32))
}

#[stilra_unit::test]
fn owner_rows_are_bounded_and_overflow_is_explicit() {
    let mut rows = Rows::default();
    for id in 0..MAX_GAUGES {
        rows.push(gauge(id as u32));
    }
    assert_eq!(rows.gauges.len(), MAX_GAUGES);
    assert!(!rows.truncated);
    for _ in 0..17 {
        rows.push(gauge(u32::MAX));
    }
    assert!(rows.truncated);
    assert_eq!(rows.gauges.len(), MAX_GAUGES);
    assert!(rows.gauges.capacity() <= MAX_GAUGES);
    assert_eq!(rows.gauges.last().unwrap().owner.1, MAX_GAUGES as u32 - 1);
}

#[stilra_unit::test]
fn gauge_json_preserves_basis_identity_and_escapes_names() {
    let mut row = Gauge::new(
        "memory:quoted \"name\"",
        "logical_size",
        ("surface", 7),
        99,
        (-1, 4),
    );
    row.surface = Some(SurfaceIdentity {
        map_generation: 3,
        commit_generation: 8,
        mapped: true,
        lazy: false,
    });
    let mut out = Vec::new();
    row.write(&mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        concat!(
            r#"{"name":"memory:quoted \"name\"","basis":"logical_size","owner_kind":"surface","#,
            r#""owner_id":7,"bytes":99,"width":0,"height":4,"map_generation":3,"#,
            r#""commit_generation":8,"mapped":true,"lazy":false}"#
        )
    );
}

#[stilra_unit::test]
fn renderer_texture_ids_do_not_claim_absent_surface_generations() {
    let identity = SurfaceIdentity {
        map_generation: 3,
        commit_generation: 8,
        mapped: true,
        lazy: false,
    };
    let mut surface = Gauge::new(
        "memory:Surface Vulkan texture",
        "vulkan_allocation",
        ("surface", 7),
        99,
        (4, 4),
    );
    let mut reserved = Gauge::new(
        "memory:Surface Vulkan texture",
        "vulkan_allocation",
        ("surface", u32::MAX),
        99,
        (4, 4),
    );
    surface.identify(&[(7, identity)]);
    reserved.identify(&[(7, identity)]);
    assert_eq!(surface.owner.0, "surface");
    assert_eq!(surface.surface.unwrap().map_generation, 3);
    assert_eq!(reserved.owner.0, "renderer_texture");
    assert!(reserved.surface.is_none());
}

#[stilra_unit::test]
fn export_keeps_the_captured_window_and_process_generation() {
    let mut rows = Rows::default();
    rows.push(gauge(7));
    rows.truncated = true;
    let snapshot = Observation {
        id: 21,
        pid: 31,
        process_start_ticks: 41,
        window: Window {
            start_ns: 51,
            end_ns: 61,
        },
        rows,
        allocator: None,
        rings: (71, 72, 73),
        sampler: (81, 82),
        identity_capacity: 32,
    };
    let mut out = Vec::new();
    snapshot.write(&mut out).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with(concat!(
        r#"{"schema_version":1,"id":21,"pid":31,"process_start_ticks":41,"#,
        r#""clock_domain":"linux-clock-monotonic","sample_start_ns":51,"sample_end_ns":61,"#,
        r#""coverage":{"status":"partial","emitted_rows":1,"truncated":true},"gauges":["#
    )));
    assert!(text.contains(r#""allocator":null"#));
    assert!(text.contains(r#""resource_sampler_occupied_bytes":82"#));
    assert!(text.ends_with("}}\n"));
    assert!(!text.contains("pss_kib"));
}

#[stilra_unit::test]
fn checkpoint_paths_require_unsigned_ids_and_absolute_directories() {
    assert_eq!(
        destination("memory-stats 4 /tmp/checkpoint dir").unwrap(),
        (4, PathBuf::from("/tmp/checkpoint dir/memory-stats-4.json"))
    );
    for command in [
        "memory-stats",
        "memory-stats -1 /tmp",
        "memory-stats 1 relative",
        "memory-stats 18446744073709551616 /tmp",
        "memory-stats 1",
    ] {
        assert!(destination(command).is_err(), "{command}");
    }
}

#[stilra_unit::test]
fn owner_observation_does_not_change_compositor_state() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, state) = harness.into_parts();
    let before = (
        state.frame.len(),
        state.surfaces.len(),
        state.dirty.is_empty(),
        state.shm.warm.memory_spans(),
    );
    let observation = Observation::read(1, &state).unwrap();
    assert_eq!(
        before,
        (
            state.frame.len(),
            state.surfaces.len(),
            state.dirty.is_empty(),
            state.shm.warm.memory_spans()
        )
    );
    assert_eq!(observation.pid, std::process::id());
    assert_eq!(
        Some(observation.process_start_ticks),
        surfaces::owner_start_ticks(observation.pid)
    );
    assert!(!observation.rows.truncated);
    assert!(observation.window.start_ns <= observation.window.end_ns);
}
