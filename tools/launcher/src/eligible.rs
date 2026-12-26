//! Whether a validated build may take the fast path: only the reviewed, pinned graph does.

use crate::graph::{LIBRARIES, NESTED_MEMBERS, PIN, config, dependencies, is_config};
use crate::inputs::Env;
use crate::json::Json;
use crate::py::{self, join1};
use crate::{Error, field};
use std::collections::HashSet;

/// Cargo variables that cannot change what a build produces, or whose effect the stamp records.
/// `tools/scripts/dev/dev` sets the job count and `just run` the progress bar: refusing them would
/// refuse the fast path inside the dev shell.
const ALLOWED: [&str; 9] = [
    "CARGO_HOME",
    "CARGO_TARGET_DIR",
    "CARGO_BUILD_TARGET_DIR",
    "CARGO_BUILD_BUILD_DIR",
    "CARGO_BUILD_JOBS",
    "CARGO_HTTP_CAINFO",
    "CARGO_NET_OFFLINE",
    "CARGO_TERM_COLOR",
    "CARGO_TERM_PROGRESS_WHEN",
];
const UNSUPPORTED: [&str; 4] = [
    "RUSTFLAGS",
    "RUSTC",
    "CARGO_ENCODED_RUSTFLAGS",
    "BASH_FUNC_",
];

fn parse(text: &str) -> Json {
    crate::toml::parse(text.as_bytes()).unwrap_or(Json::Null)
}

fn keys_within(value: Option<&Json>, allowed: &[&str]) -> bool {
    let known: HashSet<&[u8]> = allowed.iter().map(|name| name.as_bytes()).collect();
    value
        .and_then(Json::as_obj)
        .is_some_and(|fields| fields.iter().all(|(name, _)| known.contains(&name[..])))
}

fn environment_supported(environment: &Env) -> bool {
    !environment.0.iter().any(|(name, value)| {
        !value.is_empty()
            && ((name.starts_with(b"CARGO_")
                && !ALLOWED.iter().any(|known| known.as_bytes() == name))
                || UNSUPPORTED
                    .iter()
                    .any(|prefix| name.starts_with(prefix.as_bytes())))
    })
}

fn config_supported(root: &[u8], selectors: &[Vec<u8>]) -> Result<bool, Error> {
    let configs: Vec<&Vec<u8>> = selectors
        .iter()
        .filter(|path| is_config(path) && py::exists(path))
        .collect();
    let expected = join1(root, ".cargo/config.toml");
    if configs != [&expected] {
        return Ok(false);
    }
    let Some(config) = config(&expected)? else {
        return Ok(false);
    };
    let settings = config.get("build");
    Ok(keys_within(
        Some(&config),
        &["build", "unstable", "resolver", "env", "target", "alias"],
    ) && keys_within(settings, &["target-dir", "rustflags"])
        && settings
            .and_then(|build| build.get("target-dir"))
            .and_then(Json::as_bytes)
            .is_some()
        && settings.and_then(|build| build.get("rustflags"))
            == Some(&Json::strs(["-C", "force-frame-pointers=yes"]))
        && config.get("env")
            == Some(&parse(
                "[CLIPPY_CONF_DIR]\nvalue = \".cargo\"\nrelative = true",
            ))
        && config.get("unstable") == Some(&parse("feature-unification = true"))
        && config.get("resolver") == Some(&parse("feature-unification = \"workspace\""))
        && config.get("target")
            == Some(&parse(
                "[x86_64-unknown-linux-gnu]\nlinker = \"tools/scripts/dev/mold-linker\"",
            )))
}

fn workspace_supported(root: &[u8]) -> Result<bool, Error> {
    let Some(workspace) = config(&join1(root, "Cargo.toml"))? else {
        return Ok(false);
    };
    let members = match workspace.get("workspace").map(|table| table.get("members")) {
        None => Some(Vec::new()),
        Some(None) => Some(Vec::new()),
        Some(Some(members)) => members
            .as_arr()
            .and_then(|items| items.iter().map(Json::as_bytes).collect()),
    };
    let Some(members) = members else {
        return Ok(false);
    };
    let library = |member: &[u8]| {
        LIBRARIES
            .iter()
            .any(|(_, paths)| paths.iter().any(|(_, path)| path.as_bytes() == member))
    };
    let unsupported = members.iter().any(|member| {
        *member != b"packages/*/*"
            && *member != b"libs/*/*"
            && !NESTED_MEMBERS.iter().any(|path| path.as_bytes() == *member)
            && !member.starts_with(b"tools/")
            && !library(member)
    });
    Ok(!workspace.get("patch").is_some_and(Json::truthy)
        && !workspace.get("replace").is_some_and(Json::truthy)
        && !unsupported
        && members.iter().any(|member| member.starts_with(b"tools/")))
}

/// The manifest `relative` must declare, given which components are libraries.
fn expected(
    component: &str,
    relative: &str,
    libraries: &[(String, String)],
) -> Result<(Json, Json, Json), Error> {
    let library = libraries.iter().any(|(name, _)| name == component);
    let mut dependencies = Json::obj();
    let mut development = Json::obj();
    if component != "common" && !library {
        dependencies = parse("[stilra-tool-common]\npath = \"../common\"");
        for (name, path) in libraries {
            let relative = py::relpath(path.as_bytes(), relative.as_bytes())
                .map_err(|e| Error::Fail(e.to_string()))?;
            dependencies.set(
                format!("stilra-{name}"),
                Json::Obj(vec![(b"path".to_vec(), Json::Str(relative))]),
            );
        }
        development = parse("[stilra-tool-common]\npath = \"../common\"\nfeatures = [\"testing\"]");
    }
    if component == "dev" || component == "common" {
        let regex = parse(
            "version = \"=0.1.9\"\ndefault-features = false\nfeatures = [\"std\", \"string\"]",
        );
        dependencies.set("regex-lite", regex);
    }
    let features = if component == "common" {
        parse("testing = []")
    } else {
        Json::obj()
    };
    Ok((dependencies, development, features))
}

