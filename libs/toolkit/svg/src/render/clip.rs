//! Resolve clip geometry and union its bounded coverage.
use super::{Element, Geometry, MAX_DEPTH, Matrix, Renderer, shape, transform};
use stilra_raster::FillRule;

impl<'a> Renderer<'a, '_> {
    fn clip_shape<'e>(
        &mut self,
        mut child: &'e Element,
        mut matrix: Matrix,
    ) -> Option<(Geometry, FillRule)>
    where
        'a: 'e,
    {
        for _ in self.depth..MAX_DEPTH {
            let local = child.attribute("transform").and_then(transform::parse);
            matrix = matrix.then_after(local.unwrap_or(Matrix::IDENTITY));
            if child.name != "use" {
                let rule = match child.attribute("clip-rule") {
                    Some("evenodd") => FillRule::EvenOdd,
                    _ => FillRule::NonZero,
                };
                return Some((shape::outline(child, matrix)?, rule));
            }
            self.visits = self.visits.saturating_add(1);
            if self.exhausted() {
                return None;
            }
            matrix = Self::offset(child, matrix);
            child = self.document.find(child.reference()?)?;
        }
        None
    }

    /// Union of the clip path's shapes as coverage; `None` when the path is missing.
    pub(super) fn clip(&mut self, id: &str, matrix: Matrix) -> Option<Vec<u8>> {
        let clip_path = self.document.find(id).filter(|e| e.name == "clipPath")?;
        let own = clip_path.attribute("transform").and_then(transform::parse);
        let matrix = matrix.then_after(own.unwrap_or(Matrix::IDENTITY));
        let mut coverage = vec![0; self.width as usize * self.height as usize];

        let mut fractional_overlap = false;
        for child in clip_path.elements() {
            // Each child costs a mask fill and a full-canvas union.
            self.visits = self.visits.saturating_add(1);
            self.clips = self.clips.saturating_add(1);
            self.charge(2);

            if self.exhausted() {
                break;
            }

            let Some((geometry, rule)) = self.clip_shape(child, matrix) else {
                continue;
            };

            self.mask.fill(&geometry.path, rule);

            if self.exhausted() {
                break;
            }

            for (total, &value) in coverage.iter_mut().zip(&self.mask.pixels) {
                fractional_overlap |= (1..255).contains(total) && (1..255).contains(&value);
                *total = (*total).max(value);
            }
        }

        if fractional_overlap && !self.exhausted() {
            // Keep the cheap path for disjoint masks. Replay only when coverage
            // values cannot distinguish overlap from complementary areas.
            self.charge(2);
            let mut mask = std::mem::take(&mut self.mask);
            let paths = clip_path.elements().filter_map(|child| {
                if self.exhausted() {
                    return None;
                }

                self.clip_shape(child, matrix)
                    .map(|(geometry, rule)| (geometry.path, rule))
            });
            mask.fill_union(paths);
            coverage.copy_from_slice(&mask.pixels);
            self.mask = mask;
        }
        Some(coverage)
    }
}
