use super::{IconKind, Path, polyline, rounded_rect};

pub(super) fn lock(outline: &mut Path, open: bool) {
    rounded_rect(outline, 6., 11., 12., 9., 2.);

    // Shackle.
    outline.move_to(8.8, 11.);
    outline.line_to(8.8, 8.4);

    if open {
        outline.cubic_to(8.8, 4., 14.8, 3.8, 15.6, 6.8);
    } else {
        outline.cubic_to(8.8, 4., 15.2, 4., 15.2, 8.4);
        outline.line_to(15.2, 11.);
    }
}

pub(super) fn plug(outline: &mut Path) {
    rounded_rect(outline, 7., 8., 10., 9., 3.);
    polyline(outline, &[(9., 8.), (9., 4.)]);
    polyline(outline, &[(15., 8.), (15., 4.)]);
    polyline(outline, &[(12., 17.), (12., 21.)]);
}

pub(super) fn clock(outline: &mut Path) {
    outline.circle(12., 12., 10.);
    polyline(outline, &[(12., 5.), (12., 12.), (16., 16.)]);
}

pub(super) fn activity(outline: &mut Path) {
    polyline(
        outline,
        &[
            (1., 12.),
            (6., 12.),
            (10., 3.),
            (14., 21.),
            (18., 12.),
            (23., 12.),
        ],
    );
}

pub(super) fn processor(outline: &mut Path) {
    rounded_rect(outline, 6., 6., 12., 12., 0.);
    rounded_rect(outline, 9., 9., 6., 6., 0.);

    for pos in [9., 15.] {
        polyline(outline, &[(pos, 3.), (pos, 6.)]);
        polyline(outline, &[(pos, 18.), (pos, 21.)]);
        polyline(outline, &[(3., pos), (6., pos)]);
        polyline(outline, &[(18., pos), (21., pos)]);
    }
}

pub(super) fn memory(outline: &mut Path) {
    rounded_rect(outline, 2.5, 7., 19., 10., 0.);

    for x in [6., 10., 14., 18.] {
        polyline(outline, &[(x, 10.), (x, 13.)]);
        polyline(outline, &[(x, 17.), (x, 19.)]);
    }
}

/// Three by three grid of dots.
pub(super) fn grid_launcher(solid: &mut Path) {
    for x in [6., 12., 18.] {
        for y in [6., 12., 18.] {
            solid.circle(x, y, 1.7);
        }
    }
}

pub(super) fn build(kind: IconKind, outline: &mut Path) {
    match kind {
        IconKind::Home => {
            polyline(outline, &[(3., 11.), (12., 3.), (21., 11.)]);
            polyline(outline, &[(6., 9.), (6., 21.), (18., 21.), (18., 9.)]);
        }
        IconKind::Folder => {
            polyline(
                outline,
                &[
                    (3., 20.),
                    (3., 5.),
                    (9., 5.),
                    (12., 8.),
                    (21., 8.),
                    (21., 20.),
                ],
            );
            outline.close();
        }
        IconKind::Download => {
            polyline(outline, &[(12., 3.), (12., 15.)]);
            polyline(outline, &[(7., 10.), (12., 15.), (17., 10.)]);
            polyline(outline, &[(4., 16.), (4., 21.), (20., 21.), (20., 16.)]);
        }
        IconKind::Picture => {
            rounded_rect(outline, 3., 4., 18., 16., 2.);
            outline.circle(8., 9., 1.);
            polyline(
                outline,
                &[(4., 18.), (10., 13.), (13., 16.), (17., 11.), (21., 16.)],
            );
        }
        IconKind::Trash => {
            polyline(outline, &[(4., 6.), (20., 6.)]);
            polyline(outline, &[(9., 6.), (9., 3.), (15., 3.), (15., 6.)]);
            polyline(outline, &[(6., 6.), (7., 21.), (17., 21.), (18., 6.)]);
        }
        IconKind::Drive => {
            rounded_rect(outline, 3., 6., 18., 12., 2.);
            polyline(outline, &[(6., 14.), (11., 14.)]);
            outline.circle(17., 14., 0.6);
        }
        IconKind::Phone => {
            rounded_rect(outline, 6., 2., 12., 20., 2.5);
            polyline(outline, &[(10.5, 18.5), (13.5, 18.5)]);
        }
        IconKind::UsbDrive => {
            rounded_rect(outline, 6., 8., 12., 14., 2.);
            polyline(outline, &[(8., 8.), (8., 2.), (16., 2.), (16., 8.)]);
            polyline(outline, &[(10., 18.), (14., 18.)]);
        }
        IconKind::Camera => {
            rounded_rect(outline, 2., 7., 20., 14., 2.);
            polyline(outline, &[(7., 7.), (9., 4.), (15., 4.), (17., 7.)]);
            outline.circle(12., 14., 4.);
        }
        IconKind::Monitor => {
            rounded_rect(outline, 3., 4.5, 18., 12., 2.);
            polyline(outline, &[(9., 20.), (15., 20.)]);
            polyline(outline, &[(12., 16.5), (12., 20.)]);
        }
        IconKind::Search => {
            outline.circle(10., 10., 6.);
            polyline(outline, &[(14.5, 14.5), (21., 21.)]);
        }
        IconKind::List => {
            for y in [6., 12., 18.] {
                polyline(outline, &[(4., y), (20., y)]);
            }
        }
        IconKind::Minus => polyline(outline, &[(5., 12.), (19., 12.)]),
        IconKind::Close => {
            polyline(outline, &[(6., 6.), (18., 18.)]);
            polyline(outline, &[(6., 18.), (18., 6.)]);
        }
        IconKind::Eject => {
            polyline(outline, &[(5., 14.), (12., 5.), (19., 14.)]);
            outline.close();
            polyline(outline, &[(5., 19.), (19., 19.)]);
        }
        _ => unreachable!("not an interface icon"),
    }
}

