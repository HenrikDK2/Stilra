use std::os::fd::AsFd;
use stilra_sys::event::{Poll, Timer};
use stilra_sys_dmabuf::dmabuf::sync_file_ready;
use wayland_server::Resource;
use wm::testing::internals::commit::drain::{DrainStateLocal as _, DrainStateOps as _};
use wm_buffer::dmabuf::Image;
use wm_capture_ops::surface_scale::SurfaceScaleState as _;
use wm_commit_dmabuf::commit::CopyState;
use wm_commit_pixels::dmabuf::lease::recovery::DmabufLeaseRecoveryStateOps as _;
use wm_state::State;
use wm_window::fence::{gate_passed, set_export_supported};
use wm_window::syncobj::{ShownAcquire, SyncobjSurfaceOps as _};

pub(crate) mod tree_client;
use tree_client::TreeCase;

#[stilra_unit::test]
fn recovery_observes_every_tree_attachment_and_the_final_reordered_layout() {
    let mut case = TreeCase::new();
    let tree = case.state.surfaces[0]
        .dma
        .queue
        .front()
        .unwrap()
        .tree
        .clone()
        .unwrap();
    let mut visited = Vec::new();
    let root = case.root.clone();
    let child = case.child.clone();
    let buffers = case.buffers.clone();
    assert_eq!(case.state.surfaces[0].obj, root);
    assert_eq!(
        case.state.surfaces[1].sub.as_ref().unwrap().offset(),
        (0, 0)
    );

    assert!(case.state.apply_ready_tree_with(&tree, |state, index| {
        assert!(
            state
                .surfaces
                .iter()
                .all(|surface| surface.dma.queue_empty())
        );
        assert_eq!(
            state.surfaces[0].obj, child,
            "stacking has already reordered the Vec"
        );
        assert_eq!(state.surfaces[1].obj, root);
        assert_eq!(state.surfaces[0].sub.as_ref().unwrap().offset(), (7, 11));
        let parent = state.surfaces[1].rect.unwrap();
        let placed = state.surfaces[0].rect.unwrap();
        assert_eq!((placed.x, placed.y), (parent.x + 7, parent.y + 11));
        assert_eq!(state.surfaces[0].dma.current.as_ref(), Some(&buffers[1]));
        assert_eq!(state.surfaces[1].dma.current.as_ref(), Some(&buffers[0]));
        visited.push(state.surfaces[index].obj.clone());
        state.recover_dma(index)
    }));

    assert_eq!(visited, [root, child]);
    assert!(
        case.state
            .surfaces
            .iter()
            .all(|surface| !surface.dma.recovery_pending())
    );
}

/// A commit that waited while its window moved to another screen.
#[stilra_unit::test]
fn a_queued_commit_applies_its_size_limits_at_the_scale_of_the_new_screen() {
    let mut case = TreeCase::new();
    let root = case.root.clone();
    let head = case.state.surfaces[0].dma.queue.front_mut().unwrap();
    head.limits.min = (100, 50);
    for output in &mut case.state.outputs {
        output.scale = wm_output::scale::Scale::from_120(240);
    }
    case.state.assign_surface_scales();

    case.state.ready_dma();
    let surface = case.state.surfaces.iter().find(|s| s.obj == root).unwrap();
    assert!(surface.dma.queue_empty());
    assert_eq!(surface.window.limits.min, (200, 100));
}

/// A pending fence holds the queue head; a fence that never signals is dropped once its
/// timer expires, so the commit applies and the queue cannot grow without bound.
#[stilra_unit::test]
fn pending_fence_holds_the_commit_until_it_signals_or_times_out() {
    let mut case = TreeCase::new();
    let pending = Timer::new().unwrap();
    let timeout = Timer::new().unwrap();
    timeout.set(60_000_000_000).unwrap();
    {
        let head = case.state.surfaces[0].dma.queue.front_mut().unwrap();
        head.fence = Some(pending.as_fd().try_clone_to_owned().unwrap());
        head.fence_timeout = Some(std::rc::Rc::new(timeout));
    }

    case.state.ready_dma();
    let head = case.state.surfaces[0].dma.queue.front().unwrap();
    assert!(
        head.fence.is_some(),
        "a pending fence keeps the commit queued"
    );
    assert!(head.fence_timeout.is_some());

    // Expire the timeout (the head's own timer fd is the one polled).
    case.state.surfaces[0]
        .dma
        .queue
        .front()
        .unwrap()
        .fence_timeout
        .as_ref()
        .unwrap()
        .set(1)
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    case.state.ready_dma();
    assert!(
        case.state.surfaces[0]
            .dma
            .queue
            .iter()
            .all(|commit| commit.fence.is_none() && commit.fence_timeout.is_none()),
        "the timed-out fence is dropped"
    );
    // The applied commit left no write wait: the renderer sees a signaled acquire.
    let shown = case.state.surfaces.iter().all(|surface| {
        !surface.dma.writes_dropped || matches!(surface.shown_acquire(), ShownAcquire::Signaled)
    });
    assert!(shown);
    assert!(
        case.state
            .surfaces
            .iter()
            .any(|surface| surface.dma.writes_dropped),
        "a timed-out commit marks its writes dropped"
    );
}

