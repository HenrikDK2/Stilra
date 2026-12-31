use files_menu::MenuKind;

impl super::App {
    pub(in crate::app) fn folder_menu(&self, path: &std::path::Path) -> MenuKind {
        let eligible = self.picker.is_none()
            && !self.ops.picking_folder()
            && self.list.entries.selection().nth(1).is_none()
            && !files_ops::places::in_trash(path)
            && files_ops::devices::sharing::local(
                path,
                &self.mounts.snapshot(),
                &self.settings.hidden_mounts,
            );
        // Retain the original gesture while editor lookup runs.
        MenuKind::Folder {
            sharing: eligible.then(|| self.sidebar.shared_folder(path)),
            shift: self.input.mods.shift(),
        }
    }
}
