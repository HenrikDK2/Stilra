//! Connector signalling and state through toggles, fallback, gating and reload.
use super::*;

/// HDR static metadata block without luminance bytes: the EDID gives no peak or min.
const HDR_NO_LUMINANCE: [u8; 4] = [7 << 5 | 3, 0x06, 5, 0x01];

fn word(metadata: &[u8; 32], at: usize) -> u16 {
    u16::from_ne_bytes([metadata[at], metadata[at + 1]])
}

fn props_at(colorspace: u64, bpc: u64) -> Properties {
    let mut props = props();
    props.get_mut(drm::COLORSPACE).unwrap().value = colorspace;
    props.get_mut(drm::MAX_BPC).unwrap().value = bpc;

    props
}

fn plan_at(request: Request, props: &Properties) -> ConnectorPlan {
    plan(request, Some(&mut caps(Some(5))), props, &FORMATS)
}

/// A runtime toggle re-plans a connector this compositor already changed; the
/// restore values stay the ones seen at the first discover.
#[test]
fn toggles_keep_the_original_restore_values() {
    let first = plan_at(Request::On, &props_at(2, 6));
    let originals = first.restore_values();
    assert_eq!(originals, [(10, 0), (11, 2), (12, 6)]);

    let mut held = first;

    for (request, connector) in [
        (Request::Off, props_at(BT2020_RGB, 10)),
        (Request::On, props_at(0, 8)),
        (Request::Off, props_at(BT2020_RGB, 10)),
    ] {
        let mut next = plan_at(request, &connector);
        next.inherit_previous(&held);
        held = next;
    }

    assert_eq!(held.restore_values(), originals);
}

#[test]
fn sdr_fallback_clears_hdr_and_reports_the_reason() {
    let mut plan = plan_at(Request::Auto, &props());
    assert!(plan.hdr.is_some());

    plan.fall_back("modeset rejected: EINVAL".into());

    assert!(plan.hdr.is_none());
    assert_eq!(plan.fallback_reason(), Some("modeset rejected: EINVAL"));
    assert!(plan.describe().contains("modeset rejected: EINVAL"));
    assert!(plan.settings.iter().all(|p| p.value == p.sdr));
}

#[test]
fn auto_requires_the_bt2020_colorimetry_bit() {
    let hdr = [vec![7 << 5 | 6, 0x06, 5, 0x01, 0x60, 0x50, 0x20]].concat();
    let mut without = stilra_display::parse(&cta_edid(&hdr)).unwrap();
    let text = reason(Request::Auto, Some(&mut without), &props(), &FORMATS);
    assert_eq!(
        text,
        "HDR not used (auto): EDID lacks BT2020RGB colorimetry"
    );

    let mut other = [BT2020_BLOCK[0], 0x05, 0x01, 0].to_vec();
    other.extend(&hdr);
    let mut other = stilra_display::parse(&cta_edid(&other)).unwrap();
    assert!(reason(Request::Auto, Some(&mut other), &props(), &FORMATS).contains("BT2020RGB"));

    assert!(plan_at(Request::Auto, &props()).hdr.is_some());
}

#[test]
fn on_forces_pq_for_incapable_edids_with_a_warning() {
    let no_bit = cta_edid(&[7 << 5 | 6, 0x06, 5, 0x01, 0x60, 0x50, 0x20]);
    let sdr_only = [
        BT2020_BLOCK.to_vec(),
        vec![7 << 5 | 6, 0x06, 1, 0x01, 0x60, 0x50, 0x20],
    ];
    let sdr_only = cta_edid(&sdr_only.concat());
    let none = edid(None);

    for (bytes, needle) in [
        (no_bit, "BT2020RGB"),
        (sdr_only, "PQ"),
        (none, "no HDR EDID block"),
    ] {
        let mut caps = stilra_display::parse(&bytes).unwrap();
        let plan = plan(Request::On, Some(&mut caps), &props(), &FORMATS);
        let hdr = plan.hdr.as_ref().expect("hdr = yes forces PQ");
        assert_eq!(hdr.colorspace(), BT2020_RGB);
        assert_eq!(hdr.metadata[4], 2, "PQ EOTF");
        assert!(
            plan.warnings().iter().any(|w| w.contains(needle)),
            "{:?}",
            plan.warnings()
        );
    }

    assert!(plan_at(Request::On, &props()).warnings().is_empty());
}

/// The renderer assumes 1000 nits and 0.005 nits when the EDID has none; the
/// infoframe says the same instead of 0 = unknown.
#[test]
fn infoframe_and_renderer_share_peak_and_min_defaults() {
    let mut caps =
        stilra_display::parse(&cta_edid(&[BT2020_BLOCK, HDR_NO_LUMINANCE].concat())).unwrap();
    let plan = plan(Request::Auto, Some(&mut caps), &props(), &FORMATS);
    let hdr = plan.hdr.as_ref().unwrap();

    assert_eq!((hdr.peak, hdr.min), (Some(1000.), Some(0.005)));
    assert_eq!(
        (word(&hdr.metadata, 22), word(&hdr.metadata, 24)),
        (200, 50),
        "average without an EDID value: the effective white"
    );
    assert_eq!(word(&hdr.metadata, 26), 200, "MaxCLL");
}

