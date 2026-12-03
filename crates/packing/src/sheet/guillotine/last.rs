//! The last sheets emptied by a complete search: the `m` least filled sheets' pieces dealt to
//! `m - 1` sheets, every way the search can reach within its budget, each sheet laid out by the
//! greedy (`lay_out`), then groups drawn by their waste; again while a sheet comes free
//! (docs/model/packing.md#sheets).
//!
//! The ruin and recreate gathers the waste on one sheet but deals pieces at random; a solution one
//! sheet above the best often only needs its few emptiest sheets dealt again in the right way.
//! One format only: with several, which sheet to free is a matter of costs.

use super::{Cut, Failed, Guillotine, GuillotineSettings, lay_out};
use crate::Cost;
use crate::rng::Rng;
use crate::{Bin, Instance, Solution};

/// With `settings`' `last_budget`, at most `last_most` sheets dealt again at once (6 rather than
/// 4: three more 3NHO instances at their best known value, one more UO), then `last_draws` groups
/// drawn at random once the least filled sheets fail, each within `last_draw_budget`.
pub(super) fn empty_sheets(
    instance: &Instance<Guillotine>,
    mut solution: Solution<Guillotine>,
    settings: &GuillotineSettings,
    bound: Cost,
    failed: &mut Failed,
) -> Solution<Guillotine> {
    let budget = settings.last_budget;
    let most = settings.last_most as usize;
    if instance.stock.len() != 1 || budget == 0 {
        return solution;
    }
    let area = |item: usize| instance.items[item].length as i128 * instance.items[item].width as i128;
    let room = instance.inner(0).l as i128 * instance.inner(0).w as i128;
    let mut spent = 0u64;
    let mut rng = Rng(0x1a57_5eed);
    'freed: while spent < budget && instance.cost(&solution) > bound {
        let filled: Vec<i128> = solution.bins.iter().map(|sheet| sheet.placements().iter().map(|p| area(p.item)).sum()).collect();
        let mut order: Vec<usize> = (0..solution.bins.len()).collect();
        order.sort_by_key(|&s| filled[s]);
        // The least filled sheets first.
        for m in 2..=most.min(solution.bins.len()) {
            if deal(instance, &mut solution, &order[..m], room, &mut spent, budget, failed) {
                continue 'freed;
            }
            if spent >= budget {
                break 'freed;
            }
        }
        // Then groups drawn at random: the least filled sheet, and others drawn by their waste.
        let draws = if solution.bins.len() > 2 && most > 2 { settings.last_draws } else { 0 };
        for _ in 0..draws {
            if spent >= budget {
                break 'freed;
            }
            let m = rng.range(3, most.min(solution.bins.len()) as i64) as usize;
            let mut chosen = vec![order[0]];
            let mut waste: Vec<f64> = (0..solution.bins.len()).map(|s| (room - filled[s]) as f64 + 1.0).collect();
            waste[order[0]] = 0.0;
            while chosen.len() < m {
                let total: f64 = waste.iter().sum();
                if total <= 0.0 {
                    break;
                }
                let mut pick = rng.unit() * total;
                let s = (0..waste.len()).find(|&s| {
                    pick -= waste[s];
                    pick <= 0.0 && waste[s] > 0.0
                });
                let Some(s) = s.or_else(|| (0..waste.len()).rev().find(|&s| waste[s] > 0.0)) else { break };
                chosen.push(s);
                waste[s] = 0.0;
            }
            let cap = (spent + settings.last_draw_budget).min(budget);
            if deal(instance, &mut solution, &chosen, room, &mut spent, cap, failed) {
                continue 'freed;
            }
        }
        break;
    }
    solution
}

