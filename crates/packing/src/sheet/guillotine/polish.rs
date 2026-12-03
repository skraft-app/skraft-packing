//! The offcuts of each sheet made as large as can be, once the sheets are chosen
//! (docs/model/packing.md#sheets): each sheet's pieces laid out again on its stock under every
//! order, choice and split of the greedy, by the value correction's strips and stacks, by
//! shelves, and
//! squeezed into the shortest (or narrowest) band of the sheet the greedy fits them in, the rest
//! one offcut from edge to edge — as PackingSolver's leftovers objective does with the last bin.
//! The layout keeping the most offcut value wins, the one with the fewest cuts among those within
//! a tolerance of it.
//!
//! The other searches choose which pieces go on which sheet, to use fewer or cheaper sheets;
//! at equal cost they prefer larger offcuts, but they lay a sheet out by the first layout that
//! fits. With few sheets — one, often, in a workshop's cut list — the layout is all that is left
//! to choose.

use super::{CHOICES, Content, Cut, FirstCuts, Guillotine, ORDERS, Opening, SPLITS, SheetStock, order_key, pack};
use crate::Length;
use crate::{Bin, Instance, Solution};

/// `tolerance`: how much offcut value a layout may give up for fewer cuts (3 % by default: on the
/// real cut lists, it saves a few cuts and never makes the largest offcut smaller).
pub(super) fn polish(instance: &Instance<Guillotine>, solution: &mut Solution<Guillotine>, tolerance: f64) {
    if instance.keep.is_none() {
        return;
    }
    for sheet in &mut solution.bins {
        let items: Vec<usize> = sheet.placements().iter().map(|p| p.item).collect();
        let value = |cut: &Cut| instance.kept_value(&Solution { bins: vec![Bin { stock: sheet.stock, layout: cut.clone() }] });
        let mut candidates = vec![sheet.layout.clone()];
        candidates.extend(layouts(instance, sheet.stock, &items));
        for along_x in [true, false] {
            candidates.extend(squeezed(instance, sheet.stock, &items, along_x));
        }
        candidates.extend(super::svc::lay_out(instance, sheet.stock, &items));
        candidates.extend(super::svc::shelves(instance, sheet.stock, &items));
        // The most offcut value, give or take the tolerance, then the fewest cuts.
        let scored: Vec<(i128, usize, Cut)> = candidates.into_iter().map(|cut| (value(&cut), cut.cuts().len(), cut)).collect();
        let top = scored.iter().map(|c| c.0).max().unwrap_or(0) as f64;
        let chosen = scored
            .into_iter()
            .filter(|c| c.0 as f64 >= top * (1.0 - tolerance))
            .min_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
            .expect("the sheet's own layout");
        sheet.layout = chosen.2;
    }
}

/// Every layout of `items` on one sheet of stock `t` the greedy's orders, choices and splits
/// make.
fn layouts(instance: &Instance<Guillotine>, t: usize, items: &[usize]) -> Vec<Cut> {
    let mut found = Vec::new();
    each_layout(instance, t, items, &mut |cut| {
        found.push(cut);
        true
    });
    found
}

/// Whether the greedy lays `items` out on one sheet of stock `t` some way.
fn fits(instance: &Instance<Guillotine>, t: usize, items: &[usize]) -> bool {
    let mut any = false;
    each_layout(instance, t, items, &mut |_| {
        any = true;
        false
    });
    any
}

/// Calls `found` on each layout of `items` on one sheet of stock `t`, while it asks for more.
fn each_layout(instance: &Instance<Guillotine>, t: usize, items: &[usize], found: &mut dyn FnMut(Cut) -> bool) {
    let open = Opening::only(instance, t);
    let mut items = items.to_vec();
    for order in ORDERS {
        items.sort_by(|&a, &b| order_key(&instance.items[b], order).cmp(&order_key(&instance.items[a], order)).then(a.cmp(&b)));
        for choice in CHOICES {
            for split in SPLITS {
                if let Some(mut laid) = pack(instance, &items, choice, split, &open)
                    && laid.bins.len() == 1
                    && !found(laid.bins.remove(0).layout)
                {
                    return;
                }
            }
        }
    }
}

/// The layouts of `items` in the shortest band of a sheet of stock `t` along `x` (or `y`) the
/// greedy fits them in, by bisection, each followed by the rest of the sheet as one offcut: a
/// first cut across the sheet, where the first stage may run that way.
fn squeezed(instance: &Instance<Guillotine>, t: usize, items: &[usize], along_x: bool) -> Vec<Cut> {
    if instance.rules.first_cuts == if along_x { FirstCuts::AcrossWidth } else { FirstCuts::AcrossLength } {
        return Vec::new();
    }
    let inner = instance.inner(t);
    let (full, across) = if along_x { (inner.l, inner.w) } else { (inner.w, inner.l) };
    // The band's layouts as on a stock that narrow, its first cuts the band's way.
    let narrow = |size: Length| {
        let mut stock = instance.stock[t];
        if along_x {
            stock.length = size + 2 * instance.margin;
        } else {
            stock.width = size + 2 * instance.margin;
        }
        let first_cuts = if along_x { FirstCuts::AcrossLength } else { FirstCuts::AcrossWidth };
        Instance {
            stock: vec![SheetStock { copies: None, ..stock }],
            rules: Guillotine { first_cuts, ..instance.rules },
            ..instance.clone()
        }
    };
    let area: i128 = items.iter().map(|&i| instance.items[i].length as i128 * instance.items[i].width as i128).sum();
    let (mut lo, mut hi) = (((area / across.max(1) as i128) as Length).max(1), full);
    if !fits(&narrow(hi), 0, items) {
        return Vec::new();
    }
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if fits(&narrow(mid), 0, items) { hi = mid } else { lo = mid + 1 }
    }
    let rest = full - hi - instance.spacing;
    // A band leaving less than a cut is no band: the full sheet's layouts are tried already.
    if rest <= 0 {
        return Vec::new();
    }
    layouts(&narrow(hi), 0, items)
        .into_iter()
        .map(|cut| {
            let offcut = if along_x {
                Cut { x: inner.x + hi + instance.spacing, y: inner.y, length: rest, width: across, content: Content::Offcut }
            } else {
                Cut { x: inner.x, y: inner.y + hi + instance.spacing, length: across, width: rest, content: Content::Offcut }
            };
            Cut { x: inner.x, y: inner.y, length: inner.l, width: inner.w, content: Content::Split { along_x, parts: vec![cut, offcut] } }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn the_pieces_are_squeezed_into_a_band_for_one_offcut() {
        // Three 1568 or 1535 × 510 pieces on a 2520 × 1870 sheet, trimmed by 15, a spacing of 5:
        // stacked in a 1568 band along the length, they leave one 932 × 1855 offcut, past the far
        // trims (OpenCutList's solution of this cut list).
        let inst = Instance {
            stock: vec![SheetStock::format(25200, 18700)],
            spacing: 50,
            margin: 150,
            rules: Guillotine { stages: Some(3), first_cuts: FirstCuts::Any, skip_first_stage: false, ..Guillotine::default() },
            keep: Some((0, 0)),
            items: vec![
                RectItem { length: 15680, width: 5100, copies: 1, rotate: false },
                RectItem { length: 15350, width: 5100, copies: 2, rotate: false },
            ],
        };
        let solution = solve(&inst).unwrap();
        assert_eq!(check(&inst, &solution), Ok(()));
        let largest = offcuts(&inst, &solution).into_iter().max_by_key(|o| o.length * o.width).unwrap();
        assert_eq!((largest.length, largest.width), (9320, 18550));
    }
}
