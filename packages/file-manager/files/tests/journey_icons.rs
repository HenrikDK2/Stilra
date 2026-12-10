//! Files program icons: embedded PE artwork shows in Grid and List, hostile files do not
//! take Files down.

use stilra_journey::files_b::{LEAF, dib_icon, pe, resource_tree, solid_png};
use stilra_journey::{Clock, Control, Frame, Journey, Meta, Options, Pixels, frame};

const PE_ICON: Meta = Meta {
    name: "pe_icon",
    risk: "a Windows program shows no embedded PNG or DIB icon in Grid or List, or a truncated, \
           cyclic, huge or garbage PE resource tree crashes or hangs Files",
    doc: "docs/behavior/behavior-files.md#program-icons",
    paths: &["packages/file-manager/files/src/app", "libs/toolkit/image"],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_pe_icon.py (case files-pe-icon)",
};

const PNG_RGB: u32 = 0xeb15a1;
const DIB_RGB: u32 = 0x11d357;
/// An icon is a solid block of its colour, far longer than any glyph stroke.
const RUN: usize = 8;

fn sees(frame: &Frame, color: u32) -> bool {
    let area = [0, 0, frame.width as i32, frame.height as i32];

    !frame
        .rows_with_run(area, frame::rgb(color), 3, RUN)
        .is_empty()
}

fn put(folder: &std::path::Path, name: &str, bytes: &[u8]) {
    std::fs::write(folder.join(name), bytes).expect("fixture program");
}

fn fixtures(folder: &std::path::Path) {
    std::fs::create_dir(folder).expect("fixture folder");
    let png = resource_tree(&solid_png(PNG_RGB));
    let dib = resource_tree(&dib_icon(DIB_RGB));
    put(folder, "a-png.exe", &pe(&png, None));
    put(folder, "b-dib.exe", &pe(&dib, None));
    put(folder, "c-plain.exe", &pe(&[], None));
    put(
        folder,
        "d-setup.msi",
        &[
            &[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1],
            &[0; 504][..],
        ]
        .concat(),
    );
    put(folder, "e-truncated.exe", &pe(&png, None)[..0x400 + 100]);
    let mut cyclic = png.clone();
    cyclic[16..24].copy_from_slice(&[LEAF.to_le_bytes(), LEAF.to_le_bytes()].concat());
    put(folder, "f-cyclic.exe", &pe(&cyclic, None));
    let mut huge = png;
    huge[12..16].copy_from_slice(&[0xff; 4]);
    put(folder, "g-huge.exe", &pe(&huge, Some(0xffff_fff0)));
    let garbage: Vec<u8> = b"MZ"
        .iter()
        .copied()
        .chain((0..2048).map(|n| n as u8))
        .collect();
    put(folder, "h-garbage.exe", &garbage);
}

#[test]
fn pe_icon() {
    stilra_journey::run(&PE_ICON, Options::default(), |journey: &mut Journey| {
        let home = journey.home();
        let folder = home.join("Programs");
        fixtures(&folder);
        let config = home.join("files-journey.conf");
        std::fs::write(
            &config,
            "files {\n folders-first = yes\n}\nanimations = off\n",
        )
        .expect("config");
        let (config, folder) = (
            config.to_str().expect("utf-8"),
            folder.to_str().expect("utf-8"),
        );
        let files = journey.launch(env!("CARGO_BIN_EXE_files"), &["--config", config, folder]);
        journey.until("Files to map its window", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some("files"))
        });

        for (view, label) in [("Ctrl+2", "Grid"), ("Ctrl+1", "List")] {
            journey.key(view);

            for (name, color) in [("PNG", PNG_RGB), ("DIB", DIB_RGB)] {
                journey.until_frame(&format!("{label} to draw the embedded {name} icon"), |f| {
                    sees(f, color)
                });
            }
        }

        assert!(
            journey.app(files).exited().is_none(),
            "Files exited on a hostile PE file"
        );
    });
}

stilra_journey::catalog!(PE_ICON);
