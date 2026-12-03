//! Lengths cut from bars: the one-dimensional cutting stock problem, from several stocks at a
//! cost (docs/model/packing.md#lengths, decision 0002).
//!
//! The spacing is handled by a classic transformation: every piece takes its length plus the
//! spacing, and the bar its usable length plus the spacing (its last piece needs no cut after it).
//! The solvers and the bound work on these effective lengths.

mod group;
mod local;
mod stock;
mod svc;
mod triplets;

use crate::{Cost, Instance, Item, Length, PackingError, Problem, Solution, Stock};
use group::Bars;
use stock::Stocks;

/// Pieces cut from bars: no rules of its own. The spacing is the saw's kerf, the margin what it
/// trims off each end, the offcut kept the shortest worth keeping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Linear;

impl Problem for Linear {
    type Stock = LinearStock;
    type Item = LinearItem;
    type Keep = Length;
    type Layout = Vec<Piece>;
    type Settings = LinearSettings;

    fn validate(instance: &Instance<Linear>) -> Result<(), PackingError> {
        validate(instance)
    }

    fn solve_with(instance: &Instance<Linear>, settings: &LinearSettings) -> Result<Solution<Linear>, PackingError> {
        solve_with(instance, settings)
    }

    fn check(instance: &Instance<Linear>, solution: &Solution<Linear>) -> Result<(), PackingError> {
        check(instance, solution)
    }

    fn lower_bound(instance: &Instance<Linear>) -> u64 {
        lower_bound(instance)
    }

    fn cost_bound(instance: &Instance<Linear>) -> Cost {
        cost_bound(instance)
    }

    fn filled(instance: &Instance<Linear>, layout: &Vec<Piece>) -> i64 {
        layout.iter().map(|piece| instance.items[piece.item].length).sum()
    }

    fn pieces(layout: &Vec<Piece>) -> Vec<usize> {
        layout.iter().map(|piece| piece.item).collect()
    }

    fn holds(instance: &Instance<Linear>, t: usize, i: usize) -> bool {
        instance.items[i].length <= instance.usable(t)
    }
}

/// A bar on the shelves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LinearStock {
    pub length: Length,
    /// How many there are; `None`: as many as needed.
    pub copies: Option<u32>,
    /// What one costs; `None`: its length for a format, nothing for an offcut.
    pub cost: Option<Cost>,
    /// An offcut kept from an earlier solution rather than a format bought.
    pub offcut: bool,
}

impl LinearStock {
    /// A format of this length, as many as needed, costing its length.
    pub fn format(length: Length) -> LinearStock {
        LinearStock { length, copies: None, cost: None, offcut: false }
    }

    /// What one costs.
    pub fn cost(&self) -> Cost {
        self.cost.unwrap_or(if self.offcut { 0 } else { self.length })
    }
}

impl Stock for LinearStock {
    fn cost(&self) -> Cost {
        LinearStock::cost(self)
    }

    fn copies(&self) -> Option<u32> {
        self.copies
    }

    fn is_offcut(&self) -> bool {
        self.offcut
    }
}

/// A length wanted, `copies` times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LinearItem {
    pub length: Length,
    pub copies: u32,
}

impl Item for LinearItem {
    fn copies(&self) -> u32 {
        self.copies
    }

    fn with_copies(self, copies: u32) -> Self {
        LinearItem { copies, ..self }
    }
}

/// What is left of a bar past its last piece, long enough to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offcut {
    pub bar: usize,
    pub offset: Length,
    pub length: Length,
}

/// The offcuts of a solution worth keeping: past each bar's last piece and the cut after it, before
/// its margin, at least `keep` long.
pub fn kept_offcuts(instance: &Instance<Linear>, solution: &Solution<Linear>) -> Vec<Offcut> {
    let Some(keep) = instance.keep else { return Vec::new() };
    solution
        .bins
        .iter()
        .enumerate()
        .filter_map(|(b, bar)| {
            let end = bar.layout.iter().map(|p| p.offset + instance.items[p.item].length).max()?;
            let offset = end + instance.spacing;
            let length = instance.stock[bar.stock].length - instance.margin - offset;
            (length >= keep).then_some(Offcut { bar: b, offset, length })
        })
        .collect()
}

