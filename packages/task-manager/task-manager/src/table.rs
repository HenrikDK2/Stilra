use crate::{App, Hit, LEVELS, Process, Request, Scope, Snapshot, actions, level, paint};
use std::fmt::Write;
use std::{cmp::Ordering, collections::BTreeSet};
use stilra_app::wl::{KeyMods, monotonic_ns};

fn compare(left_row: &Process, right_row: &Process, column: usize, descending: bool) -> Ordering {
    let order = match column {
        0 => left_row
            .display_name()
            .bytes()
            .map(|byte| byte.to_ascii_lowercase())
            .cmp(
                right_row
                    .display_name()
                    .bytes()
                    .map(|byte| byte.to_ascii_lowercase()),
            ),
        1 => left_row.key.pid.cmp(&right_row.key.pid),
        2 => left_row.status.cmp(right_row.status),
        4 => left_row.memory.cmp(&right_row.memory),
        7 => right_row.nice.cmp(&left_row.nice),
        _ => {
            let value = |p: &Process| match column {
                5 => p.disk,
                6 => p.network,
                _ => p.cpu,
            };
            match (value(left_row), value(right_row)) {
                (Some(left), Some(right)) => left.total_cmp(&right),
                (Some(_), None) => return Ordering::Less,
                (None, Some(_)) => return Ordering::Greater,
                _ => Ordering::Equal,
            }
        }
    };
    (if descending { order.reverse() } else { order }).then(left_row.key.cmp(&right_row.key))
}

impl Process {
    pub fn protected(&self) -> bool {
        self.scope == Scope::System || actions::protected(self.key, self.uid, &self.name)
    }
    pub fn suspended(&self) -> bool {
        self.status == "Suspended"
    }
}

impl App {
    pub fn copy(&mut self) {
        if self.count() == 0 {
            return;
        }
        let mut tsv = String::from("Name\tPID\tStatus\tCPU\tMemory\tDisk\tPriority\tThreads\n");
        for p in self.targets() {
            let mut name = p.display_name().replace(['\n', '\t', '\r'], " ");
            // Spreadsheet pastes must treat untrusted task names as text.
            if name.trim_start().starts_with(['=', '+', '-', '@']) {
                name.insert(0, '\'');
            }
            let _ = writeln!(
                tsv,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                name,
                p.key.pid,
                p.status,
                paint::percent(p.cpu),
                paint::memory(p.memory),
                paint::rate(p.disk),
                LEVELS[level(p.nice)],
                p.threads
            );
        }
        self.request = Some(Request::Copy(tsv));
    }

    pub fn row(&self, index: usize) -> &Process {
        &self.snapshot.processes[self.visible[index]]
    }
    pub fn selected(&self, index: usize) -> bool {
        self.selection.contains(&self.row(index).key)
    }
    pub fn count(&self) -> usize {
        self.selection.len()
    }
    pub fn targets(&self) -> impl Iterator<Item = &Process> {
        self.visible
            .iter()
            .map(|&index| &self.snapshot.processes[index])
            .filter(|p| self.selection.contains(&p.key))
    }
    pub fn eligible(&self) -> impl Iterator<Item = &Process> {
        self.targets().filter(|p| !p.protected())
    }
    pub fn current(&self) -> Option<usize> {
        let key = self.cursor?;
        self.visible
            .iter()
            .position(|&i| self.snapshot.processes[i].key == key)
    }
    pub fn enabled(&self, hit: Hit) -> bool {
        match hit {
            Hit::None => false,
            Hit::Column(i) => !self.layout.columns[i].is_empty(),
            Hit::Clear => !self.query.is_empty(),
            Hit::Reset => self.filter != 0 || !self.query.is_empty() || self.error.is_some(),
            Hit::Row(index) => index < self.visible.len(),
            Hit::Details | Hit::Item(0 | 1) => self.count() != 0,
            Hit::End | Hit::Level(_) | Hit::Item(_) => {
                self.pending.is_none()
                    && self.eligible().any(|p| match hit {
                        Hit::Item(3) => !p.suspended(),
                        Hit::Item(4) => p.suspended(),
                        _ => true,
                    })
            }
            Hit::Confirm => self.dialog.as_ref().is_some_and(|d| d.action.is_some()),
            _ => true,
        }
    }

