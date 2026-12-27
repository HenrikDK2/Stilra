//! Icon geometry on a `DESIGN_SIZE` x `DESIGN_SIZE` grid. The outline and dim
//! paths are stroked, the solid path is filled; `Icon::paint` scales all three.

use super::DESIGN_SIZE;
use super::IconKind::{self, *};
use crate::Path;

mod chevron;
mod editing;
mod interface;
mod menus;
mod vpn;
mod zerotier;

/// Diagonal slash drawn over an icon to mark its "off" state.
const SLASH: [(f32, f32); 2] = [(3., 3.), (21., 21.)];

/// Center of the design grid, used by radially symmetric icons.
const CENTER: f32 = DESIGN_SIZE / 2.;

/// Open polyline through `points`, starting a new subpath at the first point.
fn polyline(path: &mut Path, points: &[(f32, f32)]) {
    path.move_to(points[0].0, points[0].1);

    for &(x, y) in &points[1..] {
        path.line_to(x, y);
    }
}

/// Rectangle with the same corner radius on all four corners.
fn rounded_rect(path: &mut Path, x: f32, y: f32, width: f32, height: f32, radius: f32) {
    path.rounded_rect(x, y, width, height, [radius; 4]);
}

/// Append the geometry of `kind` to the outline, solid, and dim paths.
pub(super) fn build(kind: IconKind, outline: &mut Path, solid: &mut Path, dim: &mut Path) {
    match kind {
        Pointer | Crop | Rectangle | Ellipse | ArrowUpRight | Pen | Highlighter | Text
        | Droplet | Pixelate | Undo | Redo | Save => editing::build(kind, outline),
        Wifi(level) => wifi(level, outline, solid, dim),
        WifiOff => {
            wifi(0, outline, solid, dim);
            polyline(outline, &SLASH);
        }
        Ethernet => ethernet(outline),
        EthernetOff => {
            ethernet(outline);
            polyline(outline, &SLASH);
        }
        Vpn | VpnOff | VpnConnecting => vpn::build(kind, outline, dim),
        ZeroTier => zerotier::build(solid),
        Bluetooth => bluetooth(outline),
        VolumeMute => {
            speaker_cone(outline);
            mute_cross(outline);
        }
        VolumeLow => {
            speaker_cone(outline);
            near_sound_wave(outline);
        }
        VolumeHigh => {
            speaker_cone(outline);
            near_sound_wave(outline);
            far_sound_wave(outline);
        }
        Brightness => {
            outline.circle(CENTER, CENTER, 3.6);
            rays(outline, 7.2);
        }
        Gear => {
            outline.circle(CENTER, CENTER, 5.8);
            outline.circle(CENTER, CENTER, 2.2);
            rays(outline, 6.);
        }
        Bell => bell(outline),
        Battery { level, charging } => battery(outline, solid, level, charging),
        BatteryExternal { level, .. } => battery(outline, solid, level, false),
        Activity => interface::activity(outline),
        Clock => interface::clock(outline),
        Processor => interface::processor(outline),
        Memory => interface::memory(outline),
        Lock | LockOpen => interface::lock(outline, kind == LockOpen),
        Plug => interface::plug(outline),
        Power => power(outline),
        ChevronLeft => polyline(outline, &[(14.5, 6.5), (9., 12.), (14.5, 17.5)]),
        ChevronRight => polyline(outline, &[(9.5, 6.5), (15., 12.), (9.5, 17.5)]),
        ChevronDown => polyline(outline, &[(6.5, 9.5), (12., 15.), (17.5, 9.5)]),
        ChevronUp => polyline(outline, &[(6.5, 14.5), (12., 9.), (17.5, 14.5)]),
        ChevronTurn(degrees) => chevron::draw(outline, degrees),
        Play => play_triangle(solid, 6., 17.),
        Previous => {
            play_triangle(solid, 18., 8.);
            vertical_bar(outline, 5.);
        }
        Next => {
            play_triangle(solid, 6., 17.);
            vertical_bar(outline, 19.);
        }
        Pause => pause(solid),
        Moon => moon(outline),
        DoNotDisturb => do_not_disturb(outline),
        Headphones => headphones(outline),
        Speaker => speaker(outline, solid),
        GridLauncher => interface::grid_launcher(solid),
        Tile => tile(outline),
        Floating => floating(outline),
        Expand => corner_arrows(outline, 19.5),
        Collapse => corner_arrows(outline, 14.),
        Check => polyline(outline, &[(5.5, 12.5), (9.7, 16.7), (18.5, 7.7)]),
        Plus => plus(outline),
        Microphone => microphone(outline),
        MicrophoneOff => {
            microphone(outline);
            polyline(outline, &SLASH);
        }
        Logout => logout(outline),
        Restart => restart(outline),
        File => interface::page(outline, |_| {}),
        Executable => interface::page(outline, interface::executable_mark),
        ArchiveFile => interface::page(outline, interface::archive_mark),
        VideoFile => interface::page(outline, interface::video_mark),
        AudioFile => interface::page(outline, interface::audio_mark),
        ImageFile => interface::page(outline, interface::image_mark),
        TextFile => interface::page(outline, interface::text_mark),
        Home | Folder | Download | Picture | Trash | Drive | Phone | UsbDrive | Camera | Search
        | List | Minus | Close | Eject | Monitor => interface::build(kind, outline),
        Archive | Bookmark | Clipboard | Copy | Cut | Edit | Keyboard | NewFolder | NewWindow
        | Pin | Properties | Run | Sort | Terminal | Window | WindowMinimize => {
            menus::build(kind, outline)
        }
    }
}

