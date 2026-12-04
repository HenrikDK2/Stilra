use crate::{state::State, trace::Event};
use wm_color::{ColorDescription, Primaries, SdrPqRows, Transfer, Transform};

pub(crate) struct OutputColor {
    white: u16,
    rows: SdrPqRows,
    scratch: Vec<u32>,
    pub(crate) pixels: Vec<u32>,
}

fn kernel(white: u16) -> SdrPqRows {
    let mut src = ColorDescription::default();
    src.luminance.reference_white = f32::from(white);
    src.luminance.max = f32::from(white);
    let mut dst = ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        ..src
    };
    dst.luminance.max = 10000.;
    Transform::new(&src, &dst, Default::default())
        .sdr_pq_rows()
        .expect("SDR fits the BT.2020 PQ output")
}

pub(crate) fn start(s: &mut State, enabled: bool, white: Option<u16>) {
    if enabled {
        let white = white.unwrap_or(203);
        s.output_color = Some(Box::new(OutputColor {
            white,
            rows: kernel(white),
            scratch: vec![0; s.w as usize],
            pixels: vec![0; s.frame.len() / 4],
        }));
        s.trace.push(Event::OutputColor(white));
        s.dirty.add(s.bounds());
    }
}

pub(crate) fn reload(s: &mut State, white: Option<u16>) {
    let white = white.unwrap_or(203);
    if let Some(output) = &mut s.output_color
        && output.white != white
    {
        output.rows = kernel(white);
        output.white = white;
        s.dirty.add(s.bounds());
        s.trace.push(Event::OutputColor(white));
    }
}

impl OutputColor {
    fn span(&mut self, frame: &[u8], start: usize, len: usize) {
        let input = &mut self.scratch[..len];
        for (word, bytes) in input
            .iter_mut()
            .zip(frame[start * 4..(start + len) * 4].as_chunks::<4>().0)
        {
            *word = u32::from_le_bytes(*bytes);
        }
        self.rows
            .xrgb2101010(input, &mut self.pixels[start..start + len]);
    }
}

pub(crate) fn convert(s: &mut State) {
    let Some(output) = &mut s.output_color else {
        return;
    };
    let mut pixels = 0;
    for r in s.dirty.iter() {
        for y in r.y..r.y + r.h {
            output.span(
                &s.frame,
                y as usize * s.w as usize + r.x as usize,
                r.w as usize,
            );
            pixels += r.w as u64;
        }
    }
    if pixels > 0 {
        s.trace.push(Event::Number("output-color-pixels", pixels));
    }
}
