//! A wallpaper of its own for one monitor.

use super::*;

pub(crate) const PER_MONITOR: Meta = Meta {
    name: "wallpaper_per_monitor",
    risk: "a `wallpaper NAME` block changes every monitor, drops the settings it inherits, or \
           the monitor keeps showing the shared picture",
    doc: "docs/usage/display.md#appearance",
    replaces: "",
    ..WALLPAPER_SLIDESHOW
};

#[test]
fn wallpaper_per_monitor() {
    let options = Options {
        config: GAPS.into(),
        outputs: 3,
        ..Options::default()
    };

    stilra_journey::run(&PER_MONITOR, options, |journey: &mut Journey| {
        let picture = journey.root().join("red.ppm");
        ppm(&picture, 1, 1, &[RED]);
        let config = journey.root().join("monitors.conf");
        // A centred pixel leaves the inherited colour everywhere else.
        fs::write(
            &config,
            format!(
                "wallpaper WM-2 {{\nmode = center\n}}\nwallpaper {{\npath = {}\nmode = fill\n\
                 color = #1e1e2e\n}}\nwallpaper WM-3 {{\npath = @default\ncolor = #123456\n}}\n",
                picture.display()
            ),
        )
        .expect("write the config");
        launch(journey, &config);
        let (width, height) = Options::default().size;
        let (width, middle) = (width as usize, height as usize / 2);
        journey.until_frame("each monitor to show its own wallpaper", |frame| {
            let second = width + width / 2;
            let dot = (second - 1..=second)
                .any(|x| (middle - 1..=middle).any(|y| frame.rgb(x, y) == RED));

            frame.rgb(10, 10) == RED
                && frame.rgb(width + 10, 10) == BLUE
                && dot
                && frame.rgb(2 * width + 10, 10) == [0x12, 0x34, 0x56]
        });
    });
}

pub(crate) const MONITOR_MEMORY: Meta = Meta {
    name: "wallpaper_monitor_memory",
    risk: "a picture shown on several monitors stays decoded, or a monitor that is gone keeps \
           its picture in memory",
    ..PER_MONITOR
};

#[test]
fn wallpaper_monitor_memory() {
    let options = Options {
        config: GAPS.into(),
        size: (800, 600),
        outputs: 3,
        ..Options::default()
    };

    stilra_journey::run(&MONITOR_MEMORY, options, |journey: &mut Journey| {
        let picture = journey.root().join("large.ppm");
        ppm(&picture, 4096, 4096, &vec![RED; 4096 * 4096]);
        let config = journey.root().join("large.conf");
        fs::write(
            &config,
            format!("wallpaper {{\npath = {}\n}}\n", picture.display()),
        )
        .expect("write the config");
        let config = config.to_str().expect("utf-8 path").to_owned();
        let state = journey.root().join("tested-wallpaper");
        journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-wallpaper"),
            &["--config", &config],
            &[("XDG_STATE_HOME", state.to_str().unwrap())],
        );
        let record = state.join("stilra/wallpaper-shown");
        let entry = format!("Stilra_Virtual_WM-3\t{}", picture.display());
        let shown = |_: &mut Journey| {
            fs::read_to_string(&record).is_ok_and(|text| text.lines().any(|line| line == entry))
        };
        journey.until_frame("the picture on every monitor", |frame| {
            (0..3).all(|monitor| frame.rgb(monitor * 800 + 10, 10) == RED)
        });
        // 64 MiB decoded; the compositor holds what the monitors show.
        let freed = |_: &mut Journey| resident(&config).is_some_and(|mib| mib < 40);
        journey.until("the shared picture to be freed", freed);

        journey.until("first presentation on WM-3", shown);
        journey.ctl("output off WM-3").expect("unplugged");
        journey.frames(10);
        fs::rename(&record, state.join("before-replug")).unwrap();
        journey.ctl("output on WM-3").expect("plugged in again");
        // The desktop's own wallpaper returns there too, over or under this one.
        journey.until("both wallpapers on the monitor that returned", |j| {
            let layers = j.layers().into_iter();
            let there = layers.filter(|layer| layer.rect == Some([1600, 0, 800, 600]));
            there.filter(|layer| layer.namespace == "wallpaper").count() == 2
        });
        // Both layers are mapped, but their stacking order can change on reconnect.
        // Only this process writes its shown record, after committing its buffer.
        journey.until("new picture presented on WM-3", shown);
        journey.until("the picture to be freed again", freed);
    });
}
