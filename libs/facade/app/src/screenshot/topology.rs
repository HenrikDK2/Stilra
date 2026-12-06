use std::collections::BTreeMap;

use stilra_ui::Rect;
use stilra_wlclient::still::Still;

use super::{Point, Result, Size};

#[derive(Clone)]
pub(super) struct Window {
    pub area: Rect,
    pub id: String,
    pub border: Border,
}

#[derive(Clone, Copy)]
pub(super) struct Border {
    width: u32,
    color: u32,
}

impl Border {
    pub fn surround(self, still: Still) -> Still {
        if self.width == 0 {
            return still;
        }

        let size = Size::new(
            still.size.width + 2 * self.width,
            still.size.height + 2 * self.width,
        );
        let color = 0xff00_0000 | self.color >> 8;
        let mut pixels = vec![color; size.area()];

        for (row, source) in still
            .pixels
            .chunks_exact(still.size.width as usize)
            .enumerate()
        {
            let start = (row + self.width as usize) * size.width as usize + self.width as usize;
            pixels[start..start + source.len()].copy_from_slice(source);
        }

        Still { size, pixels }
    }
}

#[derive(Default)]
pub(super) struct Topology {
    pub full: bool,
    pub preferred: Option<String>,
    windows: BTreeMap<String, Vec<Window>>,
}

impl Topology {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut args = args.into_iter();
        let mut topology = Self::default();

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--full" => topology.full = true,
                "--output" => topology.preferred = Some(args.next().ok_or("missing output name")?),
                "--window" => {
                    let output = args.next().ok_or("missing output name")?;
                    let id = args.next().ok_or("missing window identifier")?;
                    let rect = Rect::new(
                        coordinate(&mut args)?,
                        coordinate(&mut args)?,
                        coordinate(&mut args)?,
                        coordinate(&mut args)?,
                    );
                    let border = Border {
                        width: args
                            .next()
                            .ok_or("missing border width")?
                            .parse::<u32>()?
                            .min(256),
                        color: args.next().ok_or("missing border color")?.parse()?,
                    };

                    topology.windows.entry(output).or_default().push(Window {
                        area: rect,
                        id,
                        border,
                    });
                }
                _ => return Err(format!("unknown screenshot option {arg}").into()),
            }
        }

        Ok(topology)
    }

    pub fn window(&self, output: &str, (x, y): Point) -> Option<&Window> {
        self.windows
            .get(output)?
            .iter()
            .find(|window| window.area.contains(x, y))
    }
}

fn coordinate(args: &mut impl Iterator<Item = String>) -> Result<i32> {
    Ok(args.next().ok_or("missing coordinate")?.parse()?)
}
