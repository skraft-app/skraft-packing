//! Lengths cut from bars of one length: the one-dimensional cutting stock problem
//! (docs/model/packing.md#lengths).
//!
//! The kerf is handled by a classic transformation: every piece takes its length plus the
//! kerf, and the bar its length plus the kerf (its last piece needs no cut after it). The
//! solvers and the bound work on these effective lengths.

mod group;
mod local;
mod svc;

use crate::{Length, PackingError};

/// Pieces to cut from bars, as many bars as needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinearInstance {
    /// The bars' length.
    pub bar: Length,
    /// The width of a cut, lost between two pieces.
    pub kerf: Length,
    /// What is cut off each end of a bar before its pieces, the cut's kerf included.
    pub trim: Length,
    pub items: Vec<LinearItem>,
}

/// A length wanted, `copies` times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinearItem {
    pub length: Length,
    pub copies: u32,
}

/// The bars used, each with its pieces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinearPlan {
    pub bars: Vec<Vec<Piece>>,
}

/// A piece of a bar: which item, from where along the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    pub item: usize,
    pub offset: Length,
}

impl LinearInstance {
    /// Checks the instance can be solved: positive sizes, every item on a bar.
    pub fn validate(&self) -> Result<(), PackingError> {
        if self.bar <= 0 || self.kerf < 0 || self.trim < 0 || self.usable() <= 0 {
            return Err(PackingError::InvalidStock);
        }
        for (i, item) in self.items.iter().enumerate() {
            if item.length <= 0 {
                return Err(PackingError::InvalidItem(i));
            }
            if item.length > self.usable() {
                return Err(PackingError::ItemTooLarge(i));
            }
        }
        Ok(())
    }

    /// The length of a bar the pieces may take: between its trims.
    pub fn usable(&self) -> Length {
        self.bar - 2 * self.trim
    }

    /// How many pieces in all.
    pub fn number_of_pieces(&self) -> u64 {
        self.items.iter().map(|item| u64::from(item.copies)).sum()
    }

    /// The pieces one by one, longest first (ties by item, so the order is reproducible).
    fn pieces_decreasing(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.items.len()).collect();
        order.sort_by(|&a, &b| self.items[b].length.cmp(&self.items[a].length).then(a.cmp(&b)));
        order.into_iter().flat_map(|i| std::iter::repeat_n(i, self.items[i].copies as usize)).collect()
    }
}

/// The fewest bars any plan needs: the better of the continuous bound (L1) and Martello and
/// Toth's L2, which counts the pieces too long to share a bar.
pub fn lower_bound(instance: &LinearInstance) -> u64 {
    let capacity = instance.usable() + instance.kerf;
    // Effective lengths with their copies, longest first.
    let mut sizes: Vec<(Length, u64)> =
        instance.items.iter().filter(|item| item.copies > 0).map(|item| (item.length + instance.kerf, u64::from(item.copies))).collect();
    sizes.sort_by_key(|&(s, _)| std::cmp::Reverse(s));
    let total: i128 = sizes.iter().map(|&(s, n)| s as i128 * n as i128).sum();
    let l1 = div_ceil(total, capacity as i128);

    // L2(k): the pieces longer than C − k take a bar each, those in (C/2, C − k] too; the
    // pieces in [k, C/2] fill what the latter leave, then whole bars.
    let mut best = l1;
    let mut thresholds: Vec<Length> = sizes.iter().map(|&(s, _)| s).filter(|&s| 2 * s <= capacity).collect();
    thresholds.push(0);
    thresholds.dedup();
    for k in thresholds {
        let (mut n1, mut n2, mut sum2, mut sum3) = (0u64, 0u64, 0i128, 0i128);
        for &(s, n) in &sizes {
            if s > capacity - k {
                n1 += n;
            } else if 2 * s > capacity {
                n2 += n;
                sum2 += s as i128 * n as i128;
            } else if s >= k {
                sum3 += s as i128 * n as i128;
            }
        }
        let room = n2 as i128 * capacity as i128 - sum2;
        let extra = if sum3 > room { div_ceil(sum3 - room, capacity as i128) } else { 0 };
        best = best.max(n1 + n2 + extra);
    }
    best
}

fn div_ceil(a: i128, b: i128) -> u64 {
    ((a + b - 1) / b) as u64
}

