use super::{
    ALPHA_SHIFT_8, HdrKernel, HdrLookupTables, HdrOverKernel, Input, PartialCoverage, Rows,
    SHIFTS_8, convert_spans, quantize10,
};

impl Rows {
    /// Builds a packed BGRA lookup for opaque gamma 2.2 output when channels
    /// remain independent. Each entry maps the same input code in all channels.
    ///
    /// ```text
    /// fn neutral(rows: &stilra_color::Rows) {
    ///     if let Some(lut) = rows.opaque_sdr_lut() {
    ///         assert_eq!(lut[0], [0, 0, 0, 255]);
    ///     }
    /// }
    /// ```
    pub fn opaque_sdr_lut(&self) -> Option<[[u8; 4]; 256]> {
        let transform = &self.transform;

        if self.format != super::PixelFormat::Argb8888
            || !crate::icc_output::is_sdr_transform(transform)
        {
            return None;
        }

        let peak = transform.dst.peak.min(transform.dst.white);

        for (channel, row) in transform.matrix.iter().enumerate() {
            if row.iter().enumerate().any(|(input, &gain)| {
                if input == channel {
                    !(0. ..=peak).contains(&(gain * transform.src.white))
                } else {
                    gain != 0.
                }
            }) {
                return None;
            }
        }

        Some(std::array::from_fn(|code| {
            let gray = code as u32 * 0x0001_0101;
            self.argb8888_pixel(gray, false).to_le_bytes()
        }))
    }

    /// Applies independent BGRA code tables to one opaque packed span.
    ///
    /// ```text
    /// use stilra_color::Rows;
    /// let mut target = [0; 4];
    /// Rows::apply_opaque_sdr_lut(&[[0, 0, 0, 255]; 256], &[1, 2, 3, 0], &mut target);
    /// assert_eq!(target, [0, 0, 0, 255]);
    /// ```
    pub fn apply_opaque_sdr_lut(codes: &[[u8; 4]; 256], source: &[u8], target: &mut [u8]) {
        assert_eq!(source.len(), target.len());
        assert!(source.len().is_multiple_of(4));

        for (src, dst) in source
            .as_chunks::<4>()
            .0
            .iter()
            .zip(target.as_chunks_mut::<4>().0)
        {
            let [blue, green, red, _] = *src;
            *dst = [
                codes[usize::from(blue)][0],
                codes[usize::from(green)][1],
                codes[usize::from(red)][2],
                255,
            ];
        }
    }

    /// Preserve surface coverage in a premultiplied 8-bit destination image.
    pub fn argb8888(&self, src: &[u32], dst: &mut [u32], alpha: bool) {
        assert_eq!(src.len(), dst.len());

        if let Some(codes) = self.sdr_argb.get_or_init(|| self.sdr_argb_lut()) {
            for (&pixel, out) in src.iter().zip(dst) {
                let [blue, green, red, coverage] = pixel.to_le_bytes();
                let coverage = if alpha { coverage } else { 255 };
                let start = usize::from(coverage) * 256;
                let row = &codes[start..start + 256];
                *out = u32::from_le_bytes([
                    row[usize::from(blue)],
                    row[usize::from(green)],
                    row[usize::from(red)],
                    coverage,
                ]);
            }

            return;
        }

        let convert = |pixel: u32| self.argb8888_pixel(pixel, alpha);
        convert_spans(src, dst, convert, |src, dst| {
            for (&pixel, out) in src.iter().zip(dst) {
                *out = convert(pixel);
            }
        });
    }

    fn sdr_argb_lut(&self) -> Option<Box<[u8]>> {
        let transform = &self.transform;

        if self.format != super::PixelFormat::Argb8888
            || !crate::icc_output::is_sdr_transform(transform)
            || transform.matrix != crate::ID
            || transform.src.white > transform.dst.peak.min(transform.dst.white)
        {
            return None;
        }

        // Channels remain independent when no tone map or gamut compression
        // can run. Include coverage so translucent pixels retain the same rounding.
        Some(
            (0..256 * 256)
                .map(|index| {
                    let gray = (index & 255) * 0x0001_0101;
                    let pixel = ((index >> 8) << ALPHA_SHIFT_8) | gray;
                    self.argb8888_pixel(pixel, true) as u8
                })
                .collect(),
        )
    }

    /// Converts one pixel to premultiplied ARGB8888, opaque unless `alpha` is set.
    fn argb8888_pixel(&self, pixel: u32, alpha: bool) -> u32 {
        let (input, alpha8) = if alpha {
            (Input::ArgbOver([0.; 3]), self.format.alpha8(pixel))
        } else {
            (Input::Xrgb, 255)
        };
        let [red, green, blue] = self
            .pixel(pixel, input, PartialCoverage::Unblended)
            .map(|value| (value * alpha8 as f32).round() as u32);
        let [red_shift, green_shift, blue_shift] = SHIFTS_8;

        alpha8 << ALPHA_SHIFT_8 | red << red_shift | green << green_shift | blue << blue_shift
    }

    fn tables(&self) -> HdrLookupTables<'_> {
        HdrLookupTables {
            decode: &self.decode,
            straight_decode: &self.straight_decode,
            tone: self
                .tone
                .as_ref()
                .map_or(&[], |tone| tone.values.as_slice()),
            encode: &self.encode.values,
        }
    }

    /// Adds both HDR kernels when the transform qualifies for `with_kernel`.
    pub fn with_kernels(self, kernel: HdrKernel, over: HdrOverKernel) -> Self {
        let mut rows = self.with_kernel(kernel);
        rows.over_kernel = rows.kernel.map(|_| over);

        rows
    }

    /// Blend over packed destination pixels. An absent row means blend in place.
    pub fn over_row(&self, src: &[u32], dst: &mut [u32], backdrop: Option<&[u32]>) {
        assert_eq!(src.len(), dst.len());

        if let Some(row) = backdrop {
            assert_eq!(row.len(), dst.len());
        }

        let destination = &self.transform.dst;
        let done = self.over_kernel.map_or(0, |kernel| {
            kernel(
                src,
                dst,
                self.tables().into(),
                destination.luminance_weights,
                destination.peak,
                &self.backdrop,
                backdrop,
            )
        });

        for i in done..dst.len() {
            let background = backdrop.unwrap_or(dst)[i];
            let input = Input::ArgbOver(self.backdrop(background));
            dst[i] = self.packed10(src[i], input);
        }
    }

    /// Converts to XRGB2101010, using the HDR kernel for mixed spans when set.
    pub fn xrgb2101010(&self, src: &[u32], dst: &mut [u32], input: Input) {
        assert_eq!(src.len(), dst.len());

        let constant_backdrop = match input {
            Input::Xrgb => None,
            Input::ArgbOver(back) => Some(back),
        };

        let destination = &self.transform.dst;
        convert_spans(
            src,
            dst,
            |pixel| self.packed10(pixel, input),
            |src, dst| {
                let done = self.kernel.map_or(0, |kernel| {
                    kernel(
                        src,
                        dst,
                        self.tables().into(),
                        destination.luminance_weights,
                        destination.peak,
                        constant_backdrop,
                    )
                });

                for (&pixel, out) in src[done..].iter().zip(&mut dst[done..]) {
                    *out = self.packed10(pixel, input);
                }
            },
        );
    }

    /// Converts one pixel to XRGB2101010, blending partial coverage over the backdrop.
    fn packed10(&self, pixel: u32, input: Input) -> u32 {
        quantize10(self.pixel(pixel, input, PartialCoverage::BlendBackdrop))
    }
}
