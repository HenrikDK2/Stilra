#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

/// A mode with 10 % blanking each way, so the pixel clock follows size and rate.
fn mode(width: u16, height: u16, rate: u32) -> Mode {
    let (htotal, vtotal) = (width + width / 10, height + height / 10);

    Mode {
        clock: u32::from(htotal) * u32::from(vtotal) * rate / 1000,
        hdisplay: width,
        htotal,
        vdisplay: height,
        vtotal,
        ..Mode::default()
    }
}

fn names(modes: &[Mode]) -> Vec<String> {
    modes
        .iter()
        .map(|mode| format!("{}x{}@{:.0}", mode.hdisplay, mode.vdisplay, hz(mode)))
        .collect()
}

fn refused(code: i32) -> io::Error {
    io::Error::from_raw_os_error(code)
}

#[test]
fn lower_rates_come_before_smaller_sizes() {
    let modes = [
        mode(3840, 2160, 144),
        mode(3840, 2160, 60),
        mode(3840, 2160, 120),
        mode(3840, 2160, 24),
        mode(2560, 1600, 60),
        mode(1920, 1080, 240),
        mode(1920, 1080, 60),
        mode(2560, 1440, 60),
        mode(1024, 768, 60),
    ];

    assert_eq!(
        names(&ladder(&modes, modes[0])),
        [
            "3840x2160@144",
            "3840x2160@120",
            "3840x2160@60",
            "2560x1440@60",
            "1920x1080@60",
            "1024x768@60",
        ]
    );
}

#[test]
fn a_smaller_size_uses_its_highest_rate_that_needs_less_than_the_refused_one() {
    let modes = [
        mode(2560, 1440, 60),
        mode(1920, 1080, 240),
        mode(1920, 1080, 100),
        mode(1920, 1080, 75),
        mode(1920, 1080, 60),
    ];

    assert_eq!(
        names(&ladder(&modes, modes[0])),
        ["2560x1440@60", "1920x1080@100"]
    );
}

#[test]
fn unusable_modes_and_twins_are_no_rungs() {
    let mut interlaced = mode(1920, 1080, 50);
    interlaced.flags = INTERLACED;
    let mut ntsc = mode(1920, 1080, 60);
    ntsc.clock = ntsc.clock * 1000 / 1001;
    let broken = Mode {
        htotal: 0,
        ..mode(1280, 720, 60)
    };
    let wanted = mode(1920, 1080, 60);

    assert_eq!(ladder(&[interlaced, ntsc, broken], wanted).len(), 1);
    assert_eq!(
        ladder(&[], wanted).len(),
        1,
        "the wanted mode always counts"
    );
}

#[test]
fn a_long_mode_list_is_cut() {
    let modes: Vec<Mode> = (30..240).map(|rate| mode(1920, 1080, rate)).collect();
    assert_eq!(ladder(&modes, modes[209]).len(), MAX_RUNGS);
}

#[test]
fn the_search_stops_at_the_first_mode_the_driver_accepts() {
    let modes = [
        mode(3840, 2160, 60),
        mode(2560, 1440, 60),
        mode(1920, 1080, 60),
    ];
    let mut asked = 0;
    let (rung, chosen) = climb_down(&modes, |mode| {
        asked += 1;
        if mode.hdisplay > 2560 {
            Err(refused(28))
        } else {
            Ok(())
        }
    })
    .unwrap();

    assert_eq!((rung, chosen.hdisplay, asked), (1, 2560, 2));
}

#[test]
fn a_lost_display_ends_the_search_and_a_hopeless_one_reports_the_refusal() {
    let modes = [mode(3840, 2160, 60), mode(2560, 1440, 60)];
    let mut asked = 0;
    let error = climb_down(&modes, |_| {
        asked += 1;
        Err(refused(13))
    })
    .unwrap_err();
    assert_eq!((error.raw_os_error(), asked), (Some(13), 1));

    let error = climb_down(&modes, |_| Err(refused(22))).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(22));
}
