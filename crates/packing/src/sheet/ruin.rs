//! Ruin and recreate over the sheets (after Schrimpf et al. and Christiaens and Vanden Berghe):
//! each attempt empties the least filled sheet and takes a few pieces off others at random,
//! then lays them back, largest first, each on the fullest sheet that takes it, a new sheet when
//! none does (docs/model/packing.md#sheets).
//!
//! With `moves`, each attempt draws how it ruins and how it recreates among several ways
//! (`adaptive.rs`): uniformly (1), or by weights its successes adjust (2); 0 keeps the first
//! way of each.
//!
//! A sheet keeps its pieces; whether it takes one more is the greedy's answer on its pieces and
//! the new one (`lay_out`). A new sheet is cut from the cheapest stock per area that takes the
//! piece, and the sheets move to cheaper stocks their pieces still fit (`downsize`). An attempt
//! is kept when it costs no more and leaves its least filled sheet emptier: the waste gathers
//! on one sheet, until a sheet is freed.

use super::{Choice, Cut, Opening, Sheet, SheetInstance, SheetPlan, SheetSettings, Split, downsize, lay_out, pack};
use crate::Cost;
use crate::adaptive::{self, Roulette};
use crate::rng::Rng;

/// How an attempt ruins, after emptying the least filled sheet: a few pieces at random; a few
/// pieces sized like a piece freed (Shaw's relatedness); another sheet, drawn at random; the
/// next least filled sheet.
const RUINS: usize = 4;
/// How it recreates, each piece on the fullest sheet that takes it: the largest first; the
/// longest first; in any order.
const RECREATES: usize = 3;

#[derive(Clone)]
struct Laid {
    stock: usize,
    cut: Cut,
    /// Its pieces' items, in the order of its placements.
    items: Vec<usize>,
    /// The area of its pieces.
    area: i128,
}

