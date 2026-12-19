//! Release points across a flip and a failed flip, on fake timelines.
use super::*;
use crate::testing::scene::Scene;
use std::sync::Arc;
use stilra_sys_display::drm::syncobj::Timeline;
use stilra_sys_display::drm::syncobj::fake::{Fake, Signal};
use wayland_server::protocol::wl_buffer::WlBuffer;

/// A scene with one surface and a fake timeline; buffers take their points from it.
struct Rig {
    scene: Scene,
    surface: usize,
    timeline: Arc<Timeline>,
    fake: Fake,
}

impl Rig {
    fn new() -> Self {
        let mut scene = Scene::new(1);
        let surface = scene.surface(0, 4);
        let (timeline, fake) = Timeline::fake();

        Self {
            scene,
            surface,
            timeline: Arc::new(timeline),
            fake,
        }
    }

    /// A buffer whose commit named release `point`.
    fn buffer(&mut self, point: u64) -> WlBuffer {
        let buffer = self.scene.test_buffer(0);

        self.scene.state.dma_release.syncobj.add(
            &buffer,
            Point {
                timeline: self.timeline.clone(),
                value: point,
            },
        );

        buffer
    }

    /// The compositor flips: `shown` goes on screen, `old` was replaced and is retired.
    fn flip(&mut self, shown: &WlBuffer, old: Option<&WlBuffer>) {
        self.scene.state.surfaces[self.surface].dma.current = Some(shown.clone());
        self.scene.state.dma_release.retire(old.cloned());
        self.scene.state.dma_release.submit();
    }

    fn finish(&mut self) {
        self.scene.state.finish_dma_release();
    }
}

#[stilra_unit::test]
fn a_release_point_signals_once_the_flip_replaced_its_buffer() {
    let mut rig = Rig::new();
    let first = rig.buffer(1);

    // The first buffer is on screen and keeps its point.
    rig.flip(&first, None);
    rig.finish();
    assert_eq!(rig.fake.log(), []);

    let second = rig.buffer(2);
    rig.flip(&second, Some(&first));
    // Between the flip and its completion the replaced buffer may still be scanned out.
    assert_eq!(rig.fake.log(), []);
    rig.finish();
    assert_eq!(rig.fake.log(), [Signal::Cpu(1)]);

    let third = rig.buffer(3);
    rig.flip(&third, Some(&second));
    rig.finish();
    assert_eq!(rig.fake.log(), [Signal::Cpu(1), Signal::Cpu(2)]);
    assert_eq!(rig.fake.signaled(), 2);
}

#[stilra_unit::test]
fn a_failed_flip_keeps_the_points_of_buffers_a_later_frame_still_reads() {
    let mut rig = Rig::new();
    let (old, retained) = (rig.buffer(1), rig.buffer(2));
    let shown = rig.scene.test_buffer(0);

    rig.flip(&shown, Some(&old));
    rig.scene.state.dma_release.retire(Some(retained.clone()));
    rig.finish();
    // The flip's buffer is free; the one the next frame reads keeps its point.
    assert_eq!(rig.fake.log(), [Signal::Cpu(1)]);

    // The flip failed: the retry submits the same buffers again.
    rig.scene.state.dma_release.submit();
    rig.scene.state.dma_release.retire(Some(retained));
    rig.finish();
    assert_eq!(rig.fake.log(), [Signal::Cpu(1)]);

    // The frame that read it completed.
    rig.scene.state.dma_release.submit();
    rig.finish();
    assert_eq!(rig.fake.log(), [Signal::Cpu(1), Signal::Cpu(2)]);
}

#[stilra_unit::test]
fn a_refused_signal_is_not_retried_and_never_panics() {
    let mut rig = Rig::new();
    let (old, shown) = (rig.buffer(1), rig.scene.test_buffer(0));

    rig.fake.refuse(Some(22));
    rig.flip(&shown, Some(&old));
    rig.finish();

    // Like a lost release: the client keeps waiting, and wm forgot the point.
    assert_eq!(rig.fake.signaled(), 0);
    assert!(rig.scene.state.dma_release.syncobj.points.is_empty());
}

