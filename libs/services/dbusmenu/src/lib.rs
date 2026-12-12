//! Signal-driven client for one com.canonical.dbusmenu object.

use std::io;
use stilra_dbus::{Connection, Kind, Message, Proxy, Type, Value};

const INTERFACE: &str = "com.canonical.dbusmenu";

/// Display properties for a visible menu row.
/// A submenu row has `submenu == true` and is opened using its ID.
#[derive(Debug, PartialEq)]
pub struct Row {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
    pub separator: bool,
    pub submenu: bool,
    pub toggle: Option<Toggle>,
    pub icon_name: String,
    pub icon_data: Option<stilra_icons::PixelIcon>,
}

/// The kind and state of a menu toggle.
#[derive(Debug, PartialEq)]
pub enum Toggle {
    Check(i32),
    Radio(i32),
}

impl Row {
    fn decode(value: &Value) -> Option<Self> {
        let Value::Variant(value) = value else {
            return None;
        };

        let Value::Struct(fields) = value.as_ref() else {
            return None;
        };

        let [Value::I32(id), properties, Value::Array(_, children)] = fields.as_slice() else {
            return None;
        };

        let properties = properties.as_dict_sv().ok()?;
        let string = |key| match properties.get(key) {
            Some(Value::String(value)) => value.as_str(),
            _ => "",
        };

        let checked = match properties.get("toggle-state") {
            Some(Value::I32(value)) => *value,
            _ => -1,
        };

        let icon_data = match properties.get("icon-data") {
            Some(Value::Bytes(bytes)) if bytes.len() <= 256 * 1024 => {
                stilra_icons::PixelIcon::png(bytes)
            }
            Some(Value::Array(_, bytes)) if bytes.len() <= 256 * 1024 => {
                let bytes: Vec<_> = bytes
                    .iter()
                    .filter_map(|value| match value {
                        Value::Byte(byte) => Some(*byte),
                        _ => None,
                    })
                    .collect();
                stilra_icons::PixelIcon::png(&bytes)
            }
            _ => None,
        };

        (properties.get("visible") != Some(&&Value::Bool(false))).then(|| Self {
            id: *id,
            label: string("label").to_owned(),
            enabled: properties.get("enabled") != Some(&&Value::Bool(false)),
            separator: string("type") == "separator",
            submenu: string("children-display") == "submenu" || !children.is_empty(),
            toggle: match string("toggle-type") {
                "checkmark" => Some(Toggle::Check(checked)),
                "radio" => Some(Toggle::Radio(checked)),
                _ => None,
            },
            icon_name: string("icon-name").to_owned(),
            icon_data,
        })
    }
}

/// An open menu and its current page.
///
/// ```no_run
/// # fn example(bus: &mut stilra_dbus::Connection) -> std::io::Result<()> {
/// let mut menu = stilra_dbusmenu::Menu::new(":1.2", "/Menu");
/// menu.show(bus, 0)?;
/// # Ok(())
/// # }
/// ```
pub struct Menu {
    owner: String,
    path: String,
    parent: i32,
    shown_parent: Option<i32>,
    about: Option<u32>,
    layout: Option<u32>,
    dirty: bool,
    revision: u64,
    rows: Vec<Row>,
}

impl Menu {
    pub fn new(owner: &str, path: &str) -> Self {
        Self {
            owner: owner.to_owned(),
            path: path.to_owned(),
            parent: 0,
            shown_parent: None,
            about: None,
            layout: None,
            dirty: false,
            revision: 0,
            rows: Vec::new(),
        }
    }

    pub fn subscribe(bus: &mut Connection) -> io::Result<()> {
        bus.add_match("type='signal',interface='com.canonical.dbusmenu'")?;
        Ok(())
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn call(&self, bus: &mut Connection, method: &str, args: Vec<Value>) -> io::Result<u32> {
        bus.send(Proxy::new(&self.path, INTERFACE).call(&self.owner, method, args))
    }

    pub fn show(&mut self, bus: &mut Connection, parent: i32) -> io::Result<()> {
        self.parent = parent;
        self.layout = None;
        self.dirty = false;
        self.about = Some(self.call(bus, "AboutToShow", vec![Value::I32(parent)])?);

        Ok(())
    }

    fn refresh(&mut self, bus: &mut Connection) -> io::Result<()> {
        self.layout = Some(self.call(
            bus,
            "GetLayout",
            vec![
                Value::I32(self.parent),
                Value::I32(1),
                Value::Array(Type::Basic('s'), Vec::new()),
            ],
        )?);
        Ok(())
    }

    pub fn click(&self, bus: &mut Connection, id: i32, time: u32) -> io::Result<()> {
        self.call(
            bus,
            "Event",
            vec![
                Value::I32(id),
                Value::String("clicked".into()),
                Value::Variant(Box::new(Value::I32(0))),
                Value::U32(time),
            ],
        )?;
        Ok(())
    }

    pub fn handle(&mut self, bus: &mut Connection, message: &Message) -> io::Result<bool> {
        if self.about.is_some() && self.about == message.reply_serial {
            self.about = None;
            self.refresh(bus)?;
        } else if self.layout.is_some() && self.layout == message.reply_serial {
            self.layout = None;

            let rows = match message.body.as_slice() {
                [Value::U32(_), Value::Struct(root)] => match root.as_slice() {
                    [Value::I32(_), _, Value::Array(_, children)] => {
                        children.iter().take(128).filter_map(Row::decode).collect()
                    }
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            };

            let changed = self.rows != rows || self.shown_parent != Some(self.parent);

            if changed {
                self.rows = rows;
                self.shown_parent = Some(self.parent);
                self.revision += 1;
            }

            if std::mem::take(&mut self.dirty) {
                self.refresh(bus)?;
            }

            return Ok(changed);
        } else if message.kind == Kind::Signal
            && message.sender.as_deref() == Some(&self.owner)
            && message.path.as_deref() == Some(&self.path)
            && message.interface.as_deref() == Some(INTERFACE)
            && matches!(
                message.member.as_deref(),
                Some("LayoutUpdated" | "ItemsPropertiesUpdated")
            )
        {
            if self.layout.is_some() {
                self.dirty = true;
            } else if self.about.is_none() {
                self.refresh(bus)?;
            }
        }

        Ok(false)
    }
}
