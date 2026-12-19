//! Who is locked out: display name and avatar picture.

use std::path::Path;
use stilra_image::{Mode, decode_within, render};

/// Side of the normalized avatar image in pixels.
pub const AVATAR: usize = stilra_ui::widgets::sign_in::PICTURE_SIDE;
/// Maximum decoded pixel count for an avatar source before downscaling.
const AVATAR_MAX_PIXELS: usize = 4 * 1024 * 1024;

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

    /// Reads the AccountsService icon for a local account, if present.
    ///
    /// ```no_run
    /// use stilra_lock_screen::Identity;
    /// let pixels = Identity::account_picture("alice");
    /// ```
    pub fn account_picture(user: &str) -> Option<Vec<u32>> {
        if user.is_empty() || user.contains('/') || matches!(user, "." | "..") {
            return None;
        }

        read_picture(
            Path::new("/var/lib/AccountsService/icons")
                .join(user)
                .as_path(),
        )
    }
}

/// `~/.face`, else the AccountsService icon.
fn picture(user: &str) -> Option<Vec<u32>> {
    stilra_os::xdg::home()
        .and_then(|home| read_picture(&home.join(".face")))
        .or_else(|| Identity::account_picture(user))
}

fn read_picture(path: &Path) -> Option<Vec<u32>> {
    let image = decode_within(
        &super::wallpaper::read(path, 8 * 1024 * 1024)?,
        AVATAR_MAX_PIXELS,
    )
    .ok()?;

    render(Some(&image), AVATAR, AVATAR, Mode::Fill, 0).ok()
}
