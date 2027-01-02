use wayland_server::Resource;
use wayland_server::backend::ObjectId;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wayland_server::protocol::wl_subsurface::WlSubsurface;
use wayland_server::protocol::wl_surface::WlSurface;
use wm::testing::internals::user_data::Data;
use wm::testing::scene::Scene;
use wm_buffer::staged::Update;
use wm_commit_dmabuf::commit::snapshot_commit;
use wm_commit_dmabuf::held::{Snapshot, SurfaceHolds};
use wm_commit_dmabuf::release::DmabufReleaseStateOps as _;
use wm_commit_model::release::Held;

/// Queues a commit that attaches a buffer on a surface of the scene.
trait Queue {
    fn queue(&mut self, index: usize, buffer: &WlBuffer);
}

impl Queue for Scene {
    /// Queues a commit that attaches `buffer` on surface `index`.
    fn queue(&mut self, index: usize, buffer: &WlBuffer) {
        let surface = &mut self.state.surfaces[index];
        let mut commit = snapshot_commit(surface, None, None, false, false);
        commit.buffer = Update::Set(buffer.clone());
        surface.dma.queue.push_back(commit);
    }
}

/// Buffers held through `dma.current`, a queued commit, a subsurface cache, or nowhere must
/// answer like `dma.holds || sub.caches` on every query path: the scanning first query, the
/// set-backed later ones and the shared scratch snapshot.
#[stilra_unit::test]
fn answers_match_dma_holds_or_sub_caches() {
    let mut scene = Scene::new(2);
    let (current, cached, free, queued) = (
        scene.test_buffer(0),
        scene.test_buffer(0),
        scene.test_buffer(0),
        scene.test_buffer(0),
    );
    // Same protocol ids in a second client: a (id, interface) key would confuse them.
    let (other_current, other_free) = (scene.test_buffer(1), scene.test_buffer(1));
    let (first, second, third) = (
        scene.surface(0, 4),
        scene.surface(0, 5),
        scene.surface(1, 4),
    );
    let role = scene.clients[0]
        .0
        .create_resource::<WlSubsurface, Data<WlSurface>, wm_state::State>(
            &scene.display.handle(),
            6,
            Data(scene.state.surfaces[second].obj.clone()),
        )
        .unwrap();
    let parent = scene.state.surfaces[first].obj.clone();

    scene.state.surfaces[first].dma.current = Some(current.clone());
    scene.state.surfaces[second].sub = Some(Box::new(
        wm_commit_model::subsurface::Subsurface::caching(role, parent, cached.clone()),
    ));
    scene.queue(third, &queued);
    scene.state.surfaces[third].dma.current = Some(other_current.clone());
    scene.queue(first, &scene.test_buffer(1));

    let all = [
        &current,
        &cached,
        &free,
        &queued,
        &other_current,
        &other_free,
    ];
    let expected = |state: &wm_state::State, buffer: &WlBuffer| {
        state
            .surfaces
            .iter()
            .any(|s| s.dma.holds(buffer) || s.sub.as_ref().is_some_and(|sub| sub.caches(buffer)))
    };
    let check = |state: &wm_state::State, ids: &mut Vec<ObjectId>| {
        let want = all.map(|buffer| expected(state, buffer));

        for (query, want) in all.into_iter().zip(want) {
            // A fresh instance answers its first query by scanning.
            assert_eq!(SurfaceHolds::new(&state.surfaces).holds(query), want);
        }

        let mut holds = SurfaceHolds::new(&state.surfaces);
        assert_eq!(holds.holds(&free), want[2]);
        // Later queries come from the set built on the second one.
        assert_eq!(all.map(|query| holds.holds(query)), want);

        let mut snapshot = Snapshot::new(&state.surfaces, ids);
        assert_eq!(all.map(|query| Held::holds(&mut snapshot, query)), want);
        want
    };

    let mut ids = Vec::new();
    assert_eq!(
        check(&scene.state, &mut ids),
        [true, true, false, true, true, false]
    );
    // Same ids, other client: held in one, free in the other.
    assert_eq!(current.id().protocol_id(), other_current.id().protocol_id());
    assert_ne!(current.id(), other_current.id());
    assert!(!Held::holds(
        &mut Snapshot::new(&scene.state.surfaces, &mut ids),
        &other_free
    ));

    // A destroyed buffer a surface still holds stays held until the surface lets go.
    scene.destroy(&current);
    assert!(!current.is_alive());
    assert!(check(&scene.state, &mut ids)[0]);

    // Surfaces changed between calls: nothing of the earlier pass or a stale list survives.
    scene.state.surfaces[first].dma.current = None;
    scene.state.surfaces[third].dma.queue.clear();
    ids.push(free.id());
    ids.push(queued.id());
    assert_eq!(
        check(&scene.state, &mut ids),
        [false, true, false, false, true, false]
    );
    scene.state.surfaces[first].dma.current = Some(free.clone());
    assert!(check(&scene.state, &mut ids)[2]);
}

