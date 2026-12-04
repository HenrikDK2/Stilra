//! Port params announced at creation and on format list changes, and
//! refused formats.

mod client_node_support;

use client_node_support::*;
use shared_pipewire::node::{DRM_FORMAT_MOD_LINEAR, VideoFormat};
use shared_pipewire::pod::ids::{format, media_subtype, media_type, param, param_info, prop_flag};
use shared_pipewire::pod::{ChoiceKind, Fraction, Rectangle};
use shared_pipewire::protocol::opcode::core_method;

const OTHER_MODIFIER: u64 = MODIFIERS[1];

fn creation_messages() -> Vec<Sent> {
    let mut harness = Harness::connect(&config());
    harness.feed(&core_info("1.6.11")).unwrap();
    harness.feed(&factory_global("6")).unwrap();
    harness.take_sent();
    harness.feed(&done(HANDSHAKE_DONE_SEQ)).unwrap();

    harness.take_sent()
}

#[test]
fn creation_announces_dmabuf_then_memfd_enum_formats() {
    let sent = creation_messages();
    let (params, infos) = port_update(&sent);
    assert_eq!(param_kinds(&params), ["dmabuf", "memfd", "io"]);

    let dmabuf = &params[0];
    assert_eq!(
        value(dmabuf, format::MEDIA_TYPE).as_id(),
        Ok(media_type::VIDEO)
    );
    assert_eq!(
        value(dmabuf, format::MEDIA_SUBTYPE).as_id(),
        Ok(media_subtype::RAW)
    );

    let opaque = VideoFormat::Bgrx.spa_id();
    let alpha = VideoFormat::Bgra.spa_id();
    assert_eq!(
        id_choice(value(dmabuf, format::VIDEO_FORMAT)),
        (ChoiceKind::Enum, vec![opaque, opaque, alpha])
    );

    let modifier = dmabuf.find(format::VIDEO_MODIFIER).unwrap();
    assert_eq!(
        modifier.flags,
        prop_flag::MANDATORY | prop_flag::DONT_FIXATE
    );
    assert_eq!(
        long_choice(modifier.value),
        [DRM_FORMAT_MOD_LINEAR, DRM_FORMAT_MOD_LINEAR, OTHER_MODIFIER]
    );

    let size = value(dmabuf, format::VIDEO_SIZE).as_choice().unwrap();
    let sizes: Vec<Rectangle> = size
        .values()
        .map(|pod| pod.as_rectangle().unwrap())
        .collect();
    let one = Rectangle {
        width: 1,
        height: 1,
    };

    assert_eq!(size.kind(), ChoiceKind::Range);
    assert_eq!(sizes, [MAX_SIZE, one, MAX_SIZE]);
    assert_eq!(
        value(dmabuf, format::VIDEO_FRAMERATE).as_fraction(),
        Ok(Fraction { num: 0, denom: 1 })
    );

    let rates = value(dmabuf, format::VIDEO_MAX_FRAMERATE)
        .as_choice()
        .unwrap();
    let rates: Vec<u32> = rates
        .values()
        .map(|pod| pod.as_fraction().unwrap().num)
        .collect();
    assert_eq!(rates, [60, 1, 60]);
    assert!(params[1].find(format::VIDEO_MODIFIER).is_none());

    assert_ne!(info_flags(&infos, param::ENUM_FORMAT) & param_info::READ, 0);
    assert_eq!(info_flags(&infos, param::BUFFERS) & param_info::READ, 0);
    assert_ne!(info_flags(&infos, param::FORMAT) & param_info::WRITE, 0);
}

#[test]
fn memfd_only_config_announces_one_enum_format() {
    let mut harness = Harness::created(&memfd_config());
    harness.feed(&port_format(None)).unwrap();

    let sent = harness.take_sent();
    assert_eq!(param_kinds(&port_update(&sent).0), ["memfd", "io"]);
}

/// Unsupported formats get a Core Error reply; the node stays usable.
#[test]
fn unsupported_formats_are_refused() {
    let too_large = Rectangle {
        width: 4096,
        height: 720,
    };

    let cases: [(VideoFormat, Rectangle, Option<&[i64]>); 4] = [
        (VideoFormat::Rgba, STREAM_SIZE, None),
        (VideoFormat::Bgrx, too_large, None),
        (VideoFormat::Bgrx, STREAM_SIZE, Some(&[7])),
        (VideoFormat::Bgrx, STREAM_SIZE, Some(&[7, 7, 9])),
    ];

    for (video, size, modifiers) in cases {
        let mut harness = Harness::created(&config());
        harness
            .feed(&format_message(video, size, modifiers))
            .unwrap();

        let sent = harness.take_sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].header.opcode, core_method::ERROR);

        let mut error = sent[0].fields();
        assert_eq!(error.next_int(), Ok(NODE_ID as i32));
        assert_eq!(error.next_int(), Ok(7));
        assert_eq!(error.next_int(), Ok(-22));
        assert!(harness.take_events().is_empty());
        assert!(!harness.node.is_failed());
    }
}

#[test]
fn set_formats_reannounces() {
    let mut harness = Harness::created(&config());
    let formats = [VideoFormat::Rgbx];

    harness
        .node
        .set_formats(&formats, &[], &mut harness.outbox)
        .unwrap();
    let sent = harness.take_sent();
    let (params, _) = port_update(&sent);

    assert_eq!(param_kinds(&params), ["memfd", "io"]);
    assert_eq!(
        value(&params[0], format::VIDEO_FORMAT).as_id(),
        Ok(VideoFormat::Rgbx.spa_id())
    );
}
