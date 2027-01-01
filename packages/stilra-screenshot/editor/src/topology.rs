use std::collections::BTreeMap;

use stilra_ui::Rect;
use stilra_wlclient::still::Still;

use super::{Error, Point, Result, Size};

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

        let Some(pad) = self.width.checked_mul(2) else {
            return still;
        };
        let (Some(width), Some(height)) = (
            still.size.width.checked_add(pad),
            still.size.height.checked_add(pad),
        ) else {
            return still;
        };
        let Some(area) = (width as usize).checked_mul(height as usize) else {
            return still;
        };
        let size = Size::new(width, height);
        let color = 0xff00_0000 | self.color >> 8;
        let mut pixels = vec![color; area];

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
    pub fn full_output<'a>(&self, names: &'a [String]) -> Result<&'a str> {
        match &self.preferred {
            Some(name) => names
                .iter()
                .find(|candidate| *candidate == name)
                .map(String::as_str)
                .ok_or_else(|| Error::OutputUnavailable(name.clone())),
            None => names.first().map(String::as_str).ok_or(Error::NoOutput),
        }
    }

    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut args = args.into_iter();
        let mut topology = Self::default();

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--full" => topology.full = true,
                "--output" => {
                    topology.preferred = Some(args.next().ok_or(Error::MissingArg("output name"))?);
                }
                "--window" => {
                    let output = args.next().ok_or(Error::MissingArg("output name"))?;
                    let id = args.next().ok_or(Error::MissingArg("window identifier"))?;
                    let rect = Rect::new(
                        coordinate(&mut args)?,
                        coordinate(&mut args)?,
                        coordinate(&mut args)?,
                        coordinate(&mut args)?,
                    );
                    let border = Border {
                        width: args
                            .next()
                            .ok_or(Error::MissingArg("border width"))?
                            .parse::<u32>()
                            .map_err(|source| Error::ParseInt {
                                field: "border width",
                                source,
                            })?
                            .min(256),
                        color: args
                            .next()
                            .ok_or(Error::MissingArg("border color"))?
                            .parse()
                            .map_err(|source| Error::ParseInt {
                                field: "border color",
                                source,
                            })?,
                    };

                    topology.windows.entry(output).or_default().push(Window {
                        area: rect,
                        id,
                        border,
                    });
                }
                _ => return Err(Error::UnknownOption(arg)),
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
    args.next()
        .ok_or(Error::MissingArg("coordinate"))?
        .parse()
        .map_err(|source| Error::ParseInt {
            field: "coordinate",
            source,
        })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn border_surround_handles_overflowing_width_without_panicking() {
        let still = Still {
            size: Size::new(2, 2),
            pixels: vec![0xffff_0000; 4],
        };
        let border = Border {
            width: u32::MAX,
            color: 0xffff_ffff,
        };
        let expected = still.size;
        let out = border.surround(still);
        assert_eq!(out.size, expected);
    }

    #[test]
    fn named_output_never_falls_back_to_another_display() {
        let names = ["DP-1".to_owned(), "DP-2".to_owned()];
        let mut launch = Topology::default();
        assert_eq!(launch.full_output(&names).unwrap(), "DP-1");
        launch.preferred = Some("DP-2".into());
        assert_eq!(launch.full_output(&names).unwrap(), "DP-2");
        launch.preferred = Some("DP-3".into());
        assert!(launch.full_output(&names).is_err());
    }
}
