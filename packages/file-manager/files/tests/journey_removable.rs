//! A removable drive in the Files sidebar through a private system bus with a fake UDisks:
//! it is listed, a click mounts it and opens it, and Flash writes an image to it and ejects.

use stilra_fakes::udisks::Udisks;
use stilra_journey::appsmisc::{Bus, rows};
use stilra_journey::files_b::settled;
use stilra_journey::{BUTTON_LEFT, Clock, Control, Input, Journey, Meta, Options};

const REMOVABLE: Meta = Meta {
    name: "removable_drive",
    risk: "a plugged-in USB drive is missing from the sidebar, clicking it does not mount and \
           open it, or Flash writes the wrong bytes to it or never ejects it",
    doc: "docs/behavior/behavior-files.md#navigation-and-devices",
    paths: &[
        "packages/file-manager/files/src/app",
        "libs/services/udisks",
    ],
    clock: Clock::Virtual,
    full_suite_only: false,
    replaces: "scripts/journey/files_removable.py capture_removable (case files-ops): device \
               rows, mount, Flash write and eject; hover tints and focus rings are not ported",
};

fn point(journey: &mut Journey, x: f64, y: f64) {
    journey.input(Input::PointerTo { x, y });
}

fn click(journey: &mut Journey) {
    for down in [true, false] {
        journey.input(Input::Button {
            code: BUTTON_LEFT,
            down,
        });
    }
}

#[test]
fn removable_drive() {
    stilra_journey::run(&REMOVABLE, Options::default(), |journey: &mut Journey| {
        let bus = Bus::start(&journey.home().join("bus"));
        let home = journey.home();
        let folder = home.join("Images");
        let mount = home.join("usb-mount");
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::create_dir_all(&mount).expect("mount");
        std::fs::write(mount.join("on-the-drive.txt"), "drive").expect("file");
        let image: Vec<u8> = (0..1024u32).map(|n| (n * 7 + 3) as u8).collect();
        std::fs::write(folder.join("installer.iso"), &image).expect("image");
        let device = home.join("journey-usb");
        std::fs::write(&device, vec![0u8; 4096]).expect("device");
        let fake = Udisks::start(
            bus.address.as_str(),
            device.to_str().expect("utf-8"),
            mount.to_str().expect("utf-8"),
            true,
        )
        .expect("fake udisks");
        let config = home.join("files-journey.conf");
        std::fs::write(
            &config,
            "files {\n folders-first = yes\n}\nanimations = off\n",
        )
        .expect("config");
        let (config, dir) = (
            config.to_str().expect("utf-8"),
            folder.to_str().expect("utf-8"),
        );
        let files = journey.launch_env(
            env!("CARGO_BIN_EXE_files"),
            &["--config", config, dir],
            &[
                ("WM_FILES_TRACE", "1"),
                ("DBUS_SYSTEM_BUS_ADDRESS", bus.address.as_str()),
            ],
        );
        journey.until("Files to map its window", |j| {
            j.windows()
                .iter()
                .any(|w| w.app_id.as_deref() == Some("files"))
        });
        journey.until("the drive row", |j| {
            j.app(files)
                .log()
                .contains("files-devices rows=2 managed=1")
        });
        settled(journey);
        // The drive row: a click mounts it through UDisks and opens its mount point.
        point(journey, 100.0, 295.0);
        click(journey);
        journey.until("UDisks to mount the drive", |_| fake.mounted());
        let listed = "files-listed n=1 ns=";
        journey.until("Files to list the mount point", |j| {
            let log = j.app(files).log();
            log.lines()
                .any(|l| l.starts_with(listed) && l.contains(mount.to_str().expect("utf-8")))
        });
        settled(journey);
        // Back to the images; right-click the iso, last entry: Flash.
        point(journey, 28.0, 28.0);
        click(journey);
        journey.until("Files to list the images again", |j| {
            j.app(files).log().matches("files-listed n=1 ").count() >= 3
        });
        settled(journey);
        rows::click(journey, rows::ROW_Y[0], rows::BUTTON_RIGHT);
        settled(journey);
        journey.key("End");
        journey.key("Return");
        journey.until("the Flash dialog to find the image and the drive", |j| {
            let log = j.app(files).log();
            log.contains("files-flash-image bytes=1024")
                && log.contains("files-flash-targets count=1")
        });
        settled(journey);
        // Pick the drive, press Flash: the erase confirmation comes first, then the write.
        point(journey, 760.0, 388.0);
        click(journey);
        settled(journey);
        point(journey, 932.0, 555.0);
        click(journey);
        journey.until("the erase confirmation", |j| {
            j.app(files).log().contains("files-flash-confirm")
        });
        settled(journey);
        click(journey);
        fake.expect_call("OpenDevice");
        fake.release_open();
        journey.until("the flash to finish", |j| {
            j.app(files).log().contains("files-flash-result Done")
        });
        settled(journey);
        let written = std::fs::read(&device).expect("device");
        assert_eq!(written[..1024], image[..], "the image reached the drive");
        assert!(
            written[1024..].iter().all(|byte| *byte == 0),
            "wrote past the image"
        );
        eject(journey, files, &fake);
    });
}

/// Eject powers the drive off through UDisks.
fn eject(journey: &mut Journey, files: usize, fake: &Udisks) {
    point(journey, 932.0, 555.0);
    click(journey);
    fake.expect_call("PowerOff");
    journey.until("Flash to report the drive ejected", |j| {
        j.app(files).log().contains("files-flash-ejected")
    });
}

stilra_journey::catalog!(REMOVABLE);
