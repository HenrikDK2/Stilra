use super::{Active, App, Job, QUEUE_LIMIT};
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
            && let Some(index) = self.ops.waiting.iter().position(Option::is_some)
            && let Some(Some(job)) = self.ops.waiting.remove(index)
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
