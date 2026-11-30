//! Sequential value correction (Belov and Scheithauer): bars are filled one pattern at a time,
//! each the most valuable the remaining pieces allow, by values corrected from pass to pass
//! (docs/model/packing.md#lengths).
//!
//! A piece's value starts at its length. Each pattern charges its bar to its pieces in
//! proportion to their length raised to a power a little above one, its waste included: the
//! pieces that leave waste wherever they go grow dearer, so later passes place them first,
//! while there is still something to combine them with. Pieces of one length are one group.

use super::LinearInstance;
use super::group::{Bars, Group};
use super::local;
use crate::Length;
use crate::rng::Rng;

/// A pattern used `times` times: how many pieces of each group it takes.
struct Use {
    counts: Vec<(usize, u64)>,
    times: u64,
}

/// The best plan of at most `passes` passes, or `None` if none uses fewer bars than `best`.
/// Stops as soon as a plan has `target` bars (the lower bound: no plan has fewer), or once the
/// pattern searches have visited `budget` nodes; returns the nodes visited too.
pub(super) fn sequential_value_correction(
    instance: &LinearInstance,
    groups: &[Group],
    settings: &super::LinearSettings,
    target: u64,
    best: u64,
) -> (Option<Bars>, u64) {
    let capacity = instance.usable() + instance.kerf;
    if groups.is_empty() {
        return (None, 0);
    }
    let total: i128 = groups.iter().map(|g| g.length as i128 * g.demand as i128).sum();
    let mut rng = Rng(settings.seed | 1);
    let mut values: Vec<f64> = groups.iter().map(|g| g.length as f64).collect();
    let mut best_bars = best;
    let mut best_plan: Option<Bars> = None;
    let lengths: Vec<Length> = groups.iter().map(|g| g.length).collect();
    let mut local_spent = 0u64;

    let mut spent = 0u64;
    for _ in 0..settings.passes {
        if spent >= settings.budget {
            break;
        }
        let power = 1.0 + 0.15 * rng.unit();
        let mut weights: Vec<f64> = groups.iter().map(|g| g.demand as f64).collect();
        let mut demand: Vec<u64> = groups.iter().map(|g| g.demand).collect();
        let mut left = total;
        let mut bars = 0u64;
        let mut uses = Vec::new();
        while left > 0 {
            // Worse than the best, even before the exchanges: give the pass up.
            if bars + (left + capacity as i128 - 1) as u64 / capacity as u64 > best_bars {
                break;
            }
            let (counts, nodes) = pattern(groups, &values, &demand, capacity, settings.pattern_nodes);
            spent += u64::from(nodes);
            let times = counts.iter().map(|&(g, n)| demand[g] / n).min().unwrap_or(0);
            debug_assert!(times > 0, "a pattern takes at least one piece left");
            // Charge the bar to the pattern's pieces, by length^power.
            let share: f64 = counts.iter().map(|&(g, n)| (groups[g].length as f64).powf(power) * n as f64).sum();
            for &(g, n) in &counts {
                let charged = (groups[g].length as f64).powf(power) * capacity as f64 / share;
                let w = (n * times) as f64;
                values[g] = (weights[g] * values[g] + w * charged) / (weights[g] + w);
                weights[g] += w;
                demand[g] -= n * times;
                left -= groups[g].length as i128 * (n * times) as i128;
            }
            bars += times;
            uses.push(Use { counts, times });
        }
        if left > 0 {
            continue;
        }
        let mut plan = expand(&uses);
        // Each pass a new start for the exchanges emptying bars.
        if bars > target && local_spent < settings.local_budget {
            local_spent += local::eliminate(&mut plan, &lengths, capacity, target, settings.local_budget - local_spent);
        }
        if (plan.len() as u64) < best_bars {
            best_bars = plan.len() as u64;
            best_plan = Some(plan);
            if best_bars <= target {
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
            let bar: Vec<usize> = u.counts.iter().flat_map(|&(g, n)| std::iter::repeat_n(g, n as usize)).collect();
            std::iter::repeat_n(bar, u.times as usize)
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
