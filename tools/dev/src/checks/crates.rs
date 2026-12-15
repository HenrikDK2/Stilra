//! Fail if the crate graph breaks the modular component rule.
//!
//! Layout: packages/<component>/<crate>, libs/<layer>/<crate>, tools/<crate>. Each component
//! owns its crates. All libraries share one owner. Tools depend on no workspace crate.
//!
//! Component and layer rules:
//! - A component crate depends on crates of its own group and libs crates.
//! - A libs crate depends on libs crates of its own layer or a lower one. Layer order, lowest
//!   first: platform < support < protocol < toolkit < services < facade (packages count as facade).
//! - Inside a component, crates listed in COMPONENT_TIERS depend only on lower tiers.
//! - Dev-dependencies follow the same rules unless listed in TEST_ONLY.
//! - File includes (`include_str!`, `#[path]`) must not reach into another component.
//! - Only the low-level crates in UNSAFE_CRATES may opt out of the workspace `unsafe_code` lint;
//!   other files need an UNSAFE_FILES entry with a reason.
//! - Among UNSAFE_CRATES only the SYS_EDGES edges exist: core and pixels are leaves, the others
//!   build on core alone, so a crate that needs one of them never compiles the rest.

use super::crates_scan;
use crate::common::cargo::{self, Package};
use crate::common::json::Json;
use crate::common::{Result, finish, repo};
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;

pub const LIBS: &str = "libs";
pub const TOOLS: &str = "tools";
const LAYERS: &[&str] = &[
    "platform", "support", "protocol", "toolkit", "services", "facade",
];
const COMPONENTS: &[&str] = &[
    "file-manager",
    "greeter",
    "image-viewer",
    "launcher",
    "lock-screen",
    "on-screen-display",
    "notifications",
    "panel",
    "polkit-auth",
    "screenshot",
    "task-manager",
    "wm",
];

/// Crates split out of a component, lowest tier first. A listed crate depends only on listed
/// crates of a lower tier in its component; unlisted crates of the component (the composition
/// root and tools) sit on top. Keeps extracted compositor crates from reaching back into `wm`.
const COMPONENT_TIERS: &[(&str, &[&str])] = &[(
    "wm",
    &[
        "wm-core",
        "wm-portal-picker",
        "wm-output",
        "wm-effects",
        "wm-gpu",
        "wm-kms",
        "wm-capture",
        "wm-session",
        "wm-profile-probe",
        "wm-input",
        "wm-xwayland",
    ],
)];

/// Dev-dependency edges allowed for tests only: (crate, dependency, reason). They may break
/// the layer order and the libs-only rule.
const TEST_ONLY: &[(&str, &str, &str)] = &[(
    "stilra-keymap",
    "stilra-test",
    "robustness tests use the shared allocation probe",
)];
/// Normal edges of test-harness libs crates. Allowed only while every dependent takes the
/// harness as a dev-dependency, so no product build links through it.
const HARNESS: &[(&str, &str, &str)] = &[
    (
        "stilra-fakes",
        "stilra-dbus",
        "fake bus services speak the real D-Bus wire code",
    ),
    (
        "stilra-fakes",
        "stilra-wlclient",
        "fake compositor clients use the real client helpers",
    ),
    (
        "stilra-journey",
        "stilra-dbus",
        "journey harness inspects the fake session bus",
    ),
    (
        "stilra-journey",
        "stilra-image",
        "journey harness decodes captured frames",
    ),
    (
        "stilra-journey",
        "wm",
        "tier-1 journey harness drives the in-process compositor fixture",
    ),
    (
        "stilra-journey-boot",
        "stilra-dbus",
        "boot harness starts the session bus",
    ),
];

/// Low-level crates that own safe system wrappers (docs/development/architecture.md#contracts),
/// and the only allowed edges between them: crate -> sys crates it may depend on.
pub const SYS_EDGES: &[(&str, &[&str])] = &[
    ("stilra-sys", &[]),
    ("stilra-sys-display", &["stilra-sys"]),
    ("stilra-sys-pixels", &[]),
    ("stilra-sys-profiling", &["stilra-sys"]),
    ("stilra-sys-vulkan", &["stilra-sys"]),
];

