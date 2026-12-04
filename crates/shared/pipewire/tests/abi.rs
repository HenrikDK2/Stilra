//! Pins the shared-memory ABI to values measured with `offsetof`/`sizeof`
//! on x86_64 against the PipeWire 1.6.11 tarball headers
//! `src/pipewire/private.h`, `spa/include/spa/node/io.h` and
//! `spa/include/spa/buffer/{meta,buffer}.h`.

use shared_pipewire::abi::{self, activation, chunk, clock, io_buffers, meta, position};

#[test]
fn struct_sizes_match_measured_values() {
    // src/pipewire/private.h
    assert_eq!(activation::SIZE, 2312);
    assert_eq!(activation::STATE_SIZE, 12);

    // spa/include/spa/node/io.h
    assert_eq!(position::SIZE, 1688);
    assert_eq!(io_buffers::SIZE, 8);
    assert_eq!(clock::SIZE, 160);
    assert_eq!(position::SEGMENT_SIZE, 184);

    // spa/include/spa/buffer/meta.h, buffer.h
    assert_eq!(meta::HEADER_SIZE, 32);
    assert_eq!(meta::REGION_SIZE, 16);
    assert_eq!(meta::CURSOR_SIZE, 28);
    assert_eq!(meta::BITMAP_SIZE, 20);
    assert_eq!(chunk::SIZE, 16);

    assert_eq!(abi::NODE_ACTIVATION_VERSION, 1);
}

#[test]
fn activation_offsets_match_measured_values() {
    // src/pipewire/private.h: struct pw_node_activation
    let measured = [
        (activation::STATUS, 0),
        (activation::STATE, 8),
        (activation::SIGNAL_TIME, 32),
        (activation::AWAKE_TIME, 40),
        (activation::FINISH_TIME, 48),
        (activation::PREV_SIGNAL_TIME, 56),
        (activation::REPOSITION, 64),
        (activation::SEGMENT, 248),
        (activation::SEGMENT_OWNER, 432),
        (activation::PREV_AWAKE_TIME, 496),
        (activation::PADDING, 512),
        (activation::CLIENT_VERSION, 540),
        (activation::SERVER_VERSION, 544),
        (activation::ACTIVE_DRIVER_ID, 548),
        (activation::DRIVER_ID, 552),
        (activation::FLAGS, 556),
        (activation::POSITION, 560),
        (activation::SYNC_TIMEOUT, 2248),
        (activation::XRUN_COUNT, 2276),
        (activation::COMMAND, 2304),
        (activation::REPOSITION_OWNER, 2308),
    ];

    for (constant, offset) in measured {
        assert_eq!(constant, offset);
    }

    // struct pw_node_activation_state: status, required, pending.
    assert_eq!(activation::STATE0_STATUS, 8);
    assert_eq!(activation::STATE0_REQUIRED, 12);
    assert_eq!(activation::STATE0_PENDING, 16);
}

#[test]
fn activation_derived_offsets_follow_field_types() {
    // prev_finish_time follows the u64 prev_awake_time.
    assert_eq!(
        activation::PREV_FINISH_TIME,
        activation::PREV_AWAKE_TIME + 8
    );
    assert_eq!(activation::PADDING, activation::PREV_FINISH_TIME + 8);

    // padding[7] (u32) ends at client_version.
    assert_eq!(activation::CLIENT_VERSION, activation::PADDING + 7 * 4);

    // sync_timeout, sync_left (u64), cpu_load[3] (f32), xrun_count.
    assert_eq!(activation::SYNC_LEFT, activation::SYNC_TIMEOUT + 8);
    assert_eq!(activation::CPU_LOAD, activation::SYNC_LEFT + 8);
    assert_eq!(activation::XRUN_COUNT, activation::CPU_LOAD + 3 * 4);

    // xrun_time, xrun_delay, max_delay (u64, 8-aligned), command.
    assert_eq!(activation::XRUN_TIME, 2280);
    assert_eq!(activation::XRUN_DELAY, activation::XRUN_TIME + 8);
    assert_eq!(activation::MAX_DELAY, activation::XRUN_DELAY + 8);
    assert_eq!(activation::COMMAND, activation::MAX_DELAY + 8);
    assert_eq!(activation::SIZE, activation::REPOSITION_OWNER + 4);

    // The bitfield word sits between status and state[2].
    const { assert!(activation::STATUS < activation::BITS) };
    assert_eq!(activation::STATE, activation::BITS + 4);
    assert_eq!(
        activation::SIGNAL_TIME,
        activation::STATE + 2 * activation::STATE_SIZE
    );
}

