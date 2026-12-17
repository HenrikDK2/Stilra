//! The pinned regex-lite registry source must match its locked `.crate` archive byte for byte.

use crate::inputs::REGEX;
use crate::json::Json;
use crate::py::{self, join1};
use crate::tar::Kind;
use crate::{Error, field, os_error};

fn checksum(root: &[u8]) -> Result<Option<Json>, Error> {
    let Ok(text) = std::fs::read(py::path(&join1(root, "Cargo.lock"))) else {
        return Ok(None);
    };
    let Ok(lock) = crate::toml::parse(&text) else {
        return Ok(None);
    };
    let empty = Json::Arr(Vec::new());
    let Some(packages) = lock.get("package").unwrap_or(&empty).as_arr() else {
        return Ok(None);
    };
    for item in packages {
        if *field(item, "name")? == Json::str("regex-lite")
            && *field(item, "version")? == Json::str(REGEX)
        {
            return Ok(item.get("checksum").filter(|value| value.truthy()).cloned());
        }
    }
    Ok(None)
}

fn unpatched(root: &[u8]) -> Result<bool, Error> {
    let path = join1(root, "Cargo.toml");
    let text = std::fs::read(py::path(&path)).map_err(|error| os_error(&error, &path))?;
    let Ok(workspace) = crate::toml::parse(&text) else {
        return Ok(false);
    };
    Ok(!workspace.get("patch").is_some_and(Json::truthy)
        && !workspace.get("replace").is_some_and(Json::truthy))
}

fn fail(message: &str) -> Error {
    Error::Fail(message.into())
}

/// The archive's members, checked against the inventory; returns the expected file set.
fn members(archive: &[u8], package: &[u8], files: &Json) -> Result<Vec<Vec<u8>>, Error> {
    let tarball = crate::gzip::gunzip(archive)
        .map_err(|why| Error::Fail(format!("locked regex-lite archive: {why}")))?;
    let entries = crate::tar::members(&tarball)
        .map_err(|why| Error::Fail(format!("locked regex-lite archive: {why}")))?;
    let prefix = format!("regex-lite-{REGEX}/");
    let mut expected = Vec::new();
    for member in entries {
        match member.kind {
            Kind::Directory => continue,
            Kind::File if member.name.starts_with(prefix.as_bytes()) => {}
            _ => return Err(fail("unsupported locked regex-lite archive entry")),
        }
        let path = join1(package, &member.name[prefix.len()..]);
        let digest = crate::sha256::sha256(member.data);
        let recorded = files
            .get_bytes(&path)
            .and_then(Json::as_arr)
            .and_then(|record| record.get(1));
        if recorded != Some(&Json::str(digest)) {
            return Err(fail(
                "locked regex-lite source changed; restore the Cargo registry",
            ));
        }
        expected.push(path);
    }
    Ok(expected)
}

/// Registry source directories whose every byte matches the locked archive.
pub fn verify(state: &Json) -> Result<Vec<Vec<u8>>, Error> {
    let root = field(state, "root")?.as_bytes().unwrap_or_default();
    let Some(checksum) = checksum(root)? else {
        return Ok(Vec::new());
    };
    if !unpatched(root)? {
        return Ok(Vec::new());
    }
    let files = field(state, "files")?;
    let suffix = format!("/regex-lite-{REGEX}/Cargo.toml");
    let mut verified = Vec::new();
    for (manifest, _) in files.as_obj().unwrap_or_default() {
        if !manifest.ends_with(suffix.as_bytes()) {
            continue;
        }
        let package = py::dirname(manifest);
        let registry = py::dirname(&package);
        let crate_file = format!("regex-lite-{REGEX}.crate");
        let cache = join1(&py::dirname(&py::dirname(&registry)), "cache");
        let archive = py::join(&cache, &[py::basename(&registry), crate_file.as_bytes()]);
        let Some(record) = files.get_bytes(&archive) else {
            continue;
        };
        if record.as_arr().and_then(|record| record.get(1)) != Some(&checksum) {
            return Err(fail("locked regex-lite archive checksum changed"));
        }
        // Parse the very bytes that match the lock, never a second read of the path.
        let bytes =
            std::fs::read(py::path(&archive)).map_err(|error| os_error(&error, &archive))?;
        if Some(&Json::str(crate::sha256::sha256(&bytes))) != Some(&checksum) {
            return Err(fail("locked regex-lite archive checksum changed"));
        }
        let mut expected = members(&bytes, &package, files)?;
        let mut actual: Vec<Vec<u8>> = files
            .as_obj()
            .unwrap_or_default()
            .iter()
            .map(|(path, _)| path.clone())
            .filter(|path| {
                path.starts_with(&[&package[..], b"/"].concat())
                    && *path != join1(&package, ".cargo-ok")
            })
            .collect();
        for set in [&mut expected, &mut actual] {
            set.sort();
            set.dedup();
        }
        if actual != expected {
            return Err(fail(
                "locked regex-lite source membership changed; restore the Cargo registry",
            ));
        }
        verified.push(package);
    }
    Ok(verified)
}
