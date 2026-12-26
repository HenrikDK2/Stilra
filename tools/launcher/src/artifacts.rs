//! Bind artifact ownership to known compiler bytes and to the sources that built each unit.

use crate::inputs::{REGEX, digest, identity};
use crate::json::{self, Json};
use crate::py::{self, join1};
use crate::{Error, field, os_error};

/// Digest of the compiler and every sysroot library byte; `None` without full content digests.
pub fn compiler_key(state: &Json) -> Result<Json, Error> {
    let compiler = field(state, "compiler")?;
    if !compiler.truthy() {
        return Ok(Json::Null);
    }
    let sysroot = field(compiler, "sysroot")?.as_bytes().unwrap_or_default();
    let library = join1(sysroot, "lib");
    let below = [&library[..], b"/"].concat();
    let executables = field(compiler, "executables")?.as_arr().unwrap_or_default();
    let links = |record: &Json| {
        let stat = record
            .as_arr()
            .and_then(|record| record.first())
            .and_then(Json::as_arr)
            .unwrap_or_default();
        Json::Arr(stat.iter().skip(6).take(2).cloned().collect())
    };
    let content = |record: &Json| {
        record
            .as_arr()
            .and_then(|record| record.get(1))
            .cloned()
            .unwrap_or(Json::Null)
    };
    let mut files = Vec::new();
    for (path, record) in field(state, "files")?.as_obj().unwrap_or_default() {
        if executables.contains(&Json::str(path)) || path.starts_with(&below) {
            let resolved = py::realpath(path).map_err(|error| os_error(&error, path))?;
            let entry = [
                Json::str(path),
                Json::Str(resolved),
                links(record),
                content(record),
            ];
            if entry[3] == Json::Null {
                return Ok(Json::Null);
            }
            files.push((path.clone(), Json::Arr(entry.to_vec())));
        }
    }
    let mut directories = Vec::new();
    for (path, record) in field(state, "directories")?.as_obj().unwrap_or_default() {
        if *path == library || path.starts_with(&below) {
            directories.push((
                path.clone(),
                Json::Arr(vec![Json::str(path), links(record), content(record)]),
            ));
        }
    }
    for list in [&mut files, &mut directories] {
        list.sort_by(|left, right| json::py_cmp(&left.0, &right.0));
    }
    let sorted =
        |list: Vec<(Vec<u8>, Json)>| Json::Arr(list.into_iter().map(|(_, entry)| entry).collect());
    Ok(Json::str(digest(&Json::Arr(vec![
        compiler.clone(),
        sorted(files),
        sorted(directories),
    ]))))
}

/// Every recorded artifact still has its recorded identity.
pub fn artifacts_match(owner: &Json) -> bool {
    let Some(artifacts) = owner.get("artifacts").filter(|value| value.truthy()) else {
        return false;
    };
    let Some(artifacts) = artifacts.as_arr() else {
        return false;
    };
    artifacts.iter().all(|entry| match entry.as_arr() {
        Some([path, record]) => path
            .as_bytes()
            .is_some_and(|path| identity(path).is_ok_and(|value| value == *record)),
        _ => false,
    })
}

fn local_name(state: &Json, manifest: &Json) -> Result<Option<String>, Error> {
    let root = field(state, "root")?.as_bytes().unwrap_or_default();
    for (name, relative) in field(state, "components")?.as_obj().unwrap_or_default() {
        let path = py::join(
            root,
            &[relative.as_bytes().unwrap_or_default(), b"Cargo.toml"],
        );
        if *manifest == Json::Str(path) {
            return Ok(Some(String::from_utf8_lossy(name).into_owned()));
        }
    }
    Ok(None)
}

/// Record proofs for owned units; return the Cargo packages to clean before a rebuild.
pub fn ownership(
    state: &Json,
    tool: &str,
    artifacts: &[Json],
    owners: &mut Json,
) -> Result<Vec<String>, Error> {
    let key_of_compiler = field(state, "compiler_key")?;
    let registry = state
        .get("registry")
        .and_then(Json::as_arr)
        .unwrap_or_default();
    let mut dirty = Vec::new();
    for item in artifacts {
        let filenames = field(item, "filenames")?;
        let key = digest(filenames);
        let manifest = field(item, "manifest_path")?;
        let name = local_name(state, manifest)?;
        let signature = match &name {
            Some(name) => Json::Arr(vec![
                field(state, "root")?.clone(),
                field(field(state, "codes")?, name)?.clone(),
            ]),
            None => Json::Null,
        };
        let owner = owners
            .get(&key)
            .filter(|owner| owner.is_obj())
            .cloned()
            .unwrap_or_else(Json::obj);
        let current = artifacts_match(&owner);
        let compiler_owned = *key_of_compiler != Json::Null
            && owner.get("compiler") == Some(key_of_compiler)
            && owner.get("manifest") == Some(manifest)
            && current;
        let source_owned = name.is_none()
            || (owner.get("signature").unwrap_or(&Json::Null) == &signature && current);
        if item.get("fresh") != Some(&Json::Bool(false)) && !(compiler_owned && source_owned) {
            let unit = field(item, "package_id")?
                .as_bytes()
                .map(String::from_utf8_lossy)
                .unwrap_or_default();
            let path =
                String::from_utf8_lossy(manifest.as_bytes().unwrap_or_default()).into_owned();
            if *key_of_compiler == Json::Null {
                return Err(Error::Fail(format!(
                    "cannot attest reused artifacts for a redirected or unidentified compiler: {unit} ({path}); \
                     clean development artifacts with cargo clean --profile stilra-host -p PACKAGE, then rerun the launcher"
                )));
            }
            let target = field(field(item, "target")?, "name")?;
            if let Some(name) = &name {
                dirty.push(if name == "common" {
                    "stilra-tool-common".to_owned()
                } else {
                    format!("stilra-{name}")
                });
            } else if *target == Json::str("regex_lite")
                && registry.contains(&Json::Str(py::dirname(
                    manifest.as_bytes().unwrap_or_default(),
                )))
            {
                dirty.push(format!("regex-lite@{REGEX}"));
            } else {
                return Err(Error::Fail(format!(
                    "compiler ownership changed for an unsupported dependency {unit} ({path}); clean that \
                     dependency's development artifacts with cargo clean --profile stilra-host -p PACKAGE, then rerun the launcher"
                )));
            }
            continue;
        }
        // These proofs stay in memory until every unit and input passes final validation.
        let mut recorded = Vec::new();
        for path in filenames.as_arr().unwrap_or_default() {
            let path = path.as_bytes().unwrap_or_default();
            recorded.push(Json::Arr(vec![
                Json::str(path),
                identity(path).map_err(|error| os_error(&error, path))?,
            ]));
        }
        let mut proof = Json::obj();
        proof.set("signature", signature);
        proof.set("compiler", key_of_compiler.clone());
        proof.set("manifest", manifest.clone());
        proof.set("artifacts", Json::Arr(recorded));
        owners.set(&key, proof);
    }
    if !dirty.is_empty() {
        dirty.push(format!("stilra-{tool}"));
    }
    dirty.sort();
    dirty.dedup();
    Ok(dirty)
}
