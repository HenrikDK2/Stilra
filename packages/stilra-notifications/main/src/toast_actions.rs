//! Button row and click targets of a toast card.

use crate::toast::{CLOSE, Command, GAP, Stack, Target};
use stilra_notifications::Notification;
use stilra_ui::Rect;

impl Stack {
    pub(crate) fn allows_reply(item: &Notification) -> bool {
        item.actions
            .iter()
            .any(|action| action.key == "inline-reply" && action.is_button())
    }

    /// Real action buttons, plus Send while replying; empty means no button row.
    pub(crate) fn choices(
        item: &Notification,
        is_reply: bool,
        width: i32,
    ) -> Vec<(String, Command)> {
        let room = (width / 80).clamp(2, 3) as usize - usize::from(is_reply);
        let mut labels: Vec<_> = item
            .actions
            .iter()
            .filter(|action| action.is_button() && (!is_reply || action.key != "inline-reply"))
            .take(room)
            .map(|action| {
                (
                    action.label.clone(),
                    Command::Invoke(item.id, action.key.clone()),
                )
            })
            .collect();

        if is_reply {
            labels.push(("Send".into(), Command::Reply(item.id, String::new())));
        }

        labels
    }

    pub(crate) fn actions(
        &mut self,
        item: &Notification,
        area: Rect,
        row: Rect,
        labels: Vec<(String, Command)>,
    ) {
        let count = labels.len() as i32;
        let button_width = ((row.width - GAP * (count - 1)) / count.max(1)).min(112);

        for (index, (label, command)) in labels.into_iter().enumerate() {
            let area = Rect::new(
                row.x + index as i32 * (button_width + GAP),
                row.y,
                button_width,
                row.height,
            );
            self.targets.push(Target {
                card: item.id,
                area,
                command,
                label: Some(label),
            });
        }

        self.targets.push(Target {
            card: item.id,
            area: Rect::new(area.right() - CLOSE - 6, area.y + 6, CLOSE, CLOSE),
            command: Command::Dismiss(item.id),
            label: Some("Dismiss".into()),
        });

        // Clicking the card body invokes `default`; it is never a button.
        if item.actions.iter().any(|action| action.key == "default") {
            let height = if row.height > 0 {
                row.y - area.y
            } else {
                area.height
            };
            self.targets.push(Target {
                card: item.id,
                area: Rect::new(area.x, area.y, area.width, height),
                command: Command::Invoke(item.id, "default".into()),
                label: None,
            });
        }
    }
}
