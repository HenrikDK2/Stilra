use crate::rail::widgets::Rail;
use stilra_ui::Rect;

/// Dirty bit zero represents the entire surface. Child bits include the focus outline.
pub fn bounds(
    index: usize,
    rail: &Rail,
    width: i32,
    height: i32,
    drawer: Option<crate::dashboard::drawer::Layout>,
) -> Rect {
    if index == 0 {
        return Rect::new(0, 0, width, height);
    }

    let rect = if index > rail.widgets.len() {
        let Some(layout) = drawer else {
            return Rect::default();
        };

        match index - rail.widgets.len() {
            1 => layout.glass,
            2 => layout.header,
            3 => layout.detail,
            i => layout.controls[i - 4].inset(-2),
        }
    } else {
        rail.widgets[index - 1].paint_bounds()
    };
    let left = rect.x.clamp(0, width);
    let top = rect.y.clamp(0, height);
    let right = (rect.x + rect.width).clamp(left, width);
    let bottom = (rect.y + rect.height).clamp(top, height);

    Rect::new(left, top, right - left, bottom - top)
}

/// Adjacent workspace focus outlines overlap. Repaint and submit the shared
/// rows once, without joining separated widgets or widening either clip.
pub fn widget_clips(rects: impl Iterator<Item = Rect>) -> impl Iterator<Item = Rect> {
    let mut rects = rects.filter(|rect| !rect.is_empty()).peekable();
    std::iter::from_fn(move || {
        let mut clip = rects.next()?;
        while let Some(next) = rects
            .next_if(|next| clip.x == next.x && clip.width == next.width && clip.intersects(*next))
        {
            clip = clip.union(next);
        }
        Some(clip)
    })
}

/// A glass change needs one complete frost paint. Only changed bounds need
/// copying to each buffer and forwarding to the compositor.
pub fn repaint(
    changed: &mut stilra_ui::Damage,
    full: Option<Rect>,
    glass: Option<Rect>,
    clips: impl Iterator<Item = Rect>,
    mut paint: impl FnMut(Rect),
) {
    if let Some(surface) = full {
        paint(surface);
        let Some(shadow) = glass else {
            changed.add(surface);
            return;
        };
        // PERF: retain simultaneous rail, reflow and launch damage without
        // making a drawer transition upload the whole surface (glass_tests).
        changed.add(shadow);
    }
    for rect in clips {
        if full.is_none() {
            paint(rect);
        }
        changed.add(rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{rail::widgets::Plan, session::desktop::Desktop, status::providers::Demo};
    use stilra_ui::{Scale, damage::pixel_rows};

    #[test]
    fn workspace_clips_preserve_exact_buffer_coverage() {
        let plan = Plan {
            numbers: vec![1, 2, 3, 4, 5],
            apps: Vec::new(),
            ..Plan::default()
        };
        let rail = Rail::new(1080, plan, &Desktop::default(), &Demo);
        let cell = |i| bounds(i, &rail, 72, 1080, None);
        assert_eq!(
            widget_clips([cell(0)].into_iter()).next(),
            Some(Rect::new(0, 0, 72, 1080))
        );
        let original = [cell(1), cell(2), cell(3), cell(5)];
        let merged: Vec<_> = widget_clips(original.into_iter()).collect();
        assert_eq!(merged, [cell(1).union(cell(3)), cell(5)]);

        for scale in [Scale::ONE, Scale::from_units(138), Scale::from_integer(2)] {
            let stride = scale.physical(72) as usize;
            let mut painted = vec![false; stride * scale.physical(1080) as usize];
            let mut submitted = vec![false; painted.len()];
            for rect in original {
                for row in pixel_rows(rect, scale, stride) {
                    painted[row].fill(true);
                }
            }
            for &rect in &merged {
                let stilra_wlclient::SurfaceDamage::Buffer {
                    x,
                    y,
                    width,
                    height,
                } = stilra_app::buffer_damage(rect, scale)
                else {
                    panic!("expected physical damage");
                };
                for row in pixel_rows(Rect::new(x, y, width, height), Scale::ONE, stride) {
                    submitted[row].fill(true);
                }
            }
            assert!(painted == submitted);
        }
    }

    #[test]
    fn different_widget_spans_stay_separate() {
        let clips = [
            Rect::new(0, 0, 20, 20),
            Rect::new(1, 10, 20, 20),
            Rect::new(1, 20, 25, 20),
        ];
        assert!(widget_clips(clips.into_iter()).eq(clips));
        assert!(widget_clips([Rect::default()].into_iter()).next().is_none());
    }
}