/// A crowd of buffers does not leave its capacity behind.
#[stilra_unit::test]
fn scratch_shrinks_after_a_crowd() {
    let mut scene = Scene::new(1);
    let index = scene.surface(0, 4);
    let buffer = scene.test_buffer(0);
    let mut ids = Vec::with_capacity(4096);
    ids.push(buffer.id());
    scene.state.surfaces[index].dma.current = Some(buffer.clone());

    let mut snapshot = Snapshot::new(&scene.state.surfaces, &mut ids);
    assert!(Held::holds(&mut snapshot, &buffer));
    assert!(ids.capacity() < 1024);
}

/// What a client sees across a flip, a failed flip (retry) and a GPU-lost pass.
fn passes() -> Vec<Vec<(usize, u32)>> {
    let mut scene = Scene::new(2);
    let (shown, free, queued, retained, gone) = (
        scene.test_buffer(0),
        scene.test_buffer(0),
        scene.test_buffer(0),
        scene.test_buffer(0),
        scene.test_buffer(0),
    );
    // Client 1 reuses client 0's ids; only its own buffers may be released for it.
    let (twin_shown, twin_free) = (scene.test_buffer(1), scene.test_buffer(1));
    let (a, b) = (scene.surface(0, 10), scene.surface(1, 10));
    scene.state.surfaces[a].dma.current = Some(shown.clone());
    scene.state.surfaces[b].dma.current = Some(twin_shown.clone());
    scene.queue(a, &queued);
    scene.destroy(&gone);

    let release = |scene: &mut Scene| {
        scene.state.finish_dma_release();
        scene.released()
    };
    let mut seen = Vec::new();

    // Flip: everything that was on screen is retired and submitted.
    for buffer in [&shown, &free, &queued, &gone, &twin_shown, &twin_free] {
        scene.state.sync.release.retire(Some(buffer.clone()));
    }
    scene.state.sync.release.submit();
    scene.state.sync.release.retire(Some(retained.clone()));
    seen.push(release(&mut scene));

    // The flip failed: the retry resubmits and a later frame still reads `retained`.
    scene.state.sync.release.submit();
    scene.state.sync.release.retire(Some(retained));
    seen.push(release(&mut scene));

    // GPU lost: the surfaces drop their buffers and the pass runs again.
    scene.state.sync.release.submit();
    scene.state.surfaces[a].dma.current = None;
    scene.state.surfaces[a].dma.queue.clear();
    scene.state.surfaces[b].dma.current = None;
    seen.push(release(&mut scene));
    seen.push(release(&mut scene));

    seen
}

#[stilra_unit::test]
fn release_passes_emit_each_buffer_once_for_its_own_client() {
    let seen = passes();
    // Client 1 never sees a release for client 0's buffer ids, and nothing twice.
    let flat: Vec<_> = seen.iter().flatten().collect();
    assert!(!flat.is_empty());

    for (index, id) in &flat {
        assert_eq!(flat.iter().filter(|e| **e == &(*index, *id)).count(), 1);
    }
}

/// A client that disconnects mid-flip gets no release, neither now nor on a repeat.
#[stilra_unit::test]
fn destroyed_client_gets_no_release_and_live_ones_only_one() {
    let mut scene = Scene::new(2);
    let (live, dead) = (scene.test_buffer(0), scene.test_buffer(1));
    scene.state.sync.release.retire(Some(live.clone()));
    scene.state.sync.release.retire(Some(dead.clone()));
    scene.state.sync.release.submit();
    scene.display.handle().backend_handle().kill_client(
        scene.clients[1].0.id(),
        wayland_server::backend::DisconnectReason::ConnectionClosed,
    );
    scene.display.dispatch_clients(&mut scene.state).unwrap();
    assert!(!dead.is_alive());

    for _ in 0..2 {
        scene.state.finish_dma_release();
    }

    assert_eq!(scene.released(), [(0, live.id().protocol_id())]);
    // A dead buffer cannot be retired again.
    scene.state.sync.release.retire(Some(dead));
    assert!(!scene.state.sync.release.pending());
}

/// Submitting again before `finish_dma_release` (e.g. after abandoning a pending flip)
/// must merge into `submitted` rather than swapping unreleased buffers back into `next`.
#[stilra_unit::test]
fn double_submit_without_finish_does_not_swap_unreleased_buffers_back_into_next() {
    let mut scene = Scene::new(2);
    let (first, second) = (scene.test_buffer(0), scene.test_buffer(1));

    scene.state.sync.release.retire(Some(first.clone()));
    scene.state.sync.release.submit();
    assert!(!scene.state.sync.release.pending());

    scene.state.sync.release.retire(Some(second.clone()));
    scene.state.sync.release.submit();
    assert!(
        !scene.state.sync.release.pending(),
        "unreleased buffer from previous submit must not be swapped back into next"
    );

    scene.state.finish_dma_release();
    let mut released = scene.released();
    released.sort_unstable();
    let mut expected = vec![
        (0, first.id().protocol_id()),
        (1, second.id().protocol_id()),
    ];
    expected.sort_unstable();
    assert_eq!(released, expected);
}
