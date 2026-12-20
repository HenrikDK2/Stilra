use super::{Active, App, Job, QUEUE_LIMIT};

impl super::Operations {
    fn next_job(&mut self) -> Option<Box<Job>> {
        self.waiting.pop_front_if(|job| job.is_some()).flatten()
    }
}

impl App {
    pub(super) fn enqueue(&mut self, job: Job) -> bool {
        if self.ops.waiting.len() == QUEUE_LIMIT {
            self.report("Operations queue is full".into());
            return false;
        }

        self.status.clear();
        self.ops.waiting.push_back(Some(Box::new(job)));
        self.start_operation();
        self.damage.add(self.layout.footer);

        true
    }

    pub(super) fn start_operation(&mut self) {
        if self.ops.active.is_none()
            && let Some(job) = self.ops.next_job()
        {
            self.trace
                .emit(format_args!("files-op-start kind={}", job.kind.label()));
            self.submit_operation(job);
        }
    }

    pub(super) fn submit_operation(&mut self, job: Box<Job>) {
        self.ops.active = Some(Active {
            kind: job.kind,
            progress: job.progress.clone(),
            total: job.total,
        });

        if !self.lanes.operation(job) {
            self.ops.active = None;
            self.report("Could not submit file operation".into());
            self.start_operation();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_ops::fileops::Kind;

    #[test]
    fn pending_paste_preserves_order_until_resolved_or_discarded() {
        for success in [false, true] {
            let mut ops = super::super::Operations::default();
            ops.waiting.push_back(None);
            ops.waiting
                .push_back(Some(Box::new(Job::new(Kind::Undo, vec![], None))));
            assert!(ops.next_job().is_none());
            if success {
                ops.waiting[0] = Some(Box::new(Job::new(Kind::Copy, vec![], None)));
                assert!(ops.next_job().is_some_and(|job| job.kind == Kind::Copy));
            } else {
                ops.waiting.pop_front();
            }
            assert!(ops.next_job().is_some_and(|job| job.kind == Kind::Undo));
        }
    }
}
