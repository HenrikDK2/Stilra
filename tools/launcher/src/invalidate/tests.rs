use super::invalidate;
use crate::Error;
use crate::json::Json;
use std::path::{Path, PathBuf};

struct Layout {
    base: PathBuf,
    directories: Vec<Vec<u8>>,
    locked: Vec<Vec<u8>>,
    outputs: Vec<PathBuf>,
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn write(path: &Path, data: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap_or(path))
        .unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(path, data).unwrap_or_else(|error| panic!("{error}"));
}

fn layout(name: &str) -> Layout {
    let base = std::env::temp_dir().join(format!(
        "stilra-launcher-invalidate-{name}-{}",
        std::process::id()
    ));
    let _ignored = std::fs::remove_dir_all(&base);
    let (target, build) = (base.join("target"), base.join("build"));
    write(&target.join("stilra-host/.cargo-lock"), b"");
    write(&target.join("stilra-host/.cargo-artifact-lock"), b"");
    write(&build.join("stilra-host/.cargo-build-lock"), b"");
    let out = build.join("stilra-host/build/regex-lite/0123abcd/out");
    let outputs = vec![
        out.join("libregex_lite-0123abcd.rlib"),
        out.join("libregex_lite-0123abcd.rmeta"),
    ];
    for path in &outputs {
        write(path, b"library");
    }
    let canonical = |path: &Path| {
        std::fs::canonicalize(path)
            .map(|path| text(&path).into_bytes())
            .unwrap_or_default()
    };
    let directories = vec![text(&target).into_bytes(), text(&build).into_bytes()];
    let mut locked = vec![canonical(&target), canonical(&build)];
    locked.sort();
    Layout {
        base,
        directories,
        locked,
        outputs,
    }
}

fn state(registry: &str) -> Json {
    let mut state = Json::obj();
    let mut compiler = Json::obj();
    compiler.set("version", Json::str(crate::graph::PIN));
    state.set("compiler", compiler);
    state.set("registry", Json::strs([registry]));
    state
}

fn unit(files: &[PathBuf], incremental: Option<bool>) -> Json {
    let mut target = Json::obj();
    target.set("name", Json::str("regex_lite"));
    target.set("kind", Json::strs(["lib"]));
    let mut profile = Json::obj();
    if let Some(incremental) = incremental {
        profile.set("incremental", Json::Bool(incremental));
    }
    let mut unit = Json::obj();
    unit.set("target", target);
    unit.set(
        "manifest_path",
        Json::str("/registry/regex-lite-0.1.9/Cargo.toml"),
    );
    unit.set("profile", profile);
    unit.set("filenames", Json::strs(files.iter().map(|path| text(path))));
    unit
}

fn rejected(result: Result<(), Error>) -> bool {
    matches!(result, Err(Error::Unsafe | Error::Fail(_)))
}

#[test]
fn removes_exactly_the_proven_outputs() {
    let layout = layout("accept");
    let units = [unit(&layout.outputs, Some(false))];
    let result = invalidate(
        &state("/registry/regex-lite-0.1.9"),
        &units,
        &layout.directories,
        &layout.locked,
    );
    assert!(result.is_ok(), "{result:?}");
    assert!(layout.outputs.iter().all(|path| !path.exists()));
    assert!(
        layout
            .base
            .join("build/stilra-host/.cargo-build-lock")
            .exists()
    );
    let _ignored = std::fs::remove_dir_all(&layout.base);
}

#[test]
fn unprovable_invalidation_is_denied() {
    let layout = layout("deny");
    let registry = "/registry/regex-lite-0.1.9";
    let good = [unit(&layout.outputs, None)];
    let run = |state: &Json, units: &[Json]| {
        invalidate(state, units, &layout.directories, &layout.locked)
    };
    assert!(rejected(run(
        &state(registry),
        &[unit(&layout.outputs, Some(true))]
    )));
    let mut other = state(registry);
    other.set(
        "compiler",
        Json::Obj(vec![(b"version".to_vec(), Json::str("unknown"))]),
    );
    assert!(rejected(run(&other, &good)));
    assert!(rejected(run(&state("/elsewhere"), &good)));
    let outside = layout.base.join("preserved.rlib");
    write(&outside, b"outside native dev outputs");
    assert!(rejected(run(
        &state(registry),
        &[unit(&[outside.clone(), layout.outputs[1].clone()], None)]
    )));
    assert_eq!(
        std::fs::read(&outside).ok().as_deref(),
        Some(&b"outside native dev outputs"[..])
    );
    let links = layout
        .base
        .join("build/stilra-host/build/regex-lite/symlink-unit/out");
    std::fs::create_dir_all(&links).unwrap_or_else(|error| panic!("{error}"));
    let mut linked = Vec::new();
    for (path, extension) in layout.outputs.iter().zip(["rlib", "rmeta"]) {
        let link = links.join(format!("libregex_lite-symlink-unit.{extension}"));
        std::os::unix::fs::symlink(path, &link).unwrap_or_else(|error| panic!("{error}"));
        linked.push(link);
    }
    assert!(rejected(run(&state(registry), &[unit(&linked, None)])));
    let wrong = invalidate(
        &state(registry),
        &good,
        &layout.directories,
        &layout.locked[..1],
    );
    assert!(rejected(wrong));
    let parent = layout.outputs[0]
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let retained = parent.with_file_name("retained-output");
    std::fs::rename(&parent, &retained).unwrap_or_else(|error| panic!("{error}"));
    std::os::unix::fs::symlink(&retained, &parent).unwrap_or_else(|error| panic!("{error}"));
    assert!(rejected(run(&state(registry), &good)));
    assert!(layout.outputs.iter().all(|path| path.exists()));
    let _ignored = std::fs::remove_dir_all(&layout.base);
}
