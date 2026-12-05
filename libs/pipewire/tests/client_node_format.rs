//! Format negotiation and two-step DmaBuf modifier fixation.

mod client_node_support;

use client_node_support::*;
use stilra_pipewire::Error;
use stilra_pipewire::abi::meta;
use stilra_pipewire::node::{
    DRM_FORMAT_MOD_LINEAR, Event, MemoryKind, NegotiatedFormat, VideoFormat,
};

use stilra_pipewire::pod::ids::{buffers, format, node_command, param, param_info, prop_flag};
use stilra_pipewire::pod::{ChoiceKind, Fraction};

const OTHER_MODIFIER: u64 = MODIFIERS[1];

fn dmabuf_format(modifier: u64) -> NegotiatedFormat {
    NegotiatedFormat {
        format: VideoFormat::Bgrx,
        size: STREAM_SIZE,
        framerate: Fraction { num: 0, denom: 1 },
        max_framerate: Fraction { num: 60, denom: 1 },
        modifier: Some(modifier),
    }
}

#[test]
fn two_step_modifier_fixation_then_buffers_params() {
    let mut harness = Harness::created(&config());
    let open = [OTHER_MODIFIER as i64, OTHER_MODIFIER as i64, 0];

    let sent = negotiate(&mut harness, Some(&open));
    let chosen = Event::ModifierChosen {
        format: VideoFormat::Bgrx,
        size: STREAM_SIZE,
        modifier: DRM_FORMAT_MOD_LINEAR,
    };

    assert_eq!(harness.take_events(), [chosen]);

    let (params, fixating_infos) = port_update(&sent);
    assert_eq!(
        param_kinds(&params),
        ["fixed-dmabuf", "dmabuf", "memfd", "io"]
    );
    assert_eq!(
        value(&params[0], format::VIDEO_FORMAT).as_id(),
        Ok(VideoFormat::Bgrx.spa_id())
    );

    let fixed = params[0].find(format::VIDEO_MODIFIER).unwrap();
    assert_eq!(fixed.flags, prop_flag::MANDATORY);
    assert_eq!(fixed.value.as_long(), Ok(0));

    let sent = negotiate(&mut harness, Some(&[0]));
    let negotiated = dmabuf_format(DRM_FORMAT_MOD_LINEAR);
    assert_eq!(harness.take_events(), [Event::FormatNegotiated(negotiated)]);
    assert_eq!(harness.node.negotiated_format(), Some(negotiated));

    // The fixated pod stays first: EnumFormat keeps its content and
    // serial, so the daemon does not renegotiate the link.
    let (params, infos) = port_update(&sent);
    assert_eq!(
        param_kinds(&params),
        [
            "fixed-dmabuf",
            "dmabuf",
            "memfd",
            "format",
            "buffers",
            "meta",
            "meta",
            "meta",
            "meta",
            "io"
        ]
    );
    assert_eq!(
        info_flags(&infos, param::ENUM_FORMAT),
        info_flags(&fixating_infos, param::ENUM_FORMAT)
    );
    assert_ne!(info_flags(&infos, param::BUFFERS) & param_info::READ, 0);
    assert_ne!(info_flags(&infos, param::META) & param_info::READ, 0);
    assert_ne!(info_flags(&infos, param::FORMAT) & param_info::READ, 0);

    let buffers_param = &params[4];
    let data_type = value(buffers_param, buffers::DATA_TYPE)
        .as_choice()
        .unwrap();
    assert_eq!(data_type.kind(), ChoiceKind::Flags);
    assert_eq!(data_type.values().next().unwrap().as_int(), Ok(1 << 3));
    assert_eq!(value(buffers_param, buffers::BLOCKS).as_int(), Ok(1));
    assert_eq!(
        value(buffers_param, buffers::SIZE).as_int(),
        Ok(1920 * 4 * 1080)
    );
    assert_eq!(value(buffers_param, buffers::STRIDE).as_int(), Ok(1920 * 4));

    let counts = value(buffers_param, buffers::BUFFERS).as_choice().unwrap();
    let counts: Vec<i32> = counts.values().map(|pod| pod.as_int().unwrap()).collect();
    assert_eq!(counts, [4, 2, 8]);

    let meta_types: Vec<u32> = params[5..9]
        .iter()
        .map(|object| {
            value(object, stilra_pipewire::pod::ids::meta::TYPE)
                .as_id()
                .unwrap()
        })
        .collect();
    assert_eq!(
        meta_types,
        [
            meta::HEADER,
            meta::VIDEO_CROP,
            meta::VIDEO_DAMAGE,
            meta::CURSOR
        ]
    );
}

