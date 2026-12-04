use wm_core::layout::Rect;

#[derive(Default, Clone)]
pub struct Region(Vec<Rect>);

impl Region {
    pub fn add(&mut self, r: Rect) {
        if r.w > 0 && r.h > 0 {
            self.0.push(r);
        }
    }

    pub fn subtract(&mut self, cut: Rect) {
        let old = std::mem::take(&mut self.0);
        for r in old {
            let i = r.clip(cut);
            if i.w == 0 || i.h == 0 {
                self.add(r);
                continue;
            }
            for piece in [
                Rect::new(r.x, r.y, r.w, i.y - r.y),
                Rect::new(
                    r.x,
                    i.y.saturating_add(i.h),
                    r.w,
                    r.y.saturating_add(r.h)
                        .saturating_sub(i.y.saturating_add(i.h)),
                ),
                Rect::new(r.x, i.y, i.x - r.x, i.h),
                Rect::new(
                    i.x.saturating_add(i.w),
                    i.y,
                    r.x.saturating_add(r.w)
                        .saturating_sub(i.x.saturating_add(i.w)),
                    i.h,
                ),
            ] {
                self.add(piece);
            }
        }
    }

    pub fn covers(&self, r: Rect) -> bool {
        self.0.iter().any(|rect| rect.clip(r) == r)
    }
}
