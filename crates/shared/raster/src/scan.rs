use crate::{FillRule, Path, path::Command};
pub(crate) type Point = (f64, f64);
pub(crate) fn mid(a: Point, b: Point) -> Point {
    ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
fn flat(p: Point, a: Point, b: Point) -> bool {
    let (x, y) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * x + (p.1 - a.1) * y) / (x * x + y * y)).clamp(0., 1.);
    let t = if t.is_nan() { 0. } else { t };
    let dx = p.0 - a.0 - t * x;
    let dy = p.1 - a.1 - t * y;
    dx * dx + dy * dy < 0.008 * 0.008
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
fn curve(a: Point, b: Point, c: Point, d: Point, n: u8, line: &mut impl FnMut(Point)) {
    if n == 16 || flat(b, a, d) && flat(c, a, d) {
        line(d);
        return;
    }
    let ab = mid(a, b);
    let bc = mid(b, c);
    let cd = mid(c, d);
    let l = mid(ab, bc);
    let r = mid(bc, cd);
    let m = mid(l, r);
    curve(a, ab, l, m, n + 1, line);
    curve(m, r, cd, d, n + 1, line);
}

#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
pub(crate) fn contours(path: &Path, buf: &mut Vec<Point>, mut visit: impl FnMut(&[Point], bool)) {
    buf.clear();
    let mut last = (0., 0.);
    for &cmd in &path.commands {
        if buf.is_empty() {
            buf.push(last);
        }
        match cmd {
            Command::Move(x, y) => {
                buf.dedup();
                visit(buf, false);
                buf.clear();
                buf.push((x.into(), y.into()));
            }
            Command::Line(x, y) => buf.push((x.into(), y.into())),
            Command::Quad(x, y, u, v) => {
                let b = (x as f64, y as f64);
                let d = (u as f64, v as f64);
                let control = |p: Point| ((p.0 + 2. * b.0) / 3., (p.1 + 2. * b.1) / 3.);
                curve(last, control(last), control(d), d, 0, &mut |p| buf.push(p));
            }
            Command::Cubic(x, y, u, v, s, t) => curve(
                last,
                (x.into(), y.into()),
                (u.into(), v.into()),
                (s.into(), t.into()),
                0,
                &mut |p| buf.push(p),
            ),
            Command::Close => {
                last = buf[0];
                buf.dedup();
                if buf.len() > 1 && buf.last() == buf.first() {
                    buf.pop();
                }
                visit(buf, true);
                buf.clear();
                continue;
            }
        }
        last = *buf.last().unwrap();
    }
    buf.dedup();
    visit(buf, false);
}

#[derive(Clone, Copy)]
struct Edge {
    x: f64,
    y: f64,
    end: f64,
    slope: f64,
    sign: i32,
}

impl Edge {
    fn at(self, y: f64) -> f64 {
        self.x + (y - self.y) * self.slope
    }
}

#[derive(Default)]
pub(crate) struct Scan {
    points: Vec<Point>,
    edges: Vec<Edge>,
    active: Vec<Edge>,
    strips: Vec<(f64, f64)>,
    row: Vec<f64>,
}
// Integral of the fraction of a column to the left of a linear edge.
#[expect(
    clippy::many_single_char_names,
    reason = "quality backlog: rename local bindings"
)]
fn integral(a: f64, b: f64) -> f64 {
    let l = a.min(b);
    let r = a.max(b);
    if l >= 1. {
        return 1.;
    }
    if r <= 0. {
        return 0.;
    }
    if r == l {
        return l;
    }
    let u = l.clamp(0., 1.);
    let v = r.clamp(0., 1.);
    ((v - u) * (v + u) * 0.5 + (r - l.max(1.)).max(0.)) / (r - l)
}

