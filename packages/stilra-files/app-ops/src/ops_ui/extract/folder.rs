use files_app_state::{App, Host};

use super::DestinationEdit;

pub trait ExtractFolderImpl {
    fn start_folder_pick(&mut self, edit: Box<DestinationEdit>);
    fn finish_folder_pick(&mut self, accept: bool) -> bool;
}

impl<D: Host> ExtractFolderImpl for App<D> {
    fn start_folder_pick(&mut self, edit: Box<DestinationEdit>) {
        if self.search.active() {
            self.close_filter();
        }

        self.ops.folder = Some(edit);
        self.apply_filter();
        self.relayout();
    }

    fn finish_folder_pick(&mut self, accept: bool) -> bool {
        let current = self.current().to_owned();
        self.ops.finish_folder_pick(accept, &current);
        self.apply_filter();
        self.relayout();
        true
    }
}
