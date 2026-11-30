//! Sequential value correction (Belov and Scheithauer): bars are filled one pattern at a time,
//! each the most valuable the remaining pieces allow, by values corrected from pass to pass
//! (docs/model/packing.md#lengths).
//!
//! A piece's value starts at its length. Each pattern charges its bar to its pieces in
//! proportion to their length raised to a power a little above one, its waste included: the
//! pieces that leave waste wherever they go grow dearer, so later passes place them first,
//! while there is still something to combine them with. Pieces of one length are one group.

use super::group::{Bar, Bars, Group};
use super::local;
use super::stock::Stocks;
use crate::rng::Rng;
use crate::{Cost, Length};

/// A stock's pattern chosen for the next bar: (free, its value per cost or value), the stock,
/// its counts per group.
type Chosen = ((bool, f64), usize, Vec<(usize, u64)>);

/// A pattern used `times` times, cut from stock `stock`: how many pieces of each group it takes.
struct Use {
    stock: usize,
    counts: Vec<(usize, u64)>,
    times: u64,
}

/// The best plan of at most `passes` passes — the cheapest, then the one keeping most —, or
/// `None` if none beats `best`.
/// Stops as soon as a plan costs `target` (a lower bound: no plan costs less), or once the
/// pattern searches have visited `budget` nodes; returns the nodes visited too.
///
/// Each bar is cut from the stock whose most valuable pattern gives the most value for its
/// cost; a free stock (an offcut) is taken first. Its cost is charged to its pieces — a free
/// stock's at the cheapest paid rate per length, what using it saves.
pub(super) fn sequential_value_correction(
    groups: &[Group],
    stocks: &Stocks,
    settings: &super::LinearSettings,
    target: Cost,
    best: &Bars,
) -> (Option<Bars>, u64) {
    if groups.is_empty() {
        return (None, 0);
    }
    let total: i128 = groups.iter().map(|g| g.length as i128 * g.demand as i128).sum();
    let lengths: Vec<Length> = groups.iter().map(|g| g.length).collect();
    let types = stocks.capacity.len();
    let paid_rate =
        (0..types).filter(|&t| stocks.cost[t] > 0).map(|t| stocks.cost[t] as f64 / stocks.capacity[t] as f64).fold(f64::INFINITY, f64::min);
    let paid_rate = if paid_rate.is_finite() { paid_rate } else { 1.0 };
    let charged = |t: usize| if stocks.cost[t] > 0 { stocks.cost[t] as f64 } else { stocks.capacity[t] as f64 * paid_rate };
    let mut rng = Rng(settings.seed | 1);
    let mut values: Vec<f64> = groups.iter().map(|g| g.length as f64).collect();
    let mut best_cost = stocks.total(best);
    let mut best_kept = stocks.kept(best, &lengths);
    let mut best_plan: Option<Bars> = None;
    let mut local_spent = 0u64;

    let mut spent = 0u64;
    for _ in 0..settings.passes {
        if spent >= settings.budget {
            break;
        }
        let power = 1.0 + 0.15 * rng.unit();
        let mut weights: Vec<f64> = groups.iter().map(|g| g.demand as f64).collect();
        let mut demand: Vec<u64> = groups.iter().map(|g| g.demand).collect();
        let mut left_stock = stocks.copies.clone();
        let mut left = total;
        let mut cost: Cost = 0;
        let mut uses = Vec::new();
        while left > 0 {
            // Dearer than the best, even before the exchanges: give the pass up.
            if cost + stocks.fractional(left, &left_stock) > best_cost {
                break;
            }
            // Each stock's most valuable pattern; the best for its cost, a free one first.
            let mut chosen: Option<Chosen> = None;
            for t in (0..types).filter(|&t| left_stock[t].is_none_or(|n| n > 0)) {
                let (counts, nodes) = pattern(groups, &values, &demand, stocks.capacity[t], settings.pattern_nodes);
                spent += u64::from(nodes);
                if counts.is_empty() {
                    continue;
                }
                let value: f64 = counts.iter().map(|&(g, n)| values[g] * n as f64).sum();
                let key = if stocks.cost[t] == 0 { (true, value) } else { (false, value / stocks.cost[t] as f64) };
                if chosen.as_ref().is_none_or(|c| (key.0 & !c.0.0) || (key.0 == c.0.0 && key.1 > c.0.1)) {
                    chosen = Some((key, t, counts));
                }
            }
            let Some((_, t, counts)) = chosen else { break };
            let times = counts.iter().map(|&(g, n)| demand[g] / n).min().unwrap_or(0).min(left_stock[t].unwrap_or(u64::MAX));
            debug_assert!(times > 0, "a pattern takes at least one piece left");
            // Charge the bar to the pattern's pieces, by length^power.
            let share: f64 = counts.iter().map(|&(g, n)| (groups[g].length as f64).powf(power) * n as f64).sum();
            for &(g, n) in &counts {
                let charge = (groups[g].length as f64).powf(power) * charged(t) / share;
                let w = (n * times) as f64;
                values[g] = (weights[g] * values[g] + w * charge) / (weights[g] + w);
                weights[g] += w;
                demand[g] -= n * times;
                left -= groups[g].length as i128 * (n * times) as i128;
            }
            if let Some(n) = &mut left_stock[t] {
                *n -= times;
            }
            cost += stocks.cost[t] * times as Cost;
            uses.push(Use { stock: t, counts, times });
        }
        if left > 0 {
            continue;
        }
        let mut plan = expand(&uses);
        stocks.downsize(&mut plan, &lengths);
        // Each pass a new start for the exchanges emptying bars.
        if stocks.total(&plan) > target && local_spent < settings.local_budget {
            local_spent += local::eliminate(&mut plan, &lengths, stocks, target, settings.local_budget - local_spent);
        }
        let (cost, kept) = (stocks.total(&plan), stocks.kept(&plan, &lengths));
        if cost < best_cost || (cost == best_cost && kept > best_kept) {
            (best_cost, best_kept) = (cost, kept);
            let done = stocks.done_at(&plan, target);
            best_plan = Some(plan);
            if done {
                break;
            }
        }
    }
    (best_plan, spent)
}

