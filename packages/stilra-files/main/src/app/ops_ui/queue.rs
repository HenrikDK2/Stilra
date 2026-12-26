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
        if self.ops.waiting.len() >= QUEUE_LIMIT {
            self.report("Operations queue is full".into());
            return false;
        }

        self.status.clear();
        let accepted = self.dispatch_operation(Some(Box::new(job)));
        self.damage.add(self.layout.footer);
        accepted
    }

    pub(in crate::app) fn start_operation(&mut self) {
        self.dispatch_operation(None);
    }

    fn dispatch_operation(&mut self, incoming: Option<Box<Job>>) -> bool {
        let accepted = self.ops.start_operation(incoming, |job| {
            let kind = job.kind;
            self.lanes.operation(job)?;
            self.trace
                .emit(format_args!("files-op-start kind={}", kind.label()));
            Ok(())
        });
        if !accepted {
            self.report("Could not submit file operation".into());
        }
        accepted
    }

    pub(super) fn resume_job(&mut self, job: Box<Job>) {
        self.ops.active = None;
        self.ops.waiting.push_front(Waiting::Job(job));
        self.start_operation();
    }
}

impl super::Operations {
    fn start_operation(
        &mut self,
        incoming: Option<Box<Job>>,
        submit: impl FnOnce(Box<Job>) -> Result<(), Box<Job>>,
    ) -> bool {
        let direct = incoming.is_some();
        let job = if let Some(job) = incoming {
            if self.active.is_some() || !self.waiting.is_empty() {
                self.waiting.push_back(Waiting::Job(job));
                return true;
            }
            job
        } else {
            if self.active.is_some() {
                return true;
            }
            let Some(job) = self.next_job() else {
                return true;
            };
            job
        };

        let active = Active {
            kind: job.kind,
            progress: job.progress.clone(),
            total: job.total,
        };
        if let Err(job) = submit(job) {
            if !direct {
                self.waiting.push_front(Waiting::Job(job));
            }

            return false;
        }

        self.active = Some(active);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_ops::fileops::Kind;

    #[test]
    fn rejected_direct_drop_is_never_replayed() {
        let mut ops = super::super::Operations::default();
        let job = Box::new(Job::new(Kind::Move, vec![], None));
        assert!(!ops.start_operation(Some(job), Err));
        assert!(ops.waiting.is_empty() && ops.active.is_none());
        assert!(ops.start_operation(None, |_| panic!("replayed rejected drop")));
    }

    #[test]
    fn saturated_lane_retains_waiting_jobs_in_order() {
        let mut ops = super::super::Operations::default();
        for kind in [Kind::Move, Kind::Undo, Kind::Redo] {
            ops.waiting
                .push_back(Waiting::Job(Box::new(Job::new(kind, vec![], None))));
        }

        ops.waiting.push_back(Waiting::Paste(42));
        let mut submitted = Vec::new();
        assert!(!ops.start_operation(None, |job| {
            submitted.push(job.kind);
            Err(job)
        }));
        assert!(submitted == [Kind::Move]);
        assert_eq!(ops.waiting.len(), 4);
        assert!(ops.active.is_none());
        assert!(ops.resolve_paste(42, Some(Box::new(Job::new(Kind::Copy, vec![], None)))));
        for expected in [Kind::Move, Kind::Undo, Kind::Redo] {
            assert!(ops.start_operation(None, |job| {
                assert!(job.kind == expected);
                Ok(())
            }));
            ops.active = None;
        }

        assert!(ops.start_operation(None, |_| Ok(())));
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
