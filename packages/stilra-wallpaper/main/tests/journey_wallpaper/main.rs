//! The wallpaper companion: slideshow slide and cut, the owner default block, and the
//! background surviving workspace switches.

mod monitors;
mod support;

use std::{fs, time::Duration};
use stilra_journey::{Control, Frame, Journey, Meta, Options, frame};
use support::{
    BLUE, GAPS, INTERVAL_MS, RED, desktop_is, launch, lock_preview, ppm, slideshow, window,
};

const WALLPAPER_SLIDESHOW: Meta = Meta {
    name: "wallpaper_slideshow",
    risk: "a slideshow image is not centre-cropped by fill, the slide starts from a re-read file \
           instead of the shown image, the next image never arrives, or a zero-duration \
           transition shows a blend instead of a cut",
    doc: "docs/usage/display.md#appearance",
    paths: &["packages/stilra-wallpaper/main", "libs/toolkit/image"],
    replaces: "python journey visuals.py wallpaper (case wallpaper, slideshow slide and cut \
               steps; the mixed-scale second output stays tier 2)",
    ..Meta::DEFAULT
};

const WALLPAPER_CUT: Meta = Meta {
    name: "wallpaper_cut",
    ..WALLPAPER_SLIDESHOW
};

const WEBP_FOLDER: Meta = Meta {
    name: "wallpaper_webp_folder",
    risk: "A wallpaper folder containing only WebP photos shows the fallback color",
    replaces: "",
    ..WALLPAPER_SLIDESHOW
};

const WALLPAPER_DEFAULT: Meta = Meta {
    name: "wallpaper_default",
    risk: "the owner wallpaper block (path = @default, solid #1e1e2e) does not paint behind \
           windows, or the background vanishes on an empty workspace or after switching back",
    doc: "docs/usage/display.md#appearance",
    paths: &[
        "packages/stilra-wallpaper/main",
        "packages/stilra-wm/main/src",
        "packages/stilra-wm/anim/src",
        "packages/stilra-wm/boot/src",
        "packages/stilra-wm/capture-model/src",
        "packages/stilra-wm/capture-ops/src",
        "packages/stilra-wm/capture-proto/src",
        "packages/stilra-wm/capture-window/src",
        "packages/stilra-wm/color-ops/src",
        "packages/stilra-wm/commit-dmabuf/src",
        "packages/stilra-wm/commit-intake/src",
        "packages/stilra-wm/commit-model/src",
        "packages/stilra-wm/commit-pixels/src",
        "packages/stilra-wm/commit-shm/src",
        "packages/stilra-wm/commit/src",
        "packages/stilra-wm/compose/src",
        "packages/stilra-wm/diagnostics-model/src",
        "packages/stilra-wm/dispatch-base/src",
        "packages/stilra-wm/focus/src",
        "packages/stilra-wm/gpu-frame/src",
        "packages/stilra-wm/gpu-model/src",
        "packages/stilra-wm/gpu-paint/src",
        "packages/stilra-wm/gpu-scene/src",
        "packages/stilra-wm/hdr/src",
        "packages/stilra-wm/idle/src",
        "packages/stilra-wm/input/src",
        "packages/stilra-wm/kms-heads/src",
        "packages/stilra-wm/kms-scanout/src",
        "packages/stilra-wm/kms-timing/src",
        "packages/stilra-wm/kms/src",
        "packages/stilra-wm/links/src",
        "packages/stilra-wm/ops-base/src",
        "packages/stilra-wm/output/src",
        "packages/stilra-wm/profile-glue/src",
        "packages/stilra-wm/render/src",
        "packages/stilra-wm/scanout-model/src",
        "packages/stilra-wm/scene/src",
        "packages/stilra-wm/seat-model/src",
        "packages/stilra-wm/session/src",
        "packages/stilra-wm/shell-model/src",
        "packages/stilra-wm/state/src",
        "packages/stilra-wm/surface-model/src",
        "packages/stilra-wm/surface-proto/src",
        "packages/stilra-wm/selection/src",
        "packages/stilra-wm/view-model/src",
        "packages/stilra-wm/window/src",
        "packages/stilra-wm/backend-display/src",
        "packages/stilra-wm/backend-loop/src",
        "packages/stilra-wm/lifecycle/src",
        "packages/stilra-wm/backend-kms/src",
        "packages/stilra-wm/commit-apply/src",
        "packages/stilra-wm/input-base/src",
        "packages/stilra-wm/proto-base/src",
        "packages/stilra-wm/profile-report/src",
        "packages/stilra-wm/shell-proto/src",
        "packages/stilra-wm/testbed/src",
        "packages/stilra-wm/window-ops/src",
        "packages/stilra-wm/xwayland-ops/src",
        "packages/stilra-wm/core/api/src",
        "packages/stilra-wm/dnd/src",
        "packages/stilra-wm/input-ops/src",
        "packages/stilra-wm/profile-report/api/src",
        "packages/stilra-wm/journey/src/testing",
    ],
    replaces: "python journey wallpaper_default.py (case wallpaper-default; the HDR step stays \
               tier 2)",
    ..Meta::DEFAULT
};