/// Capsule on a cradle with a stand.
fn microphone(outline: &mut Path) {
    rounded_rect(outline, 9., 3., 6., 11., 3.);

    // Cradle around the capsule.
    outline.move_to(6., 11.);
    outline.cubic_to(6., 19., 18., 19., 18., 11.);

    polyline(outline, &[(12., 17.), (12., 21.)]);
}

/// Open door frame with an arrow leaving it.
fn logout(outline: &mut Path) {
    polyline(outline, &[(10., 4.), (5., 4.), (5., 20.), (10., 20.)]);
    polyline(outline, &[(9., 12.), (20., 12.)]);
    polyline(outline, &[(16., 8.), (20., 12.), (16., 16.)]);
}

/// Three quarters of a circle that ends in an arrowhead.
fn restart(outline: &mut Path) {
    outline.move_to(19.5, 12.);
    outline.cubic_to(19.5, 16.14, 16.14, 19.5, 12., 19.5);
    outline.cubic_to(7.86, 19.5, 4.5, 16.14, 4.5, 12.);
    outline.cubic_to(4.5, 7.86, 7.86, 4.5, 12., 4.5);
    outline.cubic_to(14., 4.5, 15.9, 5.3, 17.3, 6.7);

    polyline(outline, &[(17.8, 3.2), (17.3, 6.7), (13.8, 6.3)]);
}

/// Three arcs above a dot. The lowest `level` arcs go to the outline, the
/// rest to the dim path.
fn wifi(level: u8, outline: &mut Path, solid: &mut Path, dim: &mut Path) {
    let arcs = [(8.7, 16., 13.4), (5.6, 12.6, 7.6), (2.6, 9.2, 2.)];

    for (index, (start_x, start_y, peak_y)) in arcs.into_iter().enumerate() {
        let path = if index < level as usize {
            &mut *outline
        } else {
            &mut *dim
        };

        path.move_to(start_x, start_y);
        path.quad_to(CENTER, peak_y, DESIGN_SIZE - start_x, start_y);
    }

    solid.circle(CENTER, 19.4, 1.1);
}

/// Three connected boxes: one on top, two below.
fn ethernet(outline: &mut Path) {
    for (x, y) in [(9., 3.5), (3.5, 15.5), (14.5, 15.5)] {
        rounded_rect(outline, x, y, 6., 5., 1.3);
    }

    polyline(outline, &[(12., 8.5), (12., 12.)]);
    polyline(
        outline,
        &[(6.5, 15.5), (6.5, 12.), (17.5, 12.), (17.5, 15.5)],
    );
}

fn bluetooth(outline: &mut Path) {
    polyline(
        outline,
        &[
            (7., 7.5),
            (17., 16.5),
            (12., 21.),
            (12., 3.),
            (17., 7.5),
            (7., 16.5),
        ],
    );
}

/// Closed loudspeaker body shared by the volume icons.
fn speaker_cone(outline: &mut Path) {
    polyline(
        outline,
        &[
            (4., 9.5),
            (7.4, 9.5),
            (12., 5.8),
            (12., 18.2),
            (7.4, 14.5),
            (4., 14.5),
        ],
    );
    outline.close();
}

fn mute_cross(outline: &mut Path) {
    polyline(outline, &[(16., 10.), (20., 14.)]);
    polyline(outline, &[(16., 14.), (20., 10.)]);
}

fn near_sound_wave(outline: &mut Path) {
    outline.move_to(15.6, 9.2);
    outline.quad_to(18., 12., 15.6, 14.8);
}

fn far_sound_wave(outline: &mut Path) {
    outline.move_to(18.2, 6.6);
    outline.quad_to(23., 12., 18.2, 17.4);
}

