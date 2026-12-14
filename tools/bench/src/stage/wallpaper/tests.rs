use super::*;
use crate::fixture_io::Scratch;
use std::os::unix::fs::PermissionsExt;

#[test]
fn solid_slides_keep_exact_pixels_and_fail_on_an_existing_folder() {
    let scratch = Scratch::new("wallpaper-slides-").unwrap();
    let missing = scratch.path().join("missing-generator");
    let mut ctx = Ctx::new(missing.clone());
    ctx.set("WM_BENCH_WALLPAPER", "synthetic-solid");
    let folder = scratch.path().join("slides");
    slides(&ctx, &missing, &folder, |error| error.to_string()).unwrap();
    assert_eq!(
        fs::read(folder.join("0.ppm")).unwrap(),
        b"P6\n1 1\n255\n\x002P"
    );
    assert_eq!(
        fs::read(folder.join("1.ppm")).unwrap(),
        b"P6\n1 1\n255\n\x8c2P"
    );
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    let expected = fs::create_dir(&folder).unwrap_err().to_string();
    assert_eq!(
        slides(&ctx, &missing, &folder, |_| "spawn error".into()).unwrap_err(),
        expected
    );
}

#[test]
fn generated_slides_keep_selected_executable_size_seed_and_order() {
    let scratch = Scratch::new("wallpaper-generator-").unwrap();
    let bench = scratch.path().join("chosen generator");
    fs::write(
        &bench,
        b"#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$0.args\"\nprintf '%s:%s' \"$2\" \"$3\" > \"$4\"\n",
    )
    .unwrap();
    fs::set_permissions(&bench, fs::Permissions::from_mode(0o700)).unwrap();
    let mut ctx = Ctx::new(scratch.path().join("unselected-generator"));
    ctx.size = "123x456".into();
    let folder = scratch.path().join("two slides");
    slides(&ctx, &bench, &folder, |error| error.to_string()).unwrap();
    assert_eq!(fs::read(folder.join("0.ppm")).unwrap(), b"123x456:29");
    assert_eq!(fs::read(folder.join("1.ppm")).unwrap(), b"123x456:30");
    assert_eq!(
        fs::read_to_string(bench.with_file_name("chosen generator.args")).unwrap(),
        format!(
            "wallpaper\n123x456\n29\n{}\nwallpaper\n123x456\n30\n{}\n",
            folder.join("0.ppm").display(),
            folder.join("1.ppm").display()
        )
    );
}

#[test]
fn spawn_and_exit_failures_keep_their_distinct_diagnostics() {
    let scratch = Scratch::new("wallpaper-errors-").unwrap();
    let missing = scratch.path().join("missing-generator");
    let ctx = Ctx::new(missing.clone());
    let spawn = Command::new(&missing).status().unwrap_err().to_string();
    let plain = scratch.path().join("plain");
    assert_eq!(
        slides(&ctx, &missing, &plain, |error| error.to_string()).unwrap_err(),
        spawn
    );
    assert_eq!(fs::read_dir(plain).unwrap().count(), 0);
    let labeled = scratch.path().join("labeled");
    assert_eq!(
        slides(&ctx, &missing, &labeled, |error| {
            format!("{}: {error}", missing.display())
        })
        .unwrap_err(),
        format!("{}: {spawn}", missing.display())
    );
    let failed = scratch.path().join("failed");
    let status = Command::new("/bin/false").status().unwrap();
    assert_eq!(
        slides(&ctx, Path::new("/bin/false"), &failed, |_| "spawn error"
            .into())
        .unwrap_err(),
        format!("wm-bench wallpaper failed: {status}")
    );
    assert_eq!(fs::read_dir(failed).unwrap().count(), 0);
}
