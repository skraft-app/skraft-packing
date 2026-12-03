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

use super::{CHOICES, Content, Cut, FirstCuts, ORDERS, Opening, SPLITS, Sheet, SheetInstance, SheetPlan, SheetStock, order_key, pack};
use crate::Length;

/// `tolerance`: how much offcut value a layout may give up for fewer cuts (3 % by default: on the
/// real cut lists, it saves a few cuts and never makes the largest offcut smaller).
pub(super) fn polish(instance: &SheetInstance, plan: &mut SheetPlan, tolerance: f64) {
    if instance.keep.is_none() {
        return;
    }
    for sheet in &mut plan.sheets {
        let items: Vec<usize> = sheet.placements().iter().map(|p| p.item).collect();
        let value = |cut: &Cut| instance.kept_value(&SheetPlan { sheets: vec![Sheet { stock: sheet.stock, cut: cut.clone() }] });
        let mut candidates = vec![sheet.cut.clone()];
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
        sheet.cut = moved(instance, sheet.stock, chosen.2);
    }
}

/// The layout improved by moving its pieces one at a time into an offcut of the sheet, the
/// offcuts they leave merged, while a move keeps more offcut value or makes fewer cuts and
/// worsens neither (docs/model/packing.md#sheets).
fn moved(instance: &SheetInstance, t: usize, cut: Cut) -> Cut {
    let score = |cut: &Cut| (instance.kept(&Sheet { stock: t, cut: cut.clone() }), cut.cuts().len());
    let valid = |cut: &Cut| super::check_cut(instance, cut, None, 0, &mut vec![0; instance.items.len()]).is_ok();
    let mut best = cut;
    let mut normal = best.clone();
    merge_offcuts(&mut normal, instance.spacing);
    if valid(&normal) && better(score(&normal), score(&best)) {
        best = normal;
    }
    for _ in 0..MOVES {
        let current = score(&best);
        let (mut pieces, mut offcuts) = (Vec::new(), Vec::new());
        leaves(&best, &mut Vec::new(), &mut pieces, &mut offcuts);
        let mut found: Option<((i128, usize), Cut)> = None;
        for piece in &pieces {
            let Content::Piece { item, .. } = at(&best, piece).content else { continue };
            for offcut in &offcuts {
                let slot = at(&best, offcut).clone();
                for turned in instance.items[item].orientations() {
                    for into in placed(&slot, item, turned, instance.items[item].size(turned), instance.spacing) {
                        let mut cut = best.clone();
                        *at_mut(&mut cut, offcut) = into;
                        at_mut(&mut cut, piece).content = Content::Offcut;
                        merge_offcuts(&mut cut, instance.spacing);
                        if !valid(&cut) {
                            continue;
                        }
                        let s = score(&cut);
                        if better(s, current) && found.as_ref().is_none_or(|(f, _)| better(s, *f)) {
                            found = Some((s, cut));
                        }
                    }
                }
            }
        }
        match found {
            Some((_, cut)) => best = cut,
            None => break,
        }
    }
    best
}

/// At most so many moves on a sheet.
const MOVES: usize = 50;

/// Whether a layout of offcut value and cuts `a` beats `b`: no less value, no more cuts, and
/// one of them strictly.
fn better(a: (i128, usize), b: (i128, usize)) -> bool {
    a.0 >= b.0 && a.1 <= b.1 && a != b
}

/// The paths of the tree's pieces and offcuts.
fn leaves(cut: &Cut, path: &mut Vec<usize>, pieces: &mut Vec<Vec<usize>>, offcuts: &mut Vec<Vec<usize>>) {
    match &cut.content {
        Content::Piece { .. } => pieces.push(path.clone()),
        Content::Offcut => offcuts.push(path.clone()),
        Content::Split { parts, .. } => {
            for (i, part) in parts.iter().enumerate() {
                path.push(i);
                leaves(part, path, pieces, offcuts);
                path.pop();
            }
        }
    }
}

fn at<'a>(cut: &'a Cut, path: &[usize]) -> &'a Cut {
    path.iter().fold(cut, |c, &i| match &c.content {
        Content::Split { parts, .. } => &parts[i],
        _ => unreachable!("a path into a split"),
    })
}

fn at_mut<'a>(cut: &'a mut Cut, path: &[usize]) -> &'a mut Cut {
    path.iter().fold(cut, |c, &i| match &mut c.content {
        Content::Split { parts, .. } => &mut parts[i],
        _ => unreachable!("a path into a split"),
    })
}

/// The ways a piece of `size` goes into the offcut `slot`, at its origin: cut off a strip of
/// the slot either way first, the rest of the strip and of the slot left offcuts.
fn placed(slot: &Cut, item: usize, turned: bool, (l, w): (Length, Length), spacing: Length) -> Vec<Cut> {
    if l > slot.length || w > slot.width {
        return Vec::new();
    }
    let piece = Cut { x: slot.x, y: slot.y, length: l, width: w, content: Content::Piece { item, turned } };
    let row = Cut { length: slot.length, ..piece.clone() };
    let column = Cut { width: slot.width, ..piece.clone() };
    vec![
        with_rest(slot, with_rest(&row, piece.clone(), true, spacing), false, spacing),
        with_rest(slot, with_rest(&column, piece, false, spacing), true, spacing),
    ]
}

