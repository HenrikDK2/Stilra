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
        outputs: 2,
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
                 color = #1e1e2e\n}}\n",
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

            frame.rgb(10, 10) == RED && frame.rgb(width + 10, 10) == BLUE && dot
        });
    });
}
