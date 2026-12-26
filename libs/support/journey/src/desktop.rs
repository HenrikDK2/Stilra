//! The desktop around every case: built-in defaults plus the standard wallpaper.
//!
//! The template is `tools/fixtures/standard-config`, shared with the booted journeys and
//! `just session`, and the image is `tools/fixtures/wallpaper.png`. A case's own config is
//! appended after the template and may add only what the case needs functionally, never how
//! the desktop looks. The wallpaper is the real `stilra-wallpaper` app, started with the
//! same config block the compositor sees, so shots show what the owner's desktop shows.
//!
//! A case that needs another backdrop says so with [`Desktop::Own`] and a reason;
//! `check-desktop` fails a source that does so without being listed.

use std::path::{Path, PathBuf};

/// The fixtures folder, read at run time from the checkout this crate was built in.
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tools/fixtures");

/// Which desktop a case runs on.
#[derive(Clone, Copy, Debug, Default)]
pub enum Desktop {
    /// Default config and the standard wallpaper.
    #[default]
    Standard,
    /// No wallpaper client and no standard config: the case's own config is the whole
    /// desktop. The text says why the case cannot use the standard one.
    Own(&'static str),
}

impl Desktop {
    /// The compositor config text for a case that appends `case`.
    pub(crate) fn config(self, case: &str) -> String {
        match self {
            Self::Standard => {
                assert!(
                    !case.contains("wallpaper {"),
                    "journey: the case config has its own wallpaper block; \
                     use Desktop::Own(reason) and list the file in check-desktop's allowlist"
                );
                let template = std::fs::read_to_string(format!("{FIXTURES}/standard-config"))
                    .expect("read the standard config");
                let image = format!("{FIXTURES}/wallpaper.png");
                format!("{}{case}", template.replace("{wallpaper}", &image))
            }
            Self::Own(reason) => {
                assert!(!reason.trim().is_empty(), "Desktop::Own needs a reason");
                case.to_owned()
            }
        }
    }

    pub(crate) fn standard(self) -> bool {
        matches!(self, Self::Standard)
    }
}

const WALLPAPER: &str = "stilra-wallpaper";

/// The cargo profile folder above the test executable (`<target>/<profile>`).
pub(crate) fn profile_dir(exe: &Path) -> PathBuf {
    exe.ancestors()
        .skip(1)
        .find(|dir| dir.join("build").is_dir() && dir.file_name().is_some_and(|n| n != "build"))
        .expect("journey: locate the cargo profile folder")
        .to_path_buf()
}

/// Where the wallpaper app lives (`<target>/<profile>/stilra-wallpaper`).
pub(crate) fn wallpaper_binary() -> PathBuf {
    profile_dir(&std::env::current_exe().expect("test executable path")).join(WALLPAPER)
}

/// Builds the wallpaper app beside the test executable through Cargo’s freshness check, so no entry point
/// (nextest, `cargo test -p X`, CI) needs a build step of its own. Runs before the case
/// environment is entered, while cargo still has its own HOME and toolchain. Cargo's target
/// directory lock serialises concurrent cases; the finished binary appears atomically.
pub(crate) fn ensure_wallpaper() {
    let exe = std::env::current_exe().expect("test executable path");
    let dir = profile_dir(&exe);

    // Only the re-executed case lacks the caller's Cargo environment.
    if std::env::var_os(crate::env::ROOT).is_some() {
        return;
    }

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    build_wallpaper(&dir, std::process::Command::new(cargo));
}

fn build_wallpaper(dir: &Path, mut cargo: std::process::Command) {
    let profile = match dir.file_name().and_then(|n| n.to_str()) {
        Some("debug") | None => "dev",
        Some(name) => name,
    };
    let target = dir.parent().expect("target folder");
    let status = cargo
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.."))
        .args(["build", "--locked", "--profile", profile, "-p", WALLPAPER])
        .args(["--features", "stilra-sys/test-switches", "--target-dir"])
        .arg(target)
        .status()
        .expect("journey: run cargo to build the wallpaper");

    assert!(
        status.success() && dir.join(WALLPAPER).is_file(),
        "journey: building {WALLPAPER} failed ({status})"
    );
}

/// Writes the standard wallpaper block where the wallpaper app reads its config.
pub(crate) fn wallpaper_config(root: &Path) -> PathBuf {
    let path = root.join("standard-wallpaper.conf");
    std::fs::write(&path, Desktop::Standard.config("")).expect("write the standard config");

    path
}

#[test]
fn existing_wallpaper_still_runs_cargo() {
    let root = stilra_test::Sandbox::new("wallpaper-build");
    let dir = root.create_dir("debug");
    std::fs::write(dir.join(WALLPAPER), "stale").unwrap();
    let mut cargo = std::process::Command::new("sh");
    cargo
        .args(["-c", r#"test "$0" = build && echo current > "$OUT""#])
        .env("OUT", dir.join(WALLPAPER));
    build_wallpaper(&dir, cargo);
    assert_eq!(
        std::fs::read_to_string(dir.join(WALLPAPER)).unwrap(),
        "current\n"
    );
}
