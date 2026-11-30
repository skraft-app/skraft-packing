//! Ruin and recreate over the sheets (after Schrimpf et al. and Christiaens and Vanden Berghe):
//! each attempt empties the least filled sheet and takes a few pieces off others at random,
//! then lays them back, largest first, each on the fullest sheet that takes it, a new sheet when
//! none does (docs/model/packing.md#sheets).
//!
//! A sheet keeps its pieces; whether it takes one more is the greedy's answer on its pieces and
//! the new one, under a few of its orders, choices and splits. An attempt is kept when it uses
//! no more sheets and leaves its least filled sheet emptier: the waste gathers on one sheet,
//! until a sheet is freed.

use super::{CHOICES, Choice, Cut, Order, SheetInstance, SheetPlan, SheetSettings, Split, order_key, pack};
use crate::rng::Rng;

/// The greedy's settings a sheet is laid out with, tried in turn until one takes every piece.
const ORDERS: [Order; 2] = [Order::Area, Order::LongerSide];
const SPLITS: [Split; 4] = [Split::ShorterLeftover, Split::LongerLeftover, Split::MinimizeArea, Split::MaximizeArea];

/// The share of the attempts a sheet is passed over, though it would take the piece: some
/// randomness in where the pieces go.
const BLINK: f64 = 0.05;

#[derive(Clone)]
struct Sheet {
    cut: Cut,
    /// Its pieces' items, in the order of its placements.
    items: Vec<usize>,
    /// The area of its pieces.
    area: i128,
}

pub(super) fn ruin_and_recreate(instance: &SheetInstance, start: SheetPlan, settings: &SheetSettings, bound: u64) -> SheetPlan {
    let area = |item: usize| instance.items[item].length as i128 * instance.items[item].width as i128;
    let sheet_area = instance.inner().l as i128 * instance.inner().w as i128;
    let sheet = |cut: Cut| {
        let items: Vec<usize> = cut.placements().iter().map(|p| p.item).collect();
        Sheet { area: items.iter().map(|&i| area(i)).sum(), items, cut }
    };
    let mut current: Vec<Sheet> = start.sheets.iter().cloned().map(sheet).collect();
    let mut best = start;
    let pieces = instance.number_of_pieces() as i64;
    let most_ruined = (pieces / 10).clamp(1, 8);
    let mut rng = Rng(settings.seed | 1);
    let mut spent = 0u64;

    let mut stalled = 0u32;
    while spent < settings.budget && stalled < settings.stall && best.sheets.len() as u64 > bound {
        let mut attempt = current.clone();
        // Ruin: the least filled sheet, and a few pieces at random.
        let least = (0..attempt.len()).min_by_key(|&s| attempt[s].area).expect("a plan has a sheet");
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
        let mut keyed: Vec<(f64, usize)> = free.iter().map(|&i| (area(i) as f64 * (1.0 + 0.3 * rng.unit()), i)).collect();
        keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, item) in keyed {
            let mut order: Vec<usize> = (0..attempt.len()).collect();
            order.sort_by_key(|&s| std::cmp::Reverse(attempt[s].area));
            let mut placed = false;
            for s in order {
                if attempt[s].area + area(item) > sheet_area || rng.unit() < BLINK {
                    continue;
                }
                let mut items = attempt[s].items.clone();
                items.push(item);
                if let Some(cut) = lay_out(instance, &mut items, &mut spent) {
                    let items = cut.placements().iter().map(|p| p.item).collect();
                    attempt[s] = Sheet { cut, items, area: attempt[s].area + area(item) };
                    placed = true;
                    break;
                }
            }
            if !placed {
                let cut = pack(instance, &[item], Choice::Area, Split::ShorterLeftover, 1)
                    .expect("validated: the item fits a sheet")
                    .sheets
                    .remove(0);
                attempt.push(Sheet { cut, items: vec![item], area: area(item) });
            }
        }

        let key = |sheets: &[Sheet]| (sheets.len(), sheets.iter().map(|s| s.area).min().unwrap_or(0));
        let (new, old) = (key(&attempt), key(&current));
        stalled = if new < old { 0 } else { stalled + 1 };
        if new <= old {
            current = attempt;
            if current.len() < best.sheets.len() {
                best = SheetPlan { sheets: current.iter().map(|s| s.cut.clone()).collect() };
            }
        }
    }
    best
}

/// The pieces on one sheet, by the first of the greedy's settings that lays them all out.
fn lay_out(instance: &SheetInstance, items: &mut [usize], spent: &mut u64) -> Option<Cut> {
    for order in ORDERS {
        items.sort_by(|&a, &b| order_key(&instance.items[b], order).cmp(&order_key(&instance.items[a], order)).then(a.cmp(&b)));
        for choice in CHOICES {
            for split in SPLITS {
                *spent += items.len() as u64;
                if let Some(mut plan) = pack(instance, items, choice, split, 1) {
                    return Some(plan.sheets.remove(0));
                }
            }
        }
    }
    None
}
