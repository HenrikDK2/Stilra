use super::{Search, Step, Theme};
use std::{fs, path::PathBuf};
use stilra_os::file_tree::Stage;

fn next(search: &mut Search, chain: &mut [Theme], pixmaps: &[PathBuf]) -> Step {
    for _ in 0..32 {
        match search.step(chain, pixmaps, &mut 1) {
            Step::Pending => {}
            step => return step,
        }
    }
    panic!("icon search did not finish its bounded steps");
}

#[test]
fn candidates_progress_across_formats_roots_directories_and_pixmaps() {
    let stage = Stage::with_prefix(&std::env::temp_dir(), ".icon-search-").unwrap();
    let paths = [
        "first/theme/16/apps/sample.png",
        "first/theme/16/apps/sample.svg",
        "second/theme/16/apps/sample.png",
        "first/theme/32/apps/sample.png",
        "pixmaps/sample.png",
        "pixmaps/sample.svg",
    ]
    .map(|path| stage.path().join(path));
    for path in &paths {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, []).unwrap();
    }
    fs::write(
        stage.path().join("first/theme/index.theme"),
        "[Icon Theme]\nDirectories=16/apps,32/apps\n\
         [16/apps]\nSize=16\n[32/apps]\nSize=32\n",
    )
    .unwrap();
    let dirs = [stage.path().join("first"), stage.path().join("second")];
    let mut chain = [Theme::load("theme", &dirs).unwrap()];
    let pixmaps = [stage.path().join("pixmaps")];
    let mut search = Search::new("sample", 16, 1);
    assert!(matches!(
        search.step(&mut chain, &pixmaps, &mut 0),
        Step::Pending
    ));

    for expected in paths {
        let Step::Found(path) = next(&mut search, &mut chain, &pixmaps) else {
            panic!("missing candidate {}", expected.display());
        };
        assert_eq!(path, expected);
    }

    assert!(matches!(
        next(&mut search, &mut chain, &pixmaps),
        Step::Missing
    ));
    assert!(matches!(
        next(&mut search, &mut chain, &pixmaps),
        Step::Missing
    ));
}
