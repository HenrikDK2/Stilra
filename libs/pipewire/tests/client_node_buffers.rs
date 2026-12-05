//! Producer-allocated buffers and node commands.

mod client_node_support;

use client_node_support::*;
use stilra_pipewire::Error;
use stilra_pipewire::abi::{data_flag, data_type};
use stilra_pipewire::node::{BufferRequest, Event, FdToken, MemoryKind, Plane, VideoFormat};

use stilra_pipewire::pod::ids::node_command;
use stilra_pipewire::protocol::opcode::core_method;
use stilra_pipewire::protocol::{ID_INVALID, flags::use_buffers::ALLOC};

#[test]
fn alloc_buffers_answered_with_dmabuf_port_buffers() {
    let mut harness = negotiated(Some(&[0]));
    harness.feed(&use_buffers(4, ALLOC, &METAS)).unwrap();

    let request = BufferRequest {
        n_buffers: 4,
        kind: MemoryKind::DmaBuf,
        planes: 1,
        stride: 1920 * 4,
        size: BUFFER_SIZE,
    };

    assert_eq!(harness.take_events(), [Event::AllocateBuffers(request)]);
    assert!(
        harness.node.buffer_layout(0).is_none(),
        "not before PortBuffers"
    );

    provide(&mut harness, &[100, 101, 102, 103]);
    let (mix_id, n_fds, planes) = port_buffers(&harness.take_sent());

    assert_eq!(mix_id, ID_INVALID as i32);
    assert_eq!(n_fds, 4);

    for (index, plane) in planes.iter().enumerate() {
        let flags = data_flag::READWRITE as i32;
        assert_eq!(
            *plane,
            (
                data_type::DMA_BUF,
                index as i64,
                flags,
                0,
                BUFFER_SIZE as i32
            )
        );
    }

    let tokens: Vec<FdToken> = (100..104).map(FdToken).collect();
    assert_eq!(harness.outbox.fds, tokens);
    assert_eq!(
        harness.take_events(),
        [Event::BuffersReady { n_buffers: 4 }]
    );

    let skeleton = (metas_size(&METAS) + 16) as usize;
    let layout = harness.node.buffer_layout(1).unwrap();
    let base = skeleton;

    assert_eq!(layout.mem_id, BUFFER_MEM);
    assert_eq!(layout.header.unwrap().offset, base);
    assert_eq!(layout.crop.unwrap().offset, base + 32);
    assert_eq!(layout.damage.unwrap().offset, base + 48);
    assert_eq!(layout.cursor.unwrap().offset, base + 304);
    assert_eq!(layout.cursor.unwrap().size, 28 + 20 + 64 * 64 * 4);
    assert_eq!(layout.chunk(0), Some(base + metas_size(&METAS) as usize));
    assert_eq!(layout.chunk(1), None);
}

#[test]
fn memfd_buffers_share_deduplicated_fds() {
    let mut harness = negotiated(None);
    harness.feed(&use_buffers(2, ALLOC, &METAS[..2])).unwrap();
    harness.take_events();

    let first = Plane {
        fd: FdToken(7),
        offset: 0,
        size: BUFFER_SIZE,
    };

    let second = Plane {
        offset: BUFFER_SIZE,
        ..first
    };

    let slots: [&[Plane]; 2] = [&[first], &[second]];
    harness
        .node
        .provide_buffers(&slots, &mut harness.outbox)
        .unwrap();
    let (_, n_fds, planes) = port_buffers(&harness.take_sent());

    let flags = (data_flag::READWRITE | data_flag::MAPPABLE) as i32;
    assert_eq!(n_fds, 1);
    assert_eq!(
        planes[0],
        (data_type::MEM_FD, 0, flags, 0, BUFFER_SIZE as i32)
    );
    assert_eq!(
        planes[1],
        (
            data_type::MEM_FD,
            0,
            flags,
            BUFFER_SIZE as i32,
            BUFFER_SIZE as i32
        )
    );
    assert_eq!(harness.outbox.fds, [FdToken(7)]);
}

fn assert_refused(harness: &mut Harness, res: i32) {
    let sent = harness.take_sent();

    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].header.opcode, core_method::ERROR);

    let mut error = sent[0].fields();
    error.next_int().unwrap();
    error.next_int().unwrap();
    assert_eq!(error.next_int(), Ok(res));
    assert!(harness.take_events().is_empty());
    assert!(!harness.node.is_failed());
}

