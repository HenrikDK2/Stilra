use super::App;
use crate::app::theme::Animations;
use files_dialogs::compress::geometry::Geometry;
use stilra_app::{ui::widgets::Decision, wl::KeyEvent};

impl App {
    pub(in super::super) fn compress_key(&mut self, event: KeyEvent) -> bool {
        let Some(edit) = self.ops.compress.as_mut() else {
            return false;
        };

        let entries = self.search.folder_entries(&self.list.entries);
        let decision = edit.key(event, entries);
        self.compress_update(decision);
        true
    }

    pub(in super::super) fn compress_click(&mut self, x: i32, y: i32) -> bool {
        let Some(edit) = self.ops.compress.as_mut() else {
            return false;
        };

        let entries = self.search.folder_entries(&self.list.entries);
        let decision = edit.click(self.layout, x, y, entries);
        self.compress_update(decision);
        true
    }

    fn compress_update(&mut self, decision: Option<Decision>) {
        match decision {
            Some(Decision::Accept) => self.create_archive(),
            Some(Decision::Cancel) => {
                self.lanes.cancel(super::MEASURE_TOKEN);
                self.ops.compress = None;
            }
            None => {}
        }
        if let Some(edit) = self.ops.compress.as_mut() {
            edit.sync_rings(self.settings.animations == Animations::On);
        }
        self.trace_menu();
        self.damage.add(self.layout.full);
    }

    /// Report the open list's and the trigger's x/width for the journey.
    fn trace_menu(&self) {
        let Some(edit) = self.ops.compress.as_ref().filter(|edit| edit.menu) else {
            return;
        };

        let geometry = Geometry::new(self.layout, edit);
        let (menu, trigger) = (geometry.menu_area(), geometry.suffix);
        self.trace.emit(format_args!(
            "files-compress-menu x={} width={} trigger-x={} trigger-width={}",
            menu.x, menu.width, trigger.x, trigger.width
        ));
    }
}
