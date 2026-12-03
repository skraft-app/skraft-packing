//! Cutting and packing: lengths cut from bars (`linear`), parts on sheets (`sheet`), cut by guillotine
//! cuts (`sheet::guillotine`) or laid freely (`sheet::rectangle`). Every problem has the same
//! instance and solution (`Instance`, `Solution`), generic over the problem (`Problem`), and the
//! same functions: a solver, a checker, a lower bound on the number of bars or sheets, a cost bound.
//! No document, no GPU, no clock: the same code runs natively and in a web worker
//! (docs/model/packing.md).
//!
//! Lengths are integers, in whatever unit the caller chooses (a tenth of a millimetre for the
//! app): the solvers compare and add them, never divide them, so a solution is exact.

use std::fmt::Debug;

mod knapsack;
pub mod linear;
mod power;
pub mod sheet;

/// A length, in the caller's unit.
pub type Length = i64;

/// A price, in the caller's unit: by default a stock's length or area (decision 0002).
pub type Cost = i64;

/// What a problem type brings to the common instance and solution (decision 0005): its stock, its
/// items, the offcuts it keeps, what a bin of its solution holds, its solver's settings; the type
/// itself is its own rules (`Instance::rules`).
pub trait Problem: Sized + Debug + Clone + PartialEq + Eq {
    type Stock: Stock;
    type Item: Debug + Clone + Copy + PartialEq + Eq;
    /// The smallest offcut worth keeping.
    type Keep: Debug + Clone + Copy + PartialEq + Eq;
    /// What a bin of a solution holds: its pieces, its cut tree.
    type Layout: Debug + Clone + PartialEq + Eq;
    type Settings: Debug + Clone + Default;

    /// Checks the instance can be solved: a stock, positive sizes, every item in some bin.
    fn validate(instance: &Instance<Self>) -> Result<(), PackingError>;
    fn solve_with(instance: &Instance<Self>, settings: &Self::Settings) -> Result<Solution<Self>, PackingError>;
    fn check(instance: &Instance<Self>, solution: &Solution<Self>) -> Result<(), PackingError>;
    fn lower_bound(instance: &Instance<Self>) -> u64;
    fn cost_bound(instance: &Instance<Self>) -> Cost;
    /// How much of its bar or sheet a layout's pieces take: their lengths or their areas.
    fn filled(instance: &Instance<Self>, layout: &Self::Layout) -> i64;
}

/// A bar or a sheet on the shelves.
pub trait Stock: Debug + Clone + Copy + PartialEq + Eq {
    /// What one costs.
    fn cost(&self) -> Cost;
    /// Whether it is an offcut kept from an earlier solution rather than a format bought.
    fn is_offcut(&self) -> bool;
}

/// Pieces to cut or lay, taken from the stock.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(bound(
        serialize = "P: serde::Serialize, P::Stock: serde::Serialize, P::Item: serde::Serialize, P::Keep: serde::Serialize",
        deserialize = "P: serde::Deserialize<'de>, P::Stock: serde::Deserialize<'de>, P::Item: serde::Deserialize<'de>, P::Keep: serde::Deserialize<'de>"
    ))
)]
pub struct Instance<P: Problem> {
    /// The bars or sheets that may be used: formats and offcuts.
    pub stock: Vec<P::Stock>,
    /// The least length between two pieces: a saw's kerf, a tool's diameter.
    pub spacing: Length,
    /// The least length between an end of a bar, or an edge of a sheet, and its pieces: what a
    /// saw trims off, its cut included.
    pub margin: Length,
    /// The smallest offcut worth keeping: at equal cost, the solution whose kept offcuts are
    /// largest is preferred (decision 0002). `None` counts the bins alone, as the literature does.
    pub keep: Option<P::Keep>,
    pub items: Vec<P::Item>,
    /// The problem's own rules: the guillotine's stages and first cuts, nothing for the others.
    pub rules: P,
}

impl<P: Problem> Instance<P> {
    /// Checks the instance can be solved: a stock, positive sizes, every item in some bin.
    pub fn validate(&self) -> Result<(), PackingError> {
        P::validate(self)
    }

    /// What a solution costs: its bins' stocks.
    pub fn cost(&self, solution: &Solution<P>) -> Cost {
        solution.bins.iter().map(|bin| self.stock[bin.stock].cost()).sum()
    }
}

/// The bins used.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(bound(serialize = "P::Layout: serde::Serialize", deserialize = "P::Layout: serde::Deserialize<'de>"))
)]
pub struct Solution<P: Problem> {
    pub bins: Vec<Bin<P>>,
}

impl<P: Problem> Default for Solution<P> {
    fn default() -> Self {
        Solution { bins: Vec::new() }
    }
}

