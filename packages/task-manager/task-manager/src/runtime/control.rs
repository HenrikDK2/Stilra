use super::authorize;
use crate::{Action, Key, actions};
use std::{collections::BTreeSet, io};

#[cfg(test)]
mod tests;

pub(super) struct Report {
    pub(super) action: Action,
    pub(super) success: BTreeSet<Key>,
    skipped: usize,
    failed: Vec<(Key, io::Error)>,
}

pub(super) fn perform(request: (Action, Vec<Key>, usize)) -> Report {
    perform_with(request, actions::apply_local, authorize::authorize)
}

fn perform_with(
    (action, keys, skipped): (Action, Vec<Key>, usize),
    apply: impl Fn(Key, Action) -> Result<(), actions::Failure>,
    authorize: impl FnOnce(i32, &[Key]) -> io::Result<Vec<io::Result<()>>>,
) -> Report {
    let mut report = Report {
        action,
        success: BTreeSet::new(),
        skipped,
        failed: Vec::new(),
    };
    let mut denied = Vec::new();
    for key in keys {
        match apply(key, action) {
            Ok(()) => {
                report.success.insert(key);
            }
            Err(actions::Failure::PriorityDenied(_)) if matches!(action, Action::Priority(_)) => {
                denied.push(key)
            }
            Err(actions::Failure::PriorityDenied(error) | actions::Failure::Other(error)) => {
                report.failed.push((key, error))
            }
        }
    }
    if let Action::Priority(nice) = action
        && !denied.is_empty()
    {
        match authorize(nice, &denied) {
            Ok(results) => {
                for (key, result) in denied.into_iter().zip(results) {
                    match result {
                        Ok(()) => {
                            report.success.insert(key);
                        }
                        Err(error) => report.failed.push((key, error)),
                    }
                }
            }
            Err(error) => {
                report.failed.splice(
                    0..0,
                    denied
                        .into_iter()
                        .map(|key| (key, io::Error::new(error.kind(), error.to_string()))),
                );
            }
        }
    }
    report
}

impl Report {
    pub(super) fn message(&self) -> String {
        if matches!(self.action, Action::Priority(_))
            && let Some((key, error)) = self.failed.first()
        {
            let mut message = format!("{error} · PID {}", key.pid);
            if !self.success.is_empty() {
                message.push_str(&format!(" · {} changed", self.success.len()));
            }
            if self.failed.len() > 1 {
                message.push_str(&format!(" · {} failed", self.failed.len()));
            }
            if self.skipped != 0 {
                message.push_str(&format!(" · {} skipped", self.skipped));
            }
            return message;
        }
        let verb = match self.action {
            Action::Priority(_) => "Priority changed",
            Action::Suspend => "Suspend sent",
            Action::Resume => "Resume sent",
            Action::End => "End requested",
            Action::ForceEnd => "Force end sent",
        };
        let mut message = format!("{verb} · {}", self.success.len());
        if self.skipped != 0 {
            message.push_str(&format!(" · {} skipped", self.skipped));
        }
        if let Some((key, error)) = self.failed.first() {
            message.push_str(&format!(
                " · {} failed · PID {} · {error}",
                self.failed.len(),
                key.pid
            ));
        }
        message
    }
}
