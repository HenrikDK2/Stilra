//! Who is locked out: display name and avatar picture.

use std::path::PathBuf;
use stilra_image::{Mode, decode, render};

/// Avatar side in logical pixels.
pub const AVATAR: usize = 88;

/// Name shown under the avatar and the picture, when the account has one.
///
/// ```ignore
/// let account = Identity::load(user);
/// ```
pub struct Identity {
    pub name: String,
    /// Opaque `AVATAR` x `AVATAR` pixels.
    pub picture: Option<Vec<u32>>,
}

impl Identity {
    pub fn load(user: &str) -> Self {
        Self {
            name: stilra_login::Accounts::local()
                .ok()
                .and_then(|accounts| accounts.display_name(user).map(str::to_owned))
                .unwrap_or_else(|| user.to_owned()),
            picture: picture(user),
        }
    }

    /// First letter of the name, drawn when there is no picture.
    pub fn initial(&self) -> String {
        self.name
            .chars()
            .next()
            .map(|letter| letter.to_uppercase().collect())
            .unwrap_or_default()
    }
}

/// `~/.face`, else the AccountsService icon.
fn picture(user: &str) -> Option<Vec<u32>> {
    let home = stilra_os::xdg::home()?;
    let candidates: [PathBuf; 2] = [
        home.join(".face"),
        format!("/var/lib/AccountsService/icons/{user}").into(),
    ];

    let image = candidates
        .iter()
        .find_map(|path| decode(&std::fs::read(path).ok()?).ok())?;

    render(Some(&image), AVATAR, AVATAR, Mode::Fill, 0).ok()
}
