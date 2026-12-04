mod pixels;
mod scan;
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
    samples: Vec<[u8; 64]>,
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
    matrix: [[f64; 8]; 8],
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
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: JPEG symbols"
    )]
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
                samples: Vec::new(),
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
            if self.progressive {
                c.blocks.resize(count, [0; 64]);
            } else {
                c.samples.resize(count, [0; 64]);
            }
        }
        Ok(())
    }
}
#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: JPEG symbols"
)]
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
        matrix: pixels::matrix(),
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
