//! Lower bounds on the number of sheets (docs/model/packing.md#sheets), each valid with the
//! kerf: every size grown by it, the sheet's too, pieces cut apart the kerf wide do not overlap.
//! A piece that may turn counts in a class only if it belongs there either way.
//!
//! - **Projections** (Martello and Vigo's L1): pieces taller than half the sheet cannot be one
//!   above the other, so their lengths are bars to cut; the same across.
//! - **L2(p, q)** (Martello and Vigo): pieces nearly as large as the sheet both ways take a sheet
//!   alone, those larger than half one each; the others at least `p` long and `q` wide fill what
//!   the latter leave, then whole sheets.
//! - **Dual feasible functions** (Fekete and Schepers): each size mapped by a function that
//!   keeps every sheet's layout feasible — the identity, `u^(k)`, `U^(ε)` —, one per direction;
//!   the area bound on the mapped sizes.
//! - **Incompatible pieces**: pieces no two of which fit one sheet together, side by side or
//!   one above the other, however turned, each take a sheet; such a set gathered greedily, the
//!   largest first. It proves the plans of a few large pieces the others leave unproven.
//! - **Not on one sheet**: when the others say one sheet, a few pieces and one format, a
//!   complete search over guillotine layouts (`exact`) may prove they do not fit it: two.
//!
//! All in integers: a bound must never be one too high.

use super::SheetInstance;
use super::exact::{self, Fit};
use crate::Length;
use crate::linear::{self, LinearInstance, LinearItem, LinearStock};

/// At most so many pieces, and so many rectangles visited, for the search proving they do not
/// fit one sheet.
const ONE_SHEET_PIECES: usize = 16;
const ONE_SHEET_RECTANGLES: u64 = 200_000;

/// The `u^(k)` tried, `k` from 1.
const MOST_K: i64 = 20;

/// A kind of piece grown by the kerf: its sizes along `x` and `y`, one per orientation allowed.
struct Kind {
    sizes: Vec<(Length, Length)>,
    copies: u64,
}

impl Kind {
    fn all(&self, test: impl Fn(Length, Length) -> bool) -> bool {
        self.sizes.iter().all(|&(l, w)| test(l, w))
    }
}

pub(super) fn lower_bound(instance: &SheetInstance) -> u64 {
    let k = instance.kerf;
    // The smallest sheet every stock's fits in: a bound on it holds for any stock.
    let length = (0..instance.stock.len()).map(|t| instance.inner(t).l).max().unwrap_or(0) + k;
    let width = (0..instance.stock.len()).map(|t| instance.inner(t).w).max().unwrap_or(0) + k;
    let kinds: Vec<Kind> = instance
        .items
        .iter()
        .filter(|item| item.copies > 0)
        .map(|item| Kind {
            sizes: item.orientations().map(|t| item.size(t)).map(|(l, w)| (l + k, w + k)).collect(),
            copies: u64::from(item.copies),
        })
        .collect();
    if kinds.is_empty() {
        return 0;
    }
    let bound = projection(&kinds, length, width, false)
        .max(projection(&kinds, length, width, true))
        .max(l2(&kinds, length, width))
        .max(dual_feasible(&kinds, length, width))
        .max(incompatible(&kinds, length, width));
    if bound <= 1 && instance.stock.len() == 1 {
        let pieces: Vec<usize> =
            instance.items.iter().enumerate().flat_map(|(i, item)| std::iter::repeat_n(i, item.copies as usize)).collect();
        if pieces.len() <= ONE_SHEET_PIECES && matches!(exact::fit(instance, &pieces, 0, ONE_SHEET_RECTANGLES), Fit::Impossible) {
            return 2;
        }
    }
    bound
}

#[cfg(test)]
fn incompatible_count(instance: &SheetInstance) -> u64 {
    let k = instance.kerf;
    let kinds: Vec<Kind> = instance
        .items
        .iter()
        .map(|item| Kind {
            sizes: item.orientations().map(|t| item.size(t)).map(|(l, w)| (l + k, w + k)).collect(),
            copies: u64::from(item.copies),
        })
        .collect();
    incompatible(&kinds, instance.inner(0).l + k, instance.inner(0).w + k)
}

