//! Command-line options of the effects benchmark.

use super::effects::WARMUP_FRAMES;
use crate::common::Result;

/// Which rows to run; a later variant wins over an earlier one.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Selection {
    All,
    Animate,
    Baseline,
    Ranking,
    Veil,
}

pub struct Options {
    pub frost: u32,
    pub selection: Selection,
    pub renderer: String,
    pub smoke: bool,
    pub size: Option<String>,
    pub frames: usize,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            frost: 0,
            selection: Selection::All,
            renderer: "software".into(),
            smoke: false,
            size: None,
            frames: 512,
        }
    }
}

impl Options {
    pub fn ranking(&self) -> bool {
        self.selection == Selection::Ranking
    }

    pub fn veil(&self) -> bool {
        self.selection == Selection::Veil
    }

    pub fn parse(args: &[String]) -> Result<Options> {
        let mut options = Options::default();
        let mut at = 0;
        let value = |at: &mut usize, flag: &str| -> Result<String> {
            *at += 1;

            args.get(*at)
                .cloned()
                .ok_or_else(|| format!("error: {flag} needs a value"))
        };

        while at < args.len() {
            let flag = args[at].as_str();
            let select = |options: &mut Options, choice: Selection| {
                options.selection = options.selection.max(choice);
            };

            match flag {
                "--frost" => {
                    options.frost = value(&mut at, flag)?.parse().map_err(|_| "bad --frost")?
                }
                "--ranking" => select(&mut options, Selection::Ranking),
                "--renderer" => {
                    options.renderer = value(&mut at, flag)?;

                    if !["software", "vulkan"].contains(&options.renderer.as_str()) {
                        return Err("error: --renderer is software or vulkan".into());
                    }
                }
                "--baseline" => select(&mut options, Selection::Baseline),
                "--animate" => select(&mut options, Selection::Animate),
                "--veil" => select(&mut options, Selection::Veil),
                "--smoke" => options.smoke = true,
                "--size" => options.size = Some(value(&mut at, flag)?),
                "--frames" => {
                    options.frames = value(&mut at, flag)?.parse().map_err(|_| "bad --frames")?
                }
                other => return Err(format!("error: unrecognized argument {other:?}")),
            }

            at += 1;
        }

        if options.smoke {
            options.frames = WARMUP_FRAMES + 3;
            options.size = options.size.or_else(|| Some("640x480".into()));
        }

        if options.frames <= WARMUP_FRAMES {
            return Err("error: need more than five frames".into());
        }

        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options> {
        Options::parse(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn smoke_shrinks_and_short_runs_are_rejected() {
        let smoke = parse(&["--smoke"]).unwrap();

        assert_eq!((smoke.frames, smoke.size.as_deref()), (8, Some("640x480")));
        assert!(parse(&["--frames", "5"]).is_err());
    }

    #[test]
    fn selection_priority_matches_the_script() {
        assert!(parse(&["--veil", "--ranking"]).unwrap().veil());
        assert!(parse(&["--animate", "--ranking"]).unwrap().ranking());
        assert!(Selection::Baseline > Selection::Animate);
    }
}
