//! Window and monitor lookups shared by journey cases.

use crate::{Journey, Remote};
use stilra_wm_control::Compositor;

impl<C: Compositor> Journey<C> {
    /// Waits until a window with `app_id` is mapped and laid out.
    pub fn until_mapped(&mut self, app_id: &str) {
        self.until(&format!("{app_id} to map"), |journey| {
            journey
                .windows()
                .iter()
                .any(|window| window.app_id.as_deref() == Some(app_id) && window.content.is_some())
        });
    }

    /// Client content rectangle `[x, y, width, height]` of the window with `app_id`.
    pub fn content(&self, app_id: &str) -> [i32; 4] {
        self.window(app_id).content.expect("window content")
    }
}

impl Journey<Remote> {
    /// The monitors that are on, see [`monitors_in`].
    pub fn monitors(&mut self) -> Vec<String> {
        monitors_in(&self.ctl("output status").expect("output status"))
    }
}

/// `WM-2#1=4` for each monitor that is on in the text of `output status`: connector,
/// number and workspace, in the order of the numbers.
pub fn monitors_in(status: &str) -> Vec<String> {
    let word = |line: &str, key: &str| {
        let found = line.split(' ').find_map(|word| word.strip_prefix(key));
        found.unwrap_or("-").to_owned()
    };

    status
        .lines()
        .filter(|line| !line.ends_with(" off"))
        .map(|line| {
            let name = line.split_once(':').map_or(line, |(name, _)| name);
            format!(
                "{name}#{}={}",
                word(line, "number="),
                word(line, "workspace=")
            )
        })
        .collect()
}
