//! The bars on the shelves as the searches see them: each stock's capacity (its usable length
//! plus the spacing), cost and copies; which one a new bar is cut from; each bar brought down to the
//! cheapest stock that still holds it (docs/model/packing.md#lengths).

use super::Linear;
use super::group::{Bar, Bars};
use crate::Instance;
use crate::{Cost, Length};

pub(super) struct Stocks {
    pub capacity: Vec<Length>,
    spacing: Length,
    /// The shortest offcut worth keeping, if any.
    keep: Option<Length>,
    pub cost: Vec<Cost>,
    /// `None`: as many as needed.
    pub copies: Vec<Option<u64>>,
    /// The stocks a new bar is taken from, in turn: the cheapest per length first, then the
    /// longest.
    order: Vec<usize>,
}

impl Stocks {
    pub fn new(instance: &Instance<Linear>) -> Stocks {
        let capacity: Vec<Length> = (0..instance.stock.len()).map(|t| instance.usable(t) + instance.spacing).collect();
        let cost: Vec<Cost> = instance.stock.iter().map(|s| s.cost()).collect();
        let copies = instance.stock.iter().map(|s| s.copies.map(u64::from)).collect();
        let mut order: Vec<usize> = (0..capacity.len()).collect();
        // cost_a / capacity_a < cost_b / capacity_b, in integers.
        order.sort_by(|&a, &b| {
            (cost[a] as i128 * capacity[b] as i128)
                .cmp(&(cost[b] as i128 * capacity[a] as i128))
                .then(capacity[b].cmp(&capacity[a]))
                .then(a.cmp(&b))
        });
        Stocks { capacity, spacing: instance.spacing, keep: instance.keep, cost, copies, order }
    }

    /// The copies of each stock not used by `bars`.
    pub fn left(&self, bars: &Bars) -> Vec<Option<u64>> {
        let mut left = self.copies.clone();
        for bar in bars {
            if let Some(n) = &mut left[bar.stock] {
                *n -= 1;
            }
        }
        left
    }

    /// The stock a new bar holding `need` (with the spacing) is cut from: the first in order with
    /// a copy left and room enough.
    pub fn open(&self, need: Length, left: &[Option<u64>]) -> Option<usize> {
        self.order.iter().copied().find(|&t| self.capacity[t] >= need && left[t].is_none_or(|n| n > 0))
    }

    /// What is left of a bar past its last piece and the cut after it.
    fn offcut(&self, bar: &Bar, lengths: &[Length]) -> Length {
        self.capacity[bar.stock] - bar.fill(lengths) - self.spacing
    }

    /// The value of the offcuts kept: the sum of their lengths squared (decision 0002).
    pub fn kept(&self, bars: &[Bar], lengths: &[Length]) -> i128 {
        let Some(keep) = self.keep else { return 0 };
        bars.iter().map(|bar| self.offcut(bar, lengths)).filter(|&o| o >= keep).map(|o| o as i128 * o as i128).sum()
    }

    /// Whether `a` is a better solution than `b`: cheaper, or as cheap with more kept.
    pub fn better(&self, a: &Bars, b: &Bars, lengths: &[Length]) -> bool {
        let (ca, cb) = (self.total(a), self.total(b));
        ca < cb || (ca == cb && self.kept(a, lengths) > self.kept(b, lengths))
    }

    /// Whether a solution at `target` cost can stop the search: nothing to keep that a search could
    /// still improve.
    pub fn done_at(&self, bars: &Bars, target: Cost) -> bool {
        self.total(bars) <= target && self.keep.is_none()
    }

    pub fn total(&self, bars: &Bars) -> Cost {
        bars.iter().map(|bar| self.cost[bar.stock]).sum()
    }

    /// Each bar moved to the cheapest stock that still holds its pieces, the fullest bars
    /// first.
    pub fn downsize(&self, bars: &mut Bars, lengths: &[Length]) {
        let mut left = self.left(bars);
        let mut order: Vec<usize> = (0..bars.len()).collect();
        order.sort_by_key(|&b| std::cmp::Reverse(bars[b].fill(lengths)));
        for b in order {
            let need = bars[b].fill(lengths);
            if let Some(n) = &mut left[bars[b].stock] {
                *n += 1;
            }
            let cheapest = (0..self.capacity.len())
                .filter(|&t| self.capacity[t] >= need && left[t].is_none_or(|n| n > 0))
                .min_by_key(|&t| (self.cost[t], self.capacity[t], t))
                .expect("its own stock holds it");
            bars[b].stock = cheapest;
            if let Some(n) = &mut left[cheapest] {
                *n -= 1;
            }
        }
    }

    /// The least that `length` (with the spacing) more could cost, cut from the copies `left`,
    /// pieces split at will: the cheapest per length first.
    pub fn fractional(&self, length: i128, left: &[Option<u64>]) -> Cost {
        let mut length = length;
        let mut cost = 0i128;
        for &t in &self.order {
            if length <= 0 {
                break;
            }
            let room = match left[t] {
                Some(n) => (n as i128 * self.capacity[t] as i128).min(length),
                None => length,
            };
            // room × cost / capacity, rounded up.
            cost += (room * self.cost[t] as i128 + self.capacity[t] as i128 - 1) / self.capacity[t] as i128;
            length -= room;
        }
        cost.min(Cost::MAX as i128) as Cost
    }

    /// The bars that free pieces fill, first fit decreasing, each cut from the stock `open`
    /// gives; `None` if the stock runs out.
    pub fn first_fit(&self, pieces: &[usize], lengths: &[Length], left: &mut [Option<u64>]) -> Option<Bars> {
        let mut pieces = pieces.to_vec();
        pieces.sort_by_key(|&g| std::cmp::Reverse(lengths[g]));
        let mut bars: Bars = Vec::new();
        for g in pieces {
            match bars.iter_mut().find(|bar| bar.fill(lengths) + lengths[g] <= self.capacity[bar.stock]) {
                Some(bar) => bar.groups.push(g),
                None => {
                    let t = self.open(lengths[g], left)?;
                    if let Some(n) = &mut left[t] {
                        *n -= 1;
                    }
                    bars.push(Bar { stock: t, groups: vec![g] });
                }
            }
        }
        Some(bars)
    }
}