impl Scan {
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    pub(crate) fn fill(&mut self, path: &Path, rule: FillRule, w: usize, h: usize, out: &mut [u8]) {
        out.fill(0);
        self.edges.clear();
        self.row.resize(w, 0.);
        contours(path, &mut self.points, |pts, _| {
            for (&a, &b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
                if a.1 == b.1 {
                    continue;
                }
                let (l, r, sign) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
                self.edges.push(Edge {
                    x: l.0,
                    y: l.1,
                    end: r.1,
                    slope: (r.0 - l.0) / (r.1 - l.1),
                    sign,
                });
            }
        });
        self.edges.sort_unstable_by(|a, b| a.y.total_cmp(&b.y));
        let mut edges = self.edges.as_slice();
        self.active.clear();
        let mut first_row = 0;
        while first_row < h {
            let y = first_row;
            let mut a = y as f64;
            let row_end = a + 1.;
            first_row += 1;
            self.row.fill(0.);
            loop {
                self.active.retain(|e| e.end > a);
                while let Some((&edge, rest)) = edges.split_first() {
                    if edge.y > a {
                        break;
                    }
                    if edge.end > a {
                        self.active.push(edge);
                    }
                    edges = rest;
                }
                let next_vertex = self
                    .active
                    .iter()
                    .map(|e| e.end)
                    .fold(edges.first().map_or(h as f64, |e| e.y), f64::min);
                if a == y as f64 && self.active.iter().all(|e| e.slope == 0.) {
                    first_row = first_row.max(next_vertex as usize).min(h);
                }
                let b = row_end.min(next_vertex);
                self.strips.push((a, b));
                while let Some((a, b)) = self.strips.pop() {
                    let middle = (a + b) * 0.5;
                    self.active
                        .sort_unstable_by(|e, f| e.at(middle).total_cmp(&f.at(middle)));
                    let crossing = self.active.windows(2).find_map(|edges| {
                        let (left, right) = (edges[0], edges[1]);
                        let gap = right.at(a) - left.at(a);
                        if gap >= 0. && right.at(b) >= left.at(b) {
                            return None;
                        }
                        let y = a + gap / (left.slope - right.slope);
                        (a < y && y < b).then_some(y)
                    });
                    if let Some(y) = crossing {
                        self.strips.push((y, b));
                        self.strips.push((a, y));
                        continue;
                    }
                    let mut winding = 0;
                    let mut left = (0., 0.);
                    for &e in &self.active {
                        let inside = |n: i32| match rule {
                            FillRule::NonZero => n != 0,
                            FillRule::EvenOdd => n % 2 != 0,
                        };
                        let old = inside(winding);
                        winding += e.sign;
                        if !old && inside(winding) {
                            left = (e.at(a), e.at(b));
                        }
                        if old && !inside(winding) {
                            let right = (e.at(a), e.at(b));
                            accumulate_span(&mut self.row, left, right, b - a);
                        }
                    }
                }
                if b >= row_end {
                    break;
                }
                a = b;
            }
            for (dst, &v) in out[y * w..][..w].iter_mut().zip(&self.row) {
                *dst = (v.clamp(0., 1.) * 255. + 0.5) as u8;
            }
            // Vertical boundaries produce identical rows up to the next vertex.
            for repeated in y + 1..first_row {
                out.copy_within(y * w..(y + 1) * w, repeated * w);
            }
        }
    }
}

// Integrate the trapezoid between two linear edges over one horizontal strip.
fn accumulate_span(row: &mut [f64], left: Point, right: Point, height: f64) {
    let w = row.len();
    let left_column = left.0 as usize;
    let right_column = right.0 as usize;
    if left.0.min(left.1) >= 0.
        && right_column < w
        && left_column == left.1 as usize
        && right_column == right.1 as usize
    {
        let l = (left.0 + left.1) * 0.5;
        let r = (right.0 + right.1) * 0.5;
        if left_column == right_column {
            row[left_column] += height * (r - l);
        } else {
            row[left_column] += height * (left_column as f64 + 1. - l);
            row[right_column] += height * (r - right_column as f64);
            for coverage in &mut row[left_column + 1..right_column] {
                *coverage += height;
            }
        }
        return;
    }
    let start = (left.0.min(left.1).floor() as usize).min(w);
    let end = (right.0.max(right.1).ceil() as usize).min(w);
    let interior_start = (left.0.max(left.1).ceil() as usize).clamp(start, end);
    let interior_end = (right.0.min(right.1).floor() as usize).clamp(interior_start, end);
    for coverage in &mut row[interior_start..interior_end] {
        *coverage += height;
    }
    for column in (start..interior_start).chain(interior_end..end) {
        let t = column as f64;
        row[column] +=
            (height) * (integral(right.0 - t, right.1 - t) - integral(left.0 - t, left.1 - t));
    }
}
