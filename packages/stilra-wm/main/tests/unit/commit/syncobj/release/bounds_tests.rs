//! H30: per-client release point cap, subsurface null-buffer clear & replacement cleanup,
//! and timeline handle cap / error rollback / destruction cleanup tests.
use wayland_protocols::wp::linux_drm_syncobj::v1::server::wp_linux_drm_syncobj_surface_v1 as surface;

use std::sync::Arc;
use stilra_sys_display::drm::syncobj::Timeline;
use stilra_sys_display::drm::syncobj::fake::Fake;
use wayland_protocols::wp::linux_drm_syncobj::v1::server::wp_linux_drm_syncobj_timeline_v1::WpLinuxDrmSyncobjTimelineV1;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wayland_server::{Dispatch, Resource};
use wm::testing::internals::user_data::Data;
use wm::testing::scene::Scene;
use wm_buffer::dmabuf::Image;
use wm_buffer::staged::Update;
use wm_commit_model::syncobj::{
    MAX_RELEASE_POINTS_PER_CLIENT, MAX_TIMELINES_PER_CLIENT, SurfaceSync,
};
use wm_state::State;
use wm_surface_proto::Data as SurfaceData;
use wm_window::syncobj::acquire::SyncobjAcquireStateOps as _;
use wm_window::syncobj::{Point, SyncobjSurfaceOps as _};

pub(in super::super) struct BoundsRig {
    pub(in super::super) scene: Scene,
    pub(in super::super) surface: usize,
    timeline: Arc<Timeline>,
    pub(in super::super) fake: Fake,
    acquire_tl: Arc<Timeline>,
    held: WlBuffer,
}

impl BoundsRig {
    pub(in super::super) fn new(subsurface: bool) -> Self {
        let mut scene = Scene::new(1);
        let surface_idx = scene.surface(0, 4);
        let (timeline, fake) = Timeline::fake();
        let (acquire_tl, _) = Timeline::fake();
        let surface_obj = scene.state.surfaces[surface_idx].obj.clone();
        let client = surface_obj.client().unwrap();
        let held = client
            .create_resource::<WlBuffer, _, State>(
                &scene.display.handle(),
                1,
                Image::unmapped_for_test(),
            )
            .unwrap();
        scene.state.surfaces[surface_idx].dma.current = Some(held.clone());
        if subsurface {
            let sub_role = client
                .create_resource::<wayland_server::protocol::wl_subsurface::WlSubsurface, _, State>(
                    &scene.display.handle(),
                    1,
                    Data(surface_obj.clone()),
                )
                .unwrap();
            scene.state.surfaces[surface_idx].sub =
                Some(Box::new(wm_commit_model::subsurface::Subsurface::caching(
                    sub_role,
                    surface_obj.clone(),
                    held.clone(),
                )));
        }
        let sync_obj = client
            .create_resource::<surface::WpLinuxDrmSyncobjSurfaceV1, _, State>(
                &scene.display.handle(),
                1,
                SurfaceData(surface_obj),
            )
            .unwrap();
        scene.state.surfaces[surface_idx].sync = Some(Box::new(SurfaceSync::with_object(sync_obj)));

        Self {
            scene,
            surface: surface_idx,
            timeline: Arc::new(timeline),
            fake,
            acquire_tl: Arc::new(acquire_tl),
            held,
        }
    }

    pub(in super::super) fn commit(&mut self, value: u64) -> bool {
        let surface = &mut self.scene.state.surfaces[self.surface];
        surface.staged.buffer = Update::Set(self.held.clone());
        let sync = surface.sync.as_mut().unwrap();
        sync.pending.acquire = Some(Point::new(self.acquire_tl.clone(), value));
        sync.pending.release = Some(Point::new(self.timeline.clone(), value));
        surface.commit_sync(&mut self.scene.state.sync.release.syncobj)
    }
}

