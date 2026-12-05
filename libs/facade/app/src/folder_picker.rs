//! Folder chooser rendered with the shared dialog widgets.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use stilra_ui::{
    Brush, Rect,
    interact::State,
    text::Style,
    widgets::{Button, DialogCard},
};

/// Navigate folders and confirm a destination.
///
/// ```no_run
/// let picker = stilra_app::folder_picker::FolderPicker::open(std::env::temp_dir())?;
/// assert!(picker.path().is_dir());
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct FolderPicker {
    path: PathBuf,
    children: Vec<PathBuf>,
    offset: usize,
}

/// An action returned by [`FolderPicker::click`].
///
/// ```
/// use stilra_app::folder_picker::Choice;
/// assert!(matches!(Choice::Cancel, Choice::Cancel));
/// ```
pub enum Choice {
    Folder(PathBuf),
    Confirm(PathBuf),
    Cancel,
}

const ROW: i32 = 32;

impl FolderPicker {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let children = if path.exists() {
            let mut children: Vec<_> = fs::read_dir(&path)?
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .collect();
            children.sort();
            children
        } else {
            Vec::new()
        };
        Ok(Self {
            path,
            children,
            offset: 0,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn scroll(&mut self, delta: i32) {
        self.offset = self
            .offset
            .saturating_add_signed(delta as isize)
            .min(self.children.len().saturating_sub(1));
    }

    fn card(bounds: Rect) -> DialogCard {
        DialogCard::centered(bounds, 470, (bounds.height - 16).clamp(1, 352))
    }

    fn slices(&self, card: DialogCard) -> impl Iterator<Item = (Rect, &PathBuf)> {
        let count = ((card.bounds().height - 150) / ROW).max(0) as usize;
        self.children
            .iter()
            .skip(self.offset)
            .take(count)
            .enumerate()
            .map(move |(row, path)| (card.row(96 + row as i32 * ROW, ROW - 3), path))
    }

    pub fn click(&self, bounds: Rect, point: (i32, i32)) -> Option<Choice> {
        let card = Self::card(bounds);
        let at = |rect: Rect| rect.contains(point.0, point.1);
        let footer = card.footer();

        if at(footer.place(106, footer.height, 1.0, 0.0)) {
            return Some(Choice::Confirm(self.path.clone()));
        }

        if at(footer.place(90, footer.height, 0.0, 0.0)) {
            return Some(Choice::Cancel);
        }

        if at(card.row(64, ROW - 3)) {
            return self.path.parent().map(|p| Choice::Folder(p.to_owned()));
        }

        self.slices(card)
            .find(|(rect, _)| at(*rect))
            .map(|(_, path)| Choice::Folder(path.clone()))
    }

    pub fn paint(
        &self,
        brush: &mut Brush,
        bounds: Rect,
        pointer: Option<(i32, i32)>,
        title: &str,
        confirm: &str,
    ) {
        let card = Self::card(bounds);
        card.paint(brush, title);
        brush.label_left(
            &self.path.to_string_lossy(),
            Style::mono(12),
            card.row(40, 24),
            brush.theme.text2,
        );
        let state = |rect: Rect| State {
            hover: pointer.is_some_and(|(x, y)| rect.contains(x, y)),
            ..State::default()
        };

        let parent = card.row(64, ROW - 3);
        Button::new(parent, "↑ Parent folder").paint(brush, state(parent));

        for (rect, path) in self.slices(card) {
            let caption = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            Button::new(rect, &caption).paint(brush, state(rect));
        }

        let footer = card.footer();
        let cancel = footer.place(90, footer.height, 0.0, 0.0);
        let save = footer.place(106, footer.height, 1.0, 0.0);
        Button::new(cancel, "Cancel").paint(brush, state(cancel));
        Button::new(save, confirm)
            .primary()
            .paint(brush, state(save));
    }
}
