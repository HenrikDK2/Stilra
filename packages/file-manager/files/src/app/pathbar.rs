use std::path::{Path, PathBuf};

use stilra_app::ui::{
    Brush, IconKind, Rect,
    text::Text,
    widgets::{Breadcrumb, Crumb},
};

use stilra_os::xdg;

#[derive(Default)]
pub(super) struct PathBar {
    pub edit: Option<String>,
    pub failed: bool,
    crumbs: Breadcrumb<PathBuf>,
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
        self.crumbs.hit(x, y).cloned()
    }

    pub fn layout(&mut self, area: Rect, path: &Path, text: &mut Text) {
        self.crumbs
            .layout(area, text, path.ancestors(), crumb_label);
    }

    pub fn paint(&self, brush: &mut Brush, area: Rect, filter: Option<&str>) {
        if let Some(value) = filter.or(self.edit.as_deref()) {
            Breadcrumb::<PathBuf>::paint_entry(
                brush,
                area,
                value,
                filter.map(|_| "Filter files…"),
                self.failed && filter.is_none(),
            );
        } else {
            self.crumbs.paint(brush, |path| crumb_label(path));
        }
    }
}

fn crumb_label(path: &Path) -> Crumb<'_> {
    if path == Path::new("/") {
        Crumb::Icon(IconKind::Drive)
    } else {
        Crumb::Text(
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy(),
        )
    }
}
