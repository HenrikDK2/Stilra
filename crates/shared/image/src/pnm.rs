use crate::{Error, Image, dimensions};

fn token<'a>(input: &mut &'a [u8]) -> Result<&'a [u8], Error> {
    loop {
        *input = input.trim_ascii_start();
        if input.first() != Some(&b'#') {
            break;
        }
        let n = input
            .iter()
            .position(|&b| b == b'\n' || b == b'\r')
            .ok_or("unterminated comment")?;
        *input = &input[n..];
    }
    let n = input
        .iter()
        .position(|b| b.is_ascii_whitespace() || *b == b'#')
        .unwrap_or(input.len());
    if n == 0 {
        return Err("missing PNM token");
    }
    let (v, rest) = input.split_at(n);
    *input = rest;
    Ok(v)
}

fn number(input: &mut &[u8]) -> Result<usize, Error> {
    std::str::from_utf8(token(input)?)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or("invalid PNM number")
}

pub fn decode(mut input: &[u8]) -> Result<Image, Error> {
    let (gray, binary) = match token(&mut input)? {
        b"P2" => (true, false),
        b"P3" => (false, false),
        b"P5" => (true, true),
        b"P6" => (false, true),
        _ => return Err("unsupported image format"),
    };
    let width = number(&mut input)?;
    let height = number(&mut input)?;
    let n = dimensions(width, height)?;
    let max = number(&mut input)?;
    if !(1..=65535).contains(&max) {
        return Err("invalid PNM maximum");
    }
    if binary {
        if !input.first().is_some_and(u8::is_ascii_whitespace) {
            return Err("missing PNM separator");
        }
        input = if input.starts_with(b"\r\n") {
            &input[2..]
        } else {
            &input[1..]
        };
        let bytes = n * (if gray { 1 } else { 3 }) * (if max > 255 { 2 } else { 1 });
        if input.len() < bytes {
            return Err("short PNM raster");
        }
    }
    let mut sample = || {
        let value = if !binary {
            number(&mut input)?
        } else if max > 255 {
            let v = u16::from_be_bytes([input[0], input[1]]);
            input = &input[2..];
            usize::from(v)
        } else {
            let v = input[0];
            input = &input[1..];
            usize::from(v)
        };
        if value > max {
            return Err("PNM sample exceeds maximum");
        }
        Ok(((value * 255 + max / 2) / max) as u32)
    };
    let mut pixels = Vec::new();
    for _ in 0..n {
        let r = sample()?;
        let (g, b) = if gray { (r, r) } else { (sample()?, sample()?) };
        pixels.push(0xff000000 | (r << 16) | (g << 8) | b);
    }
    Ok(Image {
        width,
        height,
        pixels,
    })
}
