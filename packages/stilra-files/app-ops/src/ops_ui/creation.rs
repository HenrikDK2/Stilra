use files_app_state::{App, Host};
use files_ops::fileops::Job;

pub trait CreationImpl {
    fn settle_creation(&mut self, job: &Job, success: bool);
}

impl<D: Host> CreationImpl for App<D> {
    fn settle_creation(&mut self, job: &Job, success: bool) {
        if self.ops.finish_creation(&job.progress, success) {
            self.select_created();
        }
    }
}
