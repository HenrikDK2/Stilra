//! Fixed icon themes and desktop entries shared by the panel benchmark fixtures.

mod cache;
#[cfg(test)]
mod tests;

use crate::external::images::rgb_png;
use std::borrow::Cow;

/// Icon-less apps come first so the last queued load always changes pixels.
pub const DOCK: [&str; 6] = [
    "cache-trap",
    "missing-app",
    "svg-app",
    "inherited-app",
    "desktop-app",
    "wmclass-app",
];
pub const CENTER_X: usize = 8 + 14 + 22;
pub const FIRST_CENTER_Y: usize = 8 + 87 + 22;
pub const TILE_STEP: usize = 52;

pub fn center(index: usize) -> usize {
    FIRST_CENTER_Y + TILE_STEP * index
}

#[derive(Clone, Copy)]
enum Contents {
    Svg,
    Png([u8; 3], usize),
    Cache,
}

/// One icon payload can have multiple names, including the unlisted cache trap.
pub struct IconFiles {
    pub names: &'static [&'static str],
    contents: Contents,
}

impl IconFiles {
    pub fn bytes(&self) -> Vec<u8> {
        match self.contents {
            Contents::Svg => concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48">"#,
                r#"<rect width="48" height="48" style="fill:#ff0000"/></svg>"#
            )
            .as_bytes()
            .to_vec(),
            Contents::Png(color, side) => png(color, side),
            Contents::Cache => cache::inherited_icon(),
        }
    }
}

fn png(color: [u8; 3], side: usize) -> Vec<u8> {
    let row = color.repeat(side);

    rgb_png(side, side, &vec![row; side])
}

pub struct Theme {
    pub name: &'static str,
    pub directory: &'static str,
    kind: &'static str,
    size: u32,
    inherits: &'static str,
    pub icons: &'static [IconFiles],
}

impl Theme {
    pub fn index(&self) -> String {
        let mut text = format!(
            "[Icon Theme]\nName={}\nDirectories={}\n",
            self.name, self.directory
        );

        if !self.inherits.is_empty() {
            text.push_str(&format!("Inherits={}\n", self.inherits));
        }

        text.push_str(&format!(
            "\n[{}]\nSize={}\nType={}\n",
            self.directory, self.size, self.kind
        ));

        if self.kind == "Scalable" {
            text.push_str("MinSize=16\nMaxSize=512\n");
        }

        text
    }
}

/// Preserve the original theme and file creation order in both callers.
pub const THEMES: [Theme; 4] = [
    Theme {
        name: "Papirus-Dark",
        directory: "scalable/apps",
        kind: "Scalable",
        size: 48,
        inherits: "Parent",
        icons: &[IconFiles {
            names: &["scalable/apps/svg-app.svg"],
            contents: Contents::Svg,
        }],
    },
    Theme {
        name: "Parent",
        directory: "32x32/apps",
        kind: "Fixed",
        size: 32,
        inherits: "",
        icons: &[
            IconFiles {
                names: &["32x32/apps/inherited-app.png", "32x32/apps/cache-trap.png"],
                contents: Contents::Png([0, 0, 255], 32),
            },
            IconFiles {
                names: &["icon-theme.cache"],
                contents: Contents::Cache,
            },
        ],
    },
    Theme {
        name: "hicolor",
        directory: "48x48/apps",
        kind: "Fixed",
        size: 48,
        inherits: "",
        icons: &[IconFiles {
            names: &["48x48/apps/shared-icon.png"],
            contents: Contents::Png([0, 255, 0], 48),
        }],
    },
    Theme {
        name: "Plain",
        directory: "32x32/apps",
        kind: "Fixed",
        size: 32,
        inherits: "",
        icons: &[IconFiles {
            names: &["32x32/apps/svg-app.png"],
            contents: Contents::Png([255, 255, 0], 32),
        }],
    },
];

/// This icon is written after Plain, despite belonging to hicolor.
pub const CLASS_ICON: IconFiles = IconFiles {
    names: &["icons/hicolor/48x48/apps/class-icon.png"],
    contents: Contents::Png([0, 255, 255], 48),
};

pub struct DesktopFile {
    pub name: Cow<'static, str>,
    pub contents: Cow<'static, str>,
}

/// Desktop files in creation order; bookmarks deliberately omit `Icon=`.
pub fn applications() -> impl Iterator<Item = DesktopFile> {
    let desktop = DesktopFile {
        name: "desktop-app.desktop".into(),
        contents:
            "[Desktop Entry]\nName=Desktop\nName[de]=Anwendung\nIcon=shared-icon\nType=Application\n"
                .into(),
    };
    let bookmarks = DOCK.into_iter().take(4).map(|app| DesktopFile {
        name: format!("{app}.desktop").into(),
        contents: format!("[Desktop Entry]\nName={app}\nExec={app}\nType=Application\n").into(),
    });
    // The file name differs from the app ID; StartupWMClass supplies the match.
    let class = DesktopFile {
        name: "org.example.Unrelated.desktop".into(),
        contents: concat!(
            "[Desktop Entry]\nName=Class\nIcon=class-icon\n",
            "StartupWMClass=wmclass-app\nType=Application\n"
        )
        .into(),
    };

    std::iter::once(desktop)
        .chain(bookmarks)
        .chain(std::iter::once(class))
}