    pub fn received(&mut self, snapshot: Snapshot) {
        if !std::sync::Arc::ptr_eq(&self.snapshot.icons, &snapshot.icons) {
            self.icons =
                stilra_ui::icon::Icons::with_catalog(crate::DEFAULT_THEME, snapshot.icons.clone());
        }
        self.snapshot = snapshot;
        self.performance.refresh(&self.snapshot.detail);
        if self.focus == Hit::NextGpu && self.snapshot.detail.current.gpus.len() < 2 {
            self.focus = Hit::Card(self.performance.metric);
        }
        self.error = None;
        self.loading = false;
        self.order(false);
    }

    pub fn record_changes(&mut self, action: crate::Action, success: &BTreeSet<crate::Key>) {
        use crate::Action;
        for process in &mut self.snapshot.processes {
            if !success.contains(&process.key) {
                continue;
            }
            match action {
                Action::Priority(value) => process.nice = value,
                Action::Suspend => process.status = "Suspended",
                Action::Resume => process.status = "Resumed",
                Action::End | Action::ForceEnd => {}
            }
        }
        if self.menu.is_none() && self.dialog.is_none() && self.pressed == Hit::None {
            self.order(false);
        }
    }

    pub fn rebuild(&mut self, reset: bool) {
        let follow = matches!(self.focus,Hit::Row(i) if self.scroll.visible().contains(&i));
        let needle = self.query.value().trim().to_lowercase();
        self.visible.clear();
        let mut retained = BTreeSet::new();
        for (i, p) in self.snapshot.processes.iter().enumerate() {
            let group = match p.scope {
                Scope::Application => 1,
                Scope::Background => 2,
                Scope::System => 3,
            };
            if self.filter != 0 && self.filter != group {
                continue;
            }
            if !needle.is_empty()
                && !p.name.to_lowercase().contains(&needle)
                && !(p.identity.is_some() && p.display_name().to_lowercase().contains(&needle))
                && !p.key.pid.to_string().contains(&needle)
            {
                continue;
            }
            self.visible.push(i);
            if self.selection.contains(&p.key) {
                retained.insert(p.key);
            }
        }
        self.selection = retained;
        if self.current().is_none() {
            self.cursor = self.selection.first().copied();
        }
        if !self
            .visible
            .iter()
            .any(|&i| Some(self.snapshot.processes[i].key) == self.anchor)
        {
            self.anchor = self.cursor;
        }
        if let Hit::Row(_) = self.focus {
            self.focus = self.current().map_or(Hit::None, Hit::Row);
        }
        self.scroll.set_count(self.visible.len());
        if reset {
            self.scroll.jump_to_row(0);
        }
        self.layout.scroll_px = self.scroll.offset();
        if follow || !matches!(self.focus, Hit::Row(_)) {
            self.repair_focus();
        }
        self.track_pointer();
    }

    pub fn sort_by(&mut self, column: usize) {
        self.descending = if column == self.sort {
            !self.descending
        } else {
            column >= 3
        };
        self.sort = column;
        self.order(true);
    }

    fn order(&mut self, reset: bool) {
        self.snapshot
            .processes
            .sort_unstable_by(|a, b| compare(a, b, self.sort, self.descending));
        self.rebuild(reset);
    }

    pub fn select(&mut self, index: usize, mods: KeyMods) {
        let key = self.row(index).key;
        if !mods.ctrl() {
            self.selection.clear();
        }
        if mods.shift() {
            let anchor = self
                .visible
                .iter()
                .position(|&i| Some(self.snapshot.processes[i].key) == self.anchor)
                .unwrap_or(index);
            for row in anchor.min(index)..=anchor.max(index) {
                let key = self.row(row).key;
                self.selection.insert(key);
            }
        } else {
            if !self.selection.insert(key) {
                self.selection.remove(&key);
            }
            self.anchor = Some(key);
        }
        self.focus = Hit::Row(index);
        self.cursor = Some(key);
    }

    pub fn select_all(&mut self) {
        if self.visible.is_empty() {
            return;
        }
        self.selection = self
            .visible
            .iter()
            .map(|&i| self.snapshot.processes[i].key)
            .collect();
        let index = self.current().unwrap_or(self.scroll.first());
        self.cursor = Some(self.row(index).key);
        self.anchor = self.cursor;
        self.focus = Hit::Row(index);
        self.reveal(index);
    }

    pub fn reveal(&mut self, index: usize) {
        self.scroll.reveal(index, monotonic_ns());
        self.layout.scroll_px = self.scroll.offset();
    }
}
