use super::*;

impl Decoder {
    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    pub(super) fn scan(&mut self, mut s: &[u8], source: &mut &[u8]) -> R<()> {
        let n = usize::from(byte(&mut s)?);
        if n == 0 || n > self.comps.len() {
            return Err("invalid JPEG scan");
        }
        let mut parts = Vec::new();
        for _ in 0..n {
            let id = byte(&mut s)?;
            let i = self
                .comps
                .iter()
                .position(|c| c.id == id)
                .ok_or("unknown scan component")?;
            let tables = byte(&mut s)?;
            let (dc, ac) = (usize::from(tables >> 4), usize::from(tables & 15));
            if dc >= 4 || ac >= 4 || parts.iter().any(|&(j, _, _)| i == j) {
                return Err("invalid scan selectors");
            }
            parts.push((i, dc, 4 + ac));
        }
        let start = usize::from(byte(&mut s)?);
        let end = usize::from(byte(&mut s)?);
        let approx = byte(&mut s)?;
        let (hi, lo) = (approx >> 4, approx & 15);
        if start > end
            || end >= 64
            || hi > 13
            || lo > 13
            || if self.progressive {
                (start == 0 && end != 0) || (start != 0 && n != 1) || (hi != 0 && hi != lo + 1)
            } else {
                start != 0 || end != 63 || approx != 0
            }
        {
            return Err("unsupported JPEG scan parameters");
        }
        for &(i, _, _) in &parts {
            if !self.progressive && self.quant[self.comps[i].q].contains(&0) {
                return Err("missing JPEG quantization table");
            }
            for bit in &mut self.comps[i].last[start..=end] {
                if *bit != if hi == 0 { -1 } else { hi as i8 } {
                    return Err("invalid JPEG scan order");
                }
                *bit = lo as i8;
            }
        }
        let mut bits = Bits {
            s: source,
            v: 0,
            n: 0,
        };
        let mut predictors = [0i32; 3];
        let mut eob = 0;
        let mut restart = 0;
        let (cols, rows) = if n == 1 {
            let c = &self.comps[parts[0].0];
            (c.cols, c.rows)
        } else {
            (self.nx, self.ny)
        };
        for m in 0..cols * rows {
            if m != 0 && self.restart != 0 && m % self.restart == 0 {
                bits.n = 0;
                if marker(&mut bits.s)? != 0xd0 + restart {
                    return Err("missing JPEG restart");
                }
                restart = (restart + 1) % 8;
                predictors.fill(0);
                eob = 0;
            }
            for &(i, dc, ac) in &parts {
                let c = &mut self.comps[i];
                let (w, h) = if n == 1 { (1, 1) } else { (c.h, c.v) };
                for y in 0..h {
                    for x in 0..w {
                        let index = (m / cols * h + y) * c.stride + m % cols * w + x;
                        let mut local = [0; 64];
                        let b = if self.progressive {
                            &mut c.blocks[index]
                        } else {
                            &mut local
                        };
                        if start == 0 {
                            if hi == 0 {
                                let sym = bits.symbol(&self.huff[dc])?;
                                if sym > 11 {
                                    return Err("invalid DC magnitude");
                                }
                                predictors[i] = predictors[i]
                                    .checked_add(bits.signed(sym)?)
                                    .filter(|v| v.unsigned_abs() <= 32767)
                                    .ok_or("invalid DC prediction")?;
                                b[0] = predictors[i] << lo;
                            } else {
                                b[0] |= bits.bits(1)? << lo;
                            }
                        }
                        if end != 0 {
                            ac_block(
                                &mut bits,
                                &self.huff[ac],
                                b,
                                start.max(1)..=end,
                                lo,
                                hi != 0,
                                &mut eob,
                                self.progressive,
                            )?;
                        }
                        if !self.progressive {
                            c.samples[index] = pixels::idct(b, &self.quant[c.q], &self.matrix);
                        }
                    }
                }
            }
        }
        *source = bits.s;
        Ok(())
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "quality backlog: group decoder parameters"
)]
fn ac_block(
    bits: &mut Bits<'_>,
    tree: &Huff,
    b: &mut [i32; 64],
    range: std::ops::RangeInclusive<usize>,
    lo: u8,
    refine: bool,
    eob: &mut u32,
    progressive: bool,
) -> R<()> {
    let mut k = *range.start();
    let end = *range.end();
    let delta = 1 << lo;
    let correct = |bits: &mut Bits<'_>, v: &mut i32| -> R<()> {
        if refine && bits.bits(1)? != 0 && *v & delta == 0 {
            *v += if *v < 0 { -delta } else { delta };
        }
        Ok(())
    };
    while k <= end && *eob == 0 {
        let sym = bits.symbol(tree)?;
        let mut zeros = sym >> 4;
        let mag = sym & 15;
        if mag == 0 && zeros != 15 {
            if !progressive && zeros != 0 {
                return Err("invalid baseline EOB");
            }
            *eob = (1 << zeros) + bits.bits(zeros)? as u32;
            break;
        }
        let value = if mag == 0 {
            0
        } else if refine {
            if mag != 1 {
                return Err("invalid refinement");
            }
            if bits.bits(1)? != 0 { delta } else { -delta }
        } else {
            bits.signed(mag)? << lo
        };
        while k <= end {
            let v = &mut b[Z[k]];
            if *v != 0 {
                correct(bits, v)?;
            } else if zeros != 0 {
                zeros -= 1;
            } else {
                break;
            }
            k += 1;
        }
        if k > end {
            return Err("AC run exceeds block");
        }
        b[Z[k]] = value;
        k += 1;
    }
    if *eob != 0 {
        if refine {
            for &z in &Z[k..=end] {
                if b[z] != 0 {
                    correct(bits, &mut b[z])?;
                }
            }
        }
        *eob -= 1;
    }
    Ok(())
}