const PLAIN_MEMORY: Meta = Meta {
    name: "wallpaper_plain_memory",
    risk: "a large picture decoded before the outputs are known stays in memory although every \
           output shows a plain colour",
    replaces: "",
    ..WALLPAPER_SLIDESHOW
};

#[test]
fn wallpaper_slideshow() {
    check_slide(INTERVAL_MS);
}

#[test]
fn wallpaper_long_interval() {
    // The previous reload path only ran above the prefetch threshold.
    check_slide(1700);
}

fn check_slide(interval_ms: u64) {
    stilra_journey::run(
        &WALLPAPER_SLIDESHOW,
        Options {
            config: GAPS.into(),
            ..Options::default()
        },
        |journey: &mut Journey| {
            let (folder, config) = slideshow(journey, "300ms", interval_ms);
            launch(journey, &config);
            journey.until("the wallpaper layer", |j| {
                j.layer("wallpaper")
                    .is_some_and(|layer| layer.rect.is_some())
            });
            window(journey);
            journey.until_frame("fill to centre-crop the first image to red", |frame| {
                desktop_is(frame, RED)
            });

            // The slide starts from the image on screen, not from the rewritten file.
            ppm(&folder.join("01.ppm"), 1, 1, &[[0, 255, 0]]);
            journey.advance(Duration::from_millis(interval_ms));
            journey.until_frame("the slide to show red beside blue", |frame| {
                let middle = frame.height / 2;
                frame.rgb(20, middle) == RED && frame.rgb(frame.width - 20, middle) == BLUE
            });
            journey.until_frame("the next image", |frame| desktop_is(frame, BLUE));
        },
    );
}

#[test]
fn wallpaper_cut() {
    stilra_journey::run(
        &WALLPAPER_CUT,
        Options {
            config: GAPS.into(),
            ..Options::default()
        },
        |journey: &mut Journey| {
            let (_, config) = slideshow(journey, "0ms", INTERVAL_MS);
            launch(journey, &config);
            journey.until("the wallpaper layer", |j| {
                j.layer("wallpaper")
                    .is_some_and(|layer| layer.rect.is_some())
            });
            window(journey);
            journey.until_frame("the first image", |frame| desktop_is(frame, RED));
            journey.advance(Duration::from_millis(INTERVAL_MS));

            // A cut never shows a blend: every frame is wholly red or wholly blue.
            let mut seen_blue = false;

            for _ in 0..40 {
                journey.frames(1);
                let frame = journey.frame();
                let (red, blue) = (desktop_is(&frame, RED), desktop_is(&frame, BLUE));
                assert!(red || blue, "a frame mixed the two images");
                seen_blue |= blue;
            }

            assert!(seen_blue, "the wallpaper cut to the next image");
            let _ = frame::changed;
        },
    );
}