/// Page outline with a mark that tells the file type apart.
pub(super) fn page(outline: &mut Path, mark: fn(&mut Path)) {
    polyline(
        outline,
        &[(5., 21.), (5., 3.), (13., 3.), (19., 9.), (19., 21.)],
    );
    outline.close();
    polyline(outline, &[(13., 3.), (13., 9.), (19., 9.)]);

    mark(outline);
}

pub(super) fn executable_mark(outline: &mut Path) {
    polyline(outline, &[(10., 11.), (15., 14.5), (10., 18.)]);
    outline.close();
}

pub(super) fn archive_mark(outline: &mut Path) {
    for y in [5., 8.] {
        polyline(outline, &[(9., y), (11., y)]);
    }

    polyline(outline, &[(10., 11.), (10., 14.)]);
    rounded_rect(outline, 8., 14., 4., 5., 1.);
}

pub(super) fn video_mark(outline: &mut Path) {
    polyline(outline, &[(9.5, 12.), (15., 15.), (9.5, 18.)]);
    outline.close();
}

pub(super) fn audio_mark(outline: &mut Path) {
    outline.circle(10., 17., 1.6);
    polyline(outline, &[(11.6, 17.), (11.6, 11.), (15., 12.)]);
}

pub(super) fn image_mark(outline: &mut Path) {
    outline.circle(9.5, 13., 1.);
    polyline(outline, &[(7., 19.), (11., 15.), (13., 17.), (16., 14.)]);
}

pub(super) fn text_mark(outline: &mut Path) {
    for (y, end) in [(12., 15.), (15., 15.), (18., 12.)] {
        polyline(outline, &[(9., y), (end, y)]);
    }
}

#[test]
fn every_page_keeps_the_fold_and_its_own_mark() {
    use super::build;
    use IconKind::*;
    let mut pages = Vec::new();
    for kind in [
        File,
        Executable,
        ArchiveFile,
        VideoFile,
        AudioFile,
        ImageFile,
        TextFile,
    ] {
        let mut outline = Path::new();
        build(kind, &mut outline, &mut Path::new(), &mut Path::new());
        let mut mask = crate::Mask::new(24, 24);
        mask.stroke(&outline, 1.5, crate::Cap::Round);
        assert!(mask.pixels.iter().any(|&a| a > 0));
        for page in &pages {
            assert_ne!(&mask.pixels, page);
        }

        pages.push(mask.pixels);
    }

    for page in &pages[1..] {
        assert_eq!(page[..4 * 24], pages[0][..4 * 24]);
    }
}
