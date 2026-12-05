use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};

pub fn dump(path: &Path, s: &mut crate::state::State) -> io::Result<()> {
    let tmp = path.with_added_extension("tmp");
    let mut out = BufWriter::new(File::create(&tmp)?);
    let (w, h) = (s.w, s.h);

    if let Some(frame) = s.presented.clone() {
        let ten_bit = frame.ten_bit();
        let mut row = vec![0; w as usize * 4];
        writeln!(out, "P6\n{w} {h}\n{}", if ten_bit { 1023 } else { 255 })?;

        // A GPU dma-buf on a KMS plane has no CPU view; the dump copies it on the GPU.
        let gpu = frame
            .is_gpu()
            .then(|| s.read_lease(frame.buffer()).unwrap_or_default());
        let source = frame.source();
        let mut readable = true;

        for y in 0..h as usize {
            let width = row.len();

            if let Some(pixels) = &gpu {
                match pixels.get(y * width..(y + 1) * width) {
                    Some(copied) => row.copy_from_slice(copied),
                    None => row.fill(0),
                }
            } else if let Some(b) = &source
                && readable
                && !b.copy_rows((0, y), &mut row, width, width, 1)
            {
                frame.fault();
                readable = false;
                row.fill(0);
            }

            for p in row.as_chunks::<4>().0 {
                if ten_bit {
                    let word = u32::from_ne_bytes(*p);

                    for shift in [20, 10, 0] {
                        out.write_all(&(((word >> shift) & 1023) as u16).to_be_bytes())?;
                    }
                } else {
                    out.write_all(&[p[2], p[1], p[0]])?;
                }
            }
        }
    } else if s.output_color.is_some() {
        write!(out, "P6\n{w} {h}\n1023\n")?;

        // The Vulkan renderer keeps its PQ frame on the GPU.
        if let Some(bytes) = s.dump_gpu()? {
            let words = bytes.as_chunks::<4>().0.iter();
            write_codes(&mut out, words.map(|word| u32::from_le_bytes(*word)))?;
        } else if s.mixed_hdr() {
            write_mixed(&mut out, s)?;
        } else if let Some(color) = &s.output_color {
            if s.veil_active() {
                let mut pixels: Vec<_> = (&color.pixels).into_iter().copied().collect();

                for (area, alpha) in s.veil_areas(s.bounds()) {
                    for y in area.y..area.y + area.h {
                        let start = (y * w + area.x) as usize;
                        crate::state::idle::shade_xr30(
                            &mut pixels[start..start + area.w as usize],
                            alpha,
                        );
                    }
                }

                write_codes(&mut out, pixels.into_iter())?;
            } else {
                write_codes(&mut out, (&color.pixels).into_iter().copied())?;
            }
        }
    } else {
        write!(out, "P6\n{w} {h}\n255\n")?;
        let displayed = s.dump_gpu()?.or_else(|| shaded_dump(s));
        let pixels = displayed.as_deref().unwrap_or(s.shown_frame());

        for p in pixels.as_chunks::<4>().0 {
            out.write_all(&[p[2], p[1], p[0]])?
        }
    }

    out.flush()?;

    std::fs::rename(tmp, path)
}

fn shaded_dump(state: &crate::state::State) -> Option<Vec<u8>> {
    if !state.veil_active() {
        return None;
    }

    let mut pixels = state.shown_frame().to_vec();

    for (area, alpha) in state.veil_areas(state.bounds()) {
        for y in area.y..area.y + area.h {
            let start = ((y * state.w + area.x) * 4) as usize;
            crate::state::idle::shade_rgb(&mut pixels[start..start + area.w as usize * 4], alpha);
        }
    }

    Some(pixels)
}

/// A mixed dump uses ten bits per channel. SDR codes keep their transfer
/// function and are scaled to the PPM range.
fn write_mixed(out: &mut impl Write, state: &crate::state::State) -> io::Result<()> {
    let pq = state.output_color.as_ref().unwrap();
    let mut outputs: Vec<_> = state.outputs.iter().collect();
    outputs.sort_by_key(|output| output.canvas.x);
    let shaded_sdr = shaded_dump(state);
    let sdr = shaded_sdr.as_deref().unwrap_or_else(|| state.shown_frame());
    let veils: Vec<_> = outputs
        .iter()
        .map(|output| {
            state
                .veil_areas(output.canvas)
                .next()
                .map_or(0, |(_, alpha)| alpha)
        })
        .collect();
    let mut pq_row = Vec::new();

    for y in 0..state.h {
        for (output, alpha) in outputs.iter().zip(veils.iter().copied()) {
            let area = output.canvas;
            let start = (y * state.w + area.x) as usize;
            let end = start + area.w as usize;

            if y >= area.h {
                write_codes(out, std::iter::repeat_n(0, area.w as usize))?;
            } else if output.hdr && alpha == 0 {
                write_codes(out, pq.pixels[start..end].iter().copied())?;
            } else if output.hdr {
                pq_row.clear();
                pq_row.extend_from_slice(&pq.pixels[start..end]);
                crate::state::idle::shade_xr30(&mut pq_row, alpha);
                write_codes(out, pq_row.iter().copied())?;
            } else {
                for pixel in sdr[start * 4..end * 4].as_chunks::<4>().0 {
                    for code in [pixel[2], pixel[1], pixel[0]] {
                        let sample = (u16::from(code) * 4) + (u16::from(code) >> 6);
                        out.write_all(&sample.to_be_bytes())?;
                    }
                }
            }
        }
    }

    Ok(())
}

