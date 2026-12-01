//! Cutting plans: lengths cut from bars (`linear`), parts cut from sheets by guillotine cuts
//! (`sheet`). Each problem has its instance, its plan, a lower bound on the number of bars or
//! sheets, a checker and a solver. No document, no GPU, no clock: the same code runs natively
//! and in a web worker (docs/model/packing.md).
//!
//! Lengths are integers, in whatever unit the caller chooses (a tenth of a millimetre for the
//! app): the solvers compare and add them, never divide them, so a plan is exact.

mod adaptive;
mod knapsack;
pub mod linear;
mod power;
pub mod sheet;

/// A length, in the caller's unit.
pub type Length = i64;

/// A price, in the caller's unit: by default a stock's length or area (decision 0063).
pub type Cost = i64;

/// Why an instance has no plan, or why a plan is not one of its instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackingError {
    /// The stock has no room (a length or a side not positive), or the kerf is negative.
    InvalidStock,
    /// The item's size is not positive.
    InvalidItem(usize),
    /// The item fits on no bar or sheet, in any orientation allowed.
    ItemTooLarge(usize),
    /// The plan places the item a number of times other than its copies.
    WrongCount { item: usize, placed: u64, copies: u64 },
    /// A piece out of its bar or sheet, or turned when the item may not be.
    OutOfStock { bin: usize, item: usize },
    /// The pieces of a bin overlap, or are closer than the kerf, or (sheets) cannot be cut
    /// apart by guillotine cuts.
    NotSeparable { bin: usize },
    /// A sheet's tree has more stages of cuts than allowed, or a cut past the last stage that
    /// is not a recut.
    TooManyStages { bin: usize },
    /// The stock runs out before every piece is placed.
    NotEnoughStock,
    /// A plan uses more copies of the stock than there are.
    StockExceeded(usize),
    /// A plan names a stock the instance does not have.
    UnknownStock(usize),
    /// A piece names an item the instance does not have.
    UnknownItem(usize),
}

/// A small reproducible generator (xorshift64): the solvers' randomness comes from a seed, so
/// a run gives the same plan every time.
pub(crate) mod rng {
    pub(crate) struct Rng(pub u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        /// A number in `lo..=hi`.
        pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
            lo + (self.next() % (hi - lo + 1) as u64) as i64
        }

        /// A number in `[0, 1)`.
        pub fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
    }
}
