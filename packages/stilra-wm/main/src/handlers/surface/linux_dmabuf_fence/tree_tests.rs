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
