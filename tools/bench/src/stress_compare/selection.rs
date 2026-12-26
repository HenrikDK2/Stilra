//! One independent observation per capture, with manifest completeness checked when supplied.

use super::{Capture, Rows, USAGE, capture};
use crate::common::{Result, json::Json};
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

fn below(path: &Path, found: &mut Vec<PathBuf>, depth: usize) -> Result<()> {
    match fs::symlink_metadata(path.join("stress.phases.json")) {
        Ok(meta) if meta.is_file() => {
            found.push(path.to_owned());
            return Ok(());
        }
        Ok(_) => {
            return Err(format!(
                "{}: phase manifest must be a regular file",
                path.display()
            ));
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{}: {error}", path.display())),
    }

    if depth < 4 {
        let listing = fs::read_dir(path).map_err(|error| format!("{}: {error}", path.display()))?;
        for entry in listing {
            let entry = entry.map_err(|error| format!("{}: {error}", path.display()))?;
            if entry
                .file_type()
                .map_err(|error| format!("{}: {error}", entry.path().display()))?
                .is_dir()
            {
                below(&entry.path(), found, depth + 1)?;
            }
        }
    }
    Ok(())
}

pub(super) fn first(dir: &Path) -> Result<Option<(PathBuf, Capture)>> {
    if !dir
        .try_exists()
        .map_err(|error| format!("{}: {error}", dir.display()))?
    {
        return Ok(None);
    }

    let mut found = Vec::new();
    below(dir, &mut found, 0)?;
    match found.as_slice() {
        [] => Ok(None),
        [path] => capture(path).map(|capture| Some((path.to_owned(), capture))),
        _ => Err(format!(
            "{}: expected one capture, found {}",
            dir.display(),
            found.len()
        )),
    }
}

fn manifest(path: &Path) -> Result<Option<Vec<PathBuf>>> {
    let file = path.join("manifest.json");
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}: {error}", file.display())),
    };
    let manifest = Json::parse(&text).map_err(|error| format!("{}: {error}", file.display()))?;
    let runs = manifest.get("runs").items();
    if manifest.get("state").as_str() != Some("complete")
        || runs.is_empty()
        || manifest.get("runs_requested").as_f64() != Some(runs.len() as f64)
    {
        return Err(format!("{}: stress manifest is incomplete", file.display()));
    }

    let mut paths = Vec::new();
    let mut indices = BTreeSet::new();
    for run in runs {
        let index = run
            .get("index")
            .as_f64()
            .filter(|index| *index > 0.0 && *index <= runs.len() as f64 && index.fract() == 0.0)
            .ok_or_else(|| format!("{}: bad stress run index", file.display()))?
            as usize;
        if !indices.insert(index)
            || run.get("success").as_bool() != Some(true)
            || *run.get("failure_kind") != Json::Null
        {
            return Err(format!(
                "{}: run {index} is repeated or failed",
                file.display()
            ));
        }

        let relative = run
            .get("captures")
            .as_str()
            .map(Path::new)
            .filter(|path| {
                path.components()
                    .all(|part| matches!(part, Component::Normal(_)))
            })
            .ok_or_else(|| format!("{}: run {index} has no capture path", file.display()))?;
        let source = path.join(relative);
        let source = source
            .canonicalize()
            .map_err(|error| format!("{}: {error}", source.display()))?;
        if !source.starts_with(path) {
            return Err(format!(
                "{}: run {index} capture is outside its results directory",
                file.display()
            ));
        }

        let mut found = Vec::new();
        below(&source, &mut found, 0)?;
        if let [capture] = found.as_slice() {
            paths.push(capture.clone());
        } else {
            return Err(format!(
                "{}: run {index} needs exactly one capture",
                file.display()
            ));
        }
    }
    Ok(Some(paths))
}

#[derive(Default)]
pub(super) struct Selection {
    seen: BTreeSet<PathBuf>,
}

impl Selection {
    fn include(&mut self, found: PathBuf) -> Result<PathBuf> {
        let canonical = found
            .canonicalize()
            .map_err(|error| format!("{}: {error}", found.display()))?;
        let run = canonical
            .ancestors()
            .find(|ancestor| {
                ancestor.file_name().is_some_and(|name| name == "captures")
                    && ancestor
                        .parent()
                        .and_then(Path::file_name)
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("run-"))
            })
            .unwrap_or(&canonical);
        if !self.seen.insert(run.to_owned()) {
            return Err(format!(
                "duplicate or overlapping stress run: {}",
                found.display()
            ));
        }
        Ok(canonical)
    }

    pub(super) fn side(&mut self, paths: &[String]) -> Result<Vec<Rows>> {
        let mut found = Vec::new();
        for path in paths {
            let path = Path::new(path)
                .canonicalize()
                .map_err(|error| format!("{path}: {error}"))?;
            if let Some(listed) = manifest(&path)? {
                found.extend(listed);
            } else {
                below(&path, &mut found, 0)?;
            }
        }

        if found.len() < 2 {
            return Err(format!(
                "{USAGE}\nfound {} capture(s) in {paths:?}",
                found.len()
            ));
        }

        found.sort_unstable();
        let unique = found
            .into_iter()
            .map(|path| self.include(path))
            .collect::<Result<Vec<_>>>()?;
        unique
            .iter()
            .map(|dir| capture(dir).map(|data| data.rows))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_io::Scratch;

    #[test]
    fn path_aliases_and_capture_siblings_cannot_count_as_independent_runs() {
        let scratch = Scratch::new("capture-selection").unwrap();
        let captures = scratch.path().join("run-001/captures");
        let a = captures.join("a");
        let b = captures.join("b");
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        let alias = scratch.path().join("alias");
        std::os::unix::fs::symlink(&a, &alias).unwrap();

        let mut selecting = Selection::default();
        selecting.include(a).unwrap();
        assert!(selecting.include(alias).is_err());
        assert!(selecting.include(b).is_err());
        fs::write(
            scratch.path().join("manifest.json"),
            r#"{"state":"running","runs_requested":2,"runs":[]}"#,
        )
        .unwrap();
        assert!(manifest(scratch.path()).unwrap_err().contains("incomplete"));
    }
}
