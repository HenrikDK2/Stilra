use std::path::Path;
use stilra_dbus::{Kind, Message, Value};
use stilra_icons::PixelIcon;

pub(super) const INTERFACE: &str = "org.kde.StatusNotifierItem";

/// Stable handle for one registration on this tray connection.
pub type ItemId = u64;

/// A StatusNotifierItem visibility state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Passive,
    Active,
    NeedsAttention,
}

/// One icon source supplied by an item.
#[derive(Default, PartialEq)]
pub struct Icon {
    pub name: String,
    pub pixmaps: Vec<PixelIcon>,
    private: Vec<String>,
    symbolic: Vec<String>,
}

/// Display and interaction state of a registered item.
#[derive(PartialEq)]
pub struct Item {
    pub handle: ItemId,
    pub id: String,
    pub title: String,
    pub tooltip: (String, String),
    pub status: Status,
    pub icon: Icon,
    pub overlay: Icon,
    pub attention: Icon,
    pub theme_path: String,
    pub item_is_menu: bool,
    pub menu: Option<String>,
}

impl Icon {
    /// The app's symbolic name and private paths, resolved before its normal icon.
    pub fn symbolic_names(&self) -> impl Iterator<Item = &str> {
        self.symbolic.iter().map(String::as_str)
    }

    /// Resolve an app-supplied icon directory before the configured desktop theme.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.private
            .iter()
            .map(String::as_str)
            .chain((!self.name.is_empty()).then_some(self.name.as_str()))
    }
}

impl Item {
    pub(super) fn decode(handle: ItemId, reply: &Message) -> Option<Self> {
        let (Kind::Return, [properties]) = (reply.kind, reply.body.as_slice()) else {
            return None;
        };

        let properties = properties.as_dict_sv().ok()?;
        let string = |key| match properties.get(key) {
            Some(Value::String(value)) => value.clone(),
            _ => String::new(),
        };

        let theme_path = string("IconThemePath");
        let icon = |name, pixmap| {
            let name = string(name);

            Icon {
                private: private_paths(&theme_path, &name),
                symbolic: symbolic_paths(&theme_path, &name),
                name,
                pixmaps: match properties.get(pixmap) {
                    Some(Value::Array(_, images)) => {
                        images.iter().take(16).filter_map(pixels).collect()
                    }
                    _ => Vec::new(),
                },
            }
        };

        let tooltip = match properties.get("ToolTip") {
            Some(Value::Struct(fields)) => match fields.as_slice() {
                [_, _, Value::String(title), Value::String(text)] => (title.clone(), text.clone()),
                _ => Default::default(),
            },
            _ => Default::default(),
        };

        Some(Self {
            handle,
            id: string("Id"),
            title: string("Title"),
            tooltip,
            status: match string("Status").as_str() {
                "Passive" => Status::Passive,
                "NeedsAttention" => Status::NeedsAttention,
                _ => Status::Active,
            },
            icon: icon("IconName", "IconPixmap"),
            overlay: icon("OverlayIconName", "OverlayIconPixmap"),
            attention: icon("AttentionIconName", "AttentionIconPixmap"),
            theme_path,
            item_is_menu: properties.get("ItemIsMenu") == Some(&&Value::Bool(true)),
            menu: match properties.get("Menu") {
                Some(Value::Path(path)) if path != "/NO_DBUSMENU" => Some(path.clone()),
                _ => None,
            },
        })
    }
}

fn symbolic_paths(root: &str, name: &str) -> Vec<String> {
    if name.is_empty() || Path::new(name).file_name().is_none_or(|file| file != name) {
        return Vec::new();
    }

    let symbolic = if name.ends_with("-symbolic") {
        name.to_owned()
    } else {
        format!("{name}-symbolic")
    };
    let mut paths = private_paths(root, &symbolic);
    paths.push(symbolic);

    paths
}

fn private_paths(root: &str, name: &str) -> Vec<String> {
    let root = Path::new(root);
    let name = Path::new(name);

    if !root.is_absolute() || name.file_name() != Some(name.as_os_str()) {
        return Vec::new();
    }

    ["png", "svg"]
        .into_iter()
        .map(|extension| {
            root.join(name)
                .with_extension(extension)
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

fn pixels(value: &Value) -> Option<PixelIcon> {
    let Value::Struct(fields) = value else {
        return None;
    };

    let [
        Value::I32(width),
        Value::I32(height),
        Value::Array(_, bytes),
    ] = fields.as_slice()
    else {
        return None;
    };

    if !(1..=512).contains(width)
        || !(1..=512).contains(height)
        || bytes.len() != (*width * *height * 4) as usize
    {
        return None;
    }

    let pixels = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|argb| {
            let byte = |index| match argb[index] {
                Value::Byte(value) => value,
                _ => 0,
            };

            u32::from_be_bytes([byte(0), byte(1), byte(2), byte(3)])
        })
        .collect();

    PixelIcon::argb(*width as usize, *height as usize, pixels)
}
