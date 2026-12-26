use std::{ffi::OsStr, fs, os::unix::ffi::OsStrExt, path::Path, time::Instant};

use stilra_journey::{Journey, Meta, Options, files_a, files_b::settled, panel::recording_handler};

const SEARCH: Meta = Meta {
    name: "files_recursive_search",
    risk: "recursive results select an unrelated duplicate, drag moves a file across volumes, or navigation leaves stale results active",
    doc: "docs/usage/files.md#selection-and-views",
    paths: &[
        "packages/stilra-files/main/src/app/search.rs",
        "packages/stilra-files/ops/src/lanes/search.rs",
    ],
    ..Meta::DEFAULT
};

fn query(journey: &mut Journey, app: usize, query: &str, count: usize) {
    let before = journey
        .app(app)
        .log()
        .matches("files-search-start token=")
        .count();
    journey.key("Ctrl+f");
    let (prefix, last) = query.split_at(query.len() - 1);
    journey.text(prefix);
    let started = Instant::now();
    journey.text(last);
    let key_round_trip = started.elapsed();
    let mut first = None;
    journey.until("current recursive query to finish", |journey| {
        let log = journey.app(app).log();
        let starts = log
            .lines()
            .filter_map(|line| line.strip_prefix("files-search-start token="));
        let Some(token) = starts.skip(before).last() else {
            return false;
        };
        let finished = log.contains(&format!(
            "files-search-results token={token} n={count} scanning=false"
        ));
        if first.is_none()
            && (finished
                || log.contains(&format!(
                    "files-search-results token={token} n=1 scanning=true"
                )))
        {
            first = Some(started.elapsed());
        }
        finished
    });
    eprintln!(
        "Files query {query} key {:?}, first observed {:?}, complete observed {:?}",
        key_round_trip,
        first.expect("at least the final results were observed"),
        started.elapsed()
    );
    settled(journey);
}

#[test]
fn files_recursive_search() {
    stilra_journey::run(&SEARCH, Options::default(), |journey: &mut Journey| {
        let root = journey.home().join("tree");
        let first = root.join("alpha/deep");
        let second = root.join("beta/deep");
        let drop = root.join("destination");
        for folder in [&first, &second, &drop] {
            fs::create_dir_all(folder).unwrap();
        }
        let name = OsStr::from_bytes(b"duplicate\xff.txt");
        let first = first.join(name);
        let second = second.join(name);
        fs::write(&first, b"alpha\n").unwrap();
        fs::write(&second, b"beta\n").unwrap();
        let noise = root.join("records");
        for group in 0..64 {
            let folder = noise.join(format!("{group:02}/nested"));
            fs::create_dir_all(&folder).unwrap();
            for entry in 0..256 {
                fs::File::create(folder.join(format!("report-{entry:03}"))).unwrap();
            }
        }
        let opened = recording_handler(journey, "search-open", "text/plain");
        let app = launch_with_mount(journey, &root, first.parent().unwrap());
        files_a::until_logged(journey, app, "files-idle");
        journey.key("Ctrl+1");

        journey.key("Ctrl+f");
        journey.key("d");
        journey.key("Escape");
        files_a::until_logged(journey, app, "files-filter n=4");

        query(journey, app, "duplicate", 2);
        let [x, y, _, _] = journey.content("files");
        files_a::click(journey, x + 320, y + 148);
        journey.key("Return");
        journey.until("the selected native file to reach the application", |_| {
            opened.exists()
        });
        assert_eq!(fs::read(&opened).unwrap(), second.as_os_str().as_bytes());

        let arriving = first.with_file_name("duplicate-extra.txt");
        fs::write(&arriving, b"arriving\n").unwrap();
        let reply_count = journey.app(app).log().matches("n=3 scanning=false").count();
        journey.key("Ctrl+r");
        journey.until("refresh to add the new row ahead of the selection", |j| {
            j.app(app).log().matches("n=3 scanning=false").count() > reply_count
        });

        journey.key("F2");
        journey.text("duplicate-renamed");
        journey.key("Return");
        let renamed = second.with_file_name("duplicate-renamed.txt");
        journey.until("only beta's result to be renamed", |_| renamed.exists());
        assert!(!second.exists());
        assert_eq!(fs::read(&first).unwrap(), b"alpha\n");
        assert_eq!(fs::read(&renamed).unwrap(), b"beta\n");
        fs::remove_file(arriving).unwrap();

        journey.key("Escape");
        // The native result is on the other simulated volume. The background targets the root.
        query(journey, app, "duplicate", 2);
        files_a::drag(journey, (x + 320, y + 106), (x + 520, y + 310));
        let copied = root.join(name);
        journey.until("the nested result to copy across volumes", |_| {
            copied.exists()
        });
        assert_eq!(fs::read(&copied).unwrap(), b"alpha\n");
        assert_eq!(fs::read(&first).unwrap(), b"alpha\n");
        assert!(renamed.exists());

        journey.key("Escape");
        query(journey, app, "duplicate", 3);
        files_a::click(journey, x + 320, y + 190);
        journey.key("Delete");
        journey.until("only beta's renamed result to move to Trash", |_| {
            !renamed.exists()
        });
        assert_eq!(fs::read(&copied).unwrap(), b"alpha\n");
        assert_eq!(fs::read(&first).unwrap(), b"alpha\n");

        journey.key("Escape");
        query(journey, app, "destination", 1);
        journey.key("Return");
        journey.until("Enter to visit the matched directory", |j| {
            listed(&j.app(app).log(), &drop)
        });
        settled(journey);
        assert!(renamed.parent().unwrap().is_dir());
    });
}

fn launch_with_mount(journey: &mut Journey, root: &Path, nested: &Path) -> usize {
    let table = journey.home().join("search-mountinfo");
    fs::write(
        &table,
        format!(
            "21 1 8:1 / / rw - ext4 /dev/sda1 rw\n22 21 8:2 / {} rw - ext4 /dev/sdb1 rw\n",
            nested.display()
        ),
    )
    .unwrap();
    let config = journey.home().join("search-files.conf");
    fs::write(&config, "animations = off\n").unwrap();
    let app = journey.launch_env(
        env!("CARGO_BIN_EXE_stilra-files"),
        &["--config", config.to_str().unwrap(), root.to_str().unwrap()],
        &[
            ("WM_FILES_TRACE", "1"),
            ("STILRA_FILES_MOUNTINFO", table.to_str().unwrap()),
        ],
    );
    journey.until_mapped("files");
    app
}

fn listed(log: &str, directory: &Path) -> bool {
    let path = format!("path={directory:?}");
    log.lines()
        .any(|line| line.starts_with("files-listed ") && line.ends_with(&path))
}

stilra_journey::catalog!(SEARCH);