/// Deals the pieces of the sheets `chosen` to one sheet fewer, within `budget`; whether it did.
fn deal(
    instance: &Instance<Guillotine>,
    solution: &mut Solution<Guillotine>,
    chosen: &[usize],
    room: i128,
    spent: &mut u64,
    budget: u64,
    failed: &mut Failed,
) -> bool {
    let area = |item: usize| instance.items[item].length as i128 * instance.items[item].width as i128;
    let m = chosen.len();
    let mut items: Vec<usize> = chosen.iter().flat_map(|&s| solution.bins[s].placements().into_iter().map(|p| p.item)).collect();
    if items.iter().map(|&i| area(i)).sum::<i128>() > (m as i128 - 1) * room {
        return false;
    }
    // The largest first; pieces of a kind side by side, for the search's symmetry.
    items.sort_by_key(|&i| {
        let it = &instance.items[i];
        (std::cmp::Reverse(area(i)), it.length, it.width, it.rotate, i)
    });
    let mut search = Search {
        instance,
        items: &items,
        sheets: vec![Vec::new(); m - 1],
        cuts: vec![None; m - 1],
        area: vec![0; m - 1],
        room,
        spent,
        budget,
        failed,
    };
    if !search.deal(0, 0) {
        return false;
    }
    let cuts: Vec<Cut> = search.cuts.into_iter().flatten().collect();
    let mut drop = chosen.to_vec();
    drop.sort_unstable_by(|a, b| b.cmp(a));
    for s in drop {
        solution.bins.remove(s);
    }
    solution.bins.extend(cuts.into_iter().map(|cut| Bin { stock: 0, layout: cut }));
    true
}

struct Search<'a> {
    instance: &'a Instance<Guillotine>,
    /// The pieces to deal, the largest first.
    items: &'a [usize],
    sheets: Vec<Vec<usize>>,
    cuts: Vec<Option<Cut>>,
    area: Vec<i128>,
    room: i128,
    spent: &'a mut u64,
    budget: u64,
    failed: &'a mut Failed,
}

impl Search<'_> {
    /// Deals the pieces from the `i`-th on, the previous one having gone to sheet `last`.
    fn deal(&mut self, i: usize, last: usize) -> bool {
        let Some(&item) = self.items.get(i) else { return true };
        let spec = &self.instance.items[item];
        let area = spec.length as i128 * spec.width as i128;
        // A piece like the previous one goes to the same sheet or a later one.
        let same = i > 0 && {
            let p = &self.instance.items[self.items[i - 1]];
            (p.length, p.width, p.rotate) == (spec.length, spec.width, spec.rotate)
        };
        let first = if same { last } else { 0 };
        for s in first..self.sheets.len() {
            if *self.spent >= self.budget {
                return false;
            }
            // Empty sheets are alike: only the first.
            if self.sheets[s].is_empty() && s > 0 && self.sheets[s - 1].is_empty() {
                break;
            }
            if self.area[s] + area > self.room {
                continue;
            }
            let mut items = self.sheets[s].clone();
            items.push(item);
            let Some(cut) = lay_out(self.instance, &mut items, 0, self.spent, self.failed) else { continue };
            let (old_items, old_cut) = (std::mem::replace(&mut self.sheets[s], items), self.cuts[s].replace(cut));
            self.area[s] += area;
            if self.deal(i + 1, s) {
                return true;
            }
            self.area[s] -= area;
            self.sheets[s] = old_items;
            self.cuts[s] = old_cut;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::guillotine::{Choice, FirstCuts, Opening, Split, check, cost_bound, pack};
    use crate::sheet::{RectItem, SheetStock};

    #[test]
    fn the_last_sheets_are_dealt_again_until_one_is_left() {
        // Four 5 × 5 pieces, each on a 10 × 10 sheet of its own: one sheet holds them all.
        let instance = Instance {
            stock: vec![SheetStock::format(10, 10)],
            spacing: 0,
            margin: 0,
            rules: Guillotine { stages: None, first_cuts: FirstCuts::Any, skip_first_stage: false, ..Guillotine::default() },
            keep: None,
            items: vec![RectItem { length: 5, width: 5, copies: 4, rotate: false }],
        };
        let one =
            || pack(&instance, &[0], Choice::Area, Split::ShorterLeftover, &Opening::only(&instance, 0)).expect("a sheet").bins.remove(0);
        let solution = Solution { bins: (0..4).map(|_| one()).collect() };
        let settings = GuillotineSettings { last_budget: 100_000, ..GuillotineSettings::default() };
        let solution = empty_sheets(&instance, solution, &settings, cost_bound(&instance), &mut Failed::default());
        assert_eq!(solution.bins.len(), 1);
        assert_eq!(check(&instance, &solution), Ok(()));
    }
}
