//! The modes to try for a monitor that the hardware refuses beside the running ones:
//! lower refresh rates of the same size first, then smaller sizes. The monitors that
//! already run keep theirs.

use crate::plan::{hz, valid_mode};
use std::io;
use stilra_sys_display::drm::Mode;

#[cfg(test)]
mod tests;

/// Most modes tried. Each one asks the driver, and a refused monitor must not hold up the
/// others.
const MAX_RUNGS: usize = 16;

/// `drm_mode.h` `DRM_MODE_FLAG_INTERLACE`.
const INTERLACED: u32 = 1 << 4;

/// Refresh rates closer than this are the same rung: 59.94 Hz where 60 Hz is refused.
const SAME_RATE_HZ: f64 = 0.51;

/// A smaller picture is better than one that updates more slowly than this.
const SLOWEST_HZ: f64 = 29.5;

fn size(mode: &Mode) -> (u16, u16) {
    (mode.hdisplay, mode.vdisplay)
}

fn area(mode: &Mode) -> u32 {
    u32::from(mode.hdisplay) * u32::from(mode.vdisplay)
}

fn same_shape(first: &Mode, second: &Mode) -> bool {
    let cross = |width: u16, height: u16| i64::from(width) * i64::from(height);
    let expected = cross(first.hdisplay, second.vdisplay);
    let error = expected - cross(second.hdisplay, first.vdisplay);

    // 1366x768 passes for 16:9.
    error.abs() * 100 < expected
}

/// `wanted` and what to try after it, in order. Every step needs less bandwidth than the
/// one before.
pub fn ladder(modes: &[Mode], wanted: Mode) -> Vec<Mode> {
    let mut lower: Vec<Mode> = modes
        .iter()
        .filter(|mode| {
            valid_mode(mode)
                && mode.flags & INTERLACED == 0
                && mode.clock < wanted.clock
                && hz(mode) >= SLOWEST_HZ
        })
        .copied()
        .collect();
    let rank = |mode: &Mode| {
        let same_size = size(mode) == size(&wanted);
        (
            !same_size,
            !same_shape(mode, &wanted),
            std::cmp::Reverse(area(mode)),
            std::cmp::Reverse(mode.clock),
        )
    };
    // Equal modes are interchangeable: the driver's order decides between them.
    lower.sort_by_key(rank);

    let mut rungs = vec![wanted];

    for mode in lower {
        let last = rungs[rungs.len() - 1];

        if size(&mode) == size(&last) {
            // One rate is enough for a smaller size.
            if size(&mode) != size(&wanted) || hz(&last) - hz(&mode) < SAME_RATE_HZ {
                continue;
            }
        } else if area(&mode) >= area(&wanted) || mode.clock >= last.clock {
            continue;
        }

        rungs.push(mode);

        if rungs.len() == MAX_RUNGS {
            break;
        }
    }

    rungs
}

/// The first rung `test` accepts, and its place on the ladder.
///
/// Only a refusal of the configuration moves on to the next rung. Anything else, such as a
/// display lost to another console, ends the search with that error.
pub fn climb_down(
    rungs: &[Mode],
    mut test: impl FnMut(&Mode) -> io::Result<()>,
) -> io::Result<(usize, Mode)> {
    let mut refusal = io::Error::from(io::ErrorKind::InvalidInput);

    for (index, mode) in rungs.iter().enumerate() {
        match test(mode) {
            Ok(()) => return Ok((index, *mode)),
            Err(error) if refuses_configuration(&error) => refusal = error,
            Err(error) => return Err(error),
        }
    }

    Err(refusal)
}

/// Drivers report what the hardware cannot do as `EINVAL`, `ENOSPC` (link bandwidth, DP
/// tunnels) or `ERANGE` (clocks, scaling).
pub fn refuses_configuration(error: &io::Error) -> bool {
    const EINVAL: i32 = 22;
    const ENOSPC: i32 = 28;
    const ERANGE: i32 = 34;

    matches!(error.raw_os_error(), Some(EINVAL | ENOSPC | ERANGE))
}
