use stilra_color::{ColorDescription, Options, Rows, Transform};

pub(super) struct Output {
    dst: ColorDescription,
    ten: bool,
    options: Options,
    rows: Rows,
}

impl Output {
    pub(super) fn get(
        cache: &mut Option<Self>,
        src: ColorDescription,
        dst: ColorDescription,
        ten: bool,
        options: Options,
    ) -> &Rows {
        if cache
            .as_ref()
            .is_none_or(|o| o.dst != dst || o.ten != ten || o.options != options)
        {
            let t = Transform::from_surface(&src, &dst, options);
            let rows = (if ten { t.rows10() } else { t.rows() }).with_kernels(
                stilra_sys_pixels::color_hdr::hdr,
                stilra_sys_pixels::color_hdr::hdr_over,
            );
            *cache = Some(Self {
                dst,
                ten,
                options,
                rows,
            });
        }

        &cache.as_ref().unwrap().rows
    }
}
