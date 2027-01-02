//! Release points across a flip and a failed flip, on fake timelines.
use std::sync::Arc;
use stilra_journey::testing::scene::Scene;
use stilra_sys_display::drm::syncobj::Timeline;
use stilra_sys_display::drm::syncobj::fake::{Fake, Signal};
use wayland_server::Resource;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_commit_dmabuf::release::DmabufReleaseStateOps as _;
use wm_window::syncobj::Point;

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

        self.scene.state.sync.release.syncobj.add(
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
        self.scene.state.sync.release.retire(old.cloned());
        self.scene.state.sync.release.submit();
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
    rig.scene.state.sync.release.retire(Some(retained.clone()));
    rig.finish();
    // The flip's buffer is free; the one the next frame reads keeps its point.
    assert_eq!(rig.fake.log(), [Signal::Cpu(1)]);

    // The flip failed: the retry submits the same buffers again.
    rig.scene.state.sync.release.submit();
    rig.scene.state.sync.release.retire(Some(retained));
    rig.finish();
    assert_eq!(rig.fake.log(), [Signal::Cpu(1)]);

    // The frame that read it completed.
    rig.scene.state.sync.release.submit();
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
    assert!(rig.scene.state.sync.release.syncobj.points.is_empty());
}

#[stilra_unit::test]
fn dead_buffer_with_syncobj_point_is_retired_and_signaled() {
    let mut rig = Rig::new();
    let dead = rig.buffer(5);
    rig.scene.display.handle().backend_handle().kill_client(
        rig.scene.clients[0].0.id(),
        wayland_server::backend::DisconnectReason::ConnectionClosed,
    );
    rig.scene
        .display
        .dispatch_clients(&mut rig.scene.state)
        .unwrap();
    assert!(!dead.is_alive());

    rig.scene.state.sync.release.retire(Some(dead));
    assert!(rig.scene.state.sync.release.pending());
    rig.scene.state.sync.release.submit();
    rig.finish();
    assert_eq!(rig.fake.log(), [Signal::Cpu(5)]);
}