/// The pieces of a set no two of which share a sheet: the kinds the largest first, each taken
/// when it shares a sheet with none of the set's — with all its copies when two of them cannot
/// share one either, else one.
fn incompatible(kinds: &[Kind], length: Length, width: Length) -> u64 {
    let together = |a: &Kind, b: &Kind| {
        a.sizes.iter().any(|&(la, wa)| {
            b.sizes.iter().any(|&(lb, wb)| (la + lb <= length && wa.max(wb) <= width) || (wa + wb <= width && la.max(lb) <= length))
        })
    };
    let area = |k: &Kind| k.sizes.iter().map(|&(l, w)| l as i128 * w as i128).max().unwrap_or(0);
    let mut order: Vec<&Kind> = kinds.iter().collect();
    order.sort_by_key(|k| std::cmp::Reverse(area(k)));
    let mut set: Vec<&Kind> = Vec::new();
    let mut count = 0;
    for kind in order {
        if set.iter().all(|other| !together(kind, other)) {
            count += if together(kind, kind) { 1 } else { kind.copies };
            set.push(kind);
        }
    }
    count
}

/// The pieces that cannot be one above the other (across: one beside the other) as bars.
fn projection(kinds: &[Kind], length: Length, width: Length, across: bool) -> u64 {
    let (bar, other) = if across { (width, length) } else { (length, width) };
    let along = |&(l, w): &(Length, Length)| if across { (w, l) } else { (l, w) };
    let items: Vec<LinearItem> = kinds
        .iter()
        .filter(|kind| kind.sizes.iter().map(along).all(|(_, o)| 2 * o > other))
        .map(|kind| LinearItem {
            length: kind.sizes.iter().map(along).map(|(a, _)| a).min().expect("a kind has a size"),
            copies: kind.copies as u32,
        })
        .collect();
    if items.is_empty() {
        return 0;
    }
    linear::lower_bound(&LinearInstance { stock: vec![LinearStock::format(bar)], kerf: 0, trim: 0, keep: None, items })
}

/// Martello and Vigo's L2, the best over `p` and `q` among the pieces' sizes.
fn l2(kinds: &[Kind], length: Length, width: Length) -> u64 {
    let sheet = length as i128 * width as i128;
    let candidates = |half: Length, pick: fn(&(Length, Length)) -> Length| {
        let mut values: Vec<Length> = kinds.iter().flat_map(|kind| kind.sizes.iter().map(pick)).filter(|&v| 2 * v <= half).collect();
        values.push(1);
        values.sort_unstable();
        values.dedup();
        values
    };
    let ps = candidates(length, |s| s.0);
    let qs = candidates(width, |s| s.1);
    let mut best = 0u64;
    for &p in &ps {
        for &q in &qs {
            let (mut alone, mut halves, mut halves_area, mut rest_area) = (0u64, 0u64, 0i128, 0i128);
            for kind in kinds {
                let area = kind.sizes[0].0 as i128 * kind.sizes[0].1 as i128 * kind.copies as i128;
                if kind.all(|l, w| l > length - p && w > width - q) {
                    alone += kind.copies;
                } else if kind.all(|l, w| 2 * l > length && 2 * w > width) {
                    halves += kind.copies;
                    halves_area += area;
                } else if kind.all(|l, w| l >= p && w >= q) {
                    rest_area += area;
                }
            }
            let room = halves as i128 * sheet - halves_area;
            let extra = if rest_area > room { ((rest_area - room + sheet - 1) / sheet) as u64 } else { 0 };
            best = best.max(alone + halves + extra);
        }
    }
    best
}

/// A dual feasible function on `[0, size]`, as integers: its value and the sheet's, both scaled
/// alike.
#[derive(Clone, Copy)]
enum Dff {
    Identity,
    /// Fekete and Schepers' `u^(k)`, scaled by `k`.
    U(i64),
    /// `U^(ε)`: what is longer than `size − ε` takes it all, what is shorter than `ε` nothing.
    Epsilon(Length),
}

impl Dff {
    fn value(self, x: Length, size: Length) -> i128 {
        let (x, size) = (x as i128, size as i128);
        match self {
            Dff::Identity => x,
            Dff::U(k) => {
                let k = k as i128;
                if ((k + 1) * x) % size == 0 { x * k } else { ((k + 1) * x / size) * size }
            }
            Dff::Epsilon(e) => {
                let e = e as i128;
                if x > size - e {
                    size
                } else if x < e {
                    0
                } else {
                    x
                }
            }
        }
    }

