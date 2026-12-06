use std::path::{Path, PathBuf};

use stilra_app::ui::{
    Brush, IconKind, Rect, Scale, TextEdit,
    text::{Style, Text},
    widgets::{Breadcrumb, Crumb},
};

use stilra_os::xdg;

#[derive(Default)]
pub(super) struct PathBar {
    pub edit: Option<TextEdit>,
    pub failed: bool,
    crumbs: Breadcrumb<PathBuf>,
    click: Option<Click>,
    dragging: bool,
}

struct Click {
    at: i32,
    time: u64,
    count: u8,
}

const ENTRY_STYLE: Style = Style::new(14, 450);

impl PathBar {
    pub fn edit(&mut self, path: &Path) {
        let mut edit = TextEdit::new(path.to_string_lossy().into_owned(), 0);
        edit.end();
        self.edit = Some(edit);
        self.failed = false;
        self.click = None;
        self.dragging = false;
    }

    pub fn resolve(&self, current: &Path) -> Option<PathBuf> {
        let value = self.edit.as_ref()?.value();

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

    pub fn drop_target(&self, x: i32, y: i32) -> Option<(Rect, &Path)> {
        if self.edit.is_some() {
            return None;
        }

        self.crumbs
            .hit_region(x, y)
            .map(|(area, path)| (area, path.as_path()))
    }

    pub fn layout(&mut self, area: Rect, path: &Path, text: &mut Text) {
        self.crumbs
            .layout(area, text, path.ancestors(), crumb_label);
    }

    pub fn paint(&self, brush: &mut Brush, area: Rect, filter: Option<&TextEdit>, focused: bool) {
        if let Some(edit) = self.edit.as_ref().or(filter) {
            let invalid = self.failed && self.edit.is_some();

            let border = if invalid {
                Some(brush.theme.danger)
            } else {
                focused.then_some(brush.theme.focus)
            };
            Breadcrumb::paint_entry_frame(brush, area, 9, border);

            let placeholder = if self.edit.is_some() {
                ""
            } else {
                "Filter files…"
            };
            edit.paint_content(brush, area.inset(6), ENTRY_STYLE, focused, placeholder);
        } else {
            self.crumbs.paint(brush, |path| crumb_label(path));
        }
    }

    pub fn pointer(
        &mut self,
        event: stilra_app::wl::PointerEvent,
        filter: Option<&mut TextEdit>,
        text: &mut Text,
        area: Rect,
        scale: Scale,
    ) -> bool {
        use stilra_app::wl::{BUTTON_LEFT, PointerEvent};

        let Some(edit) = self.edit.as_mut().or(filter) else {
            self.dragging = false;
            self.click = None;
            return false;
        };

        let now = stilra_app::wl::monotonic_ns();

        let (x, count) = match event {
            PointerEvent::Button {
                pressed: true,
                button: BUTTON_LEFT,
                x,
                y,
            } if area.contains(x as i32, y as i32) => {
                let at = x as i32;
                let count = self
                    .click
                    .as_ref()
                    .filter(|click| at.abs_diff(click.at) <= 4 && now - click.time <= 400_000_000)
                    .map_or(1, |click| click.count % 3 + 1);
                self.click = Some(Click {
                    at,
                    time: now,
                    count,
                });
                self.dragging = count == 1;
                (at, count)
            }

            PointerEvent::Move { x, .. } if self.dragging => {
                self.click = None;
                (x as i32, 0)
            }
            PointerEvent::Button {
                pressed: false,
                button: BUTTON_LEFT,
                ..
            }
            | PointerEvent::Leave => {
                self.dragging = false;
                return false;
            }
            _ => return false,
        };

        edit.select_at(text, ENTRY_STYLE, (area.inset(6), scale), x, count);
        edit.restart_caret(now);

        true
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

impl super::App {
    pub(super) fn path_caret_deadline(&mut self, now: u64) -> Option<u64> {
        if !self.input.keyboard_active {
            return None;
        }

        let edit = self.pathbar.edit.as_mut().or(self.filter.query.as_mut())?;
        let was_idle = edit.caret_idle();
        let (deadline, damage) = edit.advance_caret(now, stilra_os::time::scale());

        if !was_idle && edit.caret_idle() {
            self.trace.emit(format_args!("files-caret-idle"));
        }

        if let Some(rect) = damage {
            self.damage.add(rect);
        }

        deadline
    }
}