pub(super) fn ruin_and_recreate(instance: &SheetInstance, start: SheetPlan, settings: &SheetSettings, bound: Cost) -> SheetPlan {
    let area = |item: usize| instance.items[item].length as i128 * instance.items[item].width as i128;
    let room = |t: usize| instance.inner(t).l as i128 * instance.inner(t).w as i128;
    let laid = |sheet: Sheet| {
        let items: Vec<usize> = sheet.placements().iter().map(|p| p.item).collect();
        Laid { stock: sheet.stock, area: items.iter().map(|&i| area(i)).sum(), items, cut: sheet.cut }
    };
    let plan_of = |sheets: &[Laid]| SheetPlan { sheets: sheets.iter().map(|l| Sheet { stock: l.stock, cut: l.cut.clone() }).collect() };
    let cost_of = |sheets: &[Laid]| -> Cost { sheets.iter().map(|l| instance.stock[l.stock].cost()).sum() };
    let mut current: Vec<Laid> = start.sheets.iter().cloned().map(laid).collect();
    let mut best_cost = instance.cost(&start);
    let mut best_kept = instance.kept_value(&start);
    let mut best = start;
    // With offcuts to keep, a plan at the bound may still keep more.
    let at_bound = |cost: Cost| cost <= bound && instance.keep.is_none();
    let pieces = instance.number_of_pieces() as i64;
    let most_ruined = ((pieces as f64 * settings.ruin_share) as i64).clamp(1, i64::from(settings.ruin_most.max(1)));
    let mut rng = Rng(settings.seed | 1);
    let mut spent = 0u64;

    let mut stalled = 0u32;
    let adaptive = settings.moves == 2;
    let mask = |name: &str| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(u32::MAX);
    let mut ruins = Roulette::new(RUINS, adaptive, settings.segment, settings.reaction).only(mask("RUIN_MASK"));
    let mut recreates = Roulette::new(RECREATES, adaptive, settings.segment, settings.reaction).only(mask("RECREATE_MASK"));
    // At the bound, only the offcuts are left to improve: fewer attempts in a row.
    let stall = |best_cost: Cost| if best_cost <= bound { settings.stall.min(settings.stall_at_bound) } else { settings.stall };
    while spent < settings.budget && stalled < stall(best_cost) && !at_bound(best_cost) {
        let mut attempt = current.clone();
        let (ruin, recreate) = if settings.moves == 0 { (0, 0) } else { (ruins.pick(&mut rng), recreates.pick(&mut rng)) };
        // The least filled sheet for its size.
        let least_filled = |sheets: &[Laid]| {
            (0..sheets.len())
                .min_by(|&a, &b| (sheets[a].area * room(sheets[b].stock)).cmp(&(sheets[b].area * room(sheets[a].stock))))
                .expect("a plan has a sheet")
        };
        let least = least_filled(&attempt);
        let mut free: Vec<usize> = attempt.swap_remove(least).items;
        match ruin {
            // A few pieces at random.
            0 => {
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
            }
            // A few pieces the nearest in size to a piece freed, either way.
            1 if !free.is_empty() => {
                let sizes = |i: usize| {
                    let it = &instance.items[i];
                    (it.length.max(it.width), it.length.min(it.width))
                };
                let seed = sizes(free[rng.range(0, free.len() as i64 - 1) as usize]);
                let mut near: Vec<(i64, usize, usize)> = attempt
                    .iter()
                    .enumerate()
                    .flat_map(|(s, sheet)| {
                        sheet.items.iter().enumerate().map(move |(p, &i)| {
                            let (l, w) = sizes(i);
                            ((l - seed.0).abs() + (w - seed.1).abs(), s, p)
                        })
                    })
                    .collect();
                near.sort_unstable();
                near.truncate(rng.range(1, most_ruined) as usize);
                // Taken sheet by sheet, the last pieces first, so that the others keep their place.
                near.sort_unstable_by_key(|&(_, s, p)| std::cmp::Reverse((s, p)));
                for (_, s, p) in near {
                    let item = attempt[s].cut.take_piece(p).expect("a sheet has its pieces");
                    attempt[s].items.remove(p);
                    attempt[s].area -= area(item);
                    free.push(item);
                }
                attempt.retain(|sheet| !sheet.items.is_empty());
            }
            // Another sheet, drawn at random.
            2 if !attempt.is_empty() => {
                let s = rng.range(0, attempt.len() as i64 - 1) as usize;
                free.extend(attempt.swap_remove(s).items);
            }
            // The next least filled sheet.
            3 if !attempt.is_empty() => {
                let next = least_filled(&attempt);
                free.extend(attempt.swap_remove(next).items);
            }
            _ => {}
        }

        // Recreate: the largest (or longest) first, give or take, or in any order.
        let mut keyed: Vec<(f64, usize)> = free
            .iter()
            .map(|&i| {
                let it = &instance.items[i];
                let size = match recreate {
                    0 => area(i) as f64,
                    1 => it.length.max(it.width) as f64,
                    _ => 1.0,
                };
                let shake = if recreate == 2 { 1.0 } else { settings.shake };
                (size * (1.0 + shake * rng.unit()), i)
            })
            .collect();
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
                if let Some(cut) = lay_out(instance, &mut items, attempt[s].stock, &mut spent) {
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
                    Some(mut plan) => attempt.push(laid(plan.sheets.remove(0))),
                    None => {
                        feasible = false;
                        break;
                    }
                }
            }
        }
        // What the moves gave, once the attempt is judged.
        let mut reward = |score: f64| {
            if settings.moves != 0 {
                ruins.score(ruin, score);
                recreates.score(recreate, score);
                ruins.tick();
                recreates.tick();
            }
        };
        if !feasible {
            stalled += 1;
            reward(0.0);
            continue;
        }
        if instance.stock.len() > 1 {
            let mut plan = plan_of(&attempt);
            downsize(instance, &mut plan, &mut spent);
            attempt = plan.sheets.into_iter().map(laid).collect();
        }

        let key = |sheets: &[Laid]| (cost_of(sheets), sheets.iter().map(|s| s.area).min().unwrap_or(0));
        let (new, old) = (key(&attempt), key(&current));
        stalled = if new < old { 0 } else { stalled + 1 };
        let mut score = 0.0;
        if new <= old {
            score = if new < old { adaptive::BETTER } else { adaptive::ACCEPTED };
            current = attempt;
            let plan = plan_of(&current);
            let kept = instance.kept_value(&plan);
            if new.0 < best_cost || (new.0 == best_cost && kept > best_kept) {
                (best_cost, best_kept) = (new.0, kept);
                best = plan;
                stalled = 0;
                score = adaptive::BEST;
            }
        }
        reward(score);
    }
    best
}
