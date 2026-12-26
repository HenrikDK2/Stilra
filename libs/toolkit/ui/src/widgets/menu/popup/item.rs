use crate::IconKind;

/// Artwork for one context menu item.
///
/// ```
/// use stilra_ui::{IconKind, widgets::PopupIcon};
/// let icon = PopupIcon::Symbol(IconKind::Folder);
/// ```
#[derive(Clone, Copy)]
pub enum PopupIcon<'a> {
    Symbol(IconKind),
    /// Application artwork, with the file glyph as a fallback.
    Application(&'a str),
    #[cfg(feature = "icons")]
    Image(&'a stilra_icons_pixels::PixelIcon),
}

/// One action in a context menu. A section boundary precedes the action.
///
/// ```
/// use stilra_ui::{IconKind, widgets::PopupItem};
/// let copy = PopupItem::new("Copy").symbol(IconKind::File).shortcut("Ctrl+C");
/// ```
#[derive(Clone, Copy)]
pub struct PopupItem<'a> {
    pub label: &'a str,
    pub icon: Option<PopupIcon<'a>>,
    pub shortcut: &'a str,
    pub section: bool,
    pub enabled: bool,
    pub destructive: bool,
    pub(super) alternate: Alternate,
    pub(super) kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Alternate {
    Normal,
    Shifted,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Action,
    Submenu,
    SubmenuLeft,
    Heading,
    Separator,
}

impl<'a> PopupItem<'a> {
    pub const fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            shortcut: "",
            section: false,
            enabled: true,
            destructive: false,
            alternate: Alternate::Normal,
            kind: Kind::Action,
        }
    }

    pub const fn symbol(mut self, icon: IconKind) -> Self {
        self.icon = Some(PopupIcon::Symbol(icon));
        self
    }

    pub const fn application(mut self, id: &'a str) -> Self {
        self.icon = Some(PopupIcon::Application(id));
        self
    }

    pub const fn shortcut(mut self, shortcut: &'a str) -> Self {
        self.shortcut = shortcut;
        self
    }

    pub const fn section(mut self) -> Self {
        self.section = true;
        self
    }

    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub const fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// Marks a row swapped in by holding Shift so it paints with an alternate wash and keycap.
    pub const fn shifted(mut self, shifted: bool) -> Self {
        self.alternate = if shifted {
            Alternate::Shifted
        } else {
            Alternate::Normal
        };
        self
    }

    /// Whether the row was swapped in by holding Shift.
    pub const fn is_shifted(&self) -> bool {
        matches!(self.alternate, Alternate::Shifted)
    }

    pub const fn submenu(mut self) -> Self {
        self.kind = Kind::Submenu;
        self
    }

    /// A noninteractive title above the actions.
    pub const fn heading(title: &'a str) -> Self {
        let mut item = Self::new(title).enabled(false);
        item.kind = Kind::Heading;
        item
    }

    /// The child opens on the left when the right edge is too close.
    pub const fn submenu_left(mut self) -> Self {
        self.kind = Kind::SubmenuLeft;
        self
    }

    /// Whether the row opens a submenu.
    pub const fn is_submenu(&self) -> bool {
        matches!(self.kind, Kind::Submenu | Kind::SubmenuLeft)
    }

    pub(in crate::widgets::menu) const fn is_enabled_row(&self) -> bool {
        self.enabled && !matches!(self.kind, Kind::Separator)
    }

    pub const fn separator() -> Self {
        let mut item = Self::new("").enabled(false);
        item.kind = Kind::Separator;

        item
    }
}