fn components_supported(root: &[u8], tool: &str, state: &Json) -> Result<bool, Error> {
    let components: Vec<(String, String)> = field(state, "components")?
        .as_obj()
        .unwrap_or_default()
        .iter()
        .map(|(name, path)| {
            let text = |value: &[u8]| String::from_utf8_lossy(value).into_owned();
            (text(name), text(path.as_bytes().unwrap_or_default()))
        })
        .collect();
    let libraries: Vec<(String, String)> = components
        .iter()
        .filter(|(name, _)| name != tool && name != "common")
        .cloned()
        .collect();
    for (component, relative) in &components {
        let package = join1(root, relative);
        let Some(manifest) = config(&join1(&package, "Cargo.toml"))? else {
            return Ok(false);
        };
        let (dependencies, development, features) = expected(component, relative, &libraries)?;
        let empty = Json::obj();
        let get = |name: &str| manifest.get(name).unwrap_or(&empty);
        let Some(package_table) = get("package").as_obj().map(|_| get("package")) else {
            return Ok(false);
        };
        if *get("dependencies") != dependencies
            || *get("dev-dependencies") != development
            || *get("features") != features
            || ["target", "build-dependencies"]
                .iter()
                .any(|name| get(name).truthy())
            || package_table
                .get("build")
                .is_some_and(|build| *build != Json::Null)
            || py::exists(&join1(&package, "build.rs"))
            || py::isdir(&join1(&package, "src/bin"))
        {
            return Ok(false);
        }
    }
    Ok(true)
}

fn units_supported(tool: &str, state: &Json, artifacts: &[Json]) -> Result<bool, Error> {
    let mut names = Vec::new();
    for item in artifacts {
        let target = field(item, "target")?;
        names.push(field(target, "name")?.clone());
        if field(target, "kind")?
            .as_arr()
            .is_some_and(|kind| kind.contains(&Json::str("custom-build")))
        {
            return Ok(false);
        }
    }
    let mut expected = vec![
        Json::str(format!("stilra-{tool}")),
        Json::str("stilra_tool_common"),
        Json::str("regex_lite"),
    ];
    for (name, _) in field(state, "components")?.as_obj().unwrap_or_default() {
        if *name != tool.as_bytes() && name != b"common" {
            let library: Vec<u8> = name
                .iter()
                .map(|&b| if b == b'-' { b'_' } else { b })
                .collect();
            expected.push(Json::str([b"stilra_", &library[..]].concat()));
        }
    }
    let (built, wanted): (HashSet<&[u8]>, HashSet<&[u8]>) = (
        names.iter().filter_map(Json::as_bytes).collect(),
        expected.iter().filter_map(Json::as_bytes).collect(),
    );
    if names.iter().any(|name| name.as_bytes().is_none()) || built != wanted {
        return Ok(false);
    }
    let regex = artifacts.iter().find(|item| {
        item.get("target").and_then(|t| t.get("name")) == Some(&Json::str("regex_lite"))
    });
    let manifest = field(regex.unwrap_or(&Json::Null), "manifest_path")?
        .as_bytes()
        .unwrap_or_default();
    let registry = state
        .get("registry")
        .and_then(Json::as_arr)
        .unwrap_or_default();
    if !registry.contains(&Json::Str(py::dirname(manifest))) {
        return Ok(false);
    }
    let kinds = [Json::strs(["bin"]), Json::strs(["lib"])];
    Ok(artifacts.iter().all(|item| {
        item.get("target")
            .and_then(|t| t.get("kind"))
            .is_some_and(|kind| kinds.contains(kind))
    }))
}

/// `true` only for the pinned compiler, a reviewed graph and a fully recorded dependency set.
pub fn eligible(
    state: &Json,
    tool: &str,
    environment: &Env,
    artifacts: &[Json],
    binary: &[u8],
    selectors: &[Vec<u8>],
) -> Result<bool, Error> {
    let root = field(state, "root")?.as_bytes().unwrap_or_default();
    let compiler = field(state, "compiler")?;
    if !compiler.truthy()
        || compiler.get("version") != Some(&Json::str(PIN))
        || !state.get("compiler_key").is_some_and(Json::truthy)
        || !environment_supported(environment)
        || !config_supported(root, selectors)?
        || !workspace_supported(root)?
        || !components_supported(root, tool, state)?
        || !units_supported(tool, state, artifacts)?
    {
        return Ok(false);
    }
    let files = field(state, "files")?;
    Ok(dependencies(binary)
        .is_some_and(|paths| paths.iter().all(|path| files.get_bytes(path).is_some())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supported(names: &[&str]) -> bool {
        environment_supported(&Env(names
            .iter()
            .map(|name| (name.as_bytes().to_vec(), b"1".to_vec()))
            .collect()))
    }

    #[test]
    fn the_dev_shell_and_runner_variables_keep_the_fast_path() {
        assert!(supported(&[
            "CARGO_BUILD_JOBS",
            "CARGO_TERM_COLOR",
            "CARGO_TERM_PROGRESS_WHEN",
            "CARGO_HTTP_CAINFO",
        ]));
        for name in ["CARGO_BUILD_RUSTC", "CARGO_PROFILE_DEV_DEBUG", "RUSTFLAGS"] {
            assert!(!supported(&["CARGO_BUILD_JOBS", name]), "{name}");
        }
    }
}
