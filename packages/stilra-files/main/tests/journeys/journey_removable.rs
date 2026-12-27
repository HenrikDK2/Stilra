//! A removable drive in the Files sidebar through a private system bus with a fake UDisks:
//! it is listed, a click mounts it and opens it, its unmount control unmounts it, and Flash
//! writes an image to it and ejects.

use stilra_fakes::udisks::Udisks;
use stilra_journey::appsmisc::{Bus, rows};
use stilra_journey::files_b::settled;
use stilra_journey::{BUTTON_LEFT, Frame, Journey, Meta, Options, Pixels, Rect};

const REMOVABLE: Meta = Meta {
    name: "removable_drive",
    risk: "a plugged-in USB drive is missing from the sidebar, clicking it does not mount and \
           open it, its unmount control does not unmount it or stays shown, or Flash writes \
           the wrong bytes to it or never ejects it",
    doc: "docs/usage/files.md#navigation-and-devices",
    paths: &["packages/stilra-files/main/src/app", "libs/services/udisks"],
    replaces: "python journey files_removable.py capture_removable (case files-ops): device \
               rows, mount, sidebar unmount, Flash write and eject; hover tints and focus \
               rings are not ported",
    ..Meta::DEFAULT
};

fn click(journey: &mut Journey) {
    for down in [true, false] {
        journey.button(BUTTON_LEFT, down);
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
        // The mount table is the case's own: one root mount, whatever the machine mounts.
        let table = home.join("mountinfo");
        std::fs::write(&table, "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n").expect("mount table");
        let swaps = home.join("swaps");
        std::fs::write(&swaps, "Filename Type Size Used Priority\n").expect("swap table");
        let files = journey.launch_env(
            env!("CARGO_BIN_EXE_stilra-files"),
            &["--config", config, dir],
            &[
                ("WM_FILES_TRACE", "1"),
                ("STILRA_FILES_MOUNTINFO", table.to_str().expect("utf-8")),
                ("STILRA_UDISKS_SWAPS", swaps.to_str().expect("utf-8")),
                ("DBUS_SYSTEM_BUS_ADDRESS", bus.address.as_str()),
            ],
        );
        journey.until_mapped("files");
        journey.until("the drive row", |j| {
            j.app(files)
                .log()
                .contains("files-devices rows=2 managed=1")
        });
        settled(journey);
        // The drive row: a click mounts it through UDisks and opens its mount point.
        let [x, y, width, height] = journey.content("files");
        // Home and Trash, Network with Connect, empty Bookmarks, then System and USB.
        let usb = y + 364;
        journey.click(x + 100, usb);
        journey.until("UDisks to mount the drive", |_| fake.mounted());
        let listed = "files-listed n=1 ns=";
        journey.until("Files to list the mount point", |j| {
            let log = j.app(files).log();
            log.lines()
                .any(|l| l.starts_with(listed) && l.contains(mount.to_str().expect("utf-8")))
        });
        settled(journey);
        // Back to the images to flash the ISO.
        journey.click(28.0, 28.0);
        journey.until("Files to list the images again", |j| {
            j.app(files).log().matches("files-listed n=1 ").count() >= 3
        });
        settled(journey);
        unmount(journey, files, &fake, x + 184, usb);
        choose_flash(journey, files);
        journey.until("the Flash dialog to find the image and the drive", |j| {
            let log = j.app(files).log();
            log.contains("files-flash-image bytes=1024")
                && log.contains("files-flash-targets count=1")
        });
        settled(journey);
        let (cx, cy) = (x + width / 2, y + height / 2);
        flash_uses_the_mount_snapshot(journey, files, &fake, &table);

        // Keep the new position through selection, confirmation and eject.
        stilra_journey::files_a::drag(journey, (cx, cy - 130), (cx + 64, cy - 190));
        settled(journey);
        let center = (f64::from(cx + 64), f64::from(cy - 60));
        let primary = begin_write(journey, files, &fake, center);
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
        eject(journey, files, &fake, primary);
    });
}

