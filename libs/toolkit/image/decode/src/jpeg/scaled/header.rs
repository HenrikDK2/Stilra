//! Tables, frame and the single scan of a baseline JPEG, up to its entropy-coded data.

use super::entropy::Table;
use crate::Error;
use crate::jpeg::bits::{byte, marker, take, word};
use crate::jpeg::{EOI, SOF0, SOS};

/// Extended sequential DCT, Huffman coded: decoded like baseline when 8-bit.
const SOF1: u8 = 0xc1;
const DHT: u8 = 0xc4;
const DQT: u8 = 0xdb;
const DRI: u8 = 0xdd;
/// Adobe segment: its colour transform flag changes the meaning of the components.
const APP14: u8 = 0xee;
/// Table slots per kind (B.2.4.1, B.2.4.2).
const SLOTS: usize = 4;

pub(super) struct Component {
    id: u8,
    pub(super) horizontal: usize,
    pub(super) vertical: usize,
    pub(super) quant: usize,
    dc: usize,
    ac: usize,
}

pub(super) struct Header<'a> {
    pub(super) width: usize,
    pub(super) height: usize,
    /// In frame order, which the scan must share.
    pub(super) components: Vec<Component>,
    /// Quantisation steps in zigzag order.
    pub(super) quant: [[u16; 64]; SLOTS],
    dc: [Option<Table>; SLOTS],
    ac: [Option<Table>; SLOTS],
    /// MCUs per restart interval; 0 for none.
    pub(super) restart: usize,
    /// Entropy-coded data and everything after it.
    pub(super) scan: &'a [u8],
}

impl Header<'_> {
    pub(super) fn max_sampling(&self) -> (usize, usize) {
        let h = self
            .components
            .iter()
            .map(|c| c.horizontal)
            .max()
            .unwrap_or(1);
        let v = self
            .components
            .iter()
            .map(|c| c.vertical)
            .max()
            .unwrap_or(1);
        (h, v)
    }

    pub(super) fn dc(&self, component: &Component) -> Result<&Table, Error> {
        self.dc[component.dc]
            .as_ref()
            .ok_or("missing JPEG Huffman table")
    }

    pub(super) fn ac(&self, component: &Component) -> Result<&Table, Error> {
        self.ac[component.ac]
            .as_ref()
            .ok_or("missing JPEG Huffman table")
    }
}

/// Reads segments up to the first scan. Anything outside 8-bit single-scan Huffman
/// sequential JPEG with 1 or 3 components is an error.
pub(super) fn parse(source: &[u8]) -> Result<Header<'_>, Error> {
    let mut input = source
        .strip_prefix(crate::JPEG_SOI)
        .ok_or("missing JPEG signature")?;
    let mut header = Header {
        width: 0,
        height: 0,
        components: Vec::new(),
        quant: [[0; 64]; SLOTS],
        dc: [None, None, None, None],
        ac: [None, None, None, None],
        restart: 0,
        scan: &[],
    };

    loop {
        let code = marker(&mut input)?;

        if code == EOI {
            return Err("missing JPEG scan");
        }

        let length = word(&mut input)?
            .checked_sub(2)
            .ok_or("invalid JPEG segment")?;
        let mut segment = take(&mut input, length)?;

        match code {
            DQT => quant(&mut header, &mut segment)?,
            DHT => huffman(&mut header, &mut segment)?,
            DRI => header.restart = word(&mut segment)?,
            SOF0 | SOF1 => frame(&mut header, &mut segment)?,
            SOS => {
                scan(&mut header, &mut segment)?;
                header.scan = input;
                return Ok(header);
            }
            APP14 if segment.starts_with(b"Adobe") => return Err("Adobe JPEG"),
            // Every other frame type: progressive, lossless, arithmetic, hierarchical.
            0xc2..=0xcf if !matches!(code, 0xc4 | 0xc8 | 0xcc) => {
                return Err("unsupported JPEG process");
            }
            _ => {}
        }
    }
}

fn quant(header: &mut Header, segment: &mut &[u8]) -> Result<(), Error> {
    while !segment.is_empty() {
        let info = byte(segment)?;
        let slot = usize::from(info & 15);
        let table = header.quant.get_mut(slot).ok_or("invalid JPEG table")?;

        for step in table.iter_mut() {
            *step = match info >> 4 {
                0 => u16::from(byte(segment)?),
                1 => word(segment)? as u16,
                _ => return Err("invalid JPEG table"),
            };
        }
    }

    Ok(())
}

fn huffman(header: &mut Header, segment: &mut &[u8]) -> Result<(), Error> {
    while !segment.is_empty() {
        let info = byte(segment)?;
        let counts = take(segment, 16)?;
        let total = counts.iter().map(|&c| usize::from(c)).sum();
        let table = Table::new(counts, take(segment, total)?)?;
        let slots = match info >> 4 {
            0 => &mut header.dc,
            1 => &mut header.ac,
            _ => return Err("invalid JPEG table"),
        };
        *slots
            .get_mut(usize::from(info & 15))
            .ok_or("invalid JPEG table")? = Some(table);
    }

    Ok(())
}

fn frame(header: &mut Header, segment: &mut &[u8]) -> Result<(), Error> {
    if byte(segment)? != 8 || !header.components.is_empty() {
        return Err("unsupported JPEG frame");
    }

    header.height = word(segment)?;
    header.width = word(segment)?;
    let count = byte(segment)?;

    if !matches!(count, 1 | 3) || header.width == 0 || header.height == 0 {
        return Err("unsupported JPEG frame");
    }

    for _ in 0..count {
        let [id, factors, quant] = take(segment, 3)? else {
            return Err("invalid JPEG component");
        };
        let (h, v) = (usize::from(factors >> 4), usize::from(factors & 15));

        if !(1..=4).contains(&h) || !(1..=4).contains(&v) || usize::from(*quant) >= SLOTS {
            return Err("invalid JPEG component");
        }

        header.components.push(Component {
            id: *id,
            horizontal: h,
            vertical: v,
            quant: usize::from(*quant),
            dc: 0,
            ac: 0,
        });
    }

    Ok(())
}

fn scan(header: &mut Header, segment: &mut &[u8]) -> Result<(), Error> {
    let count = usize::from(byte(segment)?);

    if count != header.components.len() {
        return Err("multi-scan JPEG");
    }

    for component in &mut header.components {
        let [id, tables] = take(segment, 2)? else {
            return Err("invalid JPEG scan");
        };
        let (dc, ac) = (usize::from(tables >> 4), usize::from(tables & 15));

        if header.quant[component.quant].contains(&0) {
            return Err("missing or invalid JPEG quantization table");
        }
        if *id != component.id || dc >= SLOTS || ac >= SLOTS {
            return Err("unsupported JPEG scan");
        }

        (component.dc, component.ac) = (dc, ac);
    }

    if take(segment, 3)? != [0, 63, 0] {
        return Err("unsupported JPEG scan");
    }

    Ok(())
}