#[stilra_unit::test]
fn release_points_cap_rejects_cap_plus_one_without_growing_points() {
    let mut rig = BoundsRig::new(false);

    for i in 1..=MAX_RELEASE_POINTS_PER_CLIENT as u64 {
        assert!(rig.commit(i), "commit {i} within cap must succeed");
    }
    assert_eq!(
        rig.scene.state.sync.release.syncobj.points.len(),
        MAX_RELEASE_POINTS_PER_CLIENT
    );

    assert!(
        !rig.commit(9999),
        "cap + 1 release point must be rejected without growing points"
    );
    assert_eq!(
        rig.scene.state.sync.release.syncobj.points.len(),
        MAX_RELEASE_POINTS_PER_CLIENT
    );
}

#[stilra_unit::test]
fn subsurface_cached_replacement_prunes_replaced_release_point() {
    let mut rig = BoundsRig::new(true);

    for i in 1..=(MAX_RELEASE_POINTS_PER_CLIENT as u64 + 32) {
        assert!(rig.commit(i));
    }

    assert_eq!(rig.scene.state.sync.release.syncobj.points.len(), 1);
    assert_eq!(
        rig.fake.signaled(),
        MAX_RELEASE_POINTS_PER_CLIENT as u64 + 31
    );
}

#[stilra_unit::test]
fn subsurface_null_buffer_commit_clears_cached_and_cannot_bypass_cap() {
    let mut rig = BoundsRig::new(true);
    assert!(rig.commit(1));
    assert_eq!(rig.scene.state.sync.release.syncobj.points.len(), 1);

    // Null-buffer commit (`Update::Clear`) must clear `sync.cached` and prune+signal point 1.
    rig.scene.state.surfaces[rig.surface].staged.buffer = Update::Clear;
    assert!(
        rig.scene.state.surfaces[rig.surface]
            .commit_sync(&mut rig.scene.state.sync.release.syncobj)
    );
    assert!(rig.scene.state.sync.release.syncobj.points.is_empty());
    assert_eq!(rig.fake.signaled(), 1);

    // Fill release points to cap; a subsequent subsurface commit must NOT bypass via stale cache.
    for i in 2..=(MAX_RELEASE_POINTS_PER_CLIENT as u64 + 1) {
        rig.scene
            .state
            .sync
            .release
            .syncobj
            .add(&rig.held, Point::new(rig.timeline.clone(), i));
    }
    assert_eq!(
        rig.scene.state.sync.release.syncobj.points.len(),
        MAX_RELEASE_POINTS_PER_CLIENT
    );
    assert!(
        !rig.commit(999),
        "subsurface commit after null-buffer clear must not bypass cap"
    );
    assert_eq!(
        rig.scene.state.sync.release.syncobj.points.len(),
        MAX_RELEASE_POINTS_PER_CLIENT
    );
}

#[stilra_unit::test]
fn timeline_handle_cap_rejects_cap_plus_one_and_cleans_up_on_release() {
    let mut rig = BoundsRig::new(false);
    let client = rig.scene.state.surfaces[rig.surface]
        .obj
        .client()
        .unwrap()
        .id();
    let releases = &mut rig.scene.state.sync.release.syncobj;

    for _ in 0..MAX_TIMELINES_PER_CLIENT {
        assert!(releases.try_reserve_timeline(&client));
    }
    assert!(!releases.try_reserve_timeline(&client));

    releases.release_timeline(&client);
    assert!(releases.try_reserve_timeline(&client));

    for _ in 0..MAX_TIMELINES_PER_CLIENT {
        releases.release_timeline(&client);
    }
    assert!(releases.timelines.is_empty());
}

