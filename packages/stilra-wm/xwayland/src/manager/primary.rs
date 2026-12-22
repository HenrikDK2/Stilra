//! The primary monitor as X programs see it. Xwayland adds and removes its RANDR outputs by
//! itself, some time after the compositor did, and makes none of them primary.

use super::*;
use stilra_x11::Extension;

#[derive(Default)]
pub(super) struct Primary {
    randr: Option<Extension>,
    /// Name of the primary monitor; `None` while there is only one.
    name: Option<String>,
    /// RANDR output made primary last. One that returns has another id.
    output: u32,
}

impl Manager {
    pub(super) fn query_randr(&mut self) -> io::Result<()> {
        self.replies
            .insert(self.conn.query_extension(b"RANDR")?, Reply::Randr);

        Ok(())
    }

    pub(super) fn randr_found(&mut self, extension: Option<Extension>) -> io::Result<()> {
        let Some(extension) = extension else {
            return Ok(());
        };

        self.conn.extension_version(extension, 1, 3)?;
        self.conn
            .randr_select_output_changes(extension, self.root)?;
        self.primary.randr = Some(extension);

        self.find_primary()
    }

    pub(super) fn publish_primary(&mut self, host: &impl XwmHost) -> io::Result<()> {
        let name = host.primary_monitor();

        if self.primary.name.as_deref() == name {
            return Ok(());
        }

        self.primary.name = name.map(str::to_owned);

        self.find_primary()
    }

    /// An event of an extension: the RANDR outputs may have changed.
    pub(super) fn outputs_changed(&mut self, code: u8) -> io::Result<()> {
        let ours = |randr: Extension| (randr.first_event..=randr.first_event + 1).contains(&code);

        if self.primary.randr.is_some_and(ours) {
            self.find_primary()?;
        }

        Ok(())
    }

    fn find_primary(&mut self) -> io::Result<()> {
        if let (Some(randr), Some(_)) = (self.primary.randr, &self.primary.name) {
            let sequence = self.conn.randr_screen_resources(randr, self.root)?;
            self.replies.insert(sequence, Reply::Outputs);
        }

        Ok(())
    }

    pub(super) fn outputs_listed(&mut self, outputs: &[u32]) -> io::Result<()> {
        let Some(randr) = self.primary.randr else {
            return Ok(());
        };

        for &output in outputs {
            let sequence = self.conn.randr_output_info(randr, output)?;
            self.replies.insert(sequence, Reply::OutputInfo(output));
        }

        Ok(())
    }

    pub(super) fn output_named(&mut self, output: u32, name: Option<&[u8]>) -> io::Result<()> {
        let primary = self.primary.name.as_deref().map(str::as_bytes);

        if let Some(randr) = self.primary.randr
            && name.is_some()
            && name == primary
            && output != self.primary.output
        {
            self.conn.randr_set_primary(randr, self.root, output)?;
            self.primary.output = output;
        }

        Ok(())
    }
}
