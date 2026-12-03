//! The power a pattern's cost is charged to its pieces by, in the sequential value corrections
//! (`linear/svc.rs`, `sheet/svc.rs`; docs/model/packing.md#sheets): a piece's share is its size
//! raised to it. The higher the power, the more the larger pieces are charged, so the sooner they
//! are laid, before the small ones that would fill around them run out. How high pays depends on
//! the cut list: the first passes sweep it, the later ones draw it around the best solution's.

use crate::rng::Rng;

pub(crate) struct Powers {
    sweep: u32,
    top: f64,
    jitter: f64,
    best: f64,
}

impl Powers {
    /// For a search of `passes` passes: the first `sweep` from 1 to `top`, the later ones
    /// drawn within `jitter` around the best solution's power.
    pub fn new(passes: u32, (sweep, top, jitter): (u32, f64, f64)) -> Powers {
        Powers { sweep: sweep.min(passes), top, jitter, best: 1.0 }
    }

    /// The power of pass `pass`.
    pub fn of(&self, pass: u32, rng: &mut Rng) -> f64 {
        if pass < self.sweep {
            1.0 + (self.top - 1.0) * f64::from(pass) / f64::from(self.sweep.max(2) - 1)
        } else {
            (self.best + self.jitter * (rng.unit() - 0.5)).max(1.0)
        }
    }

    /// The power of the pass that gave the best solution so far.
    pub fn best(&mut self, power: f64) {
        self.best = power;
    }
}
