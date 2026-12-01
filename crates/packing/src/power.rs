//! The power a pattern's cost is charged to its pieces by, in the sequential value corrections
//! (`linear/svc.rs`, `sheet/svc.rs`; docs/model/packing.md#sheets): a piece's share is its size
//! raised to it. The higher the power, the more the larger pieces are charged, so the sooner they
//! are laid, before the small ones that would fill around them run out. How high pays depends on
//! the cut list: the first passes sweep it, the later ones draw it around the best plan's.

use crate::rng::Rng;

/// The bars' sweep, as `Powers::new` takes it: 10 passes from 1 to 1.3, then the best plan's
/// power ± 0.15 (with a top of 2, the sheets', Gschwind's bars lose: 453 bars in excess instead
/// of 346). The sheets' is in their settings.
pub(crate) const BAR_SWEEP: (u32, f64, f64) = (10, 1.3, 0.3);

pub(crate) struct Powers {
    sweep: u32,
    top: f64,
    jitter: f64,
    best: f64,
}

impl Powers {
    /// For a search of `passes` passes, the sweep up to `top`.
    /// For a search of `passes` passes: the first `sweep` from 1 to `top`, the later ones
    /// drawn within `jitter` around the best plan's power.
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

    /// The power of the pass that gave the best plan so far.
    pub fn best(&mut self, power: f64) {
        self.best = power;
    }
}
