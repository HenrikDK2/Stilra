use super::*;
use crate::capture::WindowIntake as _;
use crate::commit::drain::DrainStateOps as _;
use crate::render::direct::DirectState;
use crate::{
    commit::dmabuf::{
        commit::{CopyState, enqueue_commit, snapshot_commit},
        fence::DmabufFenceSurfaceOps as _,
        import::DmabufImportStateOps as _,
        import::DmabufImportSurfaceOps as _,
    },
    state::PixelStorage,
};
use std::{
    fs::File,
    os::{fd::AsRawFd, unix::fs::FileExt},
};
use wayland_server::Display;
use wm_buffer::staged::Update;
use wm_core::layout::Rect;

fn buffer(display: &Display<State>, state: &State) -> WlBuffer {
    state.surfaces[1]
        .obj
        .client()
        .unwrap()
        .create_resource::<WlBuffer, _, State>(&display.handle(), 1, Image::unmapped_for_test())
        .unwrap()
}

fn fixture() -> (Display<State>, State, WlBuffer, File, impl Sized) {
    let (display, mut state, client) = crate::backend::kms::cursor_state();
    let buffer = buffer(&display, &state);
    let surface = &mut state.surfaces[1];
    // The test owns a mapped application surface without starting Xwayland.
    surface.xwayland.role = true;
    surface.mapped = true;
    surface.image.w = 8;
    surface.image.h = 4;
    surface.image.pixels = PixelStorage::new(128);
    surface.rect = Some(Rect::new(0, 0, 8, 4));
    surface.dma.current = Some(buffer.clone());
    surface.dma.replace_placeholder(true);
    state
        .render
        .copier
        .prepare_with(|| Err(std::io::Error::other("injected copier refusal")))
        .unwrap_err();
    state.dirty.clear();
    let trace = stilra_sys::memory::anonymous_file().unwrap();
    state.trace = crate::trace::Trace::new(
        Some(format!("/proc/self/fd/{}", trace.as_raw_fd()).into()),
        128,
    )
    .unwrap();
    (display, state, buffer, trace, client)
}

fn lease_attempts(state: &State, trace: &File) -> usize {
    state.trace.write().unwrap();
    let mut bytes = vec![0; trace.metadata().unwrap().len() as usize];
    trace.read_exact_at(&mut bytes, 0).unwrap();
    String::from_utf8(bytes)
        .unwrap()
        .matches("dmabuf-lease-import")
        .count()
}

fn queue(state: &mut State, buffer: Update<WlBuffer>, copy: CopyState, blocked: bool) {
    let surface = &mut state.surfaces[1];
    surface.staged.buffer = buffer;
    surface.frames.timing.pending.at = blocked.then_some(u64::MAX);
    let mut commit = snapshot_commit(surface, None, None, false, false);
    commit.copy = copy;
    enqueue_commit(commit, surface, &mut state.sync.scheduler);
}

fn failed_then_blocked(state: &mut State, buffer: &WlBuffer, next: Update<WlBuffer>) {
    queue(
        state,
        Update::Set(buffer.clone()),
        CopyState::ReadyRetry,
        false,
    );
    queue(state, next, CopyState::Ready, true);
    state.ready_dma();
    assert_eq!(state.surfaces[1].dma.current.as_ref(), Some(buffer));
    assert!(state.surfaces[1].dma.recovery_pending());
    assert_eq!(state.surfaces[1].dma.queue_len(), 1);
}

#[stilra_unit::test]
fn an_idle_failed_import_recovers_at_the_next_preparation_without_a_commit() {
    let (_display, mut state, buffer, trace, _client) = fixture();
    state.import_lease(1, &buffer);
    assert!(!state.surfaces[1].dma.restoring);
    let mut attempts = 0;
    state.recover_dma_placeholders_with(|_, index, current| {
        assert_eq!(index, 1);
        assert_eq!(current, &buffer);
        attempts += 1;
        false
    });
    assert_eq!(attempts, 1);
    assert!(!state.surfaces[1].dma.recovery_pending());
    state.ready_dma();
    assert_eq!(
        lease_attempts(&state, &trace),
        1,
        "only the original failed start ran"
    );
    assert!(!state.recover_dma_with(1, |_, _, _| panic!("a refusal must not spin")));
    assert!(state.surfaces[1].dma.placeholder());
    state.recover_dma_placeholders_with(|_, _, current| {
        assert_eq!(current, &buffer);
        attempts += 1;
        true
    });
    assert_eq!(attempts, 2);
    assert_eq!(state.surfaces[1].dma.current.as_ref(), Some(&buffer));
    assert!(!state.surfaces[1].dma.placeholder());
    assert!(!state.dirty.is_empty());
    assert_eq!(state.surfaces[1].dma.queue_len(), 0);
    state.surfaces[1].dma.request_recovery();
    assert!(
        !state.surfaces[1].dma.recovery_pending(),
        "sampled content needs no retry"
    );
}

