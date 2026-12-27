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

    bench.run("build/resolver", || IconLookup::new(Desktop::NONE));
    bench.run("build/theme-chain", || {
        let mut lookup = IconLookup::new(Desktop::NONE);
        black_box(lookup.load_themes());
        lookup
    });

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
            .map(|(path, _)| std::fs::read(path).expect("installed icon").len())
            .sum::<usize>()
    });

    for format in ["png", "svg"] {
        let files: Vec<_> = paths
            .iter()
            .filter(|(path, _)| path.extension().is_some_and(|ext| ext == format))
            .map(|(path, side)| {
                let bytes = std::fs::read(path).expect("read installed artwork");
                assert!(
                    stilra_icons::decode_icon(&bytes, *side).is_some(),
                    "cannot decode {}",
                    path.display()
                );
                eprintln!("{format} {side}px {}", path.display());
                (bytes, *side)
            })
            .collect();
        if files.is_empty() {
            continue;
        }

        bench.run(&format!("rasterize/{format}-{}", files.len()), || {
            let decoded = files
                .iter()
                .filter_map(|(bytes, side)| {
                    stilra_icons::decode_icon(black_box(bytes), *side).map(black_box)
                })
                .count();
            assert_eq!(decoded, files.len());
            decoded
        });
    }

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