pub struct Graph<'a> {
    pub packages: BTreeMap<String, &'a Package>,
    pub groups: BTreeMap<String, String>,
    layers: BTreeMap<String, usize>,
}

/// The group of a manifest path: a component name, `libs` or `tools`; Err for anything else.
pub fn group_of(relative: &std::path::Path) -> std::result::Result<String, String> {
    let parts: Vec<&str> = relative.iter().filter_map(|part| part.to_str()).collect();

    match parts.as_slice() {
        [LIBS, ..] => Ok(LIBS.to_string()),
        [TOOLS, ..] => Ok(TOOLS.to_string()),
        ["packages", component, _, ..] if COMPONENTS.contains(component) => {
            Ok((*component).to_string())
        }
        _ => Err(format!("invalid package path: {}", relative.display())),
    }
}

fn layer_of(relative: &std::path::Path) -> Result<usize> {
    let parts: Vec<&str> = relative.iter().filter_map(|part| part.to_str()).collect();

    if parts.first() != Some(&LIBS) {
        return Ok(LAYERS.len() - 1);
    }

    match parts
        .get(1)
        .and_then(|layer| LAYERS.iter().position(|known| known == layer))
    {
        Some(index) if parts.len() >= 3 => Ok(index),
        _ => Err(format!(
            "libs crate outside a known layer {LAYERS:?}: {}",
            relative.display()
        )),
    }
}

impl<'a> Graph<'a> {
    pub fn new(list: &'a [Package]) -> Result<Self> {
        let mut groups = BTreeMap::new();
        let mut layers = BTreeMap::new();

        for package in list {
            let relative = repo::relative(&package.manifest)
                .ok_or_else(|| format!("invalid package path: {}", package.manifest.display()))?;
            groups.insert(package.name.clone(), group_of(relative)?);
            layers.insert(package.name.clone(), layer_of(relative)?);
        }

        let packages = list
            .iter()
            .map(|package| (package.name.clone(), package))
            .collect();

        Ok(Graph {
            packages,
            groups,
            layers,
        })
    }

