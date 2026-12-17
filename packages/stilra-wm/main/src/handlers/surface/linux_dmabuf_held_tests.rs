use super::*;
use crate::handlers::linux_dmabuf::commit::Commit;
use crate::handlers::single_pixel_buffer::SolidPixel;
use crate::handlers::staged::Update;
use std::io::Read;
use std::os::unix::net::UnixStream;
use wayland_server::protocol::{wl_subsurface::WlSubsurface, wl_surface::WlSurface};
use wayland_server::{Client, Display};

struct Scene {
    display: Display<crate::state::State>,
    state: crate::state::State,
    clients: Vec<(Client, UnixStream)>,
}

impl Scene {
    fn new(clients: usize) -> Self {
        let (harness, _peer) = crate::testing::PassHarness::new(false);
        let (display, state) = harness.into_parts();
        let clients = (0..clients)
            .map(|_| {
                let (server, stream) = UnixStream::pair().unwrap();
                stream.set_nonblocking(true).unwrap();
                let origin = crate::capture::policy::Origin::new(&server, &state.policy);
                let client = display
                    .handle()
                    .insert_client(server, std::sync::Arc::new(origin))
                    .unwrap();
                (client, stream)
            })
            .collect();

        Self {
            display,
            state,
            clients,
        }
    }

    /// A buffer with the next server-allocated id of `client`; the first one of two clients
    /// shares its protocol id.
    fn buffer(&self, client: usize) -> WlBuffer {
        self.clients[client]
            .0
            .create_resource::<WlBuffer, SolidPixel, crate::state::State>(
                &self.display.handle(),
                1,
                SolidPixel([0; 4]),
            )
            .unwrap()
    }

    fn surface(&mut self, client: usize, id: u32) -> usize {
        let surface = self.clients[client]
            .0
            .create_resource::<WlSurface, (), crate::state::State>(&self.display.handle(), id, ())
            .unwrap();
        self.state.new_surface(surface);

        self.state.surfaces.len() - 1
    }

    fn destroy(&self, buffer: &WlBuffer) {
        self.display
            .handle()
            .backend_handle()
            .destroy_object::<crate::state::State>(&buffer.id())
            .unwrap();
    }

    /// Queues a commit that attaches `buffer` on surface `index`.
    fn queue(&mut self, index: usize, buffer: &WlBuffer) {
        let surface = &mut self.state.surfaces[index];
        let mut commit = Commit::snapshot(surface, None, None, false, false);
        commit.buffer = Update::Set(buffer.clone());
        surface.dma.queue.push_back(commit);
    }

    /// The protocol ids of the `wl_buffer.release` events each client has received.
    fn released(&mut self) -> Vec<(usize, u32)> {
        self.display.flush_clients().unwrap();
        let mut out = Vec::new();

        for (index, (_, stream)) in self.clients.iter_mut().enumerate() {
            let mut bytes = Vec::new();
            let _ = stream.read_to_end(&mut bytes);

            let mut rest = &bytes[..];

            while rest.len() >= 8 {
                let object = u32::from_ne_bytes(rest[..4].try_into().unwrap());
                let word = u32::from_ne_bytes(rest[4..8].try_into().unwrap());
                // Only a release is 8 bytes with opcode 0; other events (delete_id, ...) are skipped.
                if object != 1 && (word >> 16, word & 0xffff) == (8, 0) {
                    out.push((index, object));
                }
                rest = &rest[(word >> 16) as usize..];
            }
        }

        out
    }
}

