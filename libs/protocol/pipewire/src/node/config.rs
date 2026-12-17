//! Caller configuration of a client node and its owned copy.

use crate::pod::{Rectangle, ids};
use crate::protocol::Props;
use crate::{Error, Result};

/// `DRM_FORMAT_MOD_LINEAR` (`drm_fourcc.h`): plain row-major layout.
pub const DRM_FORMAT_MOD_LINEAR: u64 = 0;

/// Largest width or height a stream may announce. Keeps `stride * height`
/// of 4-byte pixels below `u32::MAX`.
pub const MAX_DIMENSION: u32 = 16384;

/// Most DmaBuf modifiers announced at once.
pub const MAX_MODIFIERS: usize = 16;

/// Packed 32-bit RGB formats the node can announce.
///
/// SPA names list bytes in memory order; DRM fourccs name the
/// little-endian 32-bit word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VideoFormat {
    /// `SPA_VIDEO_FORMAT_BGRx`, `DRM_FORMAT_XRGB8888`.
    Bgrx,
    /// `SPA_VIDEO_FORMAT_BGRA`, `DRM_FORMAT_ARGB8888`.
    Bgra,
    /// `SPA_VIDEO_FORMAT_RGBx`, `DRM_FORMAT_XBGR8888`.
    Rgbx,
    /// `SPA_VIDEO_FORMAT_RGBA`, `DRM_FORMAT_ABGR8888`.
    Rgba,
    /// Packed XRGB2101010 carrying full-range BT.2020 PQ.
    Xrgb2101010Pq,
}

impl VideoFormat {
    /// `enum spa_video_format` value
    /// (`spa/include/spa/param/video/raw.h`).
    pub fn spa_id(self) -> u32 {
        match self {
            Self::Bgrx => ids::video_format::BGRX,
            Self::Bgra => ids::video_format::BGRA,
            Self::Rgbx => ids::video_format::RGBX,
            Self::Rgba => ids::video_format::RGBA,
            Self::Xrgb2101010Pq => ids::video_format::XRGB_210LE,
        }
    }

    /// Format for an `enum spa_video_format` value; `None` when the node
    /// does not support it.
    pub fn from_spa_id(spa_id: u32) -> Option<Self> {
        [
            Self::Bgrx,
            Self::Bgra,
            Self::Rgbx,
            Self::Rgba,
            Self::Xrgb2101010Pq,
        ]
        .into_iter()
        .find(|format| format.spa_id() == spa_id)
    }

    /// DRM fourcc of the same memory layout (`drm_fourcc.h`).
    pub fn drm_fourcc(self) -> u32 {
        let code = match self {
            Self::Bgrx => b"XR24",
            Self::Bgra => b"AR24",
            Self::Rgbx => b"XB24",
            Self::Rgba => b"AB24",
            Self::Xrgb2101010Pq => b"XR30",
        };

        u32::from_le_bytes(*code)
    }
}

/// What the caller tells [`super::ClientNode::connect`].
///
/// ```
/// use stilra_pipewire::{node::Config, pod::Rectangle};
///
/// let size = Rectangle { width: 1920, height: 1080 };
/// let config = Config::video("recorder", size, 60).cursor_metadata(true);
/// ```
#[derive(Clone, Copy, Debug)]
pub struct Config<'a> {
    /// Client properties sent with Client UpdateProperties, for example
    /// `application.name`.
    pub client_props: Props<'a>,
    /// `node.name`, for example `wm-share-7`; also how the node's
    /// registry global is recognised.
    pub node_name: &'a str,
    /// `node.description`, for example `wm: DP-1`.
    pub node_description: &'a str,
    /// Formats in order of preference; at least one, no duplicates.
    pub formats: &'a [VideoFormat],
    /// Stream size, announced as the one fixed EnumFormat size: consumers
    /// with a size range (OBS asks 320x240 by default) would otherwise
    /// fixate their own default. At most `max_size`.
    pub stream_size: Rectangle,
    /// Largest stream size; buffers are sized for it.
    pub max_size: Rectangle,
    /// Output refresh rate in Hz: announced `maxFramerate` and driver
    /// clock rate.
    pub max_framerate: u32,
    /// DmaBuf modifiers in order of preference. Empty: no DmaBuf pod is
    /// announced and buffers are MemFd only.
    pub dmabuf_modifiers: &'a [u64],
    /// Offer the Cursor meta (metadata cursor mode).
    pub cursor_meta: bool,
}

