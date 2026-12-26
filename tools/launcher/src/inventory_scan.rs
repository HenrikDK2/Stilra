//! Which paths the inventory covers: tool sources, manifests, selectors, registry, compiler.

use crate::Error;
use crate::inputs::{Env, REGEX};
use crate::inventory::Inventory;
use crate::json::{self, Json};
use crate::py::{self, join1};

/// Launcher sources: a change to the validator invalidates every stamp it wrote.
pub const LAUNCHER: [&str; 2] = [
    "tools/scripts/dev/lib/launcher",
    "tools/launcher/Cargo.toml",
];
pub const LAUNCHER_SOURCES: &str = "tools/launcher/src";
/// Each component with its own files, in Python `sorted` order.
pub type Local = Vec<(String, Vec<Vec<u8>>)>;

/// Record every input; returns each component's own files for its code digest.
pub fn scan(
    inventory: &mut Inventory,
    root: &[u8],
    environment: &Env,
    compiler: &Json,
    parts: &[(String, String)],
) -> Result<Local, Error> {
    let mut local = Vec::new();
    for (component, relative) in parts {
        let package = join1(root, relative);
        // Files only ever append, so the new tail is `set(files) - start`.
        let before = inventory.files.len();
        inventory.directory(&package)?;
        inventory.tree(&join1(&package, "src"))?;
        inventory.file(&join1(&package, "Cargo.toml"))?;
        inventory.file(&join1(&package, "build.rs"))?;
        if component == "bench" {
            inventory.file(&join1(root, "libs/platform/keymap/src/us-de.xkb"))?;
        }
        let mut own: Vec<Vec<u8>> = inventory.files[before..]
            .iter()
            .map(|entry| entry.0.clone())
            .collect();
        json::py_sort(&mut own);
        local.push((component.clone(), own));
    }
    manifests(inventory, root)?;
    for name in ["Cargo.toml", "Cargo.lock", "nix/rust-toolchain.toml"]
        .iter()
        .chain(&LAUNCHER)
    {
        inventory.file(&join1(root, name))?;
    }
    inventory.tree(&join1(root, LAUNCHER_SOURCES))?;
    let selectors =
        crate::inputs::selectors(root, environment).map_err(|e| Error::Fail(e.to_string()))?;
    for path in selectors {
        inventory.file(&path)?;
    }
    registry(inventory, root, environment)?;
    if compiler.truthy() {
        for path in compiler
            .get("executables")
            .and_then(Json::as_arr)
            .unwrap_or_default()
        {
            inventory.file(path.as_bytes().unwrap_or_default())?;
        }
        let sysroot = compiler
            .get("sysroot")
            .and_then(Json::as_bytes)
            .unwrap_or_default();
        inventory.tree(&join1(sysroot, "lib"))?;
    }
    Ok(local)
}

/// Every workspace-candidate manifest, including explicit nested API packages.
fn manifests(inventory: &mut Inventory, root: &[u8]) -> Result<(), Error> {
    for member in crate::graph::API_MEMBERS {
        inventory.file(&join1(&join1(root, member), "Cargo.toml"))?;
    }

    for category in ["tools", "libs", "packages"] {
        let parent = join1(root, category);
        for name in inventory.directory(&parent)? {
            let first = join1(&parent, &name);
            if !py::isdir(&first) {
                continue;
            }
            let packages = if category == "tools" {
                vec![first]
            } else {
                let mut nested = Vec::new();
                for item in inventory.directory(&first)? {
                    let candidate = join1(&first, &item);
                    if py::isdir(&candidate) {
                        nested.push(candidate);
                    }
                }
                nested
            };
            for component in packages {
                inventory.file(&join1(&component, "Cargo.toml"))?;
            }
        }
    }
    Ok(())
}

/// Unpacked regex-lite sources and their archives in every Cargo registry.
fn registry(inventory: &mut Inventory, root: &[u8], environment: &Env) -> Result<(), Error> {
    let home = environment.get_or("HOME", b"");
    let cargo_home = environment.get_or("CARGO_HOME", &join1(&home, ".cargo"));
    let cargo_home =
        py::abspath(&join1(root, cargo_home)).map_err(|e| Error::Fail(e.to_string()))?;
    let registry = join1(&cargo_home, "registry/src");
    let crate_name = format!("regex-lite-{REGEX}");
    for name in inventory.directory(&registry)? {
        let source = py::join(&registry, &[&name, crate_name.as_bytes()]);
        if py::isdir(&source) {
            inventory.tree(&source)?;
            let archive = format!("{crate_name}.crate");
            inventory.file(&py::join(
                &cargo_home,
                &[b"registry/cache", &name, archive.as_bytes()],
            ))?;
        }
    }
    Ok(())
}
