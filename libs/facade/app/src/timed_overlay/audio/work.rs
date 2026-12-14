use super::Revision;
use std::{collections::VecDeque, io};

type SourceCard<R> = (Revision, fn(bool) -> R);

/// Deferred commands keep their presentation identity until readiness or timeout.
pub(super) struct Work<C, R> {
    waiting: Vec<(Revision, C)>,
    waiting_deadline: Option<u64>,
    source: VecDeque<SourceCard<R>>,
    pub(super) source_active: bool,
    source_deadline: Option<u64>,
}

impl<C, R> Work<C, R> {
    pub(super) fn new() -> Self {
        Self {
            waiting: Vec::new(),
            waiting_deadline: None,
            source: VecDeque::new(),
            source_active: false,
            source_deadline: None,
        }
    }

    pub(super) fn queue_audio(&mut self, revision: Revision, command: C, deadline: u64) {
        // More keys must not postpone completion of the oldest queued request.
        self.waiting_deadline.get_or_insert(deadline);
        self.waiting.push((revision, command));
    }

    pub(super) fn take_audio(&mut self) -> Vec<(Revision, C)> {
        self.waiting_deadline = None;
        std::mem::take(&mut self.waiting)
    }

    pub(super) fn expire_audio(&mut self, now: u64) -> bool {
        if self
            .waiting_deadline
            .is_some_and(|deadline| now >= deadline)
        {
            drop(self.take_audio());
            true
        } else {
            false
        }
    }

    pub(super) fn queue_source(&mut self, revision: Revision, card: fn(bool) -> R, deadline: u64) {
        self.source.push_back((revision, card));
        self.source_deadline = Some(deadline);
    }

    pub(super) fn has_source(&self) -> bool {
        !self.source.is_empty()
    }

    pub(super) fn source_result(
        &mut self,
        result: io::Result<bool>,
    ) -> io::Result<Option<(Revision, R)>> {
        self.source_active = false;
        let next = self.source.pop_front();

        if self.source.is_empty() {
            self.source_deadline = None;
        }

        let reading = next
            .map(|(revision, card)| result.map(|muted| (revision, card(muted))))
            .transpose();

        if reading.is_err() {
            self.clear_source();
        }

        reading
    }

    pub(super) fn source_expired(&self, now: u64) -> bool {
        self.source_deadline.is_some_and(|deadline| now >= deadline)
    }

    pub(super) fn clear_source(&mut self) {
        self.source.clear();
        self.source_active = false;
        self.source_deadline = None;
    }

    pub(super) fn disconnected(&mut self) {
        drop(self.take_audio());
        self.clear_source();
    }

    pub(super) fn pending(&self) -> bool {
        !self.waiting.is_empty() || self.source_deadline.is_some()
    }

    pub(super) fn deadline(&self) -> Option<u64> {
        self.waiting_deadline
            .into_iter()
            .chain(self.source_deadline)
            .min()
    }
}

#[cfg(test)]
mod tests;