/// A piece of a bar: which item, from where along the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Piece {
    pub item: usize,
    pub offset: Length,
}

/// Checks the instance can be solved: a stock, positive sizes.
fn validate(instance: &Instance<Linear>) -> Result<(), PackingError> {
    if instance.stock.is_empty() || instance.spacing < 0 || instance.margin < 0 {
        return Err(PackingError::InvalidStock);
    }
    if instance.stock.iter().any(|s| s.length - 2 * instance.margin <= 0 || s.cost.is_some_and(|c| c < 0)) {
        return Err(PackingError::InvalidStock);
    }
    if let Some(i) = instance.items.iter().position(|item| item.length <= 0) {
        return Err(PackingError::InvalidItem(i));
    }
    Ok(())
}

impl Instance<Linear> {
    /// The length of a bar of stock `t` the pieces may take: between its trims.
    pub fn usable(&self, t: usize) -> Length {
        self.stock[t].length - 2 * self.margin
    }

    /// How many pieces in all.
    pub fn number_of_pieces(&self) -> u64 {
        self.items.iter().map(|item| u64::from(item.copies)).sum()
    }
}

/// The fewest bars any solution needs: the better of the continuous bound (L1) and Martello and
/// Toth's L2, which counts the pieces too long to share a bar — on the longest stock.
pub(crate) fn lower_bound(instance: &Instance<Linear>) -> u64 {
    let capacity = (0..instance.stock.len()).map(|t| instance.usable(t)).max().unwrap_or(0) + instance.spacing;
    // Effective lengths with their copies, longest first.
    let mut sizes: Vec<(Length, u64)> =
        instance.items.iter().filter(|item| item.copies > 0).map(|item| (item.length + instance.spacing, u64::from(item.copies))).collect();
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

/// The least any solution costs: with one format alone, its cost times the fewest bars; else the
/// cheapest stock per length first, pieces split at will.
pub(crate) fn cost_bound(instance: &Instance<Linear>) -> Cost {
    if let [only] = instance.stock.as_slice()
        && only.copies.is_none()
    {
        return only.cost() * lower_bound(instance) as Cost;
    }
    let stocks = Stocks::new(instance);
    let total: i128 = instance.items.iter().map(|item| (item.length + instance.spacing) as i128 * i128::from(item.copies)).sum();
    stocks.fractional(total, &stocks.copies)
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

/// Places the pieces longest first, each on a bar chosen by `fit`, a new bar when none has room
/// — cut from the cheapest stock per length that holds it, the piece left out when none has a
/// copy left —; then each bar moved to the cheapest stock that still holds its pieces.
pub fn fit_decreasing(instance: &Instance<Linear>, fit: Fit) -> Result<Solution<Linear>, PackingError> {
    instance.validate()?;
    let groups = group::groups(instance);
    let stocks = Stocks::new(instance);
    let demand: Vec<u64> = groups.iter().map(|g| g.demand).collect();
    let mut bars = fit_groups(&groups, &stocks, fit, &demand, Vec::new());
    stocks.downsize(&mut bars, &groups.iter().map(|g| g.length).collect::<Vec<_>>());
    Ok(group::to_solution(instance, &groups, &bars))
}

/// `demand` more pieces of each group laid on `bars` by `fit`, new bars opened from the stock they
/// leave, a piece left out when no stock left holds it.
fn fit_groups(groups: &[group::Group], stocks: &Stocks, fit: Fit, demand: &[u64], mut bars: Bars) -> Bars {
    let lengths: Vec<Length> = groups.iter().map(|g| g.length).collect();
    let mut left = stocks.left(&bars);
    let mut fills: Vec<Length> = bars.iter().map(|bar| bar.fill(&lengths)).collect();
    for (g, group) in groups.iter().enumerate() {
        for _ in 0..demand[g] {
            let fits = |b: usize| fills[b] + group.length <= stocks.capacity[bars[b].stock];
            let chosen = match fit {
                Fit::First => (0..bars.len()).find(|&b| fits(b)),
                Fit::Best => (0..bars.len()).filter(|&b| fits(b)).min_by_key(|&b| (stocks.capacity[bars[b].stock] - fills[b], b)),
            };
            let b = match chosen {
                Some(b) => b,
                None => {
                    let Some(t) = stocks.open(group.length, &left) else { continue };
                    if let Some(n) = &mut left[t] {
                        *n -= 1;
                    }
                    bars.push(group::Bar { stock: t, groups: Vec::new() });
                    fills.push(0);
                    bars.len() - 1
                }
            };
            bars[b].groups.push(g);
            fills[b] += group.length;
        }
    }
    bars
}

/// How long the bars' searches go on. Their work is counted, not timed: no clock, and a run
/// gives the same solution every time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinearSettings {
    /// Passes of the value correction, each a whole solution.
    pub passes: u32,
    /// Nodes the search for one pattern may visit before it keeps the best found.
    pub pattern_nodes: u32,
    /// Nodes all the pattern searches may visit: no pass starts beyond.
    pub budget: u64,
    /// Work the exchanges emptying bars may do.
    pub local_budget: u64,
    pub seed: u64,

    // How the searches search: each tuned on the bench (docs/model/packing.md#bench).
    /// The value correction's power (`power.rs`): swept from 1 to `power_top` over the first
    /// `power_sweep` passes, then drawn within `power_jitter` around the best solution's.
    pub power_sweep: u32,
    pub power_top: f64,
    pub power_jitter: f64,
    /// The exchanges: how many of the least filled bars an attempt empties, at most; how many
    /// exchanges leaving a bar as full one descent may make — they do not shrink what is free,
    /// so they could go round in circles.
    pub most_emptied: u32,
    pub sideways: u32,
    /// The triplets filling bars exactly: groups its search may look at, all its restarts
    /// together; nodes it visits before it restarts.
    pub triplet_budget: u64,
    pub triplet_nodes: u32,
}

impl Default for LinearSettings {
    fn default() -> Self {
        LinearSettings {
            passes: 200,
            pattern_nodes: 20_000,
            budget: 20_000_000,
            local_budget: 20_000_000,
            seed: 0x5eed,
            power_sweep: 10,
            power_top: 1.3,
            power_jitter: 0.3,
            most_emptied: 3,
            sideways: 200,
            triplet_budget: 200_000_000,
            triplet_nodes: 1_000,
        }
    }
}

/// `solve_with` with the default settings.
#[cfg(test)]
pub(crate) fn solve(instance: &Instance<Linear>) -> Result<Solution<Linear>, PackingError> {
    solve_with(instance, &LinearSettings::default())
}

/// The cheapest solution of the solvers: first fit and best fit decreasing, then, while above the
/// cost bound, the sequential value correction and exchanges emptying bars. When the fits leave
/// pieces out, the searches improve their solution of the pieces they place, then those left out
/// are laid on the stock left (decision 0006).
pub(crate) fn solve_with(instance: &Instance<Linear>, settings: &LinearSettings) -> Result<Solution<Linear>, PackingError> {
    instance.validate()?;
    let groups = group::groups(instance);
    let stocks = Stocks::new(instance);
    let lengths: Vec<Length> = groups.iter().map(|g| g.length).collect();
    let demand: Vec<u64> = groups.iter().map(|g| g.demand).collect();
    let fit = |fit: Fit| {
        let mut bars = fit_groups(&groups, &stocks, fit, &demand, Vec::new());
        stocks.downsize(&mut bars, &lengths);
        bars
    };
    let (first, best) = (fit(Fit::First), fit(Fit::Best));
    // The one placing the most length (with the spacing), then the better (decision 0006).
    let placed = |bars: &Bars| bars.iter().map(|bar| bar.fill(&lengths)).sum::<Length>();
    let (p_first, p_best) = (placed(&first), placed(&best));
    let bars = if p_best > p_first || (p_best == p_first && stocks.better(&best, &first, &lengths)) { best } else { first };
    let start = group::to_solution(instance, &groups, &bars);
    if instance.complete(&start) {
        return Ok(improve(instance, &groups, &stocks, bars, settings));
    }
    // The searches on the pieces placed, as an instance of their own: its groups, its bars.
    let reduced = instance.reduced_to(&start);
    let reduced_groups = group::groups(&reduced);
    let reduced_bars = group::to_bars(&reduced_groups, &start);
    let mut solution = improve(&reduced, &reduced_groups, &stocks, reduced_bars, settings);
    // The pieces left out laid on the bars, then on the stock they leave: the searches may free one.
    let mut bars = group::to_bars(&groups, &solution);
    let mut left: Vec<u64> = demand.clone();
    for bar in &bars {
        for &g in &bar.groups {
            left[g] -= 1;
        }
    }
    bars = fit_groups(&groups, &stocks, Fit::First, &left, bars);
    solution = group::to_solution(instance, &groups, &bars);
    Ok(solution)
}

/// The searches from the fits' solution `bars`, which places every piece of `instance`.
fn improve(
    instance: &Instance<Linear>,
    groups: &[group::Group],
    stocks: &Stocks,
    mut bars: Bars,
    settings: &LinearSettings,
) -> Solution<Linear> {
    let lengths: Vec<Length> = groups.iter().map(|g| g.length).collect();
    let bound = cost_bound(instance);
    if !stocks.done_at(&bars, bound) {
        // No solution is better: as few bars as can be, and nothing left of them to keep.
        if let Some(perfect) = triplets::perfect(groups, stocks, settings.triplet_budget, settings.triplet_nodes, settings.seed) {
            return group::to_solution(instance, groups, &perfect);
        }
        if let Some(better) = svc::sequential_value_correction(groups, stocks, settings, bound, &bars).0 {
            bars = better;
        }
        if stocks.total(&bars) > bound {
            local::eliminate(&mut bars, &lengths, stocks, bound, settings, settings.local_budget);
        }
        if instance.keep.is_some() {
            local::concentrate(&mut bars, &lengths, stocks, settings.local_budget);
        }
    }
    group::to_solution(instance, groups, &bars)
}

/// Checks `solution` cuts the instance's pieces from its bars, as many as `crate::check_counts`
/// asks: each bar from a stock with a copy left, its pieces between its trims, the spacing between them.
pub(crate) fn check(instance: &Instance<Linear>, solution: &Solution<Linear>) -> Result<(), PackingError> {
    instance.validate()?;
    let mut placed = vec![0u64; instance.items.len()];
    let mut used = vec![0u64; instance.stock.len()];
    for (b, bar) in solution.bins.iter().enumerate() {
        let stock = instance.stock.get(bar.stock).ok_or(PackingError::UnknownStock(bar.stock))?;
        used[bar.stock] += 1;
        let mut pieces: Vec<(Length, Length, usize)> = Vec::with_capacity(bar.layout.len());
        for piece in &bar.layout {
            let item = instance.items.get(piece.item).ok_or(PackingError::UnknownItem(piece.item))?;
            if piece.offset < instance.margin || piece.offset + item.length > stock.length - instance.margin {
                return Err(PackingError::OutOfStock { bin: b, item: piece.item });
            }
            placed[piece.item] += 1;
            pieces.push((piece.offset, item.length, piece.item));
        }
        pieces.sort();
        if pieces.windows(2).any(|w| w[1].0 < w[0].0 + w[0].1 + instance.spacing) {
            return Err(PackingError::NotSeparable { bin: b });
        }
    }
    crate::check_counts(instance, &placed, &used)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bin, Reason, Unplaced};

    fn instance(bar: Length, spacing: Length, items: &[(Length, u32)]) -> Instance<Linear> {
        Instance {
            stock: vec![LinearStock::format(bar)],
            spacing,
            margin: 0,
            keep: None,
            items: items.iter().map(|&(length, copies)| LinearItem { length, copies }).collect(),
            rules: Linear,
        }
    }

    /// Short searches, for the many random instances.
    fn quick() -> LinearSettings {
        LinearSettings { passes: 20, pattern_nodes: 2_000, budget: 200_000, local_budget: 200_000, seed: 1, ..LinearSettings::default() }
    }

    fn offsets(bar: &Bin<Linear>) -> Vec<Length> {
        bar.layout.iter().map(|p| p.offset).collect()
    }

    #[test]
    fn margin_takes_both_ends() {
        // 100 − 2 × 5 = 90 = 3 × 30: one bar, the first piece after the margin.
        let inst = Instance { margin: 5, ..instance(100, 0, &[(30, 3)]) };
        let solution = solve(&inst).unwrap();
        assert_eq!(solution.bins.len(), 1);
        assert_eq!(offsets(&solution.bins[0]).into_iter().min(), Some(5));
        check(&inst, &solution).unwrap();
        let on_the_margin = Solution { bins: vec![Bin { stock: 0, layout: vec![Piece { item: 0, offset: 0 }] }] };
        assert_eq!(
            check(&Instance { margin: 5, ..instance(100, 0, &[(30, 1)]) }, &on_the_margin),
            Err(PackingError::OutOfStock { bin: 0, item: 0 })
        );
        let too_long = Instance { margin: 5, ..instance(100, 0, &[(95, 1)]) };
        assert_eq!(solve(&too_long).unwrap().bins, Vec::new());
    }

    #[test]
    fn exact_fill_needs_no_spacing_after_the_last_piece() {
        // 3 × 30 + 2 spacings of 5 = 100.
        let inst = instance(100, 5, &[(30, 3)]);
        let solution = solve(&inst).unwrap();
        assert_eq!(solution.bins.len(), 1);
        check(&inst, &solution).unwrap();
        assert_eq!(lower_bound(&inst), 1);
    }

    #[test]
    fn spacing_pushes_a_piece_to_the_next_bar() {
        // 3 × 32 + 2 × 3 = 102 > 100.
        let inst = instance(100, 3, &[(32, 3)]);
        let solution = solve(&inst).unwrap();
        assert_eq!(solution.bins.len(), 2);
        check(&inst, &solution).unwrap();
        assert_eq!(lower_bound(&inst), 2);
    }

    #[test]
    fn l2_counts_the_long_pieces() {
        // Six pieces of 51 on bars of 100: L1 says 4, each needs its own bar.
        let inst = instance(100, 0, &[(51, 6)]);
        assert_eq!(lower_bound(&inst), 6);
        assert_eq!(solve(&inst).unwrap().bins.len(), 6);
    }

    #[test]
    fn a_piece_longer_than_the_bar_is_left_out() {
        let inst = instance(100, 0, &[(50, 1), (101, 1)]);
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(solution.bins.len(), 1);
        assert_eq!(crate::unplaced(&inst, &solution), vec![Unplaced { item: 1, copies: 1, reason: Reason::TooLarge }]);
    }

    #[test]
    fn the_checker_refuses_overlaps_and_wrong_counts() {
        let inst = instance(100, 2, &[(40, 2)]);
        let bar = |pieces: Vec<Piece>| Solution { bins: vec![Bin { stock: 0, layout: pieces }] };
        let touching = bar(vec![Piece { item: 0, offset: 0 }, Piece { item: 0, offset: 41 }]);
        assert_eq!(check(&inst, &touching), Err(PackingError::NotSeparable { bin: 0 }));
        let missing = bar(vec![Piece { item: 0, offset: 0 }]);
        assert_eq!(check(&inst, &missing), Err(PackingError::WrongCount { item: 0, placed: 1, copies: 2 }));
    }

    #[test]
    fn offcuts_on_the_shelf_go_first() {
        // Two offcuts of 60, free, then bars of 200: the piece of 160 takes a bar, the two
        // pieces of 50 the offcuts.
        let offcut = LinearStock { length: 60, copies: Some(2), cost: None, offcut: true };
        let inst = Instance { stock: vec![LinearStock::format(200), offcut], ..instance(200, 0, &[(50, 2), (160, 1)]) };
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(inst.cost(&solution), 200);
        assert_eq!(solution.bins.iter().filter(|b| b.stock == 1).count(), 2);
    }

    #[test]
    fn the_cheaper_mix_of_formats_wins() {
        // Pieces of 90 and 40: one bar of 200 costs 200, a bar of 100 and one of 50 cost 150.
        let formats = vec![LinearStock::format(200), LinearStock::format(100), LinearStock::format(50)];
        let inst = Instance { stock: formats, ..instance(200, 0, &[(90, 1), (40, 1)]) };
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(inst.cost(&solution), 150);
        // At a price, the long bar is cheaper.
        let mut priced = inst.clone();
        priced.stock[0].cost = Some(100);
        let solution = solve(&priced).unwrap();
        assert_eq!(priced.cost(&solution), 100);
    }

    #[test]
    fn offcuts_worth_keeping_gather() {
        // Pieces of 60, 30 and 30 on bars of 100: two bars either way. Kept from 50 on, the
        // solution leaves one offcut of 70 rather than two of 40.
        let inst = Instance { keep: Some(50), ..instance(100, 0, &[(60, 1), (30, 2)]) };
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(solution.bins.len(), 2);
        let kept = kept_offcuts(&inst, &solution);
        assert_eq!(kept.iter().map(|o| o.length).collect::<Vec<_>>(), vec![70]);
        assert_eq!(kept_offcuts(&Instance { keep: None, ..inst }, &solution), Vec::new());
    }

    #[test]
    fn bins_in_the_workshops_order() {
        // A cheap bar of 100 listed first, a dear one of 160, a free offcut of 40: the offcut
        // first, then the bars in the stock's order, the fullest first (160 before 150).
        let cheap = LinearStock { copies: Some(1), cost: Some(10), ..LinearStock::format(100) };
        let offcut = LinearStock { length: 40, copies: Some(1), cost: None, offcut: true };
        let inst = Instance {
            stock: vec![cheap, LinearStock::format(160), offcut],
            ..instance(100, 0, &[(150, 1), (90, 1), (35, 1), (40, 1), (120, 1)])
        };
        let solution = crate::solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(solution.bins.iter().map(|b| b.stock).collect::<Vec<_>>(), vec![2, 0, 1, 1]);
        let fills: Vec<Length> = solution.bins.iter().map(|b| Linear::filled(&inst, &b.layout)).collect();
        assert_eq!(fills, vec![35, 90, 160, 150]);
    }

    #[test]
    fn random_short_stocks_leave_out_only_what_no_bar_left_holds() {
        let mut rng = crate::rng::Rng(29);
        let (mut short, mut whole) = (0, 0);
        for _ in 0..200 {
            let stock: Vec<LinearStock> = (0..rng.range(1, 3))
                .map(|_| LinearStock { copies: Some(rng.range(1, 6) as u32), ..LinearStock::format(rng.range(50, 200)) })
                .collect();
            let items: Vec<(Length, u32)> = (0..rng.range(1, 8)).map(|_| (rng.range(5, 210), rng.range(1, 4) as u32)).collect();
            let inst = Instance { stock, keep: (rng.range(0, 1) == 1).then_some(0), ..instance(100, rng.range(0, 3), &items) };
            let solution = solve_with(&inst, &quick()).unwrap();
            check(&inst, &solution).unwrap();
            let unplaced = crate::unplaced(&inst, &solution);
            if unplaced.is_empty() {
                whole += 1
            } else {
                short += 1
            }
            for u in unplaced {
                assert_eq!(u.reason == Reason::OutOfStock, (0..inst.stock.len()).any(|t| Linear::holds(&inst, t, u.item)));
            }
        }
        assert!(short > 50 && whole > 20, "{short} short, {whole} whole");
    }

    #[test]
    fn a_bar_freed_by_the_searches_takes_a_piece_left_out() {
        // The fits lay the 103 on the 154 and a 76 on each 137: the last 76 is left out. The
        // searches lay two 76 on the 154, the 103 on a 137: the other 137 is free for the last 76.
        let long = LinearStock { copies: Some(1), ..LinearStock::format(154) };
        let short = LinearStock { copies: Some(2), ..LinearStock::format(137) };
        let inst = Instance { stock: vec![long, short], ..instance(100, 0, &[(103, 1), (76, 3)]) };
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(crate::unplaced(&inst, &solution), Vec::new());
    }

    #[test]
    fn copies_are_counted() {
        // Only two bars of 100 for three pieces of 60.
        let short = LinearStock { copies: Some(2), ..LinearStock::format(100) };
        let inst = Instance { stock: vec![short], ..instance(100, 0, &[(60, 3)]) };
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(solution.bins.len(), 2);
        assert_eq!(crate::unplaced(&inst, &solution), vec![Unplaced { item: 0, copies: 1, reason: Reason::OutOfStock }]);
        // Left out while a bar is left: not a solution.
        let one = Solution { bins: vec![Bin { stock: 0, layout: vec![Piece { item: 0, offset: 0 }] }] };
        assert_eq!(check(&inst, &one), Err(PackingError::WrongCount { item: 0, placed: 1, copies: 3 }));
        let three = Solution { bins: vec![Bin { stock: 0, layout: vec![Piece { item: 0, offset: 0 }] }; 3] };
        assert_eq!(check(&inst, &three), Err(PackingError::StockExceeded(0)));
    }

    #[test]
    fn no_piece_takes_no_bar() {
        for keep in [None, Some(0)] {
            let mut inst = instance(1000, 4, &[]);
            inst.keep = keep;
            assert!(solve(&inst).unwrap().bins.is_empty());
        }
    }

    #[test]
    fn triplets_fill_their_bars_exactly() {
        let mut rng = crate::rng::Rng(11);
        let (bar, spacing, bars) = (1000, 4, 30);
        let mut items = Vec::new();
        for _ in 0..bars {
            // Three pieces and the two cuts between them take the whole bar.
            let a = rng.range(380, 480);
            let b = rng.range(255, (bar - 2 * spacing - a) / 2);
            items.extend([(a, 1), (b, 1), (bar - 2 * spacing - a - b, 1)]);
        }
        let mut inst = instance(bar, spacing, &items);
        for keep in [None, Some(0)] {
            inst.keep = keep;
            let solution = solve(&inst).unwrap();
            check(&inst, &solution).unwrap();
            assert_eq!(solution.bins.len() as u64, lower_bound(&inst));
            assert_eq!(solution.bins.len(), bars);
        }
    }

    #[test]
    fn random_instances_give_valid_solutions_above_the_bound() {
        let mut rng = crate::rng::Rng(7);
        for _ in 0..200 {
            let bar = rng.range(50, 1000);
            let spacing = rng.range(0, 5);
            let margin = rng.range(0, bar / 10);
            let usable = bar - 2 * margin;
            let items: Vec<(Length, u32)> = (0..rng.range(1, 30)).map(|_| (rng.range(1, usable), rng.range(1, 5) as u32)).collect();
            let inst = Instance { margin, ..instance(bar, spacing, &items) };
            let solution = solve_with(&inst, &quick()).unwrap();
            check(&inst, &solution).unwrap();
            assert!(solution.bins.len() as u64 >= lower_bound(&inst));
        }
    }

    #[test]
    fn random_stocks_give_valid_solutions_above_the_cost_bound() {
        let mut rng = crate::rng::Rng(9);
        for _ in 0..200 {
            let longest = rng.range(100, 1000);
            let mut stock = vec![LinearStock::format(longest)];
            for _ in 0..rng.range(0, 3) {
                let length = rng.range(20, longest);
                let offcut = rng.range(0, 1) == 1;
                let copies = if offcut { Some(rng.range(1, 4) as u32) } else { None };
                let cost = (rng.range(0, 1) == 1).then(|| rng.range(0, 2 * length));
                stock.push(LinearStock { length, copies, cost, offcut });
            }
            let items: Vec<(Length, u32)> = (0..rng.range(1, 20)).map(|_| (rng.range(1, longest), rng.range(1, 4) as u32)).collect();
            let keep = (rng.range(0, 1) == 1).then(|| rng.range(1, longest));
            let inst = Instance { stock, keep, ..instance(longest, rng.range(0, 3), &items) };
            let solution = solve_with(&inst, &quick()).unwrap();
            check(&inst, &solution).unwrap();
            assert!(inst.cost(&solution) >= cost_bound(&inst));
            for offcut in kept_offcuts(&inst, &solution) {
                let bar = &solution.bins[offcut.bar];
                assert!(keep.is_some_and(|k| offcut.length >= k));
                assert_eq!(offcut.offset + offcut.length, inst.stock[bar.stock].length - inst.margin);
            }
        }
    }
}
