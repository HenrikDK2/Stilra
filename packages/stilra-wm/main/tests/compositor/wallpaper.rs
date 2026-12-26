//! Exercise the compositor's real config-to-companion launch, including --config.
use std::{
    fs,
    process::Command,
    time::{Duration, Instant},
};
use stilra_test::{KillOnDrop, Sandbox};

const RED: u32 = 0xffbb_2211;
const GREEN: u32 = 0xff11_bb22;
const BLUE: u32 = 0xff22_11bb;

#[test]
fn compositor_wallpaper_resets_override_the_shared_slideshow() {
    let sandbox = Sandbox::new("wallpaper-launch");
    let slides = sandbox.create_dir("slides");
    fs::write(slides.join("01.ppm"), "P3 1 1 255 187 34 17").unwrap();
    fs::write(slides.join("02.ppm"), "P3 1 1 255 17 187 34").unwrap();
    let config = sandbox.join("wm.conf");
    let source = format!(
        "animations = off\nwallpaper WM-2 {{\npath = @default\n}}\n\
         wallpaper WM-3 {{\ninterval = @default\n}}\n\
         wallpaper {{\npath = {}\ncolor = #2211bb\ninterval = 300ms\norder = sorted\ntransition = none\n}}\n",
        slides.display()
    );
    let write = |text: &str| {
        let next = sandbox.join("next.conf");
        fs::write(&next, text).unwrap();
        let mut check = Command::new(env!("CARGO_BIN_EXE_stilra"));
        let status = sandbox
            .apply_xdg(&mut check)
            .args(["config", "check"])
            .arg(&next)
            .status()
            .unwrap();
        assert!(status.success());
        fs::rename(next, &config).unwrap();
    };
    write(&source);

    // Build the real companion next to the compositor if it is absent.
    assert!(stilra_journey::wallpaper_app().is_file());
    let frames = sandbox.create_dir("frames");
    let mut command = Command::new(env!("CARGO_BIN_EXE_stilra-wm"));
    sandbox
        .apply_xdg(&mut command)
        .args(["--backend", "headless", "--socket", "wm-test"])
        .args(["--size", "320x240", "--outputs", "3", "--config"])
        .arg(&config)
        .env("WM_TEST_ANIMATION_FRAMES", &frames)
        .env("WM_TEST_COMPANIONS", "off")
        .env("WM_TEST_IDLE", "off")
        .env("WM_PORTAL", "")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY");
    let (mut child, ready) = KillOnDrop::spawn_ready(&mut command).unwrap();
    assert_eq!(ready, "wm-test");

    // WM-1 rotates. WM-2 shows its own solid and WM-3 keeps the first slide.
    let mut seen = Vec::new();
    let mut reloading = false;
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        assert!(child.try_wait().unwrap().is_none(), "compositor exited");
        let mut paths: Vec<_> = fs::read_dir(&frames)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "ppm"))
            .collect();
        paths.sort_unstable();
        for path in paths {
            let frame = stilra_image::decode(&fs::read(&path).unwrap()).unwrap();
            fs::remove_file(path).unwrap();
            assert_eq!((frame.width, frame.height), (960, 240));
            let colors = [20, 340, 660].map(|x| frame.pixels[20 * frame.width + x]);
            if seen.last() != Some(&colors) {
                seen.push(colors);
            }

            if !reloading
                && seen.ends_with(&[[RED, BLUE, RED], [GREEN, BLUE, RED], [RED, BLUE, RED]])
            {
                // Change only resets. The supervisor must notice the new arguments.
                write(&source.replace(
                    "path = @default",
                    "path = @default\ncolor = @default\n\
                    mode = @default\norder = @default\nduration = @default\ntransition = @default",
                ));
                reloading = true;
            } else if reloading && matches!(colors, [RED | GREEN, 0xff1e_1e2e, RED]) {
                return;
            }
        }

        std::thread::sleep(Duration::from_millis(20));
    }

    panic!("expected an independent wallpaper on each monitor, saw {seen:x?}");
}
