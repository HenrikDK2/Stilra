//! Loading font files, as the panel, notifications and Files do at start: time to the first
//! laid-out label, and the proportional set size (PSS) the loaded fonts add to the process.
//! Uses the system fonts below; skipped where none are installed.

use std::{fs, path::Path};
use stilra_font::{Face, Font, FontIndex, Layout};
use stilra_microbench::{Bench, CountingAlloc, black_box};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

const FILES: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
    "/usr/share/fonts/truetype/freefont/FreeMono.ttf",
    "/usr/share/fonts/truetype/crosextra/Carlito-BoldItalic.ttf",
];
const LABEL: &str = "Files  Downloads/ report-final (2).pdf";

fn load(index: &FontIndex, path: &str) -> Option<Font> {
    index.load(path, "Regular")
}

/// `Pss_Anon` and `Pss_File` of this process in KiB.
fn pss() -> (u64, u64) {
    let rollup = fs::read_to_string("/proc/self/smaps_rollup").unwrap_or_default();
    let field = |name: &str| {
        rollup
            .lines()
            .find_map(|line| {
                line.strip_prefix(name)?
                    .trim()
                    .strip_suffix("kB")?
                    .trim()
                    .parse()
                    .ok()
            })
            .unwrap_or(0)
    };

    (field("Pss_Anon:"), field("Pss_File:"))
}

/// What loading every font and shaping one label adds to PSS, per switch state.
fn report_pss(files: &[&str]) {
    for on in [false, true] {
        stilra_sys::opt::with_opt("font-mmap-files", on, || {
            let index = FontIndex::scan(&[], None);
            let before = pss();
            let fonts: Vec<Font> = files.iter().filter_map(|path| load(&index, path)).collect();
            for font in &fonts {
                let face = Face::new(font, 14., 400, false).unwrap();
                black_box(Layout::new(vec![face]).unwrap().line(LABEL));
            }
            let after = pss();
            eprintln!(
                "pss/{}: {} fonts, anon {:+} KiB, file {:+} KiB, total {:+} KiB",
                if on { "mmap" } else { "read" },
                fonts.len(),
                after.0 as i64 - before.0 as i64,
                after.1 as i64 - before.1 as i64,
                (after.0 + after.1) as i64 - (before.0 + before.1) as i64,
            );
            drop(fonts);
            drop(index);
        });
    }
}

fn main() {
    let mut bench = Bench::from_args();
    let files: Vec<&str> = FILES
        .iter()
        .copied()
        .filter(|path| Path::new(path).is_file())
        .collect();
    let Some(&first) = files.first() else {
        return;
    };
    if !std::env::args().any(|arg| arg == "--list") {
        report_pss(&files);
    }

    // Every app does this for its first label. The first call stores the index.
    let index = FontIndex::discover();
    black_box(&index);
    bench.run("load/index-of-app", || {
        FontIndex::discover_for(&["Inter", "Noto Sans Mono"])
    });

    bench.run_switch("load/first-label", "font-mmap-files", || {
        // A fresh index: the font is read or mapped again, not taken from its cache.
        let font = load(&FontIndex::scan(&[], None), first).unwrap();
        let layout = Layout::new(vec![Face::new(&font, 14., 400, false).unwrap()]).unwrap();
        layout.line(black_box(LABEL))
    });
}
