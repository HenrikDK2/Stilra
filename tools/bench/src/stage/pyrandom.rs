//! CPython's `random.Random(seed)` (MT19937 seeded with `init_by_array`), so fixed-seed workloads
//! reproduce the Python harness's sequences: pointer sweeps and the terminal corpus.

const N: usize = 624;
const M: usize = 397;

pub struct PyRandom {
    state: [u32; N],
    index: usize,
}

fn init_genrand(seed: u32) -> [u32; N] {
    let mut mt = [0u32; N];
    mt[0] = seed;

    for i in 1..N {
        mt[i] = 1_812_433_253u32
            .wrapping_mul(mt[i - 1] ^ (mt[i - 1] >> 30))
            .wrapping_add(i as u32);
    }

    mt
}

impl PyRandom {
    /// `random.Random(seed)` for a non-negative seed below 2**32.
    pub fn new(seed: u32) -> PyRandom {
        let key = [seed];
        let mut mt = init_genrand(19_650_218);
        let (mut i, mut j) = (1usize, 0usize);

        for _ in 0..N.max(key.len()) {
            let prev = mt[i - 1] ^ (mt[i - 1] >> 30);
            mt[i] = (mt[i] ^ prev.wrapping_mul(1_664_525))
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i += 1;
            j += 1;

            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }

            if j >= key.len() {
                j = 0;
            }
        }

        for _ in 0..N - 1 {
            let prev = mt[i - 1] ^ (mt[i - 1] >> 30);
            mt[i] = (mt[i] ^ prev.wrapping_mul(1_566_083_941)).wrapping_sub(i as u32);
            i += 1;

            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }
        }

        mt[0] = 0x8000_0000;

        PyRandom {
            state: mt,
            index: N,
        }
    }

    fn twist(&mut self) {
        for k in 0..N {
            let y = (self.state[k] & 0x8000_0000) | (self.state[(k + 1) % N] & 0x7fff_ffff);
            let mut next = self.state[(k + M) % N] ^ (y >> 1);

            if y & 1 == 1 {
                next ^= 0x9908_b0df;
            }

            self.state[k] = next;
        }

        self.index = 0;
    }

    fn genrand(&mut self) -> u32 {
        if self.index >= N {
            self.twist();
        }

        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;

        y ^ (y >> 18)
    }

    /// `random.random()`.
    pub fn random(&mut self) -> f64 {
        let a = f64::from(self.genrand() >> 5);
        let b = f64::from(self.genrand() >> 6);

        (a * 67_108_864.0 + b) / 9_007_199_254_740_992.0
    }

    /// `random.randrange(bound)` for a bound below 2**32.
    pub fn below(&mut self, bound: u32) -> u32 {
        let bits = 32 - bound.leading_zeros();

        loop {
            let value = self.genrand() >> (32 - bits);

            if value < bound {
                return value;
            }
        }
    }

    /// `random.randint(low, high)`.
    pub fn randint(&mut self, low: i64, high: i64) -> i64 {
        low + i64::from(self.below((high - low + 1) as u32))
    }

    /// `random.randrange(low, high)`.
    pub fn range(&mut self, low: u32, high: u32) -> u32 {
        low + self.below(high - low)
    }

    /// One element of `random.choices(population, k=1)`.
    pub fn choice<'a, T>(&mut self, population: &'a [T]) -> &'a T {
        &population[(self.random() * population.len() as f64) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_cpython_seed_17() {
        let mut rng = PyRandom::new(17);
        let ints: Vec<i64> = (0..8).map(|_| rng.randint(1, 12)).collect();
        assert_eq!(ints, [9, 7, 5, 6, 5, 3, 12, 12]);
        let mut rng = PyRandom::new(17);
        assert!((rng.random() - 0.5219839097124932).abs() < 1e-15);
        assert_eq!(rng.range(3, 12), 7);
    }

    #[test]
    fn corpus_line_matches_cpython() {
        let words: Vec<&str> =
            "build cache target frame output dispatch layout client image compose duration"
                .split(' ')
                .collect();
        let mut rng = PyRandom::new(17);
        let count = rng.range(3, 12);
        let line: Vec<&str> = (0..count).map(|_| *rng.choice(&words)).collect();
        assert_eq!(
            line.join(" "),
            "output frame output cache client dispatch frame duration target image output"
        );
        assert_eq!(rng.range(0, 1000), 880);
    }
}
