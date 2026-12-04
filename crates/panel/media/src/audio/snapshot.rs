use super::wire::Fields;
use std::io;

#[derive(Default, Debug)]
pub struct Audio {
    pub outputs: Vec<Endpoint>,
    pub streams: Vec<Endpoint>,
    pub default_name: Option<String>,
    pub available: bool,
}

impl Audio {
    pub fn default_sink(&self) -> Option<&Endpoint> {
        self.outputs
            .iter()
            .find(|e| Some(&e.name) == self.default_name.as_ref())
    }
}

#[derive(Debug)]
pub struct Endpoint {
    pub index: u32,
    pub name: String,
    pub label: String,
    pub muted: bool,
    /// Pulse software volume per channel, 65536 at unity.
    pub volume: Vec<u32>,
}

pub(super) fn endpoints(fields: &mut Fields, streams: bool) -> io::Result<Vec<Endpoint>> {
    let mut list = vec![];
    while !fields.0.is_empty() {
        let index = fields.num()?;
        let name = fields.text()?.unwrap_or_default().to_owned();
        let mut label = if streams {
            fields.num()?;
            fields.num()?;
            fields.num()?;
            name.clone()
        } else {
            fields.text()?.unwrap_or(&name).to_owned()
        };
        fields.fixed(b'a', 6)?;
        fields.channels()?;
        if !streams {
            fields.num()?;
        }
        let volume = fields.volume()?;
        let muted = if streams {
            fields.fixed(b'U', 8)?;
            fields.fixed(b'U', 8)?;
            fields.text()?;
            fields.text()?;
            let muted = fields.boolean()?;
            if let Some(app) = fields.app_name()? {
                label = app
            }
            muted
        } else {
            let muted = fields.boolean()?;
            fields.num()?;
            fields.text()?;
            fields.fixed(b'U', 8)?;
            fields.text()?;
            fields.num()?;
            fields.app_name()?;
            fields.fixed(b'U', 8)?;
            muted
        };
        list.push(Endpoint {
            index,
            name,
            label,
            volume,
            muted,
        });
    }
    Ok(list)
}