#[stilra_unit::test]
fn a_running_copy_retains_one_permission_until_it_retires() {
    let (_display, mut state, buffer, _trace, _client) = fixture();
    state.surfaces[1].dma.restoring = true;
    state.recover_dma_placeholders_with(|_, _, _| panic!("copy still running"));
    assert!(state.surfaces[1].dma.recovery_pending());
    state.surfaces[1].dma.restoring = false;
    assert!(!state.recover_dma_with(1, |_, _, current| {
        assert_eq!(current, &buffer);
        true
    }));
    assert!(!state.surfaces[1].dma.recovery_pending());
    assert!(!state.surfaces[1].dma.placeholder());
}

#[stilra_unit::test]
fn a_ready_retry_survives_a_blocked_preserve_across_readiness_passes() {
    let (_display, mut state, buffer, trace, _client) = fixture();
    failed_then_blocked(&mut state, &buffer, Update::Preserve);
    state.ready_dma();
    assert!(state.surfaces[1].dma.recovery_pending());
    assert_eq!(state.surfaces[1].dma.queue_len(), 1);
    assert_eq!(lease_attempts(&state, &trace), 0);
    state.surfaces[1].dma.queue.front_mut().unwrap().timing.at = None;
    state.ready_dma();
    assert_eq!(state.surfaces[1].dma.current.as_ref(), Some(&buffer));
    assert_eq!(state.surfaces[1].dma.queue_len(), 0);
    assert!(!state.surfaces[1].dma.recovery_pending());
    assert_eq!(lease_attempts(&state, &trace), 1);
    assert!(!state.recover_dma_with(1, |_, _, _| panic!("the one attempt already ran")));
}

#[stilra_unit::test]
fn immediate_preserve_keeps_the_failed_attachment_until_the_queue_drains() {
    let (_display, mut state, buffer, trace, _client) = fixture();
    queue(
        &mut state,
        Update::Set(buffer.clone()),
        CopyState::ReadyRetry,
        false,
    );
    queue(&mut state, Update::Preserve, CopyState::Ready, false);
    state.ready_dma();
    assert_eq!(state.surfaces[1].dma.current.as_ref(), Some(&buffer));
    assert!(state.surfaces[1].dma.placeholder());
    assert!(!state.surfaces[1].dma.recovery_pending());
    assert_eq!(state.surfaces[1].dma.queue_len(), 0);
    assert_eq!(lease_attempts(&state, &trace), 1);
}

#[stilra_unit::test]
fn every_set_or_clear_cancels_the_previous_attachments_permission() {
    for replacement in 0..3 {
        let (display, mut state, current, trace, _client) = fixture();
        let other = buffer(&display, &state);
        let next = match replacement {
            0 => Update::Set(current.clone()),
            1 => Update::Set(other.clone()),
            _ => Update::Clear,
        };
        failed_then_blocked(&mut state, &current, next);
        state.surfaces[1].dma.queue.front_mut().unwrap().timing.at = None;
        state.ready_dma();
        let expected = match replacement {
            0 => Some(&current),
            1 => Some(&other),
            _ => None,
        };
        assert_eq!(state.surfaces[1].dma.current.as_ref(), expected);
        assert!(!state.surfaces[1].dma.recovery_pending());
        assert_eq!(lease_attempts(&state, &trace), 0);
        assert!(!state.recover_dma_with(1, |_, _, _| panic!("superseded retry")));
    }
}

#[stilra_unit::test]
fn retiring_the_surface_cancels_pending_recovery_and_queued_state() {
    let (_display, mut state, current, trace, _client) = fixture();
    failed_then_blocked(&mut state, &current, Update::Preserve);
    let surface = &mut state.surfaces[1];
    surface.retire_dma(&mut state.sync.release, &mut state.trace);
    assert!(surface.dma.current.is_none());
    assert!(surface.dma.queue_empty());
    assert!(!surface.dma.recovery_pending());
    assert!(!state.recover_dma_with(1, |_, _, _| panic!("retired attachment")));
    assert_eq!(lease_attempts(&state, &trace), 0);
}

