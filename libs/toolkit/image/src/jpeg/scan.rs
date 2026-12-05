//! Start-of-scan header parsing and the MCU walk over a scan's entropy-coded data.

mod coefficients;

use super::bits::{Bits, byte};
use super::{AC_TABLE_BASE, Component, Decoder, RST0, TABLE_SLOTS};
use crate::Error;
use coefficients::{AcScan, decode_dc};

/// Highest successive-approximation bit position accepted in a scan header.
const MAX_APPROXIMATION_BIT: u8 = 13;

/// Restart markers cycle through `RST0..=RST7`.
const RESTART_MARKER_COUNT: u8 = 8;

/// One component taking part in a scan.
struct ScanComponent {
    /// Index into `Decoder::components`.
    index: usize,
    /// Index into `Decoder::huffman`.
    dc_table: usize,
    /// Index into `Decoder::huffman`.
    ac_table: usize,
}

/// Parsed start-of-scan header.
struct Scan {
    components: Vec<ScanComponent>,
    /// First coefficient of the spectral band, in zigzag order.
    start: usize,
    /// Last coefficient of the spectral band, in zigzag order.
    end: usize,
    /// Bit position of the previous scan of this band; 0 for a first scan.
    high: u8,
    /// Bit position this scan decodes.
    low: u8,
}

impl Scan {
    /// Interleaved scans code each component's full sampling area per MCU.
    fn interleaved(&self) -> bool {
        self.components.len() != 1
    }

    fn has_valid_parameters(&self, progressive: bool) -> bool {
        if self.start > self.end
            || self.end >= 64
            || self.high > MAX_APPROXIMATION_BIT
            || self.low > MAX_APPROXIMATION_BIT
        {
            return false;
        }

        if !progressive {
            return self.start == 0 && self.end == 63 && self.high == 0 && self.low == 0;
        }

        let dc_mixed_with_ac = self.start == 0 && self.end != 0;
        let interleaved_ac = self.start != 0 && self.interleaved();
        let skipped_refinement = self.high != 0 && self.high != self.low + 1;

        !(dc_mixed_with_ac || interleaved_ac || skipped_refinement)
    }
}

/// Entropy decoding state carried across the MCUs of one scan.
struct ScanState<'a> {
    bits: Bits<'a>,
    /// DC predictor per frame component.
    predictors: [i32; 3],
    /// Blocks remaining in the current end-of-band run.
    eob_run: u32,
    /// Restart marker number expected next.
    next_restart: u8,
}

impl Decoder {
    /// Decodes one scan whose entropy-coded data starts at `source`; advances `source` past it.
    pub(super) fn scan(&mut self, mut header: &[u8], source: &mut &[u8]) -> Result<(), Error> {
        let scan = self.read_scan_header(&mut header)?;

        for part in &scan.components {
            let component = &mut self.components[part.index];

            if !self.progressive && self.quant[component.quant_table].contains(&0) {
                return Err("missing JPEG quantization table");
            }

            component.record_approximation(&scan)?;
        }

        *source = self.decode_mcus(&scan, source)?;

        Ok(())
    }

    fn read_scan_header(&self, header: &mut &[u8]) -> Result<Scan, Error> {
        let component_count = usize::from(byte(header)?);

        if component_count == 0 || component_count > self.components.len() {
            return Err("invalid JPEG scan");
        }

        let mut components: Vec<ScanComponent> = Vec::new();

        for _ in 0..component_count {
            let id = byte(header)?;
            let index = self
                .components
                .iter()
                .position(|component| component.id == id)
                .ok_or("unknown scan component")?;

            let tables = byte(header)?;
            let dc_table = usize::from(tables >> 4);
            let ac_table = usize::from(tables & 15);
            let repeated = components.iter().any(|part| part.index == index);

            if dc_table >= TABLE_SLOTS || ac_table >= TABLE_SLOTS || repeated {
                return Err("invalid scan selectors");
            }

            components.push(ScanComponent {
                index,
                dc_table,
                ac_table: AC_TABLE_BASE + ac_table,
            });
        }

        let start = usize::from(byte(header)?);
        let end = usize::from(byte(header)?);
        let approximation = byte(header)?;
        let scan = Scan {
            components,
            start,
            end,
            high: approximation >> 4,
            low: approximation & 15,
        };

        if !scan.has_valid_parameters(self.progressive) {
            return Err("unsupported JPEG scan parameters");
        }

        Ok(scan)
    }

