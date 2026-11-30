//! The power a pattern's cost is charged to its pieces by, in the sequential value corrections
//! (`linear/svc.rs`, `sheet/svc.rs`; docs/model/packing.md#sheets): a piece's share is its size
//! raised to it. The higher the power, the more the larger pieces are charged, so the sooner they
//! are laid, before the small ones that would fill around them run out. How high pays depends on
//! the cut list: the first passes sweep it, the later ones draw it around the best plan's.

use crate::rng::Rng;

/// The passes sweeping the power from 1 to the top.
const SWEEP: u32 = 10;
/// The top of the sweep: pieces a few to a sheet need a high power, bars a low one (with a
/// top of 2, Gschwind's bars lose to a top of 1.3: 453 bars in excess instead of 346).
pub(crate) const SHEET_TOP: f64 = 2.0;
pub(crate) const BAR_TOP: f64 = 1.3;
/// How far from the best plan's power the later passes draw theirs.
const JITTER: f64 = 0.3;

pub(crate) struct Powers {
    sweep: u32,
    top: f64,
    best: f64,
}

impl Powers {
    /// For a search of `passes` passes, the sweep up to `top`.
    pub fn new(passes: u32, top: f64) -> Powers {
        Powers { sweep: SWEEP.min(passes), top, best: 1.0 }
    }

    /// The power of pass `pass`.
    pub fn of(&self, pass: u32, rng: &mut Rng) -> f64 {
        if pass < self.sweep {
            1.0 + (self.top - 1.0) * f64::from(pass) / f64::from(self.sweep.max(2) - 1)
        } else {
            (self.best + JITTER * (rng.unit() - 0.5)).max(1.0)
        }
    }

    /// The power of the pass that gave the best plan so far.
    pub fn best(&mut self, power: f64) {
        self.best = power;
    }
}