/// Which bar a piece goes on, among those that have room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    /// The first opened.
    First,
    /// The one left with the least room.
    Best,
}

/// Places the pieces longest first, each on a bar chosen by `fit`, a new bar when none has room.
pub fn fit_decreasing(instance: &LinearInstance, fit: Fit) -> Result<LinearPlan, PackingError> {
    instance.validate()?;
    let mut plan = LinearPlan::default();
    // Where the next piece of each bar starts.
    let mut ends: Vec<Length> = Vec::new();
    for item in instance.pieces_decreasing() {
        let length = instance.items[item].length;
        let fits = |end: Length| end + length <= instance.usable();
        let chosen = match fit {
            Fit::First => ends.iter().position(|&end| fits(end)),
            Fit::Best => (0..ends.len()).filter(|&b| fits(ends[b])).max_by_key(|&b| (ends[b], std::cmp::Reverse(b))),
        };
        let bar = chosen.unwrap_or_else(|| {
            ends.push(0);
            plan.bars.push(Vec::new());
            ends.len() - 1
        });
        plan.bars[bar].push(Piece { item, offset: instance.trim + ends[bar] });
        ends[bar] += length + instance.kerf;
    }
    Ok(plan)
}

/// How long the bars' searches go on. Their work is counted, not timed: no clock, and a run
/// gives the same plan every time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearSettings {
    /// Passes of the value correction, each a whole plan.
    pub passes: u32,
    /// Nodes the search for one pattern may visit before it keeps the best found.
    pub pattern_nodes: u32,
    /// Nodes all the pattern searches may visit: no pass starts beyond.
    pub budget: u64,
    /// Work the exchanges emptying bars may do.
    pub local_budget: u64,
    pub seed: u64,
}

impl Default for LinearSettings {
    fn default() -> Self {
        LinearSettings { passes: 200, pattern_nodes: 20_000, budget: 20_000_000, local_budget: 20_000_000, seed: 0x5eed }
    }
}

/// The best plan of the solvers: first fit and best fit decreasing, then, while above the lower
/// bound, the sequential value correction and exchanges emptying bars.
pub fn solve(instance: &LinearInstance) -> Result<LinearPlan, PackingError> {
    solve_with(instance, &LinearSettings::default())
}

/// `solve` with its settings.
pub fn solve_with(instance: &LinearInstance, settings: &LinearSettings) -> Result<LinearPlan, PackingError> {
    let first = fit_decreasing(instance, Fit::First)?;
    let best = fit_decreasing(instance, Fit::Best)?;
    let greedy = if best.bars.len() < first.bars.len() { best } else { first };
    let bound = lower_bound(instance);
    if greedy.bars.len() as u64 <= bound {
        return Ok(greedy);
    }
    let groups = group::groups(instance);
    let mut bars = match svc::sequential_value_correction(instance, &groups, settings, bound, greedy.bars.len() as u64).0 {
        Some(bars) => bars,
        None => group::to_bars(instance, &groups, &greedy),
    };
    if bars.len() as u64 > bound {
        let lengths: Vec<Length> = groups.iter().map(|g| g.length).collect();
        local::eliminate(&mut bars, &lengths, instance.usable() + instance.kerf, bound, settings.local_budget);
    }
    Ok(group::to_plan(instance, &groups, &bars))
}

