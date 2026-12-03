//! Ruin and recreate over the sheets (after Schrimpf et al. and Christiaens and Vanden Berghe):
//! each attempt empties the least filled sheet and takes a few pieces off others at random,
//! then lays them back, largest first, each on the fullest sheet that takes it, a new sheet when
//! none does (docs/model/packing.md#sheets).
//!
//! A sheet keeps its pieces; whether it takes one more is the greedy's answer on its pieces and
//! the new one (`lay_out`). A new sheet is cut from the cheapest stock per area that takes the
//! piece, and the sheets move to cheaper stocks their pieces still fit (`downsize`). An attempt
//! is kept when it costs no more and leaves its least filled sheet emptier: the waste gathers
//! on one sheet, until a sheet is freed.

use super::{Choice, Cut, Failed, Guillotine, GuillotineSettings, Opening, Split, downsize, lay_out, pack};
use crate::Cost;
use crate::rng::Rng;
use crate::{Bin, Instance, Solution};

#[derive(Clone)]
struct Laid {
    stock: usize,
    cut: Cut,
    /// Its pieces' items, in the order of its placements.
    items: Vec<usize>,
    /// The area of its pieces.
    area: i128,
}

pub(super) fn ruin_and_recreate(
    instance: &Instance<Guillotine>,
    start: Solution<Guillotine>,
    settings: &GuillotineSettings,
    bound: Cost,
    failed: &mut Failed,
) -> Solution<Guillotine> {
    let area = |item: usize| instance.items[item].length as i128 * instance.items[item].width as i128;
    let room = |t: usize| instance.inner(t).l as i128 * instance.inner(t).w as i128;
    let laid = |sheet: Bin<Guillotine>| {
        let items: Vec<usize> = sheet.placements().iter().map(|p| p.item).collect();
        Laid { stock: sheet.stock, area: items.iter().map(|&i| area(i)).sum(), items, cut: sheet.layout }
    };
    let solution_of = |sheets: &[Laid]| Solution { bins: sheets.iter().map(|l| Bin { stock: l.stock, layout: l.cut.clone() }).collect() };
    let cost_of = |sheets: &[Laid]| -> Cost { sheets.iter().map(|l| instance.stock[l.stock].cost()).sum() };
    let mut current: Vec<Laid> = start.bins.iter().cloned().map(laid).collect();
    let mut best_cost = instance.cost(&start);
    let mut best_kept = instance.kept_value(&start);
    let mut best = start;
    // With offcuts to keep, a solution at the bound may still keep more.
    let at_bound = |cost: Cost| cost <= bound && instance.keep.is_none();
    let pieces = instance.number_of_pieces() as i64;
    let most_ruined = ((pieces as f64 * settings.ruin_share) as i64).clamp(1, i64::from(settings.ruin_most.max(1)));
    let mut rng = Rng(settings.seed | 1);
    let mut spent = 0u64;

    let mut stalled = 0u32;
    // At the bound, only the offcuts are left to improve: fewer attempts in a row.
    let stall = |best_cost: Cost| if best_cost <= bound { settings.stall.min(settings.stall_at_bound) } else { settings.stall };
    while spent < settings.budget && stalled < stall(best_cost) && !at_bound(best_cost) {
        let mut attempt = current.clone();
        // Ruin: the least filled sheet for its size, and a few pieces at random.
        let least = (0..attempt.len())
            .min_by(|&a, &b| (attempt[a].area * room(attempt[b].stock)).cmp(&(attempt[b].area * room(attempt[a].stock))))
            .expect("a solution has a sheet");
        let mut free: Vec<usize> = attempt.swap_remove(least).items;
        for _ in 0..rng.range(0, most_ruined) {
            if attempt.is_empty() {
                break;
            }
            let s = rng.range(0, attempt.len() as i64 - 1) as usize;
            let p = rng.range(0, attempt[s].items.len() as i64 - 1) as usize;
            let item = attempt[s].cut.take_piece(p).expect("a sheet has its pieces");
            attempt[s].items.remove(p);
            attempt[s].area -= area(item);
            free.push(item);
            if attempt[s].items.is_empty() {
                attempt.swap_remove(s);
            }
        }

        // Recreate: the largest first, give or take.
        let mut keyed: Vec<(f64, usize)> = free.iter().map(|&i| (area(i) as f64 * (1.0 + settings.shake * rng.unit()), i)).collect();
        keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut feasible = true;
        for (_, item) in keyed {
            let mut order: Vec<usize> = (0..attempt.len()).collect();
            order.sort_by_key(|&s| std::cmp::Reverse(attempt[s].area));
            let mut placed = false;
            for s in order {
                if attempt[s].area + area(item) > room(attempt[s].stock) || rng.unit() < settings.blink {
                    continue;
                }
                let mut items = attempt[s].items.clone();
                items.push(item);
                if let Some(cut) = lay_out(instance, &mut items, attempt[s].stock, &mut spent, failed) {
                    let items = cut.placements().iter().map(|p| p.item).collect();
                    attempt[s] = Laid { stock: attempt[s].stock, cut, items, area: attempt[s].area + area(item) };
                    placed = true;
                    break;
                }
            }
            if !placed {
                // A new sheet, from the stock left.
                let used: Vec<usize> = attempt.iter().map(|l| l.stock).collect();
                match pack(instance, &[item], Choice::Area, Split::ShorterLeftover, &Opening::left_after(instance, &used)) {
                    Some(mut solution) => attempt.push(laid(solution.bins.remove(0))),
                    None => {
                        feasible = false;
                        break;
                    }
                }
            }
        }
        if !feasible {
            stalled += 1;
            continue;
        }
        if instance.stock.len() > 1 {
            let mut solution = solution_of(&attempt);
            downsize(instance, &mut solution, &mut spent, failed);
            attempt = solution.bins.into_iter().map(laid).collect();
        }

        let key = |sheets: &[Laid]| (cost_of(sheets), sheets.iter().map(|s| s.area).min().unwrap_or(0));
        let (new, old) = (key(&attempt), key(&current));
        stalled = if new < old { 0 } else { stalled + 1 };
        if new <= old {
            current = attempt;
            let solution = solution_of(&current);
            let kept = instance.kept_value(&solution);
            if new.0 < best_cost || (new.0 == best_cost && kept > best_kept) {
                (best_cost, best_kept) = (new.0, kept);
                best = solution;
                stalled = 0;
            }
        }
    }
    best
}