/// A bar or a sheet used: which stock, what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(bound(serialize = "P::Layout: serde::Serialize", deserialize = "P::Layout: serde::Deserialize<'de>"))
)]
pub struct Bin<P: Problem> {
    pub stock: usize,
    pub layout: P::Layout,
}

/// The best solution of the problem's solver, with its default settings.
pub fn solve<P: Problem>(instance: &Instance<P>) -> Result<Solution<P>, PackingError> {
    solve_with(instance, &P::Settings::default())
}

/// `solve` with its settings.
pub fn solve_with<P: Problem>(instance: &Instance<P>, settings: &P::Settings) -> Result<Solution<P>, PackingError> {
    let mut solution = P::solve_with(instance, settings)?;
    order_bins(instance, &mut solution);
    Ok(solution)
}

/// The bins in the workshop's order (docs/model/packing.md#the-crate): the offcuts kept first,
/// then by stock in the instance's order, each stock's the fullest first; on a tie, the solver's
/// order.
fn order_bins<P: Problem>(instance: &Instance<P>, solution: &mut Solution<P>) {
    solution
        .bins
        .sort_by_cached_key(|bin| (!instance.stock[bin.stock].is_offcut(), bin.stock, std::cmp::Reverse(P::filled(instance, &bin.layout))));
}

/// Checks `solution` is one of `instance`'s: every piece placed as many times as its copies, within
/// the margins, the spacing kept, the problem's rules followed, no more copies of a stock used
/// than there are.
pub fn check<P: Problem>(instance: &Instance<P>, solution: &Solution<P>) -> Result<(), PackingError> {
    P::check(instance, solution)
}

/// The fewest bins of one format any solution takes.
pub fn lower_bound<P: Problem>(instance: &Instance<P>) -> u64 {
    P::lower_bound(instance)
}

/// The least any solution costs: the solvers stop when they reach it.
pub fn cost_bound<P: Problem>(instance: &Instance<P>) -> Cost {
    P::cost_bound(instance)
}

/// Why an instance has no solution, or why a solution is not one of its instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackingError {
    /// The stock has no room (a length or a side not positive), or the spacing is negative.
    InvalidStock,
    /// The item's size is not positive.
    InvalidItem(usize),
    /// The item fits on no bar or sheet, in any orientation allowed.
    ItemTooLarge(usize),
    /// The solution places the item a number of times other than its copies.
    WrongCount { item: usize, placed: u64, copies: u64 },
    /// A piece out of its bar or sheet, or turned when the item may not be.
    OutOfStock { bin: usize, item: usize },
    /// The pieces of a bin overlap, or are closer than the spacing, or (sheets) cannot be cut
    /// apart by guillotine cuts.
    NotSeparable { bin: usize },
    /// A sheet's tree has more stages of cuts than allowed, or a cut past the last stage that
    /// is not a recut.
    TooManyStages { bin: usize },
    /// A sheet's first cuts run against `first_cuts`, the first stage left without a cut
    /// although no piece spans the sheet (`skip_first_stage` off).
    WrongFirstCuts { bin: usize },
    /// The stock runs out before every piece is placed.
    NotEnoughStock,
    /// A solution uses more copies of the stock than there are.
    StockExceeded(usize),
    /// A solution names a stock the instance does not have.
    UnknownStock(usize),
    /// A piece names an item the instance does not have.
    UnknownItem(usize),
}

/// A small reproducible generator (xorshift64): the solvers' randomness comes from a seed, so
/// a run gives the same solution every time.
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

/// A quick hash for the searches' sets: words multiplied and rotated, as rustc's. It may only
/// tell what is in a set, never order anything.
pub(crate) mod hash {
    use std::hash::{BuildHasherDefault, Hasher};

    pub(crate) type QuickHash = BuildHasherDefault<QuickHasher>;

    #[derive(Default)]
    pub(crate) struct QuickHasher(u64);

    impl Hasher for QuickHasher {
        fn finish(&self) -> u64 {
            // The table takes the top bits and the low ones: mixed once more.
            self.0 ^ (self.0 >> 32)
        }

        fn write(&mut self, bytes: &[u8]) {
            for chunk in bytes.chunks(8) {
                let mut word = [0; 8];
                word[..chunk.len()].copy_from_slice(chunk);
                self.write_u64(u64::from_le_bytes(word));
            }
        }

        fn write_u64(&mut self, word: u64) {
            self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
        }

        fn write_i64(&mut self, word: i64) {
            self.write_u64(word as u64);
        }

        fn write_usize(&mut self, word: usize) {
            self.write_u64(word as u64);
        }
    }
}
