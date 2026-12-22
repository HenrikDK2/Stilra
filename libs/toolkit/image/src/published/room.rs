//! Room for a new frame within the limits of one account.

use super::{HEADER, MAX_ACCOUNT_PIXELS, MAX_OUTPUTS, stored};
use std::{fs, io, path::Path};

/// Remove the account's oldest frames until one of `pixels` for `name` fits the limits.
/// Monitors come and go, so names nobody uses any more must not block a new one.
pub(super) fn make(account: &Path, name: &str, pixels: usize) -> io::Result<()> {
    let mut others = Vec::new();

    for other in stored(account)?.into_iter().filter(|other| other != name) {
        let meta = fs::symlink_metadata(account.join(&other))?;
        let held = (meta.len() as usize).saturating_sub(HEADER) / 4;
        others.push((meta.modified()?, other, held));
    }

    others.sort_unstable();
    let mut total = others
        .iter()
        .fold(pixels, |total, (_, _, held)| total.saturating_add(*held));
    let mut count = others.len();

    for (_, oldest, held) in others {
        if count < MAX_OUTPUTS && total <= MAX_ACCOUNT_PIXELS {
            break;
        }

        fs::remove_file(account.join(oldest))?;
        total -= held;
        count -= 1;
    }

    Ok(())
}
