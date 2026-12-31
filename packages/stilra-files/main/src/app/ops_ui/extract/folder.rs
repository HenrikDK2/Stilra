use super::{App, DestinationEdit};

impl App {
    pub(super) fn start_folder_pick(&mut self, edit: Box<DestinationEdit>) {
        if self.search.active() {
            self.close_filter();
        }

        self.ops.folder = Some(edit);
        self.apply_filter();
        self.relayout();
    }

    pub(super) fn finish_folder_pick(&mut self, accept: bool) -> bool {
        let current = self.current().to_owned();
        self.ops.finish_folder_pick(accept, &current);
        self.apply_filter();
        self.relayout();
        true
    }
}
