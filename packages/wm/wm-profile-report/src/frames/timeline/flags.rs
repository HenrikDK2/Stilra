use super::{Frame, Sample, Write, end, io};

/// Whether the frame ran at a variable refresh rate, missed its vblank or showed stale content.
#[derive(Clone, Copy)]
pub(super) struct Verdict {
    pub variable: bool,
    pub missed: bool,
    pub stale: bool,
}

impl Frame<'_> {
    pub(super) fn write_flags(
        &self,
        out: &mut impl Write,
        verdict: Verdict,
        causes: &[&str],
        source: Option<&str>,
    ) -> io::Result<()> {
        let cursor = match self.planes.map(|event| (event.args[2], event.args[3])) {
            Some((1, _)) => "\"composited\"",
            Some((_, 1)) => "\"plane\"",
            _ => "null",
        };

        let Verdict {
            variable,
            missed,
            stale,
        } = verdict;
        write!(
            out,
            ",\"vrr\":{variable},\"direct_scanout\":{},\"cursor\":{cursor}",
            self.direct.is_some()
        )?;
        write!(
            out,
            ",\"missed_vblank\":{missed},\"stale_content\":{stale},\"primary_cause\":"
        )?;

        if let Some((primary, contributing)) = causes.split_first() {
            write!(
                out,
                "\"{primary}\",\"contributing_causes\":{contributing:?}"
            )?;
        } else {
            out.write_all(br#"null,"contributing_causes":[]"#)?;
        }

        let grant = match self.planes.map(|event| event.args[1]) {
            Some(1) => "\"rtkit-round-robin\"",
            Some(2) => "\"rtkit-high\"",
            Some(3) => "\"nice\"",
            Some(4) => "\"unchanged\"",
            _ => "null",
        };

        let gpu_done_source =
            source.map_or_else(|| "null".to_owned(), |name| format!("\"{name}\""));

        write!(out, ",\"wm_latency_grant\":{grant}")?;
        write!(
            out,
            ",\"gpu_done_source\":{gpu_done_source},\"cursor_only\":{}",
            self.cursor_only
        )
    }
}

pub(super) fn write_atomic(out: &mut impl Write, attempts: &[&Sample]) -> io::Result<()> {
    out.write_all(br#","kms_atomic":["#)?;

    for (index, event) in attempts.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        let status = match event.args[1] {
            0 => "ok",
            1 => "EBUSY",
            _ => "rejected",
        };

        write!(
            out,
            r#"{{"start_ns":{},"end_ns":{},"result":"{status}","test_only":{}}}"#,
            event.timestamp_ns,
            end(event),
            event.args[2] != 0
        )?;
    }

    out.write_all(b"]")
}
