use files_ops::fileops::Job;

use super::{Active, Operations, Waiting};

impl Operations {
    pub fn start_operation(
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
        let mut ops = Operations::default();
        let job = Box::new(Job::new(Kind::Move, vec![], None));
        assert!(!ops.start_operation(Some(job), Err));
        assert!(ops.waiting.is_empty() && ops.active.is_none());
        assert!(ops.start_operation(None, |_| panic!("replayed rejected drop")));
    }

    #[test]
    fn saturated_lane_retains_waiting_jobs_in_order() {
        let mut ops = Operations::default();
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
            let mut ops = Operations::default();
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