/// Buffers held through `dma.current`, a queued commit, a subsurface cache, or nowhere must
/// answer like `dma.holds || sub.caches` on every query path: the scanning first query, the
/// set-backed later ones and the shared scratch snapshot.
#[test]
fn answers_match_dma_holds_or_sub_caches() {
    let mut scene = Scene::new(2);
    let (current, cached, free, queued) = (
        scene.buffer(0),
        scene.buffer(0),
        scene.buffer(0),
        scene.buffer(0),
    );
    // Same protocol ids in a second client: a (id, interface) key would confuse them.
    let (other_current, other_free) = (scene.buffer(1), scene.buffer(1));
    let (first, second, third) = (
        scene.surface(0, 4),
        scene.surface(0, 5),
        scene.surface(1, 4),
    );
    let role = scene.clients[0]
        .0
        .create_resource::<WlSubsurface, WlSurface, crate::state::State>(
            &scene.display.handle(),
            6,
            scene.state.surfaces[second].obj.clone(),
        )
        .unwrap();
    let parent = scene.state.surfaces[first].obj.clone();

    scene.state.surfaces[first].dma.current = Some(current.clone());
    scene.state.surfaces[second].sub = Some(Box::new(crate::handlers::Subsurface::caching(
        role,
        parent,
        cached.clone(),
    )));
    scene.queue(third, &queued);
    scene.state.surfaces[third].dma.current = Some(other_current.clone());
    scene.queue(first, &scene.buffer(1));

    let all = [
        &current,
        &cached,
        &free,
        &queued,
        &other_current,
        &other_free,
    ];
    let expected = |state: &crate::state::State, buffer: &WlBuffer| {
        state
            .surfaces
            .iter()
            .any(|s| s.dma.holds(buffer) || s.sub.as_ref().is_some_and(|sub| sub.caches(buffer)))
    };
    let check = |state: &crate::state::State, ids: &mut Vec<ObjectId>| {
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
#[test]
fn scratch_shrinks_after_a_crowd() {
    let mut scene = Scene::new(1);
    let index = scene.surface(0, 4);
    let buffer = scene.buffer(0);
    let mut ids = Vec::with_capacity(4096);
    ids.push(buffer.id());
    scene.state.surfaces[index].dma.current = Some(buffer.clone());

    let mut snapshot = Snapshot::new(&scene.state.surfaces, &mut ids);
    assert!(Held::holds(&mut snapshot, &buffer));
    assert!(ids.capacity() < 1024);
}

/// What a client sees across a flip, a failed flip (retry) and a GPU-lost pass.
fn passes(once: bool) -> Vec<Vec<(usize, u32)>> {
    let mut scene = Scene::new(2);
    let (shown, free, queued, retained, gone) = (
        scene.buffer(0),
        scene.buffer(0),
        scene.buffer(0),
        scene.buffer(0),
        scene.buffer(0),
    );
    // Client 1 reuses client 0's ids; only its own buffers may be released for it.
    let (twin_shown, twin_free) = (scene.buffer(1), scene.buffer(1));
    let (a, b) = (scene.surface(0, 10), scene.surface(1, 10));
    scene.state.surfaces[a].dma.current = Some(shown.clone());
    scene.state.surfaces[b].dma.current = Some(twin_shown.clone());
    scene.queue(a, &queued);
    scene.destroy(&gone);

    let release = |scene: &mut Scene| {
        if once {
            scene.state.finish_dma_release_once();
        } else {
            scene.state.finish_dma_release_old();
        }
        scene.released()
    };
    let mut seen = Vec::new();

    // Flip: everything that was on screen is retired and submitted.
    for buffer in [&shown, &free, &queued, &gone, &twin_shown, &twin_free] {
        scene.state.dma_release.retire(Some(buffer.clone()));
    }
    scene.state.dma_release.submit();
    scene.state.dma_release.retire(Some(retained.clone()));
    seen.push(release(&mut scene));

    // The flip failed: the retry resubmits and a later frame still reads `retained`.
    scene.state.dma_release.submit();
    scene.state.dma_release.retire(Some(retained));
    seen.push(release(&mut scene));

    // GPU lost: the surfaces drop their buffers and the pass runs again.
    scene.state.dma_release.submit();
    scene.state.surfaces[a].dma.current = None;
    scene.state.surfaces[a].dma.queue.clear();
    scene.state.surfaces[b].dma.current = None;
    seen.push(release(&mut scene));
    seen.push(release(&mut scene));

    seen
}

#[test]
fn old_and_once_release_the_same_buffers_in_every_pass() {
    let old = passes(false);
    assert_eq!(passes(true), old);
    // Client 1 never sees a release for client 0's buffer ids, and nothing twice.
    let flat: Vec<_> = old.iter().flatten().collect();
    assert!(!flat.is_empty());

    for (index, id) in &flat {
        assert_eq!(flat.iter().filter(|e| **e == &(*index, *id)).count(), 1);
    }

    // Verify mode compares both branches itself.
    // opt-switch: owner=lead since=2026-12-16
    let seen = stilra_sys::opt_pick!("dma-release-holds-once", passes(true), passes(false));
    assert_eq!(seen, old);
}

/// A client that disconnects mid-flip gets no release, neither now nor on a repeat.
#[test]
fn destroyed_client_gets_no_release_and_live_ones_only_one() {
    for once in [false, true] {
        let mut scene = Scene::new(2);
        let (live, dead) = (scene.buffer(0), scene.buffer(1));
        scene.state.dma_release.retire(Some(live.clone()));
        scene.state.dma_release.retire(Some(dead.clone()));
        scene.state.dma_release.submit();
        scene.display.handle().backend_handle().kill_client(
            scene.clients[1].0.id(),
            wayland_server::backend::DisconnectReason::ConnectionClosed,
        );
        scene.display.dispatch_clients(&mut scene.state).unwrap();
        assert!(!dead.is_alive());

        for _ in 0..2 {
            if once {
                scene.state.finish_dma_release_once();
            } else {
                scene.state.finish_dma_release_old();
            }
        }

        assert_eq!(
            scene.released(),
            [(0, live.id().protocol_id())],
            "once={once}"
        );
        // A dead buffer cannot be retired again.
        scene.state.dma_release.retire(Some(dead));
        assert!(!scene.state.dma_release.pending());
    }
}