#[test]
fn memfd_format_negotiates_memfd_buffers() {
    let mut harness = Harness::created(&config());
    let sent = negotiate(&mut harness, None);

    let events = harness.take_events();
    let [Event::FormatNegotiated(negotiated)] = events.as_slice() else {
        panic!("unexpected events {events:?}");
    };

    assert_eq!(negotiated.memory_kind(), MemoryKind::MemFd);

    let (params, _) = port_update(&sent);
    let data_type = value(&params[3], buffers::DATA_TYPE).as_choice().unwrap();
    assert_eq!(data_type.values().next().unwrap().as_int(), Ok(1 << 2));
}

#[test]
fn modifier_failure_drops_modifier_and_reannounces() {
    let mut harness = Harness::created(&config());
    negotiate(&mut harness, Some(&[0]));
    harness.take_events();

    harness.node.modifier_failed(&mut harness.outbox).unwrap();
    assert_eq!(harness.take_events(), [Event::FormatCleared]);

    let sent = harness.take_sent();
    let (params, _) = port_update(&sent);
    assert_eq!(param_kinds(&params), ["dmabuf", "memfd", "io"]);
    assert_eq!(
        params[0]
            .find(format::VIDEO_MODIFIER)
            .unwrap()
            .value
            .as_choice()
            .unwrap()
            .values()
            .len(),
        2
    );

    assert!(matches!(
        harness.node.modifier_failed(&mut harness.outbox),
        Err(Error::State(_))
    ));

    negotiate(&mut harness, Some(&[OTHER_MODIFIER as i64]));
    harness.node.modifier_failed(&mut harness.outbox).unwrap();

    let sent = harness.take_sent();
    assert_eq!(param_kinds(&port_update(&sent).0), ["memfd", "io"]);
}

#[test]
fn cleared_format_returns_to_unnegotiated() {
    let mut harness = Harness::created(&config());
    negotiate(&mut harness, None);
    harness.take_events();

    harness.feed(&port_format(None)).unwrap();
    assert_eq!(harness.take_events(), [Event::FormatCleared]);
    assert_eq!(harness.node.negotiated_format(), None);

    let sent = harness.take_sent();
    assert_eq!(
        param_kinds(&port_update(&sent).0),
        ["dmabuf", "memfd", "io"]
    );
}

/// A flipped EnumFormat serial makes the daemon renegotiate the link
/// (`port_param_changed` in `impl-link.c`), so only changed params flip.
#[test]
fn serials_flip_only_for_changed_params() {
    let mut harness = Harness::created(&config());
    let sent = negotiate(&mut harness, None);
    let (_, first) = port_update(&sent);

    let sent = negotiate(&mut harness, None);
    let (_, repeated) = port_update(&sent);
    assert_eq!(repeated, first, "same Format: no serial flips");

    harness.feed(&command(node_command::SUSPEND)).unwrap();
    let sent = harness.take_sent();
    let (_, suspended) = port_update(&sent);

    let enum_format = info_flags(&suspended, param::ENUM_FORMAT);
    assert_eq!(enum_format, info_flags(&first, param::ENUM_FORMAT));

    let serial_flipped =
        |id| (info_flags(&suspended, id) ^ info_flags(&first, id)) & param_info::SERIAL;
    assert_ne!(serial_flipped(param::FORMAT), 0);
    assert_ne!(serial_flipped(param::BUFFERS), 0);
    assert_ne!(serial_flipped(param::META), 0);
    assert_eq!(serial_flipped(param::IO), 0);
}

/// Every open-modifier Format must restart negotiation, even when the
/// chosen modifier is already announced first.
#[test]
fn repeated_fixation_flips_enum_format_serial() {
    let mut harness = Harness::created(&config());
    let open = [0, 0, OTHER_MODIFIER as i64];

    let sent = negotiate(&mut harness, Some(&open));
    let first = info_flags(&port_update(&sent).1, param::ENUM_FORMAT);

    let sent = negotiate(&mut harness, Some(&open));
    let second = info_flags(&port_update(&sent).1, param::ENUM_FORMAT);

    assert_ne!(first ^ second, 0);
}