#[test]
fn position_and_clock_offsets_match_measured_values() {
    // spa/include/spa/node/io.h: struct spa_io_position
    assert_eq!(position::CLOCK, 0);
    assert_eq!(position::VIDEO, 160);
    assert_eq!(position::OFFSET, 200);
    assert_eq!(position::STATE, 208);
    assert_eq!(position::N_SEGMENTS, 212);
    assert_eq!(position::SEGMENTS, 216);

    // struct spa_io_clock
    let measured = [
        (clock::FLAGS, 0),
        (clock::ID, 4),
        (clock::NAME, 8),
        (clock::NSEC, 72),
        (clock::RATE, 80),
        (clock::POSITION, 88),
        (clock::DURATION, 96),
        (clock::DELAY, 104),
        (clock::RATE_DIFF, 112),
        (clock::NEXT_NSEC, 120),
        (clock::TARGET_RATE, 128),
        (clock::TARGET_DURATION, 136),
        (clock::TARGET_SEQ, 144),
        (clock::CYCLE, 148),
        (clock::XRUN, 152),
    ];

    for (constant, offset) in measured {
        assert_eq!(constant, offset);
    }

    // struct spa_io_buffers
    assert_eq!(io_buffers::STATUS, 0);
    assert_eq!(io_buffers::BUFFER_ID, 4);
}

#[test]
fn nested_structs_fit_their_containers() {
    const { assert!(activation::POSITION + position::SIZE <= activation::SIZE) };
    assert_eq!(
        activation::POSITION + position::SIZE,
        activation::SYNC_TIMEOUT
    );
    const { assert!(position::CLOCK + clock::SIZE <= position::VIDEO) };
    assert_eq!(clock::NAME + clock::NAME_SIZE, clock::NSEC);
    const { assert!(clock::XRUN + 8 <= clock::SIZE) };

    // 16 segments of spa_io_segment fill the rest of spa_io_position.
    assert_eq!(
        position::SEGMENTS + 8 * position::SEGMENT_SIZE,
        position::SIZE
    );
    assert_eq!(
        activation::SEGMENT - activation::REPOSITION,
        position::SEGMENT_SIZE
    );
}

#[test]
fn field_orders_are_monotonic() {
    let activation_fields = [
        activation::STATUS,
        activation::BITS,
        activation::STATE,
        activation::SIGNAL_TIME,
        activation::AWAKE_TIME,
        activation::FINISH_TIME,
        activation::PREV_SIGNAL_TIME,
        activation::REPOSITION,
        activation::SEGMENT,
        activation::SEGMENT_OWNER,
        activation::PREV_AWAKE_TIME,
        activation::PREV_FINISH_TIME,
        activation::PADDING,
        activation::CLIENT_VERSION,
        activation::SERVER_VERSION,
        activation::ACTIVE_DRIVER_ID,
        activation::DRIVER_ID,
        activation::FLAGS,
        activation::POSITION,
        activation::SYNC_TIMEOUT,
        activation::SYNC_LEFT,
        activation::CPU_LOAD,
        activation::XRUN_COUNT,
        activation::XRUN_TIME,
        activation::XRUN_DELAY,
        activation::MAX_DELAY,
        activation::COMMAND,
        activation::REPOSITION_OWNER,
        activation::SIZE,
    ];

    assert!(activation_fields.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn meta_offsets_match_measured_values() {
    // spa/include/spa/buffer/meta.h
    assert_eq!(meta::HEADER_FLAGS, 0);
    assert_eq!(meta::HEADER_OFFSET, 4);
    assert_eq!(meta::HEADER_PTS, 8);
    assert_eq!(meta::HEADER_DTS_OFFSET, 16);
    assert_eq!(meta::HEADER_SEQ, 24);
    assert_eq!(meta::CURSOR_ID, 0);
    assert_eq!(meta::CURSOR_FLAGS, 4);
    assert_eq!(meta::CURSOR_POSITION, 8);
    assert_eq!(meta::CURSOR_HOTSPOT, 16);
    assert_eq!(meta::CURSOR_BITMAP_OFFSET, 24);
    assert_eq!(meta::BITMAP_FORMAT, 0);
    assert_eq!(meta::BITMAP_SIZE_FIELD, 4);
    assert_eq!(meta::BITMAP_STRIDE, 12);
    assert_eq!(meta::BITMAP_OFFSET, 16);

    // spa/include/spa/buffer/buffer.h: struct spa_chunk
    assert_eq!(chunk::OFFSET, 0);
    assert_eq!(chunk::BYTES, 4);
    assert_eq!(chunk::STRIDE, 8);
    assert_eq!(chunk::FLAGS, 12);
}