/// `first` cut off the start of `outer` along `x` (or `y`), the rest an offcut: `first` alone
/// when it fills `outer`.
fn with_rest(outer: &Cut, first: Cut, along_x: bool, spacing: Length) -> Cut {
    let (end, limit) =
        if along_x { (first.x + first.length, outer.x + outer.length) } else { (first.y + first.width, outer.y + outer.width) };
    if end == limit {
        return first;
    }
    let rest = limit - end - spacing;
    let mut parts = vec![first];
    if rest > 0 {
        let offcut = if along_x {
            Cut { x: end + spacing, y: outer.y, length: rest, width: outer.width, content: Content::Offcut }
        } else {
            Cut { x: outer.x, y: end + spacing, length: outer.length, width: rest, content: Content::Offcut }
        };
        parts.push(offcut);
    }
    Cut { x: outer.x, y: outer.y, length: outer.length, width: outer.width, content: Content::Split { along_x, parts } }
}

/// A split's parts split its way joined to it, offcuts side by side made one, the last one
/// reaching the split's end, and a split left with one offcut made an offcut.
fn merge_offcuts(cut: &mut Cut, spacing: Length) {
    let (x, y, length, width) = (cut.x, cut.y, cut.length, cut.width);
    let Content::Split { along_x, parts } = &mut cut.content else { return };
    let along_x = *along_x;
    for part in parts.iter_mut() {
        merge_offcuts(part, spacing);
    }
    let mut merged: Vec<Cut> = Vec::with_capacity(parts.len());
    // A part split the same way is the same series of cuts: its parts join this one's.
    let flat: Vec<Cut> = parts
        .drain(..)
        .flat_map(|part| match part.content {
            Content::Split { along_x: way, parts } if way == along_x => parts,
            _ => vec![part],
        })
        .collect();
    for part in flat {
        match merged.last_mut() {
            Some(last) if last.content == Content::Offcut && part.content == Content::Offcut => {
                if along_x {
                    last.length = part.x + part.length - last.x;
                } else {
                    last.width = part.y + part.width - last.y;
                }
            }
            _ => merged.push(part),
        }
    }
    if let Some(last) = merged.last_mut()
        && last.content == Content::Offcut
    {
        if along_x {
            last.length = x + length - last.x;
        } else {
            last.width = y + width - last.y;
        }
    }
    if let [only] = merged.as_slice()
        && only.content == Content::Offcut
    {
        cut.content = Content::Offcut;
    } else {
        *parts = merged;
    }
}

/// Every layout of `items` on one sheet of stock `t` the greedy's orders, choices and splits
/// make.
fn layouts(instance: &SheetInstance, t: usize, items: &[usize]) -> Vec<Cut> {
    let mut found = Vec::new();
    each_layout(instance, t, items, &mut |cut| {
        found.push(cut);
        true
    });
    found
}

/// Whether the greedy lays `items` out on one sheet of stock `t` some way.
fn fits(instance: &SheetInstance, t: usize, items: &[usize]) -> bool {
    let mut any = false;
    each_layout(instance, t, items, &mut |_| {
        any = true;
        false
    });
    any
}

/// Calls `found` on each layout of `items` on one sheet of stock `t`, while it asks for more.
fn each_layout(instance: &SheetInstance, t: usize, items: &[usize], found: &mut dyn FnMut(Cut) -> bool) {
    let open = Opening::only(instance, t);
    let mut items = items.to_vec();
    for order in ORDERS {
        items.sort_by(|&a, &b| order_key(&instance.items[b], order).cmp(&order_key(&instance.items[a], order)).then(a.cmp(&b)));
        for choice in CHOICES {
            for split in SPLITS {
                if let Some(mut laid) = pack(instance, &items, choice, split, &open)
                    && laid.sheets.len() == 1
                    && !found(laid.sheets.remove(0).cut)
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
fn squeezed(instance: &SheetInstance, t: usize, items: &[usize], along_x: bool) -> Vec<Cut> {
    if instance.first_cuts == if along_x { FirstCuts::AcrossWidth } else { FirstCuts::AcrossLength } {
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
        SheetInstance { stock: vec![SheetStock { copies: None, ..stock }], first_cuts, ..instance.clone() }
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
        // trims (OpenCutList's plan of this cut list).
        let inst = SheetInstance {
            stock: vec![SheetStock::format(25200, 18700)],
            spacing: 50,
            margin: 150,
            stages: Some(3),
            first_cuts: FirstCuts::Any,
            skip_first_stage: false,
            keep: Some((0, 0)),
            items: vec![
                SheetItem { length: 15680, width: 5100, copies: 1, rotate: false },
                SheetItem { length: 15350, width: 5100, copies: 2, rotate: false },
            ],
        };
        let plan = solve(&inst).unwrap();
        assert_eq!(check(&inst, &plan), Ok(()));
        let largest = offcuts(&inst, &plan).into_iter().max_by_key(|o| o.length * o.width).unwrap();
        assert_eq!((largest.length, largest.width), (9320, 18550));
    }
}
