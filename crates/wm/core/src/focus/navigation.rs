use super::Desktop;
use crate::action::Direction;
impl Desktop {
    pub fn navigate(&mut self, d: Direction, swap: bool) {
        let s = &mut self.spaces[self.active];
        if s.windows.get(s.index).is_some_and(|w| w.fullscreen) {
            return;
        }
        let n = s.windows.len();
        let Some(origin) = s.windows.get(s.index).map(|w| w.rect) else {
            if !swap {
                s.index = 0;
            }
            return;
        };
        if swap && s.windows[s.index].floating {
            let mut r = origin;
            match d {
                Direction::Left => r.x -= self.area.w / 20,
                Direction::Right => r.x += self.area.w / 20,
                Direction::Up => r.y -= self.area.h / 20,
                Direction::Down => r.y += self.area.h / 20,
            }
            let id = s.windows[s.index].id;
            self.place(id, r);
            return;
        }
        let next = (0..n)
            .filter_map(|i| {
                let r = s.windows[i].rect;
                let aligned_x = r.x < origin.x + origin.w && origin.x < r.x + r.w;
                let aligned_y = r.y < origin.y + origin.h && origin.y < r.y + r.h;
                let (gap, overlap) = match d {
                    Direction::Left => (origin.x - (r.x + r.w), aligned_y),
                    Direction::Right => (r.x - (origin.x + origin.w), aligned_y),
                    Direction::Up => (origin.y - (r.y + r.h), aligned_x),
                    Direction::Down => (r.y - (origin.y + origin.h), aligned_x),
                };
                let dx = 2 * i64::from(r.x - origin.x) + i64::from(r.w - origin.w);
                let dy = 2 * i64::from(r.y - origin.y) + i64::from(r.h - origin.h);
                let ahead = match d {
                    Direction::Left => dx < 0,
                    Direction::Right => dx > 0,
                    Direction::Up => dy < 0,
                    Direction::Down => dy > 0,
                };
                let floating = s.windows[i].floating || s.windows[s.index].floating;
                ((gap >= 0 || floating && ahead) && !(swap && floating) && i != s.index).then_some(
                    (
                        !overlap,
                        if overlap { gap.max(0) } else { 0 },
                        dx as i128 * i128::from(dx) + dy as i128 * i128::from(dy),
                        i,
                    ),
                )
            })
            .min();
        if let Some((_, _, _, i)) = next {
            if swap {
                let destination = s.windows[i].rect;
                s.windows.swap(s.index, i);
                s.windows[i].rect = destination;
                s.windows[s.index].rect = origin;
            }
            let id = s.windows[i].id;
            self.focus(id)
        }
    }
}