#[stilra_unit::test]
fn ready_retry_cannot_be_coalesced_before_its_permission_transfers() {
    let (display, mut state, current, _trace, _client) = fixture();
    let other = buffer(&display, &state);
    queue(
        &mut state,
        Update::Set(current),
        CopyState::ReadyRetry,
        false,
    );
    queue(&mut state, Update::Set(other), CopyState::Start, false);
    assert_eq!(state.surfaces[1].dma.queue_len(), 2);
    assert!(state.surfaces[1].dma.queue.front().unwrap().copy.ready());
}

#[stilra_unit::test]
fn failed_image_readback_keeps_the_existing_retry_permission() {
    let (_display, mut state, buffer, _trace, _client) = fixture();
    state.surfaces[1].dma.request_recovery();
    let image = buffer.data::<Image>().unwrap();
    assert!(state.surfaces[1].import(image, 8, 4, false));
    assert!(state.surfaces[1].dma.placeholder());
    assert!(state.surfaces[1].dma.recovery_pending());
    state.surfaces[1].dma.cancel_recovery();
    assert!(state.surfaces[1].dma.placeholder());
    assert!(!state.surfaces[1].dma.recovery_pending());
}

#[stilra_unit::test]
fn a_plane_lease_takes_the_placeholder_and_its_retry_permission() {
    let (_display, mut state, buffer, _trace, _client) = fixture();
    state.surfaces[1].dma.request_recovery();
    state.surfaces[1].damage.clear();
    assert!(state.import_dma(1, &buffer, true));
    let surface = &state.surfaces[1];
    assert!(!surface.dma.placeholder());
    assert!(!surface.dma.recovery_pending());
    assert_eq!(surface.held.as_ref().unwrap().buffer(), &buffer);
    assert!(
        surface
            .damage
            .iter()
            .any(|rect| rect == Rect::new(0, 0, 8, 4))
    );
}

#[stilra_unit::test]
fn finishing_a_lease_import_preserves_uncommitted_client_damage() {
    for pending_damage in [None, Some(Rect::new(1, 1, 4, 2))] {
        let (display, mut state, current, _trace, _client) = fixture();
        let next = buffer(&display, &state);
        let surface = &mut state.surfaces[1];
        surface.staged.buffer = Update::Set(next.clone());
        surface.damage.clear();
        if let Some(rect) = pending_damage {
            surface.damage.add(rect);
        }
        surface.dma.restoring = true;

        assert!(!state.finish_lease_import(1, State::capture_commit));

        let surface = &state.surfaces[1];
        assert!(!surface.dma.restoring);
        assert_eq!(surface.dma.current.as_ref(), Some(&current));
        assert_eq!(surface.staged.buffer.as_set(), Some(&next));
        assert_eq!(
            surface.damage.iter().collect::<Vec<_>>(),
            pending_damage.into_iter().collect::<Vec<_>>(),
            "restoring the current image must preserve the next commit's damage"
        );
        assert!(
            !state.dirty.is_empty(),
            "lease completion must repaint the current surface"
        );
    }
}

#[stilra_unit::test]
fn leaving_a_plane_preserves_uncommitted_client_damage() {
    use crate::render::direct::{DirectPresent, PresentPath};

    for damage in [None, Some(Rect::new(1, 1, 4, 2))] {
        let (display, mut state, current, trace, _client) = fixture();
        let next = buffer(&display, &state);
        let surface = &mut state.surfaces[1];
        surface.held = DirectPresent::from_dmabuf(&current);
        surface.staged.buffer = Update::Set(next.clone());
        surface.damage.clear();
        if let Some(rect) = damage {
            surface.damage.add(rect);
        }
        state.direct.path = Some(PresentPath::Direct);
        state.prepare_present();

        let surface = &state.surfaces[1];
        assert!(surface.held.is_none());
        assert_eq!(surface.staged.buffer.as_set(), Some(&next));
        assert_eq!(
            surface.damage.iter().collect::<Vec<_>>(),
            damage.into_iter().collect::<Vec<_>>()
        );
        assert_eq!(lease_attempts(&state, &trace), 1);
    }
}
