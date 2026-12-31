//! Which screens a closed laptop lid hides.
use wm_output::outputs::built_in;

#[cfg(test)]
mod tests;

/// Whether the screen on `connector` stays dark: it is behind the closed lid, and one of the
/// `lit` monitors shows the desktop. Without another one it stays on; the login service then
/// decides whether the machine sleeps.
pub fn hidden<'a>(connector: &str, mut lit: impl Iterator<Item = &'a str>) -> bool {
    built_in(connector) && lit.any(|other| !built_in(other))
}