    /// Decodes the entropy-coded data of a scan and returns the input following it.
    #[inline]
    fn decode_mcus<'a>(&mut self, scan: &Scan, source: &'a [u8]) -> Result<&'a [u8], Error> {
        let mut state = ScanState {
            bits: Bits::new(source),
            predictors: [0; 3],
            eob_run: 0,
            next_restart: 0,
        };

        // A non-interleaved scan walks the component's own blocks, one block per MCU.
        let (columns, rows) = if scan.interleaved() {
            (self.mcu_columns, self.mcu_rows)
        } else {
            let component = &self.components[scan.components[0].index];
            (component.block_columns, component.block_rows)
        };

        for mcu in 0..columns * rows {
            if mcu != 0 && self.restart_interval != 0 && mcu % self.restart_interval == 0 {
                state.restart()?;
            }

            for part in &scan.components {
                let component = &self.components[part.index];

                let (blocks_wide, blocks_high) = if scan.interleaved() {
                    (component.horizontal, component.vertical)
                } else {
                    (1, 1)
                };
                let stride = component.stride;

                for y in 0..blocks_high {
                    for x in 0..blocks_wide {
                        let row = mcu / columns * blocks_high + y;
                        let column = mcu % columns * blocks_wide + x;
                        self.decode_block(scan, part, &mut state, row * stride + column)?;
                    }
                }
            }
        }

        Ok(state.bits.rest())
    }

    /// Decodes the block at `index` of one component and, for baseline frames,
    /// converts it to samples right away.
    #[inline]
    fn decode_block(
        &mut self,
        scan: &Scan,
        part: &ScanComponent,
        state: &mut ScanState<'_>,
        index: usize,
    ) -> Result<(), Error> {
        let component = &mut self.components[part.index];
        let mut local = [0; 64];

        let block = if self.progressive {
            &mut component.blocks[index]
        } else {
            &mut local
        };

        if scan.start == 0 {
            let predictor = &mut state.predictors[part.index];
            decode_dc(
                &mut state.bits,
                &self.huffman[part.dc_table],
                block,
                predictor,
                scan,
            )?;
        }

        if scan.end != 0 {
            let ac_scan = AcScan {
                table: &self.huffman[part.ac_table],
                band: scan.start.max(1)..=scan.end,
                low: scan.low,
                refine: scan.high != 0,
                progressive: self.progressive,
            };

            ac_scan.decode(&mut state.bits, block, &mut state.eob_run)?;
        }

        if !self.progressive {
            let quant = &self.quant[component.quant_table];
            let stride = self.scale.side().pow(2);
            let output = &mut component.samples[index * stride..][..stride];
            self.scale.block(block, quant, &self.matrix, output);
        }

        Ok(())
    }
}

impl Component {
    /// Checks that the scan continues this component's successive approximation
    /// for every coefficient of its band, then records the newly decoded bit.
    fn record_approximation(&mut self, scan: &Scan) -> Result<(), Error> {
        let expected = if scan.high == 0 { -1 } else { scan.high as i8 };

        for bit in &mut self.lowest_bit[scan.start..=scan.end] {
            if *bit != expected {
                return Err("invalid JPEG scan order");
            }

            *bit = scan.low as i8;
        }

        Ok(())
    }
}

impl ScanState<'_> {
    /// Consumes the next restart marker and resets prediction state.
    fn restart(&mut self) -> Result<(), Error> {
        if self.bits.restart_marker()? != RST0 + self.next_restart {
            return Err("missing JPEG restart");
        }

        self.next_restart = (self.next_restart + 1) % RESTART_MARKER_COUNT;
        self.predictors.fill(0);
        self.eob_run = 0;

        Ok(())
    }
}
