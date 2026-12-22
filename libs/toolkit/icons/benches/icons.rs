//! Icon loading stages against the installed theme (Papirus in the dev shell):
//! theme index build, lookup, file read, decode and the whole first load.
//! Run with `just bench stilra-icons`.

use stilra_icons::{Desktop, IconLookup, Icons};
use stilra_microbench::{Bench, black_box};

/// Icons a session start shows: panel status, launcher apps and Files places.
const COMMON: [(&str, u32); 12] = [
    ("firefox", 32),
    ("org.gnome.Nautilus", 32),
    ("utilities-terminal", 32),
    ("system-file-manager", 48),
    ("folder", 48),
    ("user-home", 48),
    ("text-x-generic", 48),
    ("image-x-generic", 48),
    ("network-wired-symbolic", 20),
    ("audio-volume-high-symbolic", 20),
    ("battery-full-symbolic", 20),
    ("bluetooth-active-symbolic", 20),
];

fn main() {
    let mut bench = Bench::from_args();

    bench.run("build/theme-chain", || IconLookup::new(Desktop::NONE));

    let mut lookup = IconLookup::new(Desktop::NONE);
    let paths: Vec<_> = COMMON
        .iter()
        .filter_map(|&(name, side)| lookup.theme_path(name, side).map(|path| (path, side)))
        .collect();
    assert!(!paths.is_empty(), "no icon theme installed");

    bench.run("lookup/common12", || {
        COMMON
            .iter()
            .filter_map(|&(name, side)| lookup.theme_path(black_box(name), side))
            .count()
    });
    bench.run("lookup/miss", || {
        lookup.theme_path(black_box("no-such-icon-x"), 32)
    });

    bench.run("read/common12", || {
        paths
            .iter()
            .map(|(path, _)| std::fs::read(path).map_or(0, |bytes| bytes.len()))
            .sum::<usize>()
    });

    let files: Vec<_> = paths
        .iter()
        .map(|(path, side)| (std::fs::read_to_string(path).unwrap_or_default(), *side))
        .collect();
    bench.run("rasterize/common12", || {
        files
            .iter()
            .filter_map(|(text, side)| stilra_svg::render(black_box(text), *side, *side).ok())
            .count()
    });

    bench.run("named/common12", || {
        COMMON
            .iter()
            .filter_map(|&(name, side)| lookup.named(black_box(name), side, 1))
            .count()
    });

    bench.run("first-load/common12", || {
        let mut icons = Icons::default();
        icons.preload(COMMON.iter().copied(), |_| {});
        while icons.has_pending() {
            icons.load_next();
        }
        icons.entries()
    });

    bench.run("file-symbols/load", stilra_icons::FileSymbols::load);
    bench.run("file-symbols/tiles", stilra_icons::FileSymbols::load_tiles);
}
