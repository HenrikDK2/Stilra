#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

fn mode(
    clock: u32,
    hdisplay: u16,
    htotal: u16,
    vdisplay: u16,
    vtotal: u16,
    preferred: bool,
) -> Mode {
    Mode {
        clock,
        hdisplay,
        hsync_start: hdisplay,
        hsync_end: hdisplay,
        htotal,
        hskew: 0,
        vdisplay,
        vsync_start: vdisplay,
        vsync_end: vdisplay,
        vtotal,
        vscan: 0,
        vrefresh: 0,
        flags: 0,
        mode_type: if preferred { 8 } else { 0 },
        name: [0; 32],
    }
}

#[test]
fn invalid_drm_modes_never_produce_nan_or_inf_and_are_skipped_by_select() {
    let zero_all = mode(0, 1920, 0, 1080, 0, true);
    let zero_htotal = mode(148_500, 1920, 0, 1080, 1125, true);
    let missing_vert_total = mode(148_500, 1920, 2200, 1080, 0, true);
    let zero_clock = mode(0, 1920, 2200, 1080, 1125, true);
    let zero_dim = mode(148_500, 0, 2200, 1080, 1125, true);
    let valid = mode(148_500, 1920, 2200, 1080, 1125, false);

    for bad in [
        zero_all,
        zero_htotal,
        missing_vert_total,
        zero_clock,
        zero_dim,
    ] {
        let rate = hz(&bad);
        assert!(rate.is_finite() && rate == 0.0, "unexpected hz={rate}");
    }

    assert!(
        select(
            &[
                zero_all,
                zero_htotal,
                missing_vert_total,
                zero_clock,
                zero_dim
            ],
            None,
            None
        )
        .is_err()
    );

    let chosen = select(&[zero_all, zero_htotal, valid], None, None).unwrap();
    assert_eq!(chosen.clock, valid.clock);
    assert_eq!(chosen.htotal, valid.htotal);
    assert_eq!(chosen.vtotal, valid.vtotal);

    assert!(select(&[valid], None, Some("1920x1080@NaN")).is_err());
    assert!(select(&[valid], None, Some("1920x1080@inf")).is_err());
    assert!(select(&[valid], None, Some("1920x1080@0")).is_err());
    assert!(select(&[valid], None, Some("1920x1080@60")).is_ok());
}

#[test]
fn displayid_preference_filters_size_and_uses_the_first_matching_driver_timing() {
    let wrong_size = mode(74_250, 1280, 1650, 720, 750, true);
    let wrong_rate = mode(149_000, 1920, 2200, 1080, 1125, true);
    let first = mode(148_650, 1920, 2200, 1080, 1125, false);
    let exact = mode(148_500, 1920, 2200, 1080, 1125, false);
    let preferred = stilra_display::Mode {
        timing: stilra_display::Timing {
            width: 1920,
            height: 1080,
            hblank: 280,
            vblank: 45,
            clock_khz: 148_500,
            interlaced: false,
        },
        sources: vec![stilra_display::Source::DisplayId],
        preferred_by: vec![stilra_display::Source::DisplayId],
    };
    let caps = stilra_display::Capabilities {
        modes: vec![preferred],
        ..Default::default()
    };
    let selected = select(&[wrong_size, wrong_rate, first, exact], Some(&caps), None).unwrap();
    assert_eq!(selected.clock, first.clock);
}
