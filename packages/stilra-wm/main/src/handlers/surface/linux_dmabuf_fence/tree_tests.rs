use super::*;

#[path = "tree_client.rs"]
mod tree_client;
use tree_client::TreeCase;

#[test]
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

/// A pending fence holds the queue head; a fence that never signals is dropped once its
/// timer expires, so the commit applies and the queue cannot grow without bound.
#[test]
fn pending_fence_holds_the_commit_until_it_signals_or_times_out() {
    let mut case = TreeCase::new();
    let pending = Timer::new().unwrap();
    let timeout = Timer::new().unwrap();
    timeout.set(60_000_000_000).unwrap();
    {
        let head = case.state.surfaces[0].dma.queue.front_mut().unwrap();
        head.fence = Some(pending.as_fd().try_clone_to_owned().unwrap());
        head.fence_timeout = Some(timeout);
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
#[test]
fn copy_waits_for_the_fence_and_starts_unfenced_after_the_timeout() {
    let mut case = TreeCase::new();
    let pending = Timer::new().unwrap();
    let timeout = Timer::new().unwrap();
    timeout.set(60_000_000_000).unwrap();
    {
        let head = case.state.surfaces[0].dma.queue.front_mut().unwrap();
        head.copy = CopyState::Start;
        head.fence = Some(pending.as_fd().try_clone_to_owned().unwrap());
        head.fence_timeout = Some(timeout);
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

/// Once a commit passed its gate with the fence signaled, later write fences on the
/// buffer are never waited on: the renderer sees a signaled acquire (and the copier, which
/// follows `writes_dropped`, starts without the producer wait).
#[test]
fn fence_attached_after_the_gate_is_not_waited_on() {
    let mut case = TreeCase::new();
    let done = Timer::new().unwrap();
    done.set(1).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    case.state.surfaces[0].dma.queue.front_mut().unwrap().fence =
        Some(done.as_fd().try_clone_to_owned().unwrap());
    case.state.ready_dma();

    let surface = &case.state.surfaces[0];
    assert!(
        surface.dma.queue.is_empty() || surface.dma.queue.front().unwrap().fence.is_none(),
        "the signaled gate fence is consumed"
    );
    let gpu = surface
        .pending
        .as_set()
        .and_then(|buffer| buffer.data::<Image>())
        .is_some_and(|image| image.map.is_none());
    assert!(
        !gpu || surface.dma.writes_dropped,
        "a gated GPU buffer stops waiting"
    );
    assert!(!gpu || matches!(surface.shown_acquire(), ShownAcquire::Signaled));
}