/// Writes XRGB2101010 words as big-endian 16-bit PPM samples.
fn write_codes(out: &mut impl Write, words: impl Iterator<Item = u32>) -> io::Result<()> {
    for pixel in words {
        for shift in [20, 10, 0] {
            out.write_all(&(((pixel >> shift) & 1023) as u16).to_be_bytes())?;
        }
    }

    Ok(())
}

pub fn arm_callbacks(
    timer: &stilra_sys::event::Timer,
    tick: &mut u64,
    period: u64,
    pending: bool,
) -> io::Result<()> {
    if pending != (*tick != 0) {
        *tick = if pending {
            let now = stilra_sys::time::monotonic_ns();
            now + period - now % period
        } else {
            0
        };
        timer.set_at(*tick)?;
    }

    Ok(())
}

pub fn compose(s: &mut crate::state::State, measure: bool) {
    let start = measure.then(stilra_sys::time::monotonic_ns);

    if measure {
        s.backdrop.build_ns = 0;
    }

    s.prepare_present();
    s.scan_out_fake();
    let changed = s.compose();
    s.dma_release.submit();
    s.finish_dma_release();

    if let Some(start) = start {
        let elapsed = stilra_sys::time::monotonic_ns() - start;

        if s.backdrop.build_ns > 0 {
            s.trace.push(crate::trace::Event::Number(
                "blur-bytes",
                s.backdrop.bytes() as u64,
            ));
            s.trace
                .push(crate::trace::Event::Number("blur-ns", s.backdrop.build_ns));
        }

        s.trace.push(crate::trace::Event::Number(
            if changed {
                "compose-ns"
            } else {
                "compose-idle-ns"
            },
            elapsed,
        ));
    }

    if changed {
        s.seq += 1;
        s.trace.push(crate::trace::Event::Number("frame", s.seq));
    }
}

pub struct Events {
    clock: Option<super::kms::fake_clock::Clock>,
    timer: stilra_sys::event::Timer,
    tick: u64,
    period: u64,
    dump: Option<std::path::PathBuf>,
    requested: bool,
    /// `WM_TEST_ANIMATION_FRAMES`: directory that receives every completed frame.
    record: Option<std::path::PathBuf>,
    recorded: u64,
}

impl Events {
    pub fn new(
        poll: &stilra_sys::event::Poll,
        refresh: u32,
        dump: Option<std::path::PathBuf>,
        mut clock: Option<super::kms::fake_clock::Clock>,
    ) -> io::Result<Self> {
        use std::os::fd::AsFd;
        let timer = stilra_sys::event::Timer::new()?;
        poll.watch(timer.as_fd(), 5)?;

        if let Some(clock) = &mut clock {
            clock.watch(poll)?;
        }

        Ok(Self {
            clock,
            timer,
            tick: 0,
            period: 1_000_000_000 / u64::from(refresh),
            dump,
            requested: false,
            record: std::env::var_os("WM_TEST_ANIMATION_FRAMES").map(Into::into),
            recorded: 0,
        })
    }

    pub fn tick(&mut self, state: &mut crate::State, refresh: u32) -> io::Result<()> {
        self.timer.consume()?;

        if let Some(clock) = &mut self.clock {
            return clock.tick(state, &self.timer);
        }

        state
            .trace
            .push(crate::trace::Event::Number("callback-tick", self.tick));
        self.tick = 0;
        state.headless_tick(refresh);

        Ok(())
    }

    pub(crate) fn fake_event(
        &mut self,
        token: u64,
        poll: &stilra_sys::event::Poll,
        state: &mut crate::State,
    ) -> io::Result<()> {
        let clock = self
            .clock
            .as_mut()
            .expect("poll token requires fake KMS clock");
        match token {
            super::kms::fake_clock::NODES => clock.nodes(poll, state, &self.timer),
            super::kms::fake_clock::POINTER => clock.pointer(state),
            _ => unreachable!(),
        }
    }

    pub(crate) fn draw(
        &mut self,
        state: &mut crate::State,
        poll: &stilra_sys::event::Poll,
        measure: bool,
    ) -> io::Result<()> {
        if let Some(clock) = &mut self.clock {
            clock.draw(state, &self.timer)?;
        } else {
            state.headless_compose(poll, measure)?;
            self.arm(state)?;
        }

        Ok(())
    }

    pub fn arm(&mut self, state: &crate::State) -> io::Result<()> {
        arm_callbacks(
            &self.timer,
            &mut self.tick,
            self.period,
            state.needs_headless_tick(),
        )
    }

    pub fn request_dump(&mut self) {
        self.requested = self.dump.is_some();
    }

    /// Writes a requested dump once the frame is complete and animations rest.
    pub fn finish_dump(&mut self, state: &mut crate::State) -> io::Result<()> {
        if let Some(directory) = &self.record
            && state.seq != self.recorded
        {
            self.recorded = state.seq;
            dump(&directory.join(format!("{:05}.ppm", state.seq)), state)?;
        }

        if self.requested
            && !state.anim.active()
            && !state.night.fading()
            && !state.idle.veil.fading()
            && !state.gpu_busy()
            && !state.lease_import_pending()
            && !self
                .clock
                .as_ref()
                .is_some_and(super::kms::fake_clock::Clock::frame_pending)
            && (state.gpu.is_none() || state.dirty.is_empty())
        {
            if let Some(path) = &self.dump {
                dump(path, state)?;
            }

            self.requested = false;
        }

        Ok(())
    }
}