    fn capacity(self, size: Length) -> i128 {
        match self {
            Dff::U(k) => size as i128 * k as i128,
            _ => size as i128,
        }
    }
}

/// The area bound on the sizes mapped by every pair of functions, one per direction.
fn dual_feasible(kinds: &[Kind], length: Length, width: Length) -> u64 {
    let functions = |size: Length, pick: fn(&(Length, Length)) -> Length| {
        let mut fs = vec![Dff::Identity];
        fs.extend((1..=MOST_K).map(Dff::U));
        let mut epsilons: Vec<Length> = kinds.iter().flat_map(|kind| kind.sizes.iter().map(pick)).filter(|&v| 2 * v <= size).collect();
        epsilons.sort_unstable();
        epsilons.dedup();
        fs.extend(epsilons.into_iter().map(Dff::Epsilon));
        fs
    };
    let along = functions(length, |s| s.0);
    let across = functions(width, |s| s.1);
    // Each function's values on every kind's every orientation.
    let values = |fs: &[Dff], size: Length, pick: fn(&(Length, Length)) -> Length| -> Vec<Vec<Vec<i128>>> {
        fs.iter().map(|f| kinds.iter().map(|kind| kind.sizes.iter().map(|s| f.value(pick(s), size)).collect()).collect()).collect()
    };
    let along_values = values(&along, length, |s| s.0);
    let across_values = values(&across, width, |s| s.1);
    let mut best = 0u64;
    for (f, fv) in along.iter().zip(&along_values) {
        for (g, gv) in across.iter().zip(&across_values) {
            let total: i128 = kinds
                .iter()
                .enumerate()
                .map(|(i, kind)| {
                    let least = (0..kind.sizes.len()).map(|o| fv[i][o] * gv[i][o]).min().expect("a kind has a size");
                    least * kind.copies as i128
                })
                .sum();
            let sheet = f.capacity(length) * g.capacity(width);
            best = best.max(((total + sheet - 1) / sheet) as u64);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::super::{SheetInstance, SheetItem};

    fn instance(length: i64, width: i64, kerf: i64, items: &[(i64, i64, u32, bool)]) -> SheetInstance {
        SheetInstance {
            stock: vec![super::super::SheetStock::format(length, width)],
            kerf,
            trim: 0,
            stages: None,
            first_cuts: super::super::FirstCuts::Any,
            keep: None,
            items: items.iter().map(|&(length, width, copies, rotate)| SheetItem { length, width, copies, rotate }).collect(),
        }
    }

    #[test]
    fn tall_pieces_cannot_stack() {
        // Three pieces 4 × 6 on a 10 × 10 sheet: the area says 1, side by side they need 2.
        assert_eq!(super::lower_bound(&instance(10, 10, 0, &[(4, 6, 3, false)])), 2);
    }

    #[test]
    fn a_turnable_piece_counts_only_if_both_ways() {
        // Turned, the third 4 × 6 lies across above the other two: one sheet, and the bound
        // must not claim two from the pieces' height.
        assert_eq!(super::lower_bound(&instance(10, 10, 0, &[(4, 6, 3, true)])), 1);
    }

    #[test]
    fn the_bound_never_exceeds_a_plan() {
        let mut rng = crate::rng::Rng(5);
        for _ in 0..300 {
            let (length, width) = (rng.range(10, 120), rng.range(10, 120));
            let kerf = rng.range(0, 3);
            let items: Vec<_> = (0..rng.range(1, 15))
                .map(|_| (rng.range(1, length), rng.range(1, width), rng.range(1, 4) as u32, rng.range(0, 1) == 1))
                .collect();
            let inst = instance(length, width, kerf, &items);
            let plan = super::super::best_greedy(&inst).unwrap();
            assert!(super::lower_bound(&inst) <= plan.sheets.len() as u64, "{inst:?}");
        }
    }

    #[test]
    fn large_pieces_no_two_of_which_share_a_sheet() {
        // Four 2344 × 1510 and two 2350 × 1026 pieces, turnable, on a 1820 × 3310 sheet, a kerf
        // of 5: however turned, no two fit together, so six sheets (the area says four, the
        // other bounds five).
        let inst = instance(1820, 3310, 5, &[(2344, 1510, 4, true), (2350, 1026, 2, true)]);
        assert_eq!(super::incompatible_count(&inst), 6);
        assert_eq!(super::lower_bound(&inst), 6);
    }
}
