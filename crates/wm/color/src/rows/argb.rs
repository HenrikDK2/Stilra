use super::{
    ALPHA_SHIFT_8, HdrKernel, HdrLookupTables, HdrOverKernel, Input, PartialCoverage, Rows,
    SHIFTS_8, convert_spans, quantize10,
};

impl Rows {
    /// Preserve surface coverage in a premultiplied 8-bit destination image.
    pub fn argb8888(&self, src: &[u32], dst: &mut [u32], alpha: bool) {
        assert_eq!(src.len(), dst.len());
        let convert = |pixel: u32| self.argb8888_pixel(pixel, alpha);
        convert_spans(src, dst, convert, |src, dst| {
            for (&pixel, out) in src.iter().zip(dst) {
                *out = convert(pixel);
            }
        });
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
