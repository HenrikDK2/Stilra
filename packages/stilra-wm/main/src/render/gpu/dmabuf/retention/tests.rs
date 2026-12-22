use super::*;
use crate::handlers::{Buffer, staged::Update};
use wayland_server::Display;

fn buffer(display: &Display<State>, state: &State, index: usize) -> WlBuffer {
    let client = state.surfaces[index].obj.client().unwrap();
    client
        .create_resource::<WlBuffer, _, State>(
            &display.handle(),
            1,
            Buffer::test_shm(&client, 8, 4),
        )
        .unwrap()
}

fn destroy(display: &Display<State>, imports: &mut Imports, buffer: &WlBuffer) {
    display
        .handle()
        .backend_handle()
        .destroy_object::<State>(&buffer.id())
        .unwrap();
    // The cache policy is independent of buffer format and successful Vulkan import.
    imports.destroyed(buffer);
}

#[stilra_unit::test]
fn unused_dead_imports_are_released_without_composition() {
    let (display, state, _client) = crate::backend::kms::cursor_state();
    let buffer = buffer(&display, &state, 1);
    let mut imports = Imports::default();
    imports.buffers.insert(buffer.clone(), (None, None));
    imports.purge(&state.surfaces);
    assert_eq!(
        imports.buffers.len(),
        1,
        "a live swapchain entry is reusable"
    );
    destroy(&display, &mut imports, &buffer);
    imports.reap_destroyed(&state.surfaces);
    assert!(imports.buffers.is_empty());
    assert!(imports.destroyed.is_empty());
}

#[stilra_unit::test]
fn destroyed_current_and_pending_attachments_outlive_protocol_objects() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let buffer = buffer(&display, &state, 1);
    let mut imports = Imports::default();
    imports.buffers.insert(buffer.clone(), (None, None));
    state.surfaces[1].dma.current = Some(buffer.clone());
    state.surfaces[0].staged.buffer = Update::Set(buffer.clone());
    destroy(&display, &mut imports, &buffer);
    imports.reap_destroyed(&state.surfaces);
    imports.purge(&state.surfaces);
    assert_eq!(imports.buffers.len(), 1);
    assert_eq!(imports.destroyed.len(), 1);

    state.surfaces[1].dma.current = None;
    imports.reap_destroyed(&state.surfaces);
    assert_eq!(
        imports.buffers.len(),
        1,
        "another surface still has a pending attachment"
    );
    state.surfaces[0].staged.buffer = Update::Preserve;
    imports.reap_destroyed(&state.surfaces);
    assert!(imports.buffers.is_empty());
    assert!(imports.destroyed.is_empty());
}

#[stilra_unit::test]
fn a_destroyed_queued_attachment_keeps_its_accepted_import_until_retired() {
    let (display, mut state, _client) = crate::backend::kms::cursor_state();
    let buffer = buffer(&display, &state, 1);
    let mut imports = Imports::default();
    imports.buffers.insert(buffer.clone(), (None, None));
    state.surfaces[1].staged.buffer = Update::Set(buffer.clone());
    state.surfaces[1].frames.timing.pending.at = Some(u64::MAX);
    assert!(state.defer_dma(1, None, None));
    assert!(state.surfaces[1].staged.buffer.is_preserved());
    assert_eq!(state.surfaces[1].dma.queue_len(), 1);

    destroy(&display, &mut imports, &buffer);
    imports.reap_destroyed(&state.surfaces);
    imports.purge(&state.surfaces);
    assert_eq!(imports.buffers.len(), 1);
    let surface = &mut state.surfaces[1];
    surface.retire_dma(&mut state.sync.release, &mut state.trace);
    imports.reap_destroyed(&state.surfaces);
    assert!(imports.buffers.is_empty());
}

mod subsurface;