#[stilra_unit::test]
fn import_timeline_error_rolls_back_without_double_decrement_and_destroy_releases() {
    let mut rig = BoundsRig::new(false);
    let client = rig.scene.state.surfaces[rig.surface].obj.client().unwrap();
    let client_id = client.id();

    let live = rig
        .scene
        .state
        .sync
        .release
        .syncobj
        .import_timeline_with(&client_id, || Ok(Timeline::fake().0))
        .unwrap();
    assert_eq!(
        rig.scene
            .state
            .sync
            .release
            .syncobj
            .timelines
            .get(&client_id),
        Some(&1)
    );

    // Inject import failure: reservation must roll back to 1 (not stay at 2).
    let err = rig
        .scene
        .state
        .sync
        .release
        .syncobj
        .import_timeline_with(&client_id, || {
            Err(std::io::Error::other("injected import failure"))
        });
    assert!(err.is_err());
    assert_eq!(
        rig.scene
            .state
            .sync
            .release
            .syncobj
            .timelines
            .get(&client_id),
        Some(&1)
    );

    // Destroying the `None` error-placeholder resource must NOT double-decrement the live slot.
    let failed_data: Option<Arc<Timeline>> = None;
    let failed_obj = client
        .create_resource::<WpLinuxDrmSyncobjTimelineV1, _, State>(
            &rig.scene.display.handle(),
            1,
            SurfaceData(failed_data.clone()),
        )
        .unwrap();
    <State as Dispatch<WpLinuxDrmSyncobjTimelineV1, SurfaceData<Option<Arc<Timeline>>>>>::destroyed(
        &mut rig.scene.state,
        client_id.clone(),
        &failed_obj,
        &SurfaceData(failed_data),
    );
    assert_eq!(
        rig.scene
            .state
            .sync
            .release
            .syncobj
            .timelines
            .get(&client_id),
        Some(&1)
    );

    // Destroying the live `Some(timeline)` resource must release the slot and clear the map.
    let live_data = Some(live);
    let live_obj = client
        .create_resource::<WpLinuxDrmSyncobjTimelineV1, _, State>(
            &rig.scene.display.handle(),
            1,
            SurfaceData(live_data.clone()),
        )
        .unwrap();
    <State as Dispatch<WpLinuxDrmSyncobjTimelineV1, SurfaceData<Option<Arc<Timeline>>>>>::destroyed(
        &mut rig.scene.state,
        client_id,
        &live_obj,
        &SurfaceData(live_data),
    );
    assert!(rig.scene.state.sync.release.syncobj.timelines.is_empty());
}

#[stilra_unit::test]
fn subsurface_destroyed_syncobj_clears_stale_cached_points() {
    let mut rig = BoundsRig::new(true);
    assert!(rig.commit(7));
    assert!(
        rig.scene.state.surfaces[rig.surface]
            .sync
            .as_ref()
            .unwrap()
            .cached
            .acquire
            .is_some()
    );

    // Destroy the syncobj surface object, then commit a replacement buffer without explicit sync.
    rig.scene.state.surfaces[rig.surface]
        .sync
        .as_mut()
        .unwrap()
        .forget();
    rig.scene.state.surfaces[rig.surface].staged.buffer = Update::Set(rig.held.clone());
    assert!(
        rig.scene.state.surfaces[rig.surface]
            .commit_sync(&mut rig.scene.state.sync.release.syncobj)
    );

    assert!(
        rig.scene.state.surfaces[rig.surface]
            .sync
            .as_ref()
            .unwrap()
            .cached
            .acquire
            .is_none()
    );
    assert!(rig.scene.state.sync.release.syncobj.points.is_empty());
    assert_eq!(rig.fake.signaled(), 7);
}

#[stilra_unit::test]
fn take_acquire_on_bufferless_commit_signals_stale_release_point() {
    let mut rig = BoundsRig::new(true);
    assert!(rig.commit(11));
    assert_eq!(rig.scene.state.sync.release.syncobj.points.len(), 1);

    // Clear pending buffer so take_acquire sees a bufferless commit with stale cached points.
    rig.scene.state.surfaces[rig.surface].staged.buffer = Update::Preserve;
    assert!(matches!(
        rig.scene.state.take_acquire(rig.surface),
        Ok(wm_window::syncobj::Acquire::Implicit)
    ));
    assert!(rig.scene.state.sync.release.syncobj.points.is_empty());
    assert_eq!(rig.fake.signaled(), 11);
}
