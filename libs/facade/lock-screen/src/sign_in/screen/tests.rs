use super::*;
use crate::sign_in::{Answer, Control};
use stilra_image_wallpaper::{Image, published};

const SIZE: (usize, usize) = (64, 48);

fn view() -> View<'static> {
    View {
        time: "12:00",
        date: "Monday",
        user: "alice",
        session: "A",
        sessions: &[],
        menu: None,
        accounts: None,
        row: None,
        account_control: None,
        answer: Answer::Hidden,
        picture: None,
        sleep: false,
        shake: 0,
        pop: 1.0,
        note: "",
        failed: false,
        focus: Control::Answer,
        field_focused: false,
        enabled: &[],
        pointer: None,
    }
}

/// A frame the account's session published, with detail that a blur removes.
fn wallpaper(directory: &std::path::Path) -> Wallpaper {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

    let uid = stilra_sys::peercred::effective_uid();
    let account = directory.join(uid.to_string());
    let (width, height) = SIZE;
    let pixels = (0..width * height)
        .map(|at| {
            if at / 4 % 2 == 0 {
                0xffff_ffff
            } else {
                0xff10_4020
            }
        })
        .collect();
    let image = Image {
        width,
        height,
        pixels,
    };
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&account)
        .unwrap();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(account.join("DP-1"))
        .unwrap();
    std::io::Write::write_all(&mut file, &published::encode(&image).unwrap()).unwrap();

    Wallpaper::load_published(directory, uid).unwrap()
}

#[test]
fn the_sharp_backdrop_is_ready_before_the_exit_and_not_kept_without_one() {
    use std::io::{Read, Seek};

    let sandbox = stilra_test::Sandbox::new("sign-in-sharp");
    let mut wallpaper = wallpaper(sandbox.path());
    let size = Size::new(SIZE.0 as u32, SIZE.1 as u32);
    let (mut memory, mut file) = OutputMemory::new(size.area() * 4).unwrap();
    let mut painting = Painting::for_greeter();
    let mut screen = Screen::default();
    let mut draw = |screen: &mut Screen| {
        let surface = Surface {
            size,
            scale: Scale::from_integer(1),
        };
        let names = ["DP-1".to_owned()];
        let backdrop = (1, Some(&mut wallpaper), &names[..]);
        screen.draw(surface, &mut memory, &mut painting, &view(), backdrop);
        let mut shown = Vec::new();
        file.rewind().unwrap();
        file.read_to_end(&mut shown).unwrap();
        shown
    };

    let blurred = draw(&mut screen);
    assert!(screen.sharp.is_none());

    screen.expect_unblur(true);
    assert!(draw(&mut screen) == blurred, "getting ready shows nothing");
    assert!(screen.sharp.is_some());

    screen.set_unblur(0.5);
    assert!(draw(&mut screen) != blurred, "the blur clears");

    // The sign-in failed after all.
    screen.set_unblur(0.0);
    screen.expect_unblur(false);
    assert!(draw(&mut screen) == blurred);
    assert!(screen.sharp.is_none());
}

#[test]
fn partial_reset_restores_blur_across_fractional_bands() {
    use std::io::{Read, Seek};
    let sandbox = stilra_test::Sandbox::new("sign-in-reset");
    let mut wallpaper = wallpaper(sandbox.path());
    let mut painting = Painting::for_greeter();
    for units in [120, 150, 180, 240] {
        let scale = Scale::from_units(units);
        let size = Size::new(83, 131);
        let count = (scale.physical(83) * scale.physical(131)) as usize;
        let (mut memory, mut file) = OutputMemory::new(count * 4).unwrap();
        let mut screen = Screen::default();
        let mut draw = |unblur, rows| {
            screen.set_unblur(unblur);
            screen.draw_rows(
                (Surface { size, scale }, rows),
                &mut memory,
                &mut painting,
                None,
                (1, Some(&mut wallpaper), &["DP-1".into()]),
            );
            file.rewind().unwrap();
            let mut shown = Vec::new();
            file.read_to_end(&mut shown).unwrap();
            shown
        };
        let blurred = draw(0.0, None);
        assert!(draw(1.0, None) != blurred);
        assert!(draw(0.0, Some(63..65)) == blurred);
        assert!(draw(0.0, Some(64..131)) == blurred);
    }
}

#[test]
fn first_still_frame_replaces_moving_pixels_outside_partial_rows() {
    use std::io::{Read, Seek};
    let size = Size::new(480, 675);
    let scale = Scale::from_units(150);
    let count = (scale.physical(480) * scale.physical(675)) as usize;
    let (mut memory, mut file) = OutputMemory::new(count * 4).unwrap();
    let mut painting = Painting::for_greeter();
    painting.text = stilra_ui::Text::hermetic();
    let mut screen = Screen::default();
    let mut draw = |levels, rows| {
        screen.set_levels(levels);
        screen.draw_rows(
            (Surface { size, scale }, rows),
            &mut memory,
            &mut painting,
            Some(&view()),
            (1, None, &[]),
        );
        file.rewind().unwrap();
        let mut shown = Vec::new();
        file.read_to_end(&mut shown).unwrap();
        shown
    };
    let steady = draw(Levels::SETTLED, None);
    assert!(draw(Levels::HIDDEN, None) != steady);
    assert!(draw(Levels::SETTLED, Some(63..65)) == steady);
}