#[test]
fn remembered_white_beats_the_edid_estimate_in_max_fall() {
    let content = Overrides {
        content_light_levels: true,
        ..Overrides::default()
    };

    let mut plan = ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps(Some(5))),
        &props(),
        &FORMATS,
        &content,
        50,
    );
    let hdr = plan.hdr.as_mut().unwrap();

    hdr.known_white(Some(176.));
    assert_eq!((hdr.white, hdr.white_source.as_str()), (176, "state"));
    assert_eq!(word(&hdr.metadata, 28), 88, "content MaxFALL = 176 x 50 %");

    hdr.known_white(Some(200.));
    assert_eq!(
        (hdr.white, hdr.white_source.as_str()),
        (176, "state"),
        "applies once"
    );

    let config = Overrides {
        reference_white_nits: Some(250.),
        ..Overrides::default()
    };

    let mut plan = ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps(Some(5))),
        &props(),
        &FORMATS,
        &config,
        100,
    );
    let hdr = plan.hdr.as_mut().unwrap();

    hdr.known_white(Some(200.));
    assert_eq!((hdr.white, hdr.white_source.as_str()), (250, "config"));
}

#[test]
fn max_fall_is_white_times_brightness() {
    let plan = ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps(Some(5))),
        &props(),
        &FORMATS,
        &Overrides::default(),
        50,
    );
    let hdr = plan.hdr.as_ref().unwrap();

    assert_eq!(hdr.white, 283);
    assert_eq!(word(&hdr.metadata, 28), 283, "average is static");

    let content = Overrides {
        content_light_levels: true,
        ..Overrides::default()
    };

    let plan = ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps(Some(5))),
        &props(),
        &FORMATS,
        &content,
        50,
    );
    let hdr = plan.hdr.as_ref().unwrap();

    assert_eq!(word(&hdr.metadata, 28), 141, "content planned blob");
    assert_eq!(
        word(&hdr.metadata_with_white(300).unwrap(), 28),
        150,
        "content recommit"
    );

    let unknown = Overrides {
        unknown_light_levels: true,
        ..Overrides::default()
    };

    let plan = ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps(Some(5))),
        &props(),
        &FORMATS,
        &unknown,
        50,
    );
    let blob = plan.hdr.unwrap().metadata_with_white(300).unwrap();
    assert_eq!((word(&blob, 26), word(&blob, 28)), (0, 0));
}

#[test]
fn reload_replans_hdr_peak_min_and_metadata() {
    let mut options = Options::default();
    let mut config = wm_settings::config::Config::default();
    options.configure("kms", &config).unwrap();
    let before = plan_at(Request::Auto, &props());
    assert_eq!(options.hdr_request("DP-1"), Request::Auto);

    config.named_outputs.push(wm_settings::config::NamedOutput {
        hdr: Some(wm_settings::config::HdrMode::Off),
        ..wm_settings::config::NamedOutput::new("DP-1")
    });
    config.peak_nits = Some(600.);
    config.color.metadata = wm_settings::config::HdrMetadata::None;
    config.color.brightness = 80;
    options.reload_hdr(&config);

    assert_eq!(options.hdr_request("DP-1"), Request::Off);
    assert_eq!(options.overrides.peak_nits, Some(600.));
    assert!(options.overrides.unknown_light_levels);
    assert_eq!(options.tuning.brightness, 80);

    let after = ConnectorPlan::new(
        Request::Auto,
        Some(&mut caps(Some(5))),
        &props(),
        &FORMATS,
        &options.overrides,
        80,
    );
    assert!(
        !before.same_signalling(&after),
        "changed peak or metadata re-plans"
    );
    assert!(before.same_signalling(&plan_at(Request::Auto, &props())));
}

#[test]
fn monitor_hdr_settings_follow_its_identity_and_reload_clears_only_changes() {
    use wm_settings::config::{HdrMode, NamedOutput};

    let mut options = Options::default();
    let mut config = wm_settings::config::Config::default();
    let display = "ACM HDR 999";
    let mut connector = NamedOutput::new("DP-1");
    connector.hdr = Some(HdrMode::Off);
    let mut monitor = NamedOutput::new(display);
    monitor.hdr = Some(HdrMode::On);
    config.named_outputs = vec![connector, monitor];

    options.hdr_flag = Some(false);
    options.configure("kms", &config).unwrap();
    assert_eq!(options.hdr_request_for("DP-1", display), Request::On);
    assert_eq!(options.hdr_request_for("DP-2", display), Request::On);
    assert_eq!(options.hdr_request_for("DP-1", "other"), Request::Off);

    options.note_monitor("DP-1", display);
    options.runtime_hdr.insert("DP-1".into(), HdrMode::Off);
    options.runtime_hdr.insert("DP-2".into(), HdrMode::On);
    config.named_outputs.push(NamedOutput::new("DP-2"));
    options.reload_hdr(&config);
    assert_eq!(options.hdr_mode("DP-1"), Some(HdrMode::Off));
    assert_eq!(options.hdr_mode("DP-2"), Some(HdrMode::On));

    config.named_outputs[1].hdr = Some(HdrMode::Auto);
    options.reload_hdr(&config);
    assert_eq!(options.hdr_mode("DP-1"), Some(HdrMode::Auto));
    assert_eq!(options.hdr_mode("DP-2"), Some(HdrMode::On));
    assert!(!options.runtime_hdr.contains_key("DP-1"));
}