#[test]
fn buffers_without_alloc_flag_fail_closed() {
    let mut harness = negotiated(None);
    let error = Error::State("buffers without alloc flag");

    assert_eq!(harness.feed(&use_buffers(2, 0, &METAS)), Err(error.clone()));
    assert!(harness.take_sent().is_empty(), "no Core Error reply");
    assert_eq!(harness.take_events(), [Event::Failed(error)]);
    assert!(harness.node.is_failed());
    assert!(harness.feed(&use_buffers(2, ALLOC, &METAS)).is_err());
}

#[test]
fn buffers_without_format_are_refused() {
    let mut harness = Harness::transported(&config());
    harness.add_mem(BUFFER_MEM, vec![0; 4096]);
    harness.take_events();
    harness.feed(&use_buffers(2, ALLOC, &METAS)).unwrap();
    assert_refused(&mut harness, -22);
}

#[test]
fn provide_buffers_checks_request() {
    let mut harness = negotiated(None);
    let slots: [&[Plane]; 1] = [&slot(1)];

    let result = harness.node.provide_buffers(&slots, &mut harness.outbox);
    assert!(matches!(result, Err(Error::State(_))));

    harness.feed(&use_buffers(2, ALLOC, &METAS)).unwrap();
    let result = harness.node.provide_buffers(&slots, &mut harness.outbox);
    assert!(matches!(result, Err(Error::Malformed(_))));
}

#[test]
fn metas_beyond_their_block_fail_closed() {
    let mut harness = negotiated(None);
    let huge = [(1, u32::MAX)];

    assert!(harness.feed(&use_buffers(1, ALLOC, &huge)).is_err());
}

#[test]
fn commands_keep_slots_and_resend_them_without_realloc() {
    let mut harness = negotiated(None);
    harness.feed(&use_buffers(4, ALLOC, &METAS)).unwrap();
    provide(&mut harness, &[10, 11, 12, 13]);
    harness.take_sent();
    harness.take_events();

    harness.feed(&command(node_command::START)).unwrap();
    harness.feed(&command(node_command::PAUSE)).unwrap();
    assert_eq!(harness.take_events(), [Event::Started, Event::Paused]);

    harness.feed(&command(node_command::SUSPEND)).unwrap();
    let suspended = [
        Event::BuffersCleared,
        Event::FormatCleared,
        Event::Suspended,
    ];
    assert_eq!(harness.take_events(), suspended);

    harness
        .feed(&format_message(VideoFormat::Bgrx, STREAM_SIZE, None))
        .unwrap();
    harness.take_sent();
    harness.take_events();
    harness.outbox.fds.clear();

    harness.feed(&use_buffers(4, ALLOC, &METAS)).unwrap();
    assert_eq!(
        harness.take_events(),
        [Event::BuffersReady { n_buffers: 4 }]
    );

    let (_, n_fds, _) = port_buffers(&harness.take_sent());
    let tokens: Vec<FdToken> = (10..14).map(FdToken).collect();
    assert_eq!(n_fds, 4);
    assert_eq!(harness.outbox.fds, tokens);

    // Fewer buffers reuse the first slots.
    harness.outbox.fds.clear();
    harness.feed(&use_buffers(0, ALLOC, &METAS)).unwrap();
    harness.feed(&use_buffers(2, ALLOC, &METAS)).unwrap();
    let events = [Event::BuffersCleared, Event::BuffersReady { n_buffers: 2 }];
    assert_eq!(harness.take_events(), events);
    assert_eq!(harness.outbox.fds, tokens[..2]);

    // A different memory kind needs new slots.
    harness.take_sent();
    harness
        .feed(&format_message(VideoFormat::Bgrx, STREAM_SIZE, Some(&[0])))
        .unwrap();
    harness.feed(&use_buffers(4, ALLOC, &METAS)).unwrap();
    let events = harness.take_events();
    let Some(Event::AllocateBuffers(request)) = events.last() else {
        panic!("expected a buffer request, got {events:?}");
    };

    assert_eq!(request.kind, MemoryKind::DmaBuf);
}

#[test]
fn buffers_past_their_block_fail_closed() {
    let mut harness = negotiated(None);
    let too_many = (128 * 1024 / metas_size(&METAS)) + 1;

    let result = harness.feed(&use_buffers(too_many, ALLOC, &METAS));
    assert!(matches!(result, Err(Error::OutOfBounds { .. })));
    assert!(harness.node.is_failed());
}