/// Eight rays from `inner_radius` out to a fixed outer radius, every 45 degrees.
fn rays(outline: &mut Path, inner_radius: f32) {
    let outer_radius = 9.;

    for index in 0..8 {
        let (dy, dx) = (index as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let inner = (CENTER + dx * inner_radius, CENTER + dy * inner_radius);
        let outer = (CENTER + dx * outer_radius, CENTER + dy * outer_radius);
        polyline(outline, &[inner, outer]);
    }
}

fn bell(outline: &mut Path) {
    outline.move_to(6.2, 16.5);
    outline.line_to(6.2, 11.);
    outline.cubic_to(6.2, 3.3, 17.8, 3.3, 17.8, 11.);

    for (x, y) in [(17.8, 16.5), (19.4, 18.5), (4.6, 18.5)] {
        outline.line_to(x, y);
    }

    outline.close();

    // Clapper below the bell.
    outline.move_to(10., 20.5);
    outline.quad_to(12., 23., 14., 20.5);
}

/// Battery body with a filled charge bar; `level` is a percentage clamped to 100.
fn battery(outline: &mut Path, solid: &mut Path, level: u8, charging: bool) {
    let full_bar_width = 12.;

    rounded_rect(outline, 2.8, 7.5, 16.4, 9., 2.4);
    polyline(outline, &[(21.6, 10.6), (21.6, 13.4)]);

    let bar_width = full_bar_width * level.min(100) as f32 / 100.;
    rounded_rect(solid, 5., 9.7, bar_width, 4.6, 1.);

    if charging {
        // Extend the bolt above and below the charge bar.
        polyline(outline, &[(13., 4.5), (9., 11.5), (14., 11.5), (10., 19.5)]);
    }
}

fn power(outline: &mut Path) {
    polyline(outline, &[(12., 3.5), (12., 11.5)]);

    outline.move_to(7.2, 6.6);
    outline.cubic_to(-1., 15., 11., 26., 18., 17.);
    outline.quad_to(22., 11., 16.8, 6.6);
}

/// Filled triangle with its flat side at `base_x` and its point at `tip_x`.
fn play_triangle(solid: &mut Path, base_x: f32, tip_x: f32) {
    polyline(solid, &[(base_x, 5.5), (tip_x, 12.), (base_x, 18.5)]);
    solid.close();
}

/// Skip bar beside the triangle of the previous and next icons.
fn vertical_bar(outline: &mut Path, x: f32) {
    polyline(outline, &[(x, 6.), (x, 18.)]);
}

fn pause(solid: &mut Path) {
    for x in [7., 13.6] {
        rounded_rect(solid, x, 5.5, 3.4, 13., 1.);
    }
}

fn moon(outline: &mut Path) {
    outline.move_to(19.5, 14.6);
    outline.cubic_to(12., 18., 6., 11.4, 9.4, 4.5);
    outline.cubic_to(-2., 8., 6., 28., 19.5, 14.6);
    outline.close();
}

fn do_not_disturb(outline: &mut Path) {
    outline.circle(CENTER, CENTER, 8.2);
    polyline(outline, &[(8.2, 12.), (15.8, 12.)]);
}

fn headphones(outline: &mut Path) {
    outline.move_to(4.5, 16.);
    outline.line_to(4.5, 12.);
    outline.cubic_to(4.5, 2., 19.5, 2., 19.5, 12.);
    outline.line_to(19.5, 16.);

    // Ear cups.
    for x in [4., 16.] {
        rounded_rect(outline, x, 14., 4., 6., 1.6);
    }
}

fn speaker(outline: &mut Path, solid: &mut Path) {
    rounded_rect(outline, 6., 3.5, 12., 17., 2.5);
    outline.circle(12., 14., 3.2);
    solid.circle(12., 7.6, 0.9);
}

/// One tall window beside two stacked windows.
fn tile(outline: &mut Path) {
    rounded_rect(outline, 3.5, 4.5, 9., 15., 2.);

    for y in [4.5, 13.] {
        rounded_rect(outline, 14.5, y, 6., 6.5, 1.6);
    }
}

/// Two overlapping windows.
fn floating(outline: &mut Path) {
    rounded_rect(outline, 3., 4., 12., 11., 2.);
    rounded_rect(outline, 9., 10., 12., 10., 2.);
}

/// Two diagonal arrows in opposite corners. The arrowheads point outward when
/// `corner` is 19.5 (expand) and inward when it is 14 (collapse).
fn corner_arrows(outline: &mut Path, corner: f32) {
    // The arrowhead legs end where the other icon variant has its corner.
    let leg_end = 33.5 - corner;

    for mirrored in [false, true] {
        let map = |v: f32| if mirrored { DESIGN_SIZE - v } else { v };

        polyline(
            outline,
            &[
                (map(leg_end), map(DESIGN_SIZE - corner)),
                (map(corner), map(DESIGN_SIZE - corner)),
                (map(corner), map(DESIGN_SIZE - leg_end)),
            ],
        );
        polyline(outline, &[(map(19.5), map(4.5)), (map(14.), map(10.))]);
    }
}

fn plus(outline: &mut Path) {
    polyline(outline, &[(5., 12.), (19., 12.)]);
    polyline(outline, &[(12., 5.), (12., 19.)]);
}