/// Right-clicks the first row and waits for its menu: it opens once its choices load, and
/// keys sent before then go to the list. Flash precedes Properties and Trash.
fn flash_uses_the_mount_snapshot(
    journey: &mut Journey,
    files: usize,
    fake: &Udisks,
    table: &std::path::Path,
) {
    // A simulated system filesystem that cannot be mapped must hide the drive from Flash.
    // Change only the isolated snapshot, then signal UDisks to re-evaluate the same drive.
    let publish = |filesystem| {
        std::fs::write(
            table,
            format!("21 1 8:1 / / rw - {filesystem} /dev/sda1 rw\n"),
        )
        .unwrap();
        fake.set_property(
            stilra_fakes::udisks::DRIVE,
            "org.freedesktop.UDisks2.Drive",
            "Model",
            stilra_dbus::Value::String(format!("Journey USB ({filesystem})")),
        );
    };
    publish("zfs");
    journey.until(
        "Flash to reject the fixture with unresolvable system devices",
        |j| j.app(files).log().contains("files-flash-targets count=0"),
    );
    publish("ext4");
    journey.until("Flash to accept the fixture again", |j| {
        j.app(files)
            .log()
            .matches("files-flash-targets count=1")
            .count()
            == 2
    });
}

fn choose_flash(journey: &mut Journey, files: usize) {
    let menus = journey.app(files).log().matches("files-menu-ready").count();
    rows::click(journey, rows::ROW_Y[0], rows::BUTTON_RIGHT);
    journey.until("the context menu to open", |j| {
        j.app(files).log().matches("files-menu-ready").count() > menus
    });
    settled(journey);
    journey.key("End");
    journey.key("Up");
    journey.key("Up");
    journey.key("Return");
}

/// The sidebar unmount click unmounts the drive through UDisks and the control goes away;
/// the row stays, now not mounted.
fn unmount(journey: &mut Journey, files: usize, fake: &Udisks, x: i32, y: i32) {
    // Look for the minus glyph immediately left of eject, independent of hover tint.
    let unmount_shown = |frame: &Frame| {
        let slot: Rect = [x - 6, y - 5, 13, 11];
        let fill = frame.pixels(slot).next().expect("pixel").2;
        !frame.uniform(slot, fill, 8)
    };
    journey.until_frame("the mounted drive's unmount control", unmount_shown);
    journey.click(x, y);
    fake.expect_call("Unmount");
    journey.until("UDisks to unmount the drive", |_| !fake.mounted());
    journey.until("Files to finish the unmount", |j| {
        j.app(files).log().contains("files-device-complete drive=")
    });
    journey.until_frame("the unmount control to go", |f| !unmount_shown(f));
    let log = journey.app(files).log();
    let last = log.lines().rfind(|l| l.starts_with("files-devices rows="));
    assert_eq!(
        last,
        Some("files-devices rows=2 managed=1"),
        "the unmounted drive keeps its row"
    );
    // Off the sidebar again for the Flash steps.
    journey.pointer_to(640.0, 400.0);
    settled(journey);
}

/// Pick the drive and verify the erase prompt before releasing the fake device.
fn begin_write(
    journey: &mut Journey,
    files: usize,
    fake: &Udisks,
    center: (f64, f64),
) -> (f64, f64) {
    let primary = (center.0 + 154., center.1 + 123.);
    journey.click(center.0, center.1 - 30.);
    settled(journey);
    journey.click(primary.0, primary.1);
    journey.until("the erase confirmation", |j| {
        j.app(files).log().contains("files-flash-confirm")
    });
    settled(journey);
    click(journey);
    fake.expect_call("OpenDevice");

    // A running write has just one button. The old Back position must be inert.
    settled(journey);
    journey.click(center.0 + 40., primary.1);
    settled(journey);
    fake.release_open();
    primary
}

/// Eject powers the drive off through UDisks.
fn eject(journey: &mut Journey, files: usize, fake: &Udisks, primary: (f64, f64)) {
    journey.click(primary.0, primary.1);
    fake.expect_call("PowerOff");
    journey.until("Flash to report the drive ejected", |j| {
        j.app(files).log().contains("files-flash-ejected")
    });
}

stilra_journey::catalog!(REMOVABLE);
