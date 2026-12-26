use std::{
    fs::File,
    io::{self, Write},
    os::unix::fs::FileExt,
    path::PathBuf,
};

use stilra_os_api::AtomicWrite;

const PIXELS_PER_CHUNK: usize = 4096;

/// Disk encoding for a four-byte capture pixel or an unchanged byte stream.
///
/// See the example on [`CaptureDump`].
#[derive(Clone, Copy)]
pub enum DumpFormat {
    /// XRGB8888 as three bytes in RGB order.
    Rgb8,
    /// XRGB2101010 as three little-endian u16 samples in RGB order.
    Rgb10Le,
    /// Copy the source without conversion.
    Raw,
}

/// Publish a capture fixture from a borrowed file, starting at offset zero.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// use std::fs::File;
/// use stilra_test::{CaptureDump, DumpFormat};
///
/// let pixels = File::open("capture.shm")?;
/// let length = CaptureDump::pixel_bytes(640, 480)?;
/// CaptureDump::new(&pixels, length).write("frame.rgb", DumpFormat::Rgb8)?;
/// # Ok(())
/// # }
/// ```
pub struct CaptureDump<'file> {
    file: &'file File,
    byte_len: usize,
}

impl<'file> CaptureDump<'file> {
    pub fn new(file: &'file File, byte_len: usize) -> Self {
        Self { file, byte_len }
    }

    /// Checked byte count for a tightly packed four-byte pixel buffer.
    pub fn pixel_bytes(width: u32, height: u32) -> io::Result<usize> {
        (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "capture size overflow"))
    }

    /// Replace the fixture only after every source byte has been read.
    pub fn write(self, path: impl Into<PathBuf>, format: DumpFormat) -> io::Result<()> {
        if !matches!(format, DumpFormat::Raw) && !self.byte_len.is_multiple_of(4) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "partial capture pixel",
            ));
        }

        AtomicWrite::new(path)
            .without_sync()
            .write_with(|output| self.copy(output, format))
    }

    fn copy(self, output: &mut File, format: DumpFormat) -> io::Result<()> {
        let mut source = [0; PIXELS_PER_CHUNK * 4];
        let mut encoded = [0; PIXELS_PER_CHUNK * 6];
        let mut offset = 0;

        while offset < self.byte_len {
            let count = (self.byte_len - offset).min(source.len());
            let chunk = &mut source[..count];
            self.file.read_exact_at(chunk, offset as u64)?;
            offset += count;
            let pixels = chunk.as_chunks::<4>().0;

            match format {
                DumpFormat::Raw => output.write_all(chunk)?,
                DumpFormat::Rgb8 => {
                    let target = &mut encoded[..pixels.len() * 3];

                    for (pixel, rgb) in pixels.iter().zip(target.as_chunks_mut::<3>().0) {
                        *rgb = [pixel[2], pixel[1], pixel[0]];
                    }

                    output.write_all(target)?;
                }
                DumpFormat::Rgb10Le => {
                    let target = &mut encoded[..pixels.len() * 6];

                    for (pixel, rgb) in pixels.iter().zip(target.as_chunks_mut::<6>().0) {
                        let word = u32::from_le_bytes(*pixel);

                        for (sample, shift) in
                            rgb.as_chunks_mut::<2>().0.iter_mut().zip([20, 10, 0])
                        {
                            *sample = (((word >> shift) & 1023) as u16).to_le_bytes();
                        }
                    }

                    output.write_all(target)?;
                }
            }
        }

        Ok(())
    }
}