#[test]
fn wallpaper_default() {
    stilra_journey::run(
        &WALLPAPER_DEFAULT,
        Options {
            config: GAPS.into(),
            ..Options::default()
        },
        |journey: &mut Journey| {
            let config = journey.root().join("wallpaper.conf");
            fs::write(
                &config,
                "wallpaper {\npath = @default\nmode = fill\ncolor = #1e1e2e\ninterval = @default\n\
                 order = random\ntransition = fade\nduration = 600ms\n}\n",
            )
            .expect("write the config");
            launch(journey, &config);
            journey.until("the wallpaper layer", |j| {
                j.layer("wallpaper")
                    .is_some_and(|layer| layer.rect.is_some())
            });
            window(journey);
            let around = |frame: &Frame| {
                // Outside the tile: the wallpaper shows in the gaps and corners.
                frame.rgb(10, 10) == BLUE && frame.rgb(frame.width - 10, frame.height - 10) == BLUE
            };

            journey.until_frame("the owner wallpaper to paint", |frame| around(frame));

            journey.key("Super+2");
            journey.until_frame("the wallpaper on an empty workspace", |frame| {
                desktop_is(frame, BLUE)
            });
            journey.key("Super+1");
            journey.until_frame("the wallpaper after switching back", |frame| around(frame));
        },
    );
}

#[test]
fn wallpaper_webp_folder() {
    stilra_journey::run(&WEBP_FOLDER, Options::default(), |journey: &mut Journey| {
        let slides = journey.home().join("slides");
        let nested = slides.join("photos");
        fs::create_dir_all(&nested).unwrap();
        fs::write(
            nested.join("green.WeBp"),
            include_bytes!("../../../../../libs/toolkit/image/tests/images/webp-green.webp"),
        )
        .unwrap();
        let config = journey.root().join("wallpaper.conf");
        fs::write(
            &config,
            format!(
                "wallpaper {{\npath = {}\nmode = tile\ncolor = #123456\n}}\n",
                slides.display()
            ),
        )
        .unwrap();

        launch(journey, &config);
        let green = [0, 255, 0];
        let frame = journey.until_frame("the wallpaper to appear", |frame| {
            desktop_is(frame, green) || desktop_is(frame, [0x12, 0x34, 0x56])
        });
        journey.shot("webp-folder");
        assert!(desktop_is(&frame, green), "the folder scan skipped WebP");

        // The lock screen's blur follows the picture instead of holding it back.
        journey.until("the lock screen's copy of the picture", |j| {
            lock_preview(j).is_some_and(|ppm| ppm.ends_with(&green))
        });
    });
}

/// Resident memory in MiB of the process started with `argument`.
fn resident(argument: &str) -> Option<u64> {
    fs::read_dir("/proc").ok()?.flatten().find_map(|entry| {
        let arguments = fs::read(entry.path().join("cmdline")).ok()?;
        let ours = arguments
            .split(|&byte| byte == 0)
            .any(|part| part == argument.as_bytes());
        let status = fs::read_to_string(entry.path().join("status")).ok()?;
        let resident = status
            .lines()
            .find_map(|line| line.strip_prefix("VmRSS:"))?;
        let kib: u64 = resident.trim().strip_suffix(" kB")?.parse().ok()?;

        ours.then_some(kib >> 10)
    })
}

#[test]
fn wallpaper_plain_memory() {
    let options = Options {
        config: GAPS.into(),
        ..Options::default()
    };

    stilra_journey::run(&PLAIN_MEMORY, options, |journey: &mut Journey| {
        let picture = journey.root().join("large.ppm");
        // 64 MiB once decoded.
        ppm(&picture, 4096, 4096, &vec![RED; 4096 * 4096]);
        let config = journey.root().join("plain.conf");
        fs::write(
            &config,
            format!("wallpaper {{\npath = {}\n}}\n", picture.display()),
        )
        .expect("write the config");
        let config = config.to_str().expect("utf-8 path").to_owned();
        let plain = [
            "--config", &config, "-o", "WM-1", "-m", "solid", "-c", "#4875ac",
        ];
        journey.launch(env!("CARGO_BIN_EXE_stilra-wallpaper"), &plain);
        journey.until_frame("the requested solid wallpaper", |frame| {
            desktop_is(frame, [0x48, 0x75, 0xac])
        });
        journey.until("the unused picture to be freed", |_| {
            resident(&config).is_some_and(|mib| mib < 40)
        });
    });
}

stilra_journey::catalog!(
    WALLPAPER_SLIDESHOW,
    WALLPAPER_CUT,
    WALLPAPER_DEFAULT,
    WEBP_FOLDER,
    PLAIN_MEMORY,
    monitors::PER_MONITOR,
    monitors::MONITOR_MEMORY
);
