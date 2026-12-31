use files_ops::fileops::Job;

use super::App;

impl App {
    pub(super) fn settle_creation(&mut self, job: &Job, success: bool) {
        if self.ops.finish_creation(&job.progress, success) {
            self.select_created();
        }
    }
}