/// Checks `plan` cuts exactly the instance's pieces from its bars, the kerf between them.
pub fn check(instance: &LinearInstance, plan: &LinearPlan) -> Result<(), PackingError> {
    instance.validate()?;
    let mut placed = vec![0u64; instance.items.len()];
    for (b, bar) in plan.bars.iter().enumerate() {
        let mut pieces: Vec<(Length, Length, usize)> = Vec::with_capacity(bar.len());
        for piece in bar {
            let item = instance.items.get(piece.item).ok_or(PackingError::UnknownItem(piece.item))?;
            if piece.offset < instance.trim || piece.offset + item.length > instance.bar - instance.trim {
                return Err(PackingError::OutOfStock { bin: b, item: piece.item });
            }
            placed[piece.item] += 1;
            pieces.push((piece.offset, item.length, piece.item));
        }
        pieces.sort();
        if pieces.windows(2).any(|w| w[1].0 < w[0].0 + w[0].1 + instance.kerf) {
            return Err(PackingError::NotSeparable { bin: b });
        }
    }
    for (i, item) in instance.items.iter().enumerate() {
        if placed[i] != u64::from(item.copies) {
            return Err(PackingError::WrongCount { item: i, placed: placed[i], copies: u64::from(item.copies) });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(bar: Length, kerf: Length, items: &[(Length, u32)]) -> LinearInstance {
        LinearInstance { bar, kerf, trim: 0, items: items.iter().map(|&(length, copies)| LinearItem { length, copies }).collect() }
    }

    #[test]
    fn trims_take_both_ends() {
        // 100 − 2 × 5 = 90 = 3 × 30: one bar, the first piece after the trim.
        let inst = LinearInstance { trim: 5, ..instance(100, 0, &[(30, 3)]) };
        let plan = solve(&inst).unwrap();
        assert_eq!(plan.bars.len(), 1);
        assert_eq!(plan.bars[0].iter().map(|p| p.offset).min(), Some(5));
        check(&inst, &plan).unwrap();
        let on_the_trim = LinearPlan { bars: vec![vec![Piece { item: 0, offset: 0 }]] };
        assert_eq!(
            check(&LinearInstance { trim: 5, ..instance(100, 0, &[(30, 1)]) }, &on_the_trim),
            Err(PackingError::OutOfStock { bin: 0, item: 0 })
        );
        assert_eq!(solve(&LinearInstance { trim: 5, ..instance(100, 0, &[(95, 1)]) }), Err(PackingError::ItemTooLarge(0)));
    }

    #[test]
    fn exact_fill_needs_no_kerf_after_the_last_piece() {
        // 3 × 30 + 2 kerfs of 5 = 100.
        let inst = instance(100, 5, &[(30, 3)]);
        let plan = solve(&inst).unwrap();
        assert_eq!(plan.bars.len(), 1);
        check(&inst, &plan).unwrap();
        assert_eq!(lower_bound(&inst), 1);
    }

    #[test]
    fn kerf_pushes_a_piece_to_the_next_bar() {
        // 3 × 32 + 2 × 3 = 102 > 100.
        let inst = instance(100, 3, &[(32, 3)]);
        let plan = solve(&inst).unwrap();
        assert_eq!(plan.bars.len(), 2);
        check(&inst, &plan).unwrap();
        assert_eq!(lower_bound(&inst), 2);
    }

    #[test]
    fn l2_counts_the_long_pieces() {
        // Six pieces of 51 on bars of 100: L1 says 4, each needs its own bar.
        let inst = instance(100, 0, &[(51, 6)]);
        assert_eq!(lower_bound(&inst), 6);
        assert_eq!(solve(&inst).unwrap().bars.len(), 6);
    }

    #[test]
    fn a_piece_longer_than_the_bar_is_refused() {
        assert_eq!(solve(&instance(100, 0, &[(50, 1), (101, 1)])), Err(PackingError::ItemTooLarge(1)));
    }

    #[test]
    fn the_checker_refuses_overlaps_and_wrong_counts() {
        let inst = instance(100, 2, &[(40, 2)]);
        let touching = LinearPlan { bars: vec![vec![Piece { item: 0, offset: 0 }, Piece { item: 0, offset: 41 }]] };
        assert_eq!(check(&inst, &touching), Err(PackingError::NotSeparable { bin: 0 }));
        let missing = LinearPlan { bars: vec![vec![Piece { item: 0, offset: 0 }]] };
        assert_eq!(check(&inst, &missing), Err(PackingError::WrongCount { item: 0, placed: 1, copies: 2 }));
    }

    #[test]
    fn random_instances_give_valid_plans_above_the_bound() {
        let mut rng = crate::rng::Rng(7);
        for _ in 0..200 {
            let bar = rng.range(50, 1000);
            let kerf = rng.range(0, 5);
            let trim = rng.range(0, bar / 10);
            let usable = bar - 2 * trim;
            let items: Vec<(Length, u32)> = (0..rng.range(1, 30)).map(|_| (rng.range(1, usable), rng.range(1, 5) as u32)).collect();
            let inst = LinearInstance { trim, ..instance(bar, kerf, &items) };
            let plan = solve(&inst).unwrap();
            check(&inst, &plan).unwrap();
            assert!(plan.bars.len() as u64 >= lower_bound(&inst));
        }
    }
}
