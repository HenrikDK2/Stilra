use super::{Active, App, Job, QUEUE_LIMIT};

pub(super) enum Waiting {
    Paste(u64),
    Job(Box<Job>),
}

impl super::Operations {
    pub(super) fn resolve_paste(&mut self, ticket: u64, job: Option<Box<Job>>) -> bool {
        let Some(index) = self
            .waiting
            .iter()
            .position(|entry| matches!(entry,Waiting::Paste(id) if *id==ticket))
        else {
            return false;
        };
        if let Some(job) = job {
            self.waiting[index] = Waiting::Job(job);
        } else {
            self.waiting.remove(index);
        }
        true
    }

    fn next_job(&mut self) -> Option<Box<Job>> {
        if matches!(self.waiting.front(), Some(Waiting::Job(_)))
            && let Some(Waiting::Job(job)) = self.waiting.pop_front()
        {
            Some(job)
        } else {
            None
        }
    }
}

impl Drop for super::Operations {
    fn drop(&mut self) {
        if let Some(active) = &self.active {
            active.progress.force_cancel();
        }
    }
}

impl App {
    /// Cancel active work and return the monotonic nanosecond deadline for closing.
    pub(in crate::app) fn finish_operations_on_close(&mut self, now_ns: u64) -> Option<u64> {
        self.ops.waiting.clear();

        if self.ops.paused.take().is_some() {
            self.ops.active = None;
        }

        let active = self.ops.active.as_ref()?;
        active.progress.cancel();
        let due = *self
            .ops
            .close_due_ns
            .get_or_insert(now_ns + super::CLOSE_WAIT_NS);

        if now_ns >= due {
            active.progress.force_cancel();
        }
        (now_ns < due).then_some(due)
    }

    pub(super) fn enqueue(&mut self, job: Job) -> bool {
        if self.ops.waiting.len() == QUEUE_LIMIT {
            self.report("Operations queue is full".into());
            return false;
        }

        self.status.clear();
        self.ops.waiting.push_back(Waiting::Job(Box::new(job)));
        let accepted = self.start_operation();
        self.damage.add(self.layout.footer);
        accepted
    }

    pub(super) fn start_operation(&mut self) -> bool {
        let mut rejected = false;
        let accepted = self.ops.start_operation(|job| {
            self.trace
                .emit(format_args!("files-op-start kind={}", job.kind.label()));
            let submitted = self.lanes.operation(job);
            rejected |= !submitted;
            submitted
        });
        if rejected {
            self.report("Could not submit file operation".into());
        }
        accepted
    }

    pub(super) fn submit_operation(&mut self, job: Box<Job>) -> bool {
        let accepted = self
            .ops
            .submit_operation(job, |job| self.lanes.operation(job));
        if !accepted {
            self.report("Could not submit file operation".into());
        }
        accepted
    }
}

impl super::Operations {
    fn start_operation(&mut self, mut submit: impl FnMut(Box<Job>) -> bool) -> bool {
        let mut accepted = true;
        while self.active.is_none()
            && let Some(job) = self.next_job()
        {
            accepted = self.submit_operation(job, &mut submit);
        }
        accepted
    }

    fn submit_operation(&mut self, job: Box<Job>, submit: impl FnOnce(Box<Job>) -> bool) -> bool {
        let active = Active {
            kind: job.kind,
            progress: job.progress.clone(),
            total: job.total,
        };
        if submit(job) {
            self.active = Some(active);
            return true;
        }
        self.active = None;
        if self
            .created
            .as_ref()
            .is_some_and(|created| std::sync::Arc::ptr_eq(&created.progress, &active.progress))
        {
            self.created = None;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_ops::fileops::Kind;

    #[test]
    fn saturated_lane_rejects_drop_and_drains_in_order() {
        let mut ops = super::super::Operations::default();
        for kind in [Kind::Move, Kind::Undo, Kind::Redo] {
            ops.waiting
                .push_back(Waiting::Job(Box::new(Job::new(kind, vec![], None))));
        }
        ops.waiting.push_back(Waiting::Paste(42));
        let mut submitted = Vec::new();
        assert!(!ops.start_operation(|job| {
            submitted.push(job.kind);
            false
        }));
        assert!(submitted == [Kind::Move, Kind::Undo, Kind::Redo]);
        assert!(ops.active.is_none());
        assert!(ops.resolve_paste(42, Some(Box::new(Job::new(Kind::Copy, vec![], None)))));
        assert!(ops.start_operation(|_| true));
        assert!(
            ops.active
                .as_ref()
                .is_some_and(|active| active.kind == Kind::Copy)
        );
    }

    #[test]
    fn pending_paste_preserves_order_until_resolved_or_discarded() {
        for success in [false, true] {
            let mut ops = super::super::Operations::default();
            ops.waiting.push_back(Waiting::Paste(1));
            ops.waiting
                .push_back(Waiting::Job(Box::new(Job::new(Kind::Undo, vec![], None))));
            ops.waiting.push_back(Waiting::Paste(2));
            assert!(ops.resolve_paste(2, None));
            assert!(!ops.resolve_paste(2, None));
            assert!(ops.next_job().is_none());
            if success {
                assert!(ops.resolve_paste(1, Some(Box::new(Job::new(Kind::Copy, vec![], None)))));
                assert!(ops.next_job().is_some_and(|job| job.kind == Kind::Copy));
            } else {
                assert!(ops.resolve_paste(1, None));
            }
            assert!(ops.next_job().is_some_and(|job| job.kind == Kind::Undo));
        }
    }
}
