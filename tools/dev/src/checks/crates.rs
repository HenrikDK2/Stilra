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

pub(super) mod thin;

use super::crates_scan;
pub use super::crates_tables::SYS_EDGES;
use super::crates_tables::{COMPONENT_TIERS, HARNESS, HARNESS_HOSTS, TEST_ONLY, TOOL_EDGES};
use super::report::{CONTRACTS, finding, locate_key};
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
    "stilra-files",
    "stilra-greeter",
    "stilra-image-viewer",
    "stilra-launcher",
    "stilra-lock",
    "stilra-notifications",
    "stilra-osd",
    "stilra-panel",
    "stilra-polkit",
    "stilra-screenshot",
    "stilra-task-manager",
    "stilra-wallpaper",
    "stilra-wm",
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
                    || ((HARNESS_HOSTS.contains(&name.as_str())
                        || HARNESS.iter().any(|(owner, _, _)| owner == name))
                        && self.dev_only(name))
            })
        })
    }

    /// True when `name` depends on no other workspace crate.
    fn is_leaf(&self, name: &str) -> bool {
        self.packages[name]
            .dependencies
            .iter()
            .all(|dep| !self.packages.contains_key(dep.name.as_str()))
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

            let manifest = &self.packages[name].manifest;

            if outside && SYS_EDGES.iter().any(|(sys, _)| *sys == target) {
                problems.push(finding(
                    &locate_key(manifest, target),
                    "sys-edge",
                    &format!("{name} -> {target} is outside SYS_EDGES"),
                    "drop the dependency or list the reviewed edge in SYS_EDGES",
                    CONTRACTS,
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
            } else if dep.kind == "normal"
                && let Some(edge) = TOOL_EDGES.iter().find(|e| (e.0, e.1) == (name, target))
            {
                if self.is_leaf(target) {
                    Some(("tool-edge", edge.2))
                } else {
                    problems.push(finding(
                        &locate_key(manifest, target),
                        "crate-layer",
                        &format!("{target} must stay a leaf: it has workspace dependencies"),
                        "drop its workspace dependencies or remove the TOOL_EDGES entry",
                        CONTRACTS,
                    ));
                    Some(("tool-edge", edge.2))
                }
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
                problems.push(finding(
                    &locate_key(manifest, target),
                    "crate-layer",
                    &format!(
                        "{name} ({}) -> {target} ({}) [{}] crosses the component or layer order",
                        self.where_is(name),
                        self.where_is(target),
                        dep.kind
                    ),
                    "move the shared code to a lower layer or drop the dependency",
                    CONTRACTS,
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
            .chain(TOOL_EDGES.iter().map(|e| (e.0, e.1)))
            .map(|(owner, dep)| format!("{owner} -> {dep}"))
            .filter(|key| !used.contains(key))
            .collect();
        stale.sort_unstable();
        problems.extend(
            stale
                .into_iter()
                .map(|key| format!("stale TEST_ONLY/HARNESS/TOOL_EDGES entry: {key}")),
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

    let mut sources = thin::Sources::new(&graph);
    Ok(crates_scan::scan(&graph, &mut Vec::new(), &mut sources))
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
    let mut sources = thin::Sources::new(&graph);
    let found = crates_scan::scan(&graph, &mut problems, &mut sources);

    if let Err(error) = sources.check() {
        problems.push(error);
    }

    if !problems.is_empty() {
        return Err(format!(
            "crate graph violations:\n  {}",
            problems.join("\n  ")
        ));
    }

    Ok(found)
}
