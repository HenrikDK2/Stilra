//! A summary lives only in the view. Its root can also be the first real row,
//! so navigation distinguishes the two and only real rows yield action keys.
use crate::{App, Key, Process, Scope};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowKey {
    Group(Key),
    Task(Key),
}

pub(crate) struct Row {
    pub index: usize,
    pub kind: Kind,
}

pub(crate) enum Kind {
    Single,
    Group(Box<Summary>),
    Member(Branch),
}

pub(crate) struct Summary {
    pub totals: Process,
    pub count: usize,
    pub mixed_priority: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Branch {
    pub depth: usize,
    pub continuing: u64,
    pub last: bool,
    pub parent: usize,
    pub root: Key,
}

impl Row {
    pub fn single(index: usize) -> Self {
        Self {
            index,
            kind: Kind::Single,
        }
    }

    pub fn group(&self) -> bool {
        matches!(self.kind, Kind::Group(_))
    }

    pub fn task<'a>(&self, processes: &'a [Process]) -> Option<&'a Process> {
        (!self.group()).then(|| &processes[self.index])
    }

    pub fn key(&self, processes: &[Process]) -> RowKey {
        let key = processes[self.index].key;
        if self.group() {
            RowKey::Group(key)
        } else {
            RowKey::Task(key)
        }
    }
}

// Ignore ambiguous observations. In particular a newer incarnation of an
// already exited parent cannot adopt its predecessor's children.
fn parents(tasks: &[Process]) -> (Vec<Option<usize>>, Vec<bool>) {
    let mut ids = HashMap::with_capacity(tasks.len());
    for (i, p) in tasks.iter().enumerate() {
        ids.entry(p.key.pid)
            .and_modify(|id| *id = None)
            .or_insert(Some(i));
    }
    let mut parents: Vec<_> = tasks
        .iter()
        .map(|p| {
            let i = ids.get(&p.parent_pid).copied().flatten()?;
            let parent = &tasks[i];
            (parent.uid == p.uid
                && parent.key.start_ticks <= p.key.start_ticks
                && parent.scope != Scope::System
                && p.scope != Scope::System)
                .then_some(i)
        })
        .collect();
    // Discard every edge in a cycle. Same-tick forks are legitimate, so
    // ordering by start time alone cannot guarantee an acyclic forest.
    let mut seen = vec![None; tasks.len()];
    for start in 0..tasks.len() {
        let mut next = Some(start);
        while let Some(i) = next {
            if let Some(origin) = seen[i] {
                if origin == start {
                    while let Some(j) = next {
                        next = parents[j].take();
                    }
                }
                break;
            }
            seen[i] = Some(start);
            next = parents[i];
        }
    }
    let unique = tasks.iter().map(|p| ids[&p.key.pid].is_some()).collect();
    (parents, unique)
}

struct Family {
    root: usize,
    summary: Summary,
    members: Vec<(usize, Branch)>,
}

impl Family {
    fn new(index: usize, root: &Process) -> Self {
        Self {
            root: index,
            summary: Summary {
                totals: root.clone(),
                count: 1,
                mixed_priority: false,
            },
            members: Vec::new(),
        }
    }

    fn add(&mut self, index: usize, branch: Branch, child: &Process) {
        self.members.push((index, branch));
        let summary = &mut self.summary;
        summary.count += 1;
        let totals = &mut summary.totals;
        totals.memory = totals.memory.saturating_add(child.memory);
        totals.threads = totals.threads.saturating_add(child.threads);
        // Never present a partial total as a complete measurement.
        totals.cpu = totals.cpu.zip(child.cpu).map(|(a, b)| a + b);
        totals.disk = totals.disk.zip(child.disk).map(|(a, b)| a + b);
        if totals.status != child.status {
            totals.status = "Mixed";
        }
        summary.mixed_priority |= crate::level(totals.nice) != crate::level(child.nice);
    }
}

fn families(tasks: &[Process]) -> Vec<Family> {
    let (parents, unique) = parents(tasks);
    let mut children = vec![Vec::new(); tasks.len()];
    let mut stack = Vec::new();
    for (i, parent) in parents.into_iter().enumerate() {
        if !unique[i] {
            continue;
        }
        if let Some(parent) = parent {
            children[parent].push(i);
        } else {
            stack.push((i, None));
        }
    }
    let mut groups: Vec<Family> = Vec::new();
    // Traverse iteratively, including helpers between two launcher processes.
    // Split a different application even if launched by a terminal or browser.
    while let Some((i, owner)) = stack.pop() {
        let p = &tasks[i];
        let mut owner: Option<(usize, Branch)> = owner;
        if p.scope == Scope::Application && owner.is_none() {
            owner = Some((
                groups.len(),
                Branch {
                    depth: 0,
                    continuing: 0,
                    last: true,
                    parent: 0,
                    root: p.key,
                },
            ));
            groups.push(Family::new(i, p));
        }
        let Some((g, branch)) = owner else {
            stack.extend(children[i].iter().map(|&child| (child, None)));
            continue;
        };
        let group = &mut groups[g];
        if i != group.root {
            group.add(i, branch, p);
        }
        let position = group.members.len();
        let mut continuing = branch.continuing;
        if !branch.last && branch.depth < 64 {
            continuing |= 1 << branch.depth;
        }
        let mut last = true;
        for &child in children[i].iter().rev() {
            let child_task = &tasks[child];
            let separate = child_task.scope == Scope::Application
                && (child_task.desktop_id().is_none()
                    || child_task.desktop_id() != tasks[group.root].desktop_id());
            let next = Branch {
                depth: branch.depth + 1,
                continuing,
                last,
                parent: position,
                root: branch.root,
            };
            stack.push((child, (!separate).then_some((g, next))));
            last &= separate;
        }
    }
    groups
}

impl App {
    pub(super) fn applications(&mut self, needle: &str) {
        let tasks = &self.snapshot.processes;
        let mut groups = families(tasks);
        if !needle.is_empty() {
            // Search returns only matching, actionable processes, even for
            // closed groups. Clearing it restores the prior disclosure state.
            let mut included = vec![false; tasks.len()];
            for group in groups {
                included[group.root] = true;
                for (i, _) in group.members {
                    included[i] = true;
                }
            }
            for (i, p) in tasks.iter().enumerate() {
                if included[i] && super::matches(p, needle) {
                    self.visible.push(Row::single(i));
                }
            }
            return;
        }
        groups.sort_unstable_by(|a, b| {
            super::compare(
                &a.summary.totals,
                &b.summary.totals,
                self.sort,
                self.descending,
            )
        });
        for group in groups {
            let index = group.root;
            if group.members.is_empty() {
                self.visible.push(Row::single(index));
                continue;
            }
            let root = tasks[index].key;
            let start = self.visible.len();
            self.visible.push(Row {
                index,
                kind: Kind::Group(Box::new(group.summary)),
            });
            if !self.expanded.contains(&root) {
                continue;
            }
            let main = Branch {
                depth: 0,
                continuing: 0,
                last: true,
                parent: start,
                root,
            };
            self.visible.push(Row {
                index,
                kind: Kind::Member(main),
            });
            for (index, mut branch) in group.members {
                branch.parent += start + 1;
                self.visible.push(Row {
                    index,
                    kind: Kind::Member(branch),
                });
            }
        }
    }
}
