use crate::{Error, Image, dimensions};

const Z: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
type R<T> = Result<T, Error>;
fn take<'a>(s: &mut &'a [u8], n: usize) -> R<&'a [u8]> {
    let (a, b) = s.split_at_checked(n).ok_or("truncated JPEG")?;
    *s = b;
    Ok(a)
}
fn byte(s: &mut &[u8]) -> R<u8> {
    Ok(take(s, 1)?[0])
}
fn word(s: &mut &[u8]) -> R<usize> {
    let b = take(s, 2)?;
    Ok(usize::from(u16::from_be_bytes([b[0], b[1]])))
}
fn marker(s: &mut &[u8]) -> R<u8> {
    if byte(s)? != 255 {
        return Err("missing JPEG marker");
    }
    loop {
        let v = byte(s)?;
        if v != 255 {
            return Ok(v);
        }
    }
}

#[derive(Default)]
struct Huff {
    counts: [u8; 16],
    values: Vec<u8>,
}
struct Bits<'a> {
    s: &'a [u8],
    v: u8,
    n: u8,
}
impl Bits<'_> {
    fn bits(&mut self, n: u8) -> R<i32> {
        let mut v = 0;
        for _ in 0..n {
            if self.n == 0 {
                self.v = byte(&mut self.s)?;
                if self.v == 255 && byte(&mut self.s)? != 0 {
                    return Err("unexpected entropy marker");
                }
                self.n = 8;
            }
            self.n -= 1;
            v = v * 2 + i32::from((self.v >> self.n) & 1);
        }
        Ok(v)
    }
    fn signed(&mut self, n: u8) -> R<i32> {
        if n > 15 {
            return Err("excess JPEG magnitude");
        }
        let v = self.bits(n)?;
        Ok(if n != 0 && v < 1 << (n - 1) {
            v + 1 - (1 << n)
        } else {
            v
        })
    }
    fn symbol(&mut self, t: &Huff) -> R<u8> {
        let (mut idx, mut pos) = (0, 0usize);
        for &n in &t.counts {
            idx = idx * 2 + self.bits(1)?;
            if idx < i32::from(n) {
                return t
                    .values
                    .get(pos + idx as usize)
                    .copied()
                    .ok_or("missing Huffman code");
            }
            idx -= i32::from(n);
            pos += usize::from(n);
        }
        Err("invalid JPEG Huffman code")
    }
}
struct Component {
    id: u8,
    h: usize,
    v: usize,
    q: usize,
    stride: usize,
    cols: usize,
    rows: usize,
    blocks: Vec<[i32; 64]>,
    last: [i8; 64],
}
struct Decoder {
    comps: Vec<Component>,
    w: usize,
    h: usize,
    mx: usize,
    my: usize,
    nx: usize,
    ny: usize,
    progressive: bool,
    quant: [[u16; 64]; 4],
    huff: [Huff; 8],
    restart: usize,
    orientation: u8,
    rgb: bool,
}
fn orientation(b: &[u8]) -> Option<u8> {
    let s = b.strip_prefix(b"Exif\0\0")?;
    let le = match s.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let short = |i: usize| {
        let v = s.get(i..)?.get(..2)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(v)
        } else {
            u16::from_be_bytes(v)
        })
    };
    let long = |i: usize| {
        let v = s.get(i..)?.get(..4)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(v)
        } else {
            u32::from_be_bytes(v)
        })
    };
    if short(2)? != 42 {
        return None;
    }
    let i = usize::try_from(long(4)?).ok()?;
    for j in 0..usize::from(short(i)?) {
        let p = i.checked_add(2 + 12 * j)?;
        if short(p)? == 274 && short(p + 2)? == 3 && long(p + 4)? == 1 {
            return u8::try_from(short(p + 8)?)
                .ok()
                .filter(|v| (1..=8).contains(v));
        }
    }
    None
}
impl Decoder {
    fn frame(&mut self, mut s: &[u8]) -> R<()> {
        if !self.comps.is_empty() || byte(&mut s)? != 8 {
            return Err("unsupported JPEG frame");
        }
        self.h = word(&mut s)?;
        self.w = word(&mut s)?;
        dimensions(self.w, self.h)?;
        let n = byte(&mut s)?;
        if n != 1 && n != 3 {
            return Err("unsupported JPEG components");
        }
        for _ in 0..n {
            let id = byte(&mut s)?;
            let hv = byte(&mut s)?;
            let (h, v) = (usize::from(hv >> 4), usize::from(hv & 15));
            let q = usize::from(byte(&mut s)?);
            if !(1..=4).contains(&h)
                || !(1..=4).contains(&v)
                || q >= 4
                || self.comps.iter().any(|c| c.id == id)
            {
                return Err("invalid JPEG component");
            }
            self.mx = self.mx.max(h);
            self.my = self.my.max(v);
            self.comps.push(Component {
                id,
                h,
                v,
                q,
                stride: 0,
                cols: 0,
                rows: 0,
                blocks: Vec::new(),
                last: [-1; 64],
            });
        }
        self.nx = self.w.div_ceil(self.mx * 8);
        self.ny = self.h.div_ceil(self.my * 8);
        let mut total = 0;
        for c in &mut self.comps {
            c.stride = self.nx * c.h;
            c.cols = (self.w * c.h).div_ceil(self.mx * 8);
            c.rows = (self.h * c.v).div_ceil(self.my * 8);
            let count = c.stride * self.ny * c.v;
            total += count;
            if total > 2_097_152 {
                return Err("JPEG coefficient storage limit");
            }
            c.blocks.resize(count, [0; 64]);
        }
        Ok(())
    }
    fn scan(&mut self, mut s: &[u8], source: &mut &[u8]) -> R<()> {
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
                        let b = &mut c.blocks[(m / cols * h + y) * c.stride + m % cols * w + x];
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
                    }
                }
            }
        }
        *source = bits.s;
        Ok(())
    }
    fn finish(mut self) -> R<Image> {
        if self.comps.is_empty() {
            return Err("missing JPEG frame");
        }
        let matrix: [[f64; 8]; 8] = std::array::from_fn(|x| {
            std::array::from_fn(|u| {
                let norm = if u == 0 {
                    std::f64::consts::FRAC_1_SQRT_2
                } else {
                    1.
                };
                0.5 * norm * ((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI / 16.).cos()
            })
        });
        for c in &mut self.comps {
            if c.last[0] < 0 || self.quant[c.q].contains(&0) {
                return Err("missing JPEG component data");
            }
            for block in &mut c.blocks {
                let mut temp = [[0.; 8]; 8];
                for (v, row) in temp.iter_mut().enumerate() {
                    for (x, m) in matrix.iter().enumerate() {
                        row[x] = m
                            .iter()
                            .enumerate()
                            .map(|(u, &f)| {
                                f * f64::from(block[v * 8 + u])
                                    * f64::from(self.quant[c.q][v * 8 + u])
                            })
                            .sum();
                    }
                }
                for (y, m) in matrix.iter().enumerate() {
                    for x in 0..8 {
                        let val: f64 = m.iter().enumerate().map(|(v, f)| f * temp[v][x]).sum();
                        block[y * 8 + x] = (128. + val).round().clamp(0., 255.) as i32;
                    }
                }
            }
        }
        let (w, h) = (self.w, self.h);
        let mut pixels = vec![0; w * h];
        let rotated = self.orientation >= 5;
        let width = if rotated { h } else { w };
        for y in 0..h {
            for x in 0..w {
                let at = |i: usize| {
                    let c = &self.comps[i];
                    let u = x * c.h / self.mx;
                    let v = y * c.v / self.my;
                    c.blocks[v / 8 * c.stride + u / 8][v % 8 * 8 + u % 8]
                };
                let l = at(0);
                let (r, g, b) = if self.comps.len() == 1 {
                    (l, l, l)
                } else if self.rgb {
                    (l, at(1), at(2))
                } else {
                    let (u, v) = (at(1) - 128, at(2) - 128);
                    (
                        l + ((91881 * v + 32768) >> 16),
                        l - ((22554 * u + 46802 * v + 32768) >> 16),
                        l + ((116130 * u + 32768) >> 16),
                    )
                };
                let (dx, dy) = match self.orientation {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (h - 1 - y, x),
                    7 => (h - 1 - y, w - 1 - x),
                    8 => (y, w - 1 - x),
                    _ => (x, y),
                };
                pixels[dy * width + dx] = 0xff000000
                    | ((r.clamp(0, 255) as u32) << 16)
                    | ((g.clamp(0, 255) as u32) << 8)
                    | b.clamp(0, 255) as u32;
            }
        }
        Ok(Image {
            width,
            height: if rotated { w } else { h },
            pixels,
        })
    }
}

