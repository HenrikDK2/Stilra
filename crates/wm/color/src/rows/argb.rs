use super::{HdrKernel, HdrOverKernel, HdrTables, Input, Rows, convert_spans, pack};

impl Rows {
    /// Preserve surface coverage in a premultiplied 8-bit destination image.
    pub fn argb8888(&self, src: &[u32], dst: &mut [u32], alpha: bool) {
        assert_eq!(src.len(), dst.len());
        let convert = |p: u32| {
            let (input, a) = if alpha {
                let a = if self.decode.len() == 1024 {
                    (p >> 30) * 85
                } else {
                    p >> 24
                };
                (Input::ArgbOver([0.; 3]), a)
            } else {
                (Input::Xrgb, 255)
            };
            let [r, g, b] = self
                .pixel(p, input, true)
                .map(|v| (v * a as f32).round() as u32);
            a << 24 | r << 16 | g << 8 | b
        };
        convert_spans(src, dst, convert, |src, dst| {
            for (&p, d) in src.iter().zip(dst) {
                *d = convert(p);
            }
        });
    }

    fn tables(&self) -> HdrTables<'_> {
        (
            &self.decode,
            &self.straight_decode,
            self.tone.as_ref().map_or(&[], |t| t.values.as_slice()),
            &self.encode.values,
        )
    }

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
        let done = self.over_kernel.map_or(0, |f| {
            f(
                src,
                dst,
                self.tables(),
                self.t.dst.y,
                self.t.dst.peak,
                &self.backdrop,
                backdrop,
            )
        });
        for i in done..dst.len() {
            let background = backdrop.unwrap_or(dst)[i];
            let input = Input::ArgbOver(self.backdrop(background));
            dst[i] = pack(
                self.pixel(src[i], input, false)
                    .map(|v| (v * 1023.).round() as u32),
            );
        }
    }

    pub fn xrgb2101010(&self, src: &[u32], dst: &mut [u32], input: Input) {
        assert_eq!(src.len(), dst.len());
        convert_spans(
            src,
            dst,
            |p| {
                pack(
                    self.pixel(p, input, false)
                        .map(|v| (v * 1023.).round() as u32),
                )
            },
            |src, dst| {
                let done = match self.kernel {
                    Some(f) => f(
                        src,
                        dst,
                        self.tables(),
                        self.t.dst.y,
                        self.t.dst.peak,
                        match input {
                            Input::Xrgb => None,
                            Input::ArgbOver(back) => Some(back),
                        },
                    ),
                    _ => 0,
                };
                for (&p, d) in src[done..].iter().zip(&mut dst[done..]) {
                    *d = pack(
                        self.pixel(p, input, false)
                            .map(|v| (v * 1023.).round() as u32),
                    );
                }
            },
        );
    }
}
