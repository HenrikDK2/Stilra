//! PQ output storage. The renderer addresses one logical scanline at a time.
use crate::render::Damage;
use std::{
    ops::{Index, IndexMut, Range},
    sync::Arc,
};

use stilra_sys_display::drm::DumbMapping;

pub(crate) enum Pixels {
    Memory(Arc<Vec<u32>>),
    Pending(Box<Damage>),
    Scanout {
        map: DumbMapping<'static>,
        width: usize,
        stride: usize,
    },
}

impl Pixels {
    pub(crate) fn packed_mut(&mut self) -> Option<&mut [u32]> {
        match self {
            Self::Memory(words) => Some(Arc::make_mut(words).as_mut_slice()),
            Self::Scanout { map, width, stride } if width == stride => Some(map.words_mut()),
            _ => None,
        }
    }

    pub(super) fn write(&mut self, offset: usize, bytes: &[u8]) -> std::io::Result<()> {
        let Self::Scanout { map, .. } = self else {
            unreachable!()
        };

        map.write(offset, bytes)
    }
}

impl Index<Range<usize>> for Pixels {
    type Output = [u32];

    fn index(&self, range: Range<usize>) -> &[u32] {
        let Self::Memory(words) = self else {
            unreachable!("scanout is write-only")
        };

        &words[range]
    }
}

impl IndexMut<Range<usize>> for Pixels {
    fn index_mut(&mut self, range: Range<usize>) -> &mut [u32] {
        match self {
            Self::Memory(words) => &mut Arc::make_mut(words)[range],
            Self::Scanout { map, width, stride } => {
                let x = range.start % *width;
                let start = range.start / *width * *stride + x;
                assert!(range.len() <= *width - x);
                &mut map.words_mut()[start..start + range.len()]
            }
            Self::Pending(_) => unreachable!("missing scanout target"),
        }
    }
}

impl<'a> IntoIterator for &'a Pixels {
    type Item = &'a u32;
    type IntoIter = std::slice::Iter<'a, u32>;

    fn into_iter(self) -> Self::IntoIter {
        let Pixels::Memory(words) = self else {
            unreachable!("only headless dumps pixels")
        };

        words.iter()
    }
}
