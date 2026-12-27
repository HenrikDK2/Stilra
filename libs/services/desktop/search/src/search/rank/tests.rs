use super::*;

#[test]
fn versioned_program_names_keep_their_extension() {
    for (query, file) in [
        ("bsglauncher.exe", "bsglauncher.15.2.0.4683.exe"),
        ("example.appimage", "example-v1.2.appimage"),
    ] {
        let query_text = query;
        let query = Query::new(query_text);
        assert!(matches!(query.file(file), Some(Quality::Prefix)));
        assert!(matches!(query.file(query_text), Some(Quality::Exact)));
    }
    let query = Query::new("bsglauncher.exe");
    for name in [
        "bsglauncher.docs.exe",
        "bsglauncher.15.2.exe.txt",
        "bsglauncher-helper.exe",
    ] {
        assert!(query.file(name).is_none());
    }
    assert!(
        Query::new("invoice.pdf")
            .file("invoice.15.2.1.pdf")
            .is_none()
    );
}

#[test]
fn crowded_prefix_keeps_a_file_without_displacing_the_leading_folder() {
    let scores = Scores::default();
    for index in [0, 5, 12] {
        let mut ranked = Ranked::new(8, &scores);
        let dir = Path::new("/home/test");
        let parent = || Parent::new(dir, &scores);
        for i in 0..=12 {
            if i == index {
                ranked.consider(
                    Quality::Prefix,
                    parent,
                    EntryKind::File,
                    "nvforever-launcher".len(),
                    || dir.join("nvforever-launcher"),
                );
            } else {
                let folder = format!("nvforever-{i}");
                ranked.consider(
                    Quality::Prefix,
                    parent,
                    EntryKind::Directory,
                    folder.len(),
                    || dir.join(&folder),
                );
            }
        }
        let paths: Vec<_> = ranked.paths().collect();
        assert_eq!(paths.len(), 8);
        assert!(paths[0].directory);
        assert!(paths[2].path.ends_with("nvforever-launcher"));
        assert_eq!(paths.iter().filter(|item| !item.directory).count(), 1);
    }
}

#[test]
fn the_seek_index_and_recursive_walk_agree_on_matching_and_activity_ties() {
    use crate::{
        path_search::{self, Event, Normalization, Policy},
        search::files::FileNames,
    };
    use std::fs;
    use stilra_test::Sandbox;

    let fixture = Sandbox::new("shared-rank");
    let root = fixture.path();
    for file in [
        "a/report",
        "b/report",
        "c/report",
        "a/report-april",
        "a/april-report",
        "b/report-notes",
    ] {
        let file = root.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, b"example").unwrap();
    }

    let b = root.join("b/report");
    let highest = root.join("a/report-april");
    let usage = [
        (
            b.as_path(),
            Activity {
                count: 2,
                recency: 1,
            },
        ),
        (
            highest.as_path(),
            Activity {
                count: 10,
                recency: 2,
            },
        ),
    ];
    let scores = Scores::from_path_activity(&usage);
    let lookup = |path: &Path| scores.get(Usage::Path(path));

    let mut seek = FileNames::recording(vec![(root.to_owned(), true)]);
    while !seek.complete() {
        seek.advance(5);
    }

    for text in ["report", "april report", "reprot", "b/report", "notes"] {
        let mut ranked = Ranked::new(8, &scores);
        seek.matches(0..seek.len(), &Query::new(text), &mut ranked);
        let mut recursive = Vec::new();
        let policy = Policy {
            hidden: false,
            normalization: Normalization::Lowercase,
            activity: Some(&lookup),
        };
        path_search::scan(
            [root.to_owned()],
            text,
            policy,
            || false,
            |event| {
                if let Event::Match(hit, _) = event {
                    recursive.push(hit);
                }
            },
        )
        .unwrap();
        recursive.sort_unstable();
        let seek: Vec<_> = ranked.paths().map(|hit| hit.path.as_path()).collect();
        let recursive: Vec<_> = recursive.iter().map(|hit| hit.path.as_path()).collect();
        assert_eq!(seek, recursive, "{text}");
        if text == "report" {
            assert_eq!(
                seek[..3],
                [
                    b.as_path(),
                    root.join("a/report").as_path(),
                    root.join("c/report").as_path()
                ]
            );
        }
    }
}

#[test]
fn recent_visible_paths_can_extend_seek_beyond_its_indexed_roots() {
    use crate::search::files::FileNames;
    use std::fs;
    use stilra_test::Sandbox;

    let fixture = Sandbox::new("seek-recent");
    let home = fixture.create_dir("home");
    let steam = fixture.create_dir("library/steamapps/common");
    let outside = fixture.create_dir("work").join("find-me");
    let hidden = fixture.create_dir(".private").join("find-me");
    let missing = fixture.join("removed/find-me");
    fs::write(&outside, b"visible").unwrap();
    fs::write(&hidden, b"hidden").unwrap();

    let activity = Activity {
        count: 1,
        recency: 1,
    };
    let scores = Scores::from_path_activity(&[
        (&outside, activity),
        (&hidden, activity),
        (&missing, activity),
    ]);
    let query = Query::new("find-me");
    let mut ranked = Ranked::new(8, &scores);
    let mut index = FileNames::recording(vec![(home, true), (steam, false)]);

    while !index.complete() {
        index.advance(8);
    }

    index.matches(0..index.len(), &query, &mut ranked);
    assert_eq!(ranked.paths().count(), 0);
    ranked.recent(&query);
    assert_eq!(
        ranked.paths().map(|hit| &hit.path).collect::<Vec<_>>(),
        [&outside]
    );
}

#[test]
fn seek_and_recursive_walk_agree_on_accents_stem_word_prefix_acronym_and_segments() {
    use crate::{
        path_search::{self, Event, Normalization, Policy},
        search::files::FileNames,
    };
    use std::fs;
    use stilra_test::Sandbox;

    let fixture = Sandbox::new("shared-rank-rich");
    let root = fixture.path();
    for file in [
        "documents/2026/report.pdf",
        "documents/2026/report-2026-backup.zip",
        "documents/2026/my-report.pdf",
        "documents/2026/MyReport.txt",
        "documents/2026/preportable.txt",
        "documents/2026/FooBar.txt",
        "documents/2026/Café.txt",
        "documents/2026/résumé.pdf",
    ] {
        let file = root.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, b"sample").unwrap();
    }

    let scores = Scores::default();
    let mut seek = FileNames::recording(vec![(root.to_owned(), true)]);
    while !seek.complete() {
        seek.advance(16);
    }

    for text in ["report", "doc/rep", "fb", "cafe", "resume"] {
        let mut ranked = Ranked::new(16, &scores);
        seek.matches(0..seek.len(), &Query::new(text), &mut ranked);
        let mut recursive = Vec::new();
        let policy = Policy {
            hidden: false,
            normalization: Normalization::Fold(path_search::fold::fold),
            activity: None,
        };
        path_search::scan(
            [root.to_owned()],
            text,
            policy,
            || false,
            |event| {
                if let Event::Match(hit, _) = event {
                    recursive.push(hit);
                }
            },
        )
        .unwrap();
        recursive.sort_unstable();
        let seek_paths: Vec<_> = ranked.paths().map(|hit| hit.path.as_path()).collect();
        let walk_paths: Vec<_> = recursive.iter().map(|hit| hit.path.as_path()).collect();
        assert_eq!(seek_paths, walk_paths, "{text}");
    }
}
