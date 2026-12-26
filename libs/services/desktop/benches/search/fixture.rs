use std::{
    env,
    fs::{self, File},
    path::PathBuf,
    process::{self, Command},
    time::{Duration, SystemTime},
};

use stilra_test::Sandbox;

const FIXTURE: &str = "STILRA_SEARCH_BENCH_FIXTURE";

/// Start measurements in a child with its own cache and a settled index fixture by default.
pub fn enter() -> PathBuf {
    if let Some(root) = env::var_os(FIXTURE) {
        let root = PathBuf::from(root);
        let cache = root.join("cache");
        assert!(
            root.file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"search-bench-"))
        );
        assert_eq!(
            stilra_os_api::xdg::cache_home().as_deref(),
            Some(cache.as_path())
        );
        return cache.join("stilra-desktop");
    }

    let fixture = Sandbox::new("search-bench");
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(env::args_os().skip(1))
        .env(FIXTURE, fixture.path())
        .env("XDG_CACHE_HOME", fixture.join("cache"));
    if env::var_os("STILRA_BENCH_QUERY").is_none() {
        seed_default(&mut command, &fixture);
    }

    let status = command.status().unwrap();
    drop(fixture);
    process::exit(status.code().unwrap_or(1));
}

fn seed_default(command: &mut Command, fixture: &Sandbox) {
    let home = fixture.create_dir("home");
    let data = fixture.create_dir("data/applications");
    let then = SystemTime::now() - Duration::from_secs(60);
    for group in 0..128 {
        let parent = format!("home/group-{group:03}");
        let depth = fixture.create_dir(format!("{parent}/work/nested"));
        for number in 0..128 {
            File::create(depth.join(format!("report-{number:03}.txt"))).unwrap();
        }

        if group == 46 {
            File::create(depth.join("needle-target.txt")).unwrap();
        }

        for dir in [
            depth,
            fixture.join(format!("{parent}/work")),
            fixture.join(parent),
        ] {
            File::open(dir).unwrap().set_modified(then).unwrap();
        }
    }

    File::open(&home).unwrap().set_modified(then).unwrap();
    for number in 0..256 {
        fs::write(
            data.join(format!("app{number}.desktop")),
            format!("[Desktop Entry]\nType=Application\nName=App {number}\nExec=/bin/true\n"),
        )
        .unwrap();
    }

    command
        .env("HOME", &home)
        .env("XDG_DATA_HOME", fixture.join("data"))
        .env("XDG_DATA_DIRS", fixture.join("data"))
        .env("XDG_STATE_HOME", fixture.join("state"));
}
