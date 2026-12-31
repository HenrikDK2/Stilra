use super::{App, Job, QUEUE_LIMIT, Waiting};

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
