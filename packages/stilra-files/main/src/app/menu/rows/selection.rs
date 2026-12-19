use super::{Choice, Declaration, MenuItem, MenuKind};

impl Declaration<'_> {
    pub(super) fn default_after(&self, choice: Choice<'_>) -> bool {
        let MenuKind::Context {
            runnable: true,
            terminal,
            ..
        } = self.kind
        else {
            return false;
        };
        if self.layout.is_none() && terminal.is_some() {
            choice == Choice::RunInTerminal
        } else {
            choice == Choice::Run
        }
    }

    pub(super) fn selection_section(&self, choice: Choice<'_>) -> Option<bool> {
        if self.layout.is_some()
            || !matches!(
                self.kind,
                MenuKind::Folder { .. } | MenuKind::Context { .. } | MenuKind::Archive { .. }
            )
        {
            return None;
        }
        Some(match choice {
            Choice::Cut
            | Choice::ExtractHere
            | Choice::ExtractTrash
            | Choice::Compress
            | Choice::Trash
            | Choice::Delete => true,
            Choice::Flash | Choice::Share => self.compress.is_none(),
            Choice::Properties => self.compress.is_none() && !self.flash,
            _ => false,
        })
    }

    /// Explicit menus keep their configured order and access to both removal commands.
    pub(super) fn selection_items(
        &self,
        shift: bool,
    ) -> ([(Choice<'static>, MenuItem<'static>); 16], usize) {
        let mut items = [(Choice::None, MenuItem::Row("")); 16];
        let mut count = 0;
        let mut push = |item| {
            items[count] = item;
            count += 1;
        };
        let custom = self.layout.is_some();
        let [trash, delete] = self.removal;
        let can_trash = matches!(trash, MenuItem::Row(_));

        match self.kind {
            MenuKind::Folder { .. } => {
                push(Choice::Open.row());
                push(Choice::Terminal.row());
            }
            MenuKind::Context {
                runnable, terminal, ..
            } => {
                push(if runnable { Choice::Run } else { Choice::Open }.row());
                if runnable && terminal.is_some() {
                    push(Choice::RunInTerminal.row());
                }
                push(Choice::OpenWith.submenu());
            }
            MenuKind::Archive { source, .. } => {
                push(Choice::Open.row());
                push(Choice::OpenWith.submenu());
                let trash_archive = shift && can_trash;
                if !trash_archive || custom {
                    push(Choice::ExtractHere.enabled_row(source.is_some()));
                }
                if trash_archive || custom {
                    push(Choice::ExtractTrash.enabled_row(source.is_some() && can_trash));
                }
            }
            _ => unreachable!("only selected items have these commands"),
        }
        push(Choice::Edit.row());

        push(Choice::Cut.row());
        push(Choice::Copy.row());
        if matches!(self.kind, MenuKind::Folder { .. }) && (self.paste || custom) {
            push(Choice::PasteInto.enabled_row(self.paste));
        }
        push(Choice::Rename.row());

        if let Some(enabled) = self.compress {
            push(Choice::Compress.enabled_row(enabled));
        }
        if self.flash {
            push(Choice::Flash.row());
        }
        if let MenuKind::Folder {
            sharing: Some(shared),
            ..
        } = self.kind
        {
            let label = if shared {
                "Manage sharing"
            } else {
                "Share on network"
            };
            push((Choice::Share, MenuItem::Row(label)));
        }
        push(Choice::Properties.row());

        if !can_trash {
            push(Choice::Restore.row());
        }

        let permanent = shift || !can_trash;
        if !permanent || custom {
            push((Choice::Trash, trash));
        }
        if permanent || custom {
            push((Choice::Delete, delete));
        }

        self.arrange(items, count)
    }
}
