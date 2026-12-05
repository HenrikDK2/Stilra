use std::path::{Path, PathBuf};

use stilra_app::ui::{Brush, Rect, text::Style};
use stilra_os::xdg;

#[derive(Default)]
pub(super) struct PathBar {
    pub edit: Option<String>,
    pub failed: bool,
    crumbs: Vec<(Rect, PathBuf)>,
}

impl PathBar {
    pub fn edit(&mut self, path: &Path) {
        self.edit = Some(path.to_string_lossy().into_owned());
        self.failed = false;
    }

    pub fn resolve(&self, current: &Path) -> Option<PathBuf> {
        let value = self.edit.as_deref()?;

        if value == "~" {
            return xdg::home();
        }

        if let Some(tail) = value.strip_prefix("~/") {
            return xdg::home().map(|home| home.join(tail));
        }

        Some(current.join(value))
    }

    pub fn target(&self, x: i32, y: i32) -> Option<PathBuf> {
        self.crumbs
            .iter()
            .find(|(area, _)| area.contains(x, y))
            .map(|(_, path)| path.clone())
    }

    pub fn layout(&mut self, area: Rect, path: &Path) {
        self.crumbs.clear();
        let mut end = area.x + area.width - 22;

        for crumb in path.ancestors() {
            let label = crumb.file_name().unwrap_or(crumb.as_os_str());
            let width = (label.to_string_lossy().chars().count() as i32 * 8 + 22).clamp(34, 190);
            let start = end - width;

            if start < area.x {
                break;
            }

            self.crumbs.push((
                Rect::new(start, area.y, width, area.height),
                crumb.to_owned(),
            ));
            end = start;
        }

        for (area_rect, _) in &mut self.crumbs {
            area_rect.x -= end - area.x;
        }
    }

    pub fn paint(&self, brush: &mut Brush, area: Rect, filter: Option<&str>) {
        if let Some(value) = filter.or(self.edit.as_deref()) {
            brush.painter.fill(area, 9, brush.theme.card);

            if self.failed && filter.is_none() {
                brush.painter.ring(area, 9, 1, brush.theme.danger);
            }

            let placeholder = filter.is_some() && value.is_empty();
            brush.label_left(
                if placeholder {
                    "Filter files…"
                } else {
                    value
                },
                Style::new(14, 450),
                area.inset(6),
                if placeholder {
                    brush.theme.text3
                } else {
                    brush.theme.text1
                },
            );
            return;
        }

        for (index, (area, path)) in self.crumbs.iter().enumerate() {
            let value = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            brush.label_left(
                &value,
                Style::new(14, if index == 0 { 650 } else { 450 }),
                area.inset(5),
                brush.theme.text1,
            );

            if index != 0 {
                brush.caption(
                    "›",
                    Style::new(14, 400),
                    Rect::new(area.right() - 13, area.y, 13, area.height),
                    brush.theme.text3,
                );
            }
        }
    }
}