#[allow(clippy::too_many_arguments)]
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

pub fn decode(mut s: &[u8]) -> R<Image> {
    if marker(&mut s)? != 0xd8 {
        return Err("missing JPEG SOI");
    }
    let mut d = Decoder {
        w: 0,
        h: 0,
        mx: 0,
        my: 0,
        nx: 0,
        ny: 0,
        progressive: false,
        quant: [[0; 64]; 4],
        huff: Default::default(),
        restart: 0,
        orientation: 1,
        rgb: false,
        comps: vec![],
    };
    loop {
        let tag = marker(&mut s)?;
        if tag == 0xd9 {
            return d.finish();
        }
        let n = word(&mut s)?.checked_sub(2).ok_or("short JPEG segment")?;
        let mut b = take(&mut s, n)?;
        match tag {
            0xc0 | 0xc2 => {
                d.progressive = tag == 0xc2;
                d.frame(b)?;
            }
            0xda => d.scan(b, &mut s)?,
            0xdb => {
                while !b.is_empty() {
                    let spec = byte(&mut b)?;
                    let q = d
                        .quant
                        .get_mut(usize::from(spec & 15))
                        .ok_or("invalid quantization table")?;
                    for z in Z {
                        q[z] = match spec >> 4 {
                            0 => u16::from(byte(&mut b)?),
                            1 => word(&mut b)? as u16,
                            _ => return Err("invalid DQT precision"),
                        };
                    }
                }
            }
            0xc4 => {
                while !b.is_empty() {
                    let spec = byte(&mut b)?;
                    if spec >> 4 > 1 || spec & 15 > 3 {
                        return Err("invalid Huffman selector");
                    }
                    let t = &mut d.huff[usize::from((spec >> 4) * 4 + (spec & 15))];
                    t.counts.copy_from_slice(take(&mut b, 16)?);
                    let mut free = 1;
                    for &count in &t.counts {
                        free = 2 * free - i32::from(count);
                        if free <= 0 {
                            return Err("invalid Huffman lengths");
                        }
                    }
                    let n = t.counts.iter().map(|&v| usize::from(v)).sum();
                    if n > 256 {
                        return Err("excess Huffman symbols");
                    }
                    t.values = take(&mut b, n)?.to_vec();
                }
            }
            0xdd => d.restart = word(&mut b)?,
            0xe1 => {
                if let Some(v) = orientation(b) {
                    d.orientation = v;
                }
            }
            0xee if b.starts_with(b"Adobe") => d.rgb = b.get(11) == Some(&0),
            0xe0..=0xef | 0xfe => (),
            _ => return Err("unsupported JPEG marker"),
        }
    }
}
