//! Bound the amount of downstream Rust rebuilt by an implementation change.
mod debt;
#[cfg(test)]
mod tests;

use super::Graph;
use crate::common::Result;
use debt::Debt;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Both working edits and branch commits must shrink the thin-crate ledger.
pub(crate) fn thin_revisions() -> crate::common::Result<Vec<String>> {
    use crate::common::git;
    let mut revisions = vec![git::output(&["rev-parse", "HEAD"])?];
    let base = crate::checks::check_base()?
        .ok_or("check-crates: no parent or shared base, fetch history for origin/dev or main")?;
    if revisions[0] != base {
        revisions.push(base);
    }

    Ok(revisions)
}

const LIMIT: usize = 5_000;
const DOWNSTREAM: usize = 50_000;

#[derive(Default)]
struct Node {
    lines: usize,
    users: BTreeSet<String>,
    program: bool,
}

type Nodes = BTreeMap<String, Node>;

/// Accumulate counts during the existing source walk, including in-source test modules.
pub(in crate::checks) struct Sources<'a> {
    owners: BTreeMap<&'a Path, &'a str>,
    nodes: Nodes,
}

impl<'a> Sources<'a> {
    pub(super) fn new(graph: &'a Graph) -> Self {
        let mut nodes = Nodes::new();
        let mut owners = BTreeMap::new();

        for (name, package) in &graph.packages {
            owners.insert(package.directory(), name.as_str());
            nodes.entry(name.clone()).or_default().program = package.has_bin();

            for dep in &package.dependencies {
                if dep.kind == "normal" && graph.packages.contains_key(&dep.name) {
                    nodes
                        .entry(dep.name.clone())
                        .or_default()
                        .users
                        .insert(name.clone());
                }
            }
        }

        Self { owners, nodes }
    }

    /// Return the path relative to the owning member. Nested members have their own pass.
    pub(in crate::checks) fn relative<'f>(&self, name: &str, file: &'f Path) -> Option<&'f Path> {
        let dir = file.ancestors().find(|dir| self.owners.contains_key(dir))?;
        if self.owners[dir] != name {
            return None;
        }

        file.strip_prefix(dir).ok()
    }

    pub(in crate::checks) fn count(&mut self, package: &str, relative: &Path, text: &str) {
        if relative.starts_with("src") {
            self.nodes.get_mut(package).expect("workspace source").lines += text.lines().count();
        }
    }

    fn check_layout(&self) -> Result<()> {
        for (dir, name) in &self.owners {
            if let Some(owner) = name.strip_suffix("-api") {
                if !dir.ends_with("api")
                    || dir.parent().and_then(|path| self.owners.get(path)).copied() != Some(owner)
                {
                    return Err(format!(
                        "{name}: place the API under {owner}'s api/ directory"
                    ));
                }

                if !self.nodes[*name].users.contains(owner) {
                    return Err(format!(
                        "{owner}: depend directly on {name} and preserve existing imports"
                    ));
                }
            }
        }

        Ok(())
    }

    pub(super) fn check(&self) -> Result<()> {
        self.check_layout()?;
        let measured = measure(&self.nodes)?;
        measured.verify()
    }
}

/// A diamond or repeated conditional edge charges each caller only once.
fn downstream<'a>(nodes: &'a Nodes, name: &str) -> BTreeSet<&'a str> {
    let mut pending: Vec<_> = nodes[name].users.iter().map(String::as_str).collect();
    let mut reached = BTreeSet::new();

    while let Some(user) = pending.pop() {
        if reached.insert(user) {
            pending.extend(nodes[user].users.iter().map(String::as_str));
        }
    }

    reached
}

fn final_program(nodes: &Nodes, name: &str) -> bool {
    nodes[name].program
        && downstream(nodes, name)
            .iter()
            .all(|user| nodes[*user].program)
}

fn measure(nodes: &Nodes) -> Result<Debt> {
    let mut debt = Debt::default();
    let mut errors = Vec::new();

    for (name, node) in nodes {
        if name.ends_with("-api") {
            if node.lines > LIMIT {
                errors.push(format!(
                    "{name}: {} src lines, limit {LIMIT}. Move implementation into its owner.",
                    node.lines
                ));
            }

            continue;
        }

        let api = format!("{name}-api");
        if nodes.contains_key(&api) {
            if downstream(nodes, name).contains(api.as_str()) {
                errors.push(format!(
                    "{api} depends on {name}. Remove the path back to the implementation."
                ));
            }

            for user in &node.users {
                if !final_program(nodes, user) {
                    debt.edges.insert((name.clone(), user.clone()));
                }
            }
        } else if node.lines > LIMIT {
            let callers = downstream(nodes, name);
            let above: usize = callers.iter().map(|user| nodes[*user].lines).sum();
            if above > DOWNSTREAM {
                debt.lines.insert(name.clone(), node.lines);
            }
        }
    }

    if errors.is_empty() {
        Ok(debt)
    } else {
        Err(errors.join("\n"))
    }
}