impl<'a> Config<'a> {
    /// Fixed-size BGRx video over MemFd, with cursor metadata disabled.
    pub fn video(node_name: &'a str, size: Rectangle, refresh_hz: u32) -> Self {
        Self {
            client_props: &[],
            node_name,
            node_description: node_name,
            formats: &[VideoFormat::Bgrx],
            stream_size: size,
            max_size: size,
            max_framerate: refresh_hz,
            dmabuf_modifiers: &[],
            cursor_meta: false,
        }
    }

    pub fn identity(mut self, description: &'a str, client_props: Props<'a>) -> Self {
        self.node_description = description;
        self.client_props = client_props;

        self
    }

    pub fn buffers(
        mut self,
        max_size: Rectangle,
        formats: &'a [VideoFormat],
        modifiers: &'a [u64],
    ) -> Self {
        self.max_size = max_size;
        self.formats = formats;
        self.dmabuf_modifiers = modifiers;
        self
    }

    pub fn cursor_metadata(mut self, enabled: bool) -> Self {
        self.cursor_meta = enabled;
        self
    }
}

/// Owned copy of [`Config`].
#[derive(Clone, Debug)]
pub(super) struct Settings {
    pub client_props: Vec<(String, String)>,
    pub node_name: String,
    pub node_description: String,
    pub formats: Vec<VideoFormat>,
    pub stream_size: Rectangle,
    pub max_size: Rectangle,
    pub max_framerate: u32,
    pub modifiers: Vec<u64>,
    pub cursor_meta: bool,
}

impl Settings {
    /// Validates and copies `config`.
    pub fn new(config: &Config<'_>) -> Result<Self> {
        validate_sizes(config.stream_size, config.max_size)?;

        if config.max_framerate == 0 {
            return Err(Error::Malformed("max_framerate is zero"));
        }

        let client_props = config
            .client_props
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();

        let mut settings = Self {
            client_props,
            node_name: config.node_name.to_string(),
            node_description: config.node_description.to_string(),
            formats: Vec::new(),
            stream_size: config.stream_size,
            max_size: config.max_size,
            max_framerate: config.max_framerate,
            modifiers: Vec::new(),
            cursor_meta: config.cursor_meta,
        };

        settings.set_formats(config.formats, config.dmabuf_modifiers)?;

        Ok(settings)
    }

    /// Validates and replaces the size and format constraints together.
    #[cfg(feature = "node-link")]
    pub fn set_video_offer(
        &mut self,
        stream_size: Rectangle,
        max_size: Rectangle,
        formats: &[VideoFormat],
        modifiers: &[u64],
    ) -> Result<()> {
        validate_sizes(stream_size, max_size)?;
        self.set_formats(formats, modifiers)?;
        self.stream_size = stream_size;
        self.max_size = max_size;

        Ok(())
    }

    /// Replaces the format and modifier lists after validating them.
    fn set_formats(&mut self, formats: &[VideoFormat], modifiers: &[u64]) -> Result<()> {
        if formats.is_empty() {
            return Err(Error::Malformed("no video formats"));
        }

        if has_duplicates(formats) || has_duplicates(modifiers) {
            return Err(Error::Malformed("duplicate format or modifier"));
        }

        if modifiers.len() > MAX_MODIFIERS {
            return Err(Error::TooLarge);
        }

        self.formats = formats.to_vec();
        self.modifiers = modifiers.to_vec();

        Ok(())
    }

    /// Bytes per row of a max-size buffer (4 bytes per pixel).
    pub fn max_stride(&self) -> u32 {
        self.max_size.width * BYTES_PER_PIXEL
    }

    /// Bytes of a max-size buffer.
    pub fn max_buffer_size(&self) -> u32 {
        self.max_stride() * self.max_size.height
    }
}

fn validate_sizes(stream: Rectangle, size: Rectangle) -> Result<()> {
    let size_valid =
        (1..=MAX_DIMENSION).contains(&size.width) && (1..=MAX_DIMENSION).contains(&size.height);

    if !size_valid {
        return Err(Error::Malformed("max_size out of range"));
    }

    let stream_valid =
        (1..=size.width).contains(&stream.width) && (1..=size.height).contains(&stream.height);

    if !stream_valid {
        return Err(Error::Malformed("stream_size out of range"));
    }

    Ok(())
}

/// All supported formats are packed 32-bit.
const BYTES_PER_PIXEL: u32 = 4;

fn has_duplicates<T: PartialEq>(items: &[T]) -> bool {
    items
        .iter()
        .enumerate()
        .any(|(index, item)| items[..index].contains(item))
}