#[stilra_unit::test]
fn release_points_cap_rejects_cap_plus_one_without_growing_points() {
    let mut rig = Rig::new();
    let surface_obj = rig.scene.state.surfaces[rig.surface].obj.clone();
    let client = surface_obj.client().unwrap();
    let held = client
        .create_resource::<WlBuffer, _, State>(
            &rig.scene.display.handle(),
            1,
            Image::unmapped_for_test(),
        )
        .unwrap();
    rig.scene.state.surfaces[rig.surface].dma.current = Some(held.clone());
    let sync_obj = client
        .create_resource::<super::super::surface::WpLinuxDrmSyncobjSurfaceV1, _, State>(
            &rig.scene.display.handle(),
            1,
            surface_obj,
        )
        .unwrap();
    rig.scene.state.surfaces[rig.surface].sync =
        Some(Box::new(super::super::SurfaceSync::with_object(sync_obj)));

    let (acquire_tl, _acq_fake) = Timeline::fake();
    let acquire_tl = Arc::new(acquire_tl);

    for i in 1..=MAX_RELEASE_POINTS_PER_CLIENT as u64 {
        let surface = &mut rig.scene.state.surfaces[rig.surface];
        surface.pending = crate::handlers::staged::Update::Set(held.clone());
        let sync = surface.sync.as_mut().unwrap();
        sync.pending.acquire = Some(Point::for_test(acquire_tl.clone(), i));
        sync.pending.release = Some(Point::for_test(rig.timeline.clone(), i));
        assert!(
            surface.commit_sync(&mut rig.scene.state.dma_release.syncobj),
            "commit {i} within cap must succeed"
        );
    }

    assert_eq!(
        rig.scene.state.dma_release.syncobj.points.len(),
        MAX_RELEASE_POINTS_PER_CLIENT
    );

    // Cap + 1 must fail without adding a point or clearing pending state.
    let surface = &mut rig.scene.state.surfaces[rig.surface];
    surface.pending = crate::handlers::staged::Update::Set(held);
    let sync = surface.sync.as_mut().unwrap();
    sync.pending.acquire = Some(Point::for_test(acquire_tl, 9999));
    sync.pending.release = Some(Point::for_test(rig.timeline.clone(), 9999));
    assert!(
        !surface.commit_sync(&mut rig.scene.state.dma_release.syncobj),
        "cap + 1 release point must be rejected"
    );
    assert_eq!(
        rig.scene.state.dma_release.syncobj.points.len(),
        MAX_RELEASE_POINTS_PER_CLIENT
    );
}

#[stilra_unit::test]
fn subsurface_cached_replacement_prunes_replaced_release_point() {
    let mut rig = Rig::new();
    let surface_obj = rig.scene.state.surfaces[rig.surface].obj.clone();
    let client = surface_obj.client().unwrap();
    let held = client
        .create_resource::<WlBuffer, _, State>(
            &rig.scene.display.handle(),
            1,
            Image::unmapped_for_test(),
        )
        .unwrap();
    rig.scene.state.surfaces[rig.surface].dma.current = Some(held.clone());
    let sub_role = client
        .create_resource::<wayland_server::protocol::wl_subsurface::WlSubsurface, _, State>(
            &rig.scene.display.handle(),
            1,
            surface_obj.clone(),
        )
        .unwrap();
    rig.scene.state.surfaces[rig.surface].sub = Some(Box::new(
        crate::handlers::Subsurface::caching(sub_role, surface_obj.clone(), held.clone()),
    ));

    let sync_obj = client
        .create_resource::<super::super::surface::WpLinuxDrmSyncobjSurfaceV1, _, State>(
            &rig.scene.display.handle(),
            1,
            surface_obj,
        )
        .unwrap();
    rig.scene.state.surfaces[rig.surface].sync =
        Some(Box::new(super::super::SurfaceSync::with_object(sync_obj)));

    let (acquire_tl, _acq_fake) = Timeline::fake();
    let acquire_tl = Arc::new(acquire_tl);

    // Replacing a cached subsurface commit more than MAX_RELEASE_POINTS_PER_CLIENT times
    // must prune and signal each replaced point instead of growing `points`.
    for i in 1..=(MAX_RELEASE_POINTS_PER_CLIENT as u64 + 32) {
        let surface = &mut rig.scene.state.surfaces[rig.surface];
        surface.pending = crate::handlers::staged::Update::Set(held.clone());
        let sync = surface.sync.as_mut().unwrap();
        sync.pending.acquire = Some(Point::for_test(acquire_tl.clone(), i));
        sync.pending.release = Some(Point::for_test(rig.timeline.clone(), i));
        assert!(surface.commit_sync(&mut rig.scene.state.dma_release.syncobj));
    }

    assert_eq!(rig.scene.state.dma_release.syncobj.points.len(), 1);
    assert_eq!(
        rig.fake.signaled(),
        MAX_RELEASE_POINTS_PER_CLIENT as u64 + 31
    );
}

#[stilra_unit::test]
fn timeline_handle_cap_rejects_cap_plus_one_and_cleans_up_on_release() {
    let mut rig = Rig::new();
    let client = rig.scene.state.surfaces[rig.surface]
        .obj
        .client()
        .unwrap()
        .id();
    let releases = &mut rig.scene.state.dma_release.syncobj;

    for _ in 0..MAX_TIMELINES_PER_CLIENT {
        assert!(releases.try_reserve_timeline(&client));
    }
    assert!(
        !releases.try_reserve_timeline(&client),
        "cap + 1 timeline reservation must be refused"
    );

    releases.release_timeline(&client);
    assert!(
        releases.try_reserve_timeline(&client),
        "releasing one timeline must free a slot"
    );

    for _ in 0..MAX_TIMELINES_PER_CLIENT {
        releases.release_timeline(&client);
    }
    assert!(
        releases.timelines.is_empty(),
        "releasing all timelines must remove the client map entry"
    );
}
