//! Startup, dispatch and drawing for the nested backend.

use super::*;

pub enum Host {
    Single(Box<Nested>),
    Multi(Box<multi::Multi>),
}

impl Host {
    pub fn start(
        state: &mut State,
        outputs: usize,
        color: &crate::backend::kms::Options,
        poll: &stilra_sys::event::Poll,
    ) -> Result<Self> {
        let mut host = if outputs > 1 {
            let multi = multi::Multi::connect(state)?;

            if multi.supports_hdr() {
                color.start_named_color(state);
            }

            poll.watch(multi.conn.as_fd(), 4)?;
            Self::Multi(Box::new(multi))
        } else {
            let single = Nested::connect(state)?;
            poll.watch(single.conn.as_fd(), 4)?;
            Self::Single(Box::new(single))
        };
        host.draw(state)?;
        Ok(host)
    }

    pub fn dispatch(&mut self, state: &mut State) -> Result<()> {
        match self {
            Self::Single(nested) => nested.dispatch(state),
            Self::Multi(nested) => nested.dispatch(state),
        }
    }

    pub fn draw(&mut self, state: &mut State) -> Result<()> {
        match self {
            Self::Single(nested) => {
                nested.draw(state)?;
                nested.conn.flush()?;
                Ok(())
            }
            Self::Multi(nested) => nested.draw(state),
        }
    }
}
