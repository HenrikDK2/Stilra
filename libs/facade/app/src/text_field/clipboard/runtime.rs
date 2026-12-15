use super::{Clipboard, ClipboardClient, Dispatch, Globals, WlDataDevice, WlDataDeviceManager, io};
use crate::Runtime;

impl Clipboard {
    /// Bind the seat selection and register paste readiness on this runtime.
    /// Missing seats or clipboard support yield `None`. Use [Self::for_seat]
    /// and [Self::watch] separately if registration must wait for setup.
    ///
    /// ```ignore
    /// let clipboard = Clipboard::watched(&globals, &seat, &mut runtime)?;
    /// ```
    pub fn watched<D>(
        globals: &Globals,
        seat: &stilra_wlclient::Seat<impl Copy>,
        runtime: &mut Runtime<'_, D>,
    ) -> io::Result<Option<Self>>
    where
        D: ClipboardClient
            + Dispatch<WlDataDeviceManager, ()>
            + Dispatch<WlDataDevice, ()>
            + 'static,
    {
        let clipboard = Self::for_seat(globals, &runtime.queue(), seat)?;
        if let Some(clipboard) = &clipboard {
            clipboard.watch(runtime)?;
        }

        Ok(clipboard)
    }

    pub fn watch<D: ClipboardClient + 'static>(
        &self,
        runtime: &mut Runtime<'_, D>,
    ) -> Result<(), std::io::Error> {
        runtime.on_readable(self.readiness(), |model: &mut D, _| {
            while let Some(clipboard) = model.text_clipboard() {
                let Some(paste) = clipboard.receive()? else {
                    break;
                };

                model.text_paste(paste);
            }

            Ok(true)
        })?;
        Ok(())
    }
}