/// A commit the copier reads starts its copy only once the fence signaled or timed out:
/// the copy's submit would otherwise wait on the producer inside the renderer's queue, and
/// no copy is in flight to block a later buffer replace or surface destroy.
#[stilra_unit::test]
fn copy_waits_for_the_fence_and_starts_unfenced_after_the_timeout() {
    let mut case = TreeCase::new();
    let pending = Timer::new().unwrap();
    let timeout = Timer::new().unwrap();
    timeout.set(60_000_000_000).unwrap();
    {
        let head = case.state.surfaces[0].dma.queue.front_mut().unwrap();
        head.copy = CopyState::Start;
        head.fence = Some(pending.as_fd().try_clone_to_owned().unwrap());
        head.fence_timeout = Some(std::rc::Rc::new(timeout));
    }

    case.state.ready_dma();
    let surface = &case.state.surfaces[0];
    let head = surface.dma.queue.front().unwrap();
    assert!(
        head.copy == CopyState::Start,
        "no copy while the fence is pending"
    );
    assert!(surface.dma.active_copy.is_none());

    head.fence_timeout.as_ref().unwrap().set(1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    case.state.ready_dma();
    let surface = &case.state.surfaces[0];
    assert!(surface.dma.writes_dropped || surface.dma.queue.is_empty());
    assert!(
        surface
            .dma
            .queue
            .front()
            .is_none_or(|head| head.copy != CopyState::Start && head.fence.is_none()),
        "the timed-out commit starts its copy without the producer wait"
    );
}

/// Applies the fixture's head commit behind an already signaled gate fence.
fn apply_gated(case: &mut TreeCase) {
    let done = Timer::new().unwrap();
    done.set(1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    case.state.surfaces[0].dma.queue.front_mut().unwrap().fence =
        Some(done.as_fd().try_clone_to_owned().unwrap());
    case.state.ready_dma();
    assert!(case.state.surfaces[0].dma.queue.is_empty());
}

/// Once a commit passed its gate with the fence signaled, later write fences on the
/// buffer are never waited on: the renderer sees a signaled acquire and the copier
/// (`gate_passed()` gives its `wait_for_writes`) starts without the producer wait.
#[stilra_unit::test]
fn fence_attached_after_the_gate_is_not_waited_on() {
    let mut case = TreeCase::new();
    set_export_supported(true);
    if !gate_passed() {
        // Switch off: the old wait stays (covered by the no-export test).
        return;
    }

    apply_gated(&mut case);

    let surface = &case.state.surfaces[0];
    let image = surface
        .dma
        .current
        .as_ref()
        .unwrap()
        .data::<Image>()
        .unwrap();
    assert!(image.map.is_none());
    assert!(
        surface.dma.writes_dropped,
        "a gated GPU buffer stops waiting"
    );
    // A fence a client attaches now changes nothing: the state holds no fd to re-read.
    assert!(matches!(surface.shown_acquire(), ShownAcquire::Signaled));
    assert!(
        gate_passed(),
        "the copier starts with wait_for_writes=false"
    );
}

/// Without `export_sync_file` no gate observed the fence: the renderer keeps waiting on
/// the implicit fence itself, and the copier waits for writes.
#[stilra_unit::test]
fn kernel_without_export_keeps_the_implicit_wait() {
    let mut case = TreeCase::new();
    set_export_supported(false);
    apply_gated(&mut case);

    let surface = &case.state.surfaces[0];
    assert!(!surface.dma.writes_dropped);
    assert!(matches!(surface.shown_acquire(), ShownAcquire::Implicit));
    assert!(!gate_passed());
}

#[stilra_unit::test]
fn commits_queued_together_share_one_timeout_until_it_expires() {
    let poll = Poll::new().unwrap();
    let mut shared = None;
    let first = wm_window::fence::fence_timeout(&poll, &mut shared).unwrap();
    let second = wm_window::fence::fence_timeout(&poll, &mut shared).unwrap();

    assert!(std::rc::Rc::ptr_eq(&first, &second));

    // An expired timeout is never handed to a new commit.
    first.set(1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    let third = wm_window::fence::fence_timeout(&poll, &mut shared).unwrap();

    assert!(!std::rc::Rc::ptr_eq(&first, &third));
    assert!(!sync_file_ready(third.as_fd()).unwrap());
}

#[stilra_unit::test]
fn invalid_fence_on_one_surface_does_not_starve_other_surfaces() {
    use std::os::unix::net::UnixStream;

    let mut case = TreeCase::new();
    // Detach the subsurface tree so surface 0 and surface 1 drain independently.
    for surface in &mut case.state.surfaces {
        if let Some(commit) = surface.dma.queue.front_mut() {
            commit.tree = None;
        }
    }

    // Give surface 0 a hung-up UnixStream (POLLHUP -> sync_file_ready returns Err).
    let (bad_fd, peer) = UnixStream::pair().unwrap();
    drop(peer);
    case.state.surfaces[0].dma.queue.front_mut().unwrap().fence = Some(bad_fd.into());
    case.state.surfaces[1].dma.queue.front_mut().unwrap().fence = None;

    case.state.ready_dma();

    assert!(
        case.state.surfaces[0].dma.queue_empty(),
        "offending surface queue should be cleared on invalid fence"
    );
    assert!(
        case.state.surfaces[1].dma.queue_empty(),
        "healthy sibling surface must still drain its commit despite another client's invalid fence"
    );
}
