//! Who is locked out: display name and avatar picture.

use std::path::Path;
use stilra_image_api::Mode;
use stilra_image_decode::decode_within;
use stilra_image_render::render;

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
    stilra_os_api::xdg::home()
        .and_then(|home| read_picture(&home.join(".face")))
        .or_else(|| Identity::account_picture(user))
}

fn decode_avatar(bytes: &[u8]) -> Result<stilra_image_api::Image, stilra_image_api::Error> {
    decode_within(bytes, AVATAR_MAX_PIXELS)
}

fn read_picture(path: &Path) -> Option<Vec<u32>> {
    let image = decode_avatar(&super::wallpaper::read(path, 8 * 1024 * 1024)?).ok()?;

    render(Some(&image), AVATAR, AVATAR, Mode::Fill, 0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_avatar_rejects_images_over_pixel_limit() {
        // Minimal PNG signature + IHDR chunk declaring 2049x2049 (> 4 Mi pixels).
        let mut png = Vec::with_capacity(33);
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&2049u32.to_be_bytes());
        png.extend_from_slice(&2049u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        png.extend_from_slice(&0u32.to_be_bytes());

        assert_eq!(decode_avatar(&png).err(), Some("image exceeds pixel limit"));
    }
}
