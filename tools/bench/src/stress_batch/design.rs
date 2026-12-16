//! Screening designs over on/off switches: Plackett-Burman, its foldover, and one-factor-at-a-time.
//!
//! A design is rows of switch states; every row is one stress run. Each wave adds one all-off
//! center run so drift between waves stays visible.

use crate::common::json::Json;

/// Cyclic first rows of the Plackett-Burman designs that are not powers of two.
const CYCLIC: &[(usize, &str)] = &[
    (12, "++-+++---+-"),
    (20, "++--++++-+-+----++-"),
    (24, "+++++-+-++--++--+-+----"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Pb,
    Foldover,
    Ofat,
}

/// One run: which switches are on, whether it is the all-off center run, and the
/// `(switch, block)` of the ABBA block it belongs to (paired runs only).
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub on: Vec<bool>,
    pub center: bool,
    pub pair: Option<(usize, usize)>,
}

/// Run count of the smallest PB design with a column per switch.
pub fn size(switches: usize) -> Option<usize> {
    [4, 8, 12, 16, 20, 24, 32]
        .into_iter()
        .find(|r| *r > switches)
}

fn hadamard(order: usize) -> Vec<Vec<i8>> {
    let mut h = vec![vec![1_i8]];
    while h.len() < order {
        let n = h.len();
        let mut next = vec![vec![0; 2 * n]; 2 * n];
        for i in 0..n {
            for j in 0..n {
                next[i][j] = h[i][j];
                next[i][j + n] = h[i][j];
                next[i + n][j] = h[i][j];
                next[i + n][j + n] = -h[i][j];
            }
        }
        h = next;
    }
    h
}

/// `r` runs by `r - 1` columns of +1/-1, columns balanced and mutually orthogonal.
fn plackett_burman(run_count: usize) -> Vec<Vec<i8>> {
    if let Some((_, generator)) = CYCLIC.iter().find(|(n, _)| *n == run_count) {
        let first: Vec<i8> = generator
            .bytes()
            .map(|c| if c == b'+' { 1 } else { -1 })
            .collect();
        let n = first.len();
        let mut rows: Vec<Vec<i8>> = (0..n)
            .map(|shift| (0..n).map(|j| first[(j + n - shift) % n]).collect())
            .collect();
        rows.push(vec![-1; n]);
        rows
    } else {
        hadamard(run_count)
            .into_iter()
            .map(|row| row[1..].to_vec())
            .collect()
    }
}

/// Deterministic xorshift64 shuffle; the seed is recorded with the design.
pub fn shuffle<T>(items: &mut [T], seed: u64) {
    let mut state = seed | 1;
    for i in (1..items.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        items.swap(i, (state % (i as u64 + 1)) as usize);
    }
}

/// All runs for `switches` columns, `waves` repetitions, each wave in its own random order.
pub fn build(kind: Kind, switches: usize, waves: usize, seed: u64) -> Result<Vec<Run>, String> {
    let mut base: Vec<Vec<bool>> = match kind {
        Kind::Ofat => {
            let mut rows = vec![vec![false; switches]];
            rows.extend((0..switches).map(|i| (0..switches).map(|j| i == j).collect()));
            rows
        }
        Kind::Pb | Kind::Foldover => {
            let r = size(switches).ok_or("at most 31 switches per batch")?;
            let table = plackett_burman(r);
            let mut rows: Vec<Vec<bool>> = table
                .iter()
                .map(|row| row[..switches].iter().map(|v| *v > 0).collect())
                .collect();
            if kind == Kind::Foldover {
                let flipped: Vec<_> = rows
                    .iter()
                    .map(|row| row.iter().map(|v| !v).collect())
                    .collect();
                rows.extend(flipped);
            }
            rows
        }
    };
    if kind == Kind::Ofat {
        base.remove(0); // the center run is the off reference
    }
    let mut runs = Vec::new();
    for wave in 0..waves {
        let mut chunk: Vec<Run> = base
            .iter()
            .map(|on| Run {
                on: on.clone(),
                center: false,
                pair: None,
            })
            .collect();
        chunk.push(Run {
            on: vec![false; switches],
            center: true,
            pair: None,
        });
        shuffle(&mut chunk, seed.wrapping_add(wave as u64 * 0x9E37_79B9));
        runs.extend(chunk);
    }
    Ok(runs)
}

/// A run as a `design.json` row.
pub fn run_json(run: &Run) -> Json {
    let mut row = vec![
        ("center".into(), Json::Bool(run.center)),
        (
            "on".into(),
            Json::Arr(run.on.iter().map(|v| Json::Bool(*v)).collect()),
        ),
    ];
    if let Some((switch, block)) = run.pair {
        row.push((
            "pair".into(),
            Json::Arr(vec![Json::Num(switch as f64), Json::Num(block as f64)]),
        ));
    }
    Json::Obj(row)
}

/// `STILRA_OPT` text: `none` plus each switch that is on.
pub fn mask(names: &[String], run: &Run) -> String {
    let on: Vec<&str> = names
        .iter()
        .zip(&run.on)
        .filter(|(_, on)| **on)
        .map(|(n, _)| n.as_str())
        .collect();
    if on.is_empty() {
        "none".into()
    } else {
        format!("none,{}", on.join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_design_is_balanced_and_orthogonal() {
        for r in [4, 8, 12, 16, 20, 24, 32] {
            let table = plackett_burman(r);
            assert_eq!(table.len(), r);
            for a in 0..r - 1 {
                assert_eq!(
                    table.iter().map(|row| i32::from(row[a])).sum::<i32>(),
                    0,
                    "R={r} col {a}"
                );
                for b in a + 1..r - 1 {
                    let dot: i32 = table.iter().map(|row| i32::from(row[a] * row[b])).sum();
                    assert_eq!(dot, 0, "R={r} columns {a},{b}");
                }
            }
        }
    }

    #[test]
    fn waves_add_a_center_run_and_masks_name_the_switches() {
        let runs = build(Kind::Pb, 3, 2, 7).unwrap();
        assert_eq!(runs.len(), 2 * (4 + 1));
        assert_eq!(runs.iter().filter(|r| r.center).count(), 2);
        let names: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        assert_eq!(
            mask(
                &names,
                &Run {
                    on: vec![true, false, true],
                    center: false,
                    pair: None
                }
            ),
            "none,a,c"
        );
        assert_eq!(
            mask(
                &names,
                &Run {
                    on: vec![false; 3],
                    center: true,
                    pair: None
                }
            ),
            "none"
        );
        assert_eq!(build(Kind::Foldover, 3, 1, 1).unwrap().len(), 8 + 1);
        assert_eq!(build(Kind::Ofat, 3, 1, 1).unwrap().len(), 3 + 1);
        assert!(build(Kind::Pb, 40, 1, 1).is_err());
    }
}
