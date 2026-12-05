/// DRM Y'CbCr pixel formats the decoder reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YuvFormat {
    /// 8-bit 4:2:0, a luma plane and one interleaved Cb,Cr plane.
    Nv12,
    /// 10-bit 4:2:0 in the high bits of 16-bit samples, same planes as NV12.
    P010,
    /// 8-bit 4:2:2 in one plane: Y0 Cb Y1 Cr.
    Yuyv,
    /// 8-bit 4:2:0 in three planes: Y, Cb, Cr (`YU12`).
    Yuv420,
}

impl YuvFormat {
    pub fn from_fourcc(code: [u8; 4]) -> Option<Self> {
        match &code {
            b"NV12" => Some(Self::Nv12),
            b"P010" => Some(Self::P010),
            b"YUYV" => Some(Self::Yuyv),
            b"YU12" => Some(Self::Yuv420),
            _ => None,
        }
    }

    pub fn fourcc(self) -> [u8; 4] {
        match self {
            Self::Nv12 => *b"NV12",
            Self::P010 => *b"P010",
            Self::Yuyv => *b"YUYV",
            Self::Yuv420 => *b"YU12",
        }
    }

    /// Significant bits per sample; also the bit depth of the decoded RGB.
    pub fn bit_depth(self) -> u8 {
        match self {
            Self::P010 => 10,
            _ => 8,
        }
    }

    /// Memory planes in a dma-buf (one fd and offset each).
    pub fn plane_count(self) -> usize {
        match self {
            Self::Yuyv => 1,
            Self::Nv12 | Self::P010 => 2,
            Self::Yuv420 => 3,
        }
    }

    /// Chroma has half the luma rows.
    pub fn halves_rows(self) -> bool {
        !matches!(self, Self::Yuyv)
    }

    /// Bytes one row of `plane` needs for an image `width` pixels wide.
    /// Width must be even.
    pub fn row_bytes(self, plane: usize, width: usize) -> usize {
        match (self, plane) {
            (Self::Nv12, _) | (Self::Yuv420, 0) => width,
            (Self::Yuv420, _) => width / 2,
            (Self::P010, _) | (Self::Yuyv, _) => width * 2,
        }
    }

    /// Rows `plane` holds for an image `height` pixels tall.
    pub fn plane_rows(self, plane: usize, height: usize) -> usize {
        if plane > 0 && self.halves_rows() {
            height / 2
        } else {
            height
        }
    }
}
