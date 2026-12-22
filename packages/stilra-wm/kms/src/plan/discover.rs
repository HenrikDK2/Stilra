mod heads;
mod modeset;
mod wanted;

use super::{Options, Plan, Result, connector_name};
use std::{io, path::Path};
use stilra_sys_display::{device, drm::Card};
pub use wanted::{Dark, Found, Wanted};

/// Rejects output transforms outside `--dry-run`, which the live path cannot apply yet.
fn reject_live_transforms(opts: &Options) -> Result<()> {
    if !opts.dry
        && opts.named.iter().any(|output| {
            output.enabled != Some(false)
                && output
                    .transform
                    .is_some_and(|t| t != stilra_scale::Transform::Normal)
                && opts.output.as_ref().is_none_or(|name| *name == output.name)
        })
    {
        return Err("KMS output transforms require --dry-run".into());
    }

    Ok(())
}

/// Opens a card node; `None` skips it, an error aborts discovery.
fn open_card(
    opts: &Options,
    path: &Path,
    open: &mut impl FnMut(&Path) -> io::Result<Card>,
) -> Result<Option<Card>> {
    match open(path) {
        Ok(card) => Ok(Some(card)),
        Err(error) if !opts.dry && error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) if !opts.dry && opts.card.is_none() => {
            stilra_log::warn!("kms", "skipping {}: {error}", path.display());
            Ok(None)
        }
        Err(error) => Err(format!(
            "{}: {error}; requires DRM seat access (video group)",
            path.display()
        )
        .into()),
    }
}

impl Plan {
    /// The first connected monitor; its failure is an error.
    pub fn discover(
        opts: &Options,
        open: impl FnMut(&Path) -> io::Result<Card>,
    ) -> Result<Option<Self>> {
        Self::discover_first(opts, None, open)
    }

    /// Like [`Self::discover`], preferring the monitor on `connector`.
    pub fn discover_first(
        opts: &Options,
        connector: Option<u32>,
        open: impl FnMut(&Path) -> io::Result<Card>,
    ) -> Result<Option<Self>> {
        let wanted = Wanted {
            first: connector,
            ..Wanted::ONE
        };

        let Some(mut found) = Self::discover_all(opts, &wanted, open)? else {
            return Ok(None);
        };

        match found.dark.pop() {
            Some(dark) => Err(dark.reason),
            None => Ok(found.lit.pop()),
        }
    }

    /// The monitors of the first card that has a wanted one connected; `None` without any.
    pub fn discover_all(
        opts: &Options,
        wanted: &Wanted<'_>,
        mut open: impl FnMut(&Path) -> io::Result<Card>,
    ) -> Result<Option<Found>> {
        reject_live_transforms(opts)?;

        for node in device::cards()? {
            let named_elsewhere = opts
                .card
                .as_ref()
                .is_some_and(|p| p != &node.node && Some(p.as_os_str()) != node.node.file_name());

            if named_elsewhere || node.connectors.is_empty() {
                continue;
            }

            let Some(card) = open_card(opts, &node.node, &mut open)? else {
                continue;
            };

            card.atomic()?;

            if !card.monotonic_timestamps()? {
                return Err("KMS requires monotonic presentation timestamps".into());
            }

            let found = heads::find(opts, (&card, &node.node), wanted)?;

            if !found.lit.is_empty() || !found.dark.is_empty() {
                return Ok(Some(found));
            }
        }

        Ok(None)
    }
}