    fn tiers(&self, name: &str) -> &'static [&'static str] {
        let group = self.groups[name].as_str();

        COMPONENT_TIERS
            .iter()
            .find(|(owner, _)| *owner == group)
            .map_or(&[], |(_, tiers)| tiers)
    }

    fn allowed(&self, owner: &str, dependency: &str) -> bool {
        let (owner_group, dependency_group) = (&self.groups[owner], &self.groups[dependency]);

        if owner_group == TOOLS || dependency_group == TOOLS {
            return owner_group == dependency_group;
        }

        if dependency_group == LIBS {
            return owner_group != LIBS || self.layers[dependency] <= self.layers[owner];
        }

        if owner_group == LIBS || owner_group != dependency_group {
            return false;
        }

        let tiers = self.tiers(owner);
        let position = |name: &str| tiers.iter().position(|tier| *tier == name);

        match position(owner) {
            None => true,
            Some(own) => position(dependency).is_some_and(|other| other < own),
        }
    }

    fn where_is(&self, name: &str) -> String {
        if self.groups[name] == LIBS {
            return format!("libs/{}", LAYERS[self.layers[name]]);
        }

        let position = self.tiers(name).iter().position(|tier| *tier == name);
        let tier = position
            .map(|index| format!(" tier {index}"))
            .unwrap_or_default();

        format!("package {}{tier}", self.groups[name])
    }

    /// True when no product build links `harness`: every dependent takes it as a
    /// dev-dependency, or is itself a harness crate that only dev-dependents link.
    fn dev_only(&self, harness: &str) -> bool {
        self.packages.iter().all(|(name, package)| {
            package.dependencies.iter().all(|dep| {
                dep.name != harness
                    || dep.kind == "dev"
                    || (HARNESS.iter().any(|(owner, _, _)| owner == name) && self.dev_only(name))
            })
        })
    }

    fn edge_problems(
        &self,
        name: &str,
        problems: &mut Vec<String>,
        used: &mut BTreeSet<String>,
        verbose: bool,
    ) {
        let sys_edges = SYS_EDGES.iter().find(|(crate_name, _)| *crate_name == name);

        for dep in &self.packages[name].dependencies {
            let target = dep.name.as_str();
            let outside = sys_edges.is_some_and(|(_, allowed)| !allowed.contains(&target));

            if outside && SYS_EDGES.iter().any(|(sys, _)| *sys == target) {
                problems.push(format!(
                    "{name} -> {target}: sys crate edge outside SYS_EDGES"
                ));
            }

            if !self.packages.contains_key(target) || self.allowed(name, target) {
                continue;
            }

            let key = format!("{name} -> {target}");

            let exception = if dep.kind == "dev" {
                TEST_ONLY
                    .iter()
                    .find(|e| (e.0, e.1) == (name, target))
                    .map(|e| ("test-only", e.2))
            } else if dep.kind == "normal" && self.dev_only(name) {
                HARNESS
                    .iter()
                    .find(|e| (e.0, e.1) == (name, target))
                    .map(|e| ("test-harness", e.2))
            } else {
                None
            };

            if let Some((label, reason)) = exception {
                if verbose {
                    println!("{label} exception: {key}: {reason}");
                }
                used.insert(key);
            } else {
                problems.push(format!(
                    "{name} ({}) -> {target} ({}) [{}]",
                    self.where_is(name),
                    self.where_is(target),
                    dep.kind
                ));
            }
        }
    }

    fn dependency_problems(&self, verbose: bool) -> Vec<String> {
        let (mut problems, mut used) = (Vec::new(), BTreeSet::new());

        for name in self.packages.keys() {
            self.edge_problems(name, &mut problems, &mut used, verbose);
        }

        let mut stale: Vec<String> = TEST_ONLY
            .iter()
            .map(|e| (e.0, e.1))
            .chain(HARNESS.iter().map(|e| (e.0, e.1)))
            .map(|(owner, dep)| format!("{owner} -> {dep}"))
            .filter(|key| !used.contains(key))
            .collect();
        stale.sort();
        problems.extend(
            stale
                .into_iter()
                .map(|key| format!("stale TEST_ONLY/HARNESS entry: {key}")),
        );

        problems
    }
}

pub fn run(args: &[String]) -> ExitCode {
    finish(check(args))
}

fn check(args: &[String]) -> Result<()> {
    let references = match args {
        [] => None,
        [flag, path] if flag == "--references" => Some(path),
        _ => return Err("usage: check-crates [--references FILE]".to_string()),
    };

    let found = verify(&cargo::packages()?)?;

    if let Some(path) = references {
        let object = found
            .iter()
            .map(|(file, names)| {
                (
                    file.clone(),
                    Json::Arr(names.iter().map(|n| Json::Str(n.clone())).collect()),
                )
            })
            .collect();
        std::fs::write(path, Json::Obj(object).write()).map_err(|e| format!("{path}: {e}"))?;
    }

    Ok(())
}

/// Include file -> crates that read it, from every workspace source; problems are dropped.
pub fn references(list: &[Package]) -> Result<BTreeMap<String, Vec<String>>> {
    let graph = Graph::new(list)?;

    Ok(crates_scan::scan(&graph, &mut Vec::new()))
}

/// Check the graph and print the summary. Returns the include references.
pub fn verify(list: &[Package]) -> Result<BTreeMap<String, Vec<String>>> {
    let found = verified_references(list, true)?;
    println!("crate graph ok ({} workspace crates)", list.len());
    Ok(found)
}

pub(crate) fn verified_references(
    list: &[Package],
    verbose: bool,
) -> Result<BTreeMap<String, Vec<String>>> {
    let graph = Graph::new(list)?;
    let mut problems = graph.dependency_problems(verbose);
    let found = crates_scan::scan(&graph, &mut problems);

    if !problems.is_empty() {
        return Err(format!(
            "crate graph violations:\n  {}",
            problems.join("\n  ")
        ));
    }

    Ok(found)
}
