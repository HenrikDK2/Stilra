use super::{Frame, Sample, Write, io};

impl Frame<'_> {
    pub(super) fn write_present_mode(
        &self,
        out: &mut impl Write,
        flip: Option<&Sample>,
    ) -> io::Result<()> {
        let basis = match (
            self.fake_kms,
            self.headless_composited,
            flip.map(|event| event.name),
        ) {
            (true, _, Some(_)) => "simulated-flip",
            (_, _, Some("page-flip")) => "kms-flip",
            (_, _, Some("nested-presented")) => "host-feedback",
            (_, Some(_), _) => "headless-compose",
            _ => "unavailable",
        };

        write!(
            out,
            r#","presentation_basis":"{basis}","kms_present_mode":"#
        )?;

        if let Some(mode) = self.present_mode {
            let [_, requested, effective, fallback] = mode.args;

            let fallback = match fallback {
                1 => "\"modeset\"",
                2 => "\"async-refused\"",
                3 => "\"vrr-unavailable\"",
                _ => "null",
            };

            write!(
                out,
                concat!(
                    r#"{{"requested_async":{},"requested_vrr":{},"#,
                    r#""effective_async":{},"effective_vrr":{},"fallback":{}}}"#,
                ),
                requested & 1 != 0,
                requested & 2 != 0,
                effective & 1 != 0,
                effective & 2 != 0,
                fallback,
            )?;
        } else {
            out.write_all(b"null")?;
        }

        out.write_all(br#","kms_test_refusals":["#)?;

        for (index, sample) in self.refused_planes.iter().enumerate() {
            if index != 0 {
                out.write_all(b",")?;
            }

            let [_, plane, format, modifier] = sample.args;
            write!(
                out,
                r#"{{"suspected_plane_id":{plane},"fourcc":{format},"modifier":{modifier}}}"#
            )?;
        }

        out.write_all(b"]")
    }
}