/// The bars of the patterns.
fn expand(uses: &[Use]) -> Bars {
    uses.iter()
        .flat_map(|u| {
            let groups: Vec<usize> = u.counts.iter().flat_map(|&(g, n)| std::iter::repeat_n(g, n as usize)).collect();
            std::iter::repeat_n(Bar { stock: u.stock, groups }, u.times as usize)
        })
        .collect()
}

/// The most valuable pattern of the pieces left: a bounded knapsack, by depth-first search with
/// the fractional bound, the groups by value per length.
fn pattern(groups: &[Group], values: &[f64], demand: &[u64], capacity: Length, nodes: u32) -> (Vec<(usize, u64)>, u32) {
    let mut order: Vec<usize> = (0..groups.len()).filter(|&g| demand[g] > 0).collect();
    order.sort_by(|&a, &b| {
        let ra = values[a] / groups[a].length as f64;
        let rb = values[b] / groups[b].length as f64;
        rb.total_cmp(&ra).then(groups[b].length.cmp(&groups[a].length))
    });
    let mut search = Knapsack {
        lengths: order.iter().map(|&g| groups[g].length).collect(),
        values: order.iter().map(|&g| values[g]).collect(),
        most: order.iter().map(|&g| demand[g]).collect(),
        current: vec![0; order.len()],
        best: vec![0; order.len()],
        best_value: 0.0,
        nodes: 0,
        limit: nodes,
    };
    search.dfs(0, capacity, 0.0);
    let counts = order.iter().zip(&search.best).filter(|&(_, &n)| n > 0).map(|(&g, &n)| (g, n)).collect();
    (counts, search.nodes)
}

struct Knapsack {
    lengths: Vec<Length>,
    values: Vec<f64>,
    most: Vec<u64>,
    current: Vec<u64>,
    best: Vec<u64>,
    best_value: f64,
    nodes: u32,
    limit: u32,
}

impl Knapsack {
    fn dfs(&mut self, i: usize, room: Length, value: f64) {
        self.nodes += 1;
        if value > self.best_value {
            self.best_value = value;
            self.best.copy_from_slice(&self.current);
        }
        if i == self.lengths.len() || self.nodes > self.limit || value + self.bound(i, room) <= self.best_value * (1.0 + 1e-12) {
            return;
        }
        let most = self.most[i].min((room / self.lengths[i]) as u64);
        for n in (0..=most).rev() {
            self.current[i] = n;
            self.dfs(i + 1, room - n as Length * self.lengths[i], value + n as f64 * self.values[i]);
            if self.nodes > self.limit {
                break;
            }
        }
        self.current[i] = 0;
    }

    /// What the rest could add at most: the groups from `i` taken by value per length, the last
    /// one in part.
    fn bound(&self, i: usize, mut room: Length) -> f64 {
        let mut value = 0.0;
        for j in i..self.lengths.len() {
            let n = self.most[j].min((room / self.lengths[j]) as u64);
            value += n as f64 * self.values[j];
            room -= n as Length * self.lengths[j];
            if n < self.most[j] {
                return value + room as f64 * self.values[j] / self.lengths[j] as f64;
            }
        }
        value
    }
}
