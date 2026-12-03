//! The parts of each split put in the order the rules ask (`StageOrder`), once the solution is
//! found (docs/model/packing.md#sheets). The parts of a split span its rectangle the other way:
//! laid again one after the other from its start, in any order, the cuts stay guillotine, at the
//! same stages, as many.

use std::cmp::{Ordering, Reverse};

use super::{Content, Cut, Guillotine, StageOrder};
use crate::{Instance, Length, Solution};

/// Every sheet's splits in the rules' order, the offcuts last.
pub(super) fn order_stages(instance: &Instance<Guillotine>, solution: &mut Solution<Guillotine>) {
    let order = instance.rules.order;
    if order == StageOrder::Solver {
        return;
    }
    for bin in &mut solution.bins {
        order_cut(instance, order, &mut bin.layout);
    }
}

/// Orders the tree under `cut`, its parts' trees first; returns the area of its pieces.
fn order_cut(instance: &Instance<Guillotine>, order: StageOrder, cut: &mut Cut) -> i128 {
    let Content::Split { along_x, parts } = &mut cut.content else {
        return match cut.content {
            Content::Piece { .. } => i128::from(cut.length) * i128::from(cut.width),
            _ => 0,
        };
    };
    let along_x = *along_x;
    let mut keyed: Vec<(Key, Cut)> = parts
        .drain(..)
        .map(|mut part| {
            let filled = order_cut(instance, order, &mut part);
            let size = if along_x { part.length } else { part.width };
            let area = i128::from(part.length) * i128::from(part.width);
            let offcut = part.content == Content::Offcut;
            (Key { offcut, size, filled, area }, part)
        })
        .collect();
    // Stable: on a tie, the solver's order.
    keyed.sort_by(|(a, _), (b, _)| a.offcut.cmp(&b.offcut).then_with(|| a.compare(b, order)));
    let filled = keyed.iter().map(|(key, _)| key.filled).sum();
    let mut next = if along_x { cut.x } else { cut.y };
    for (_, mut part) in keyed {
        let at = if along_x { part.x } else { part.y };
        if along_x {
            part.shift(next - at, 0);
        } else {
            part.shift(0, next - at);
        }
        next += if along_x { part.length } else { part.width } + instance.spacing;
        parts.push(part);
    }
    filled
}

/// What a part is ordered by.
struct Key {
    offcut: bool,
    /// Along the split.
    size: Length,
    /// The area of its pieces, and its own.
    filled: i128,
    area: i128,
}

impl Key {
    /// The first of the two in `order`.
    fn compare(&self, other: &Key, order: StageOrder) -> Ordering {
        let size = Reverse(self.size).cmp(&Reverse(other.size));
        // The denser first: filled / area larger, by cross products.
        let density = (other.filled * self.area).cmp(&(self.filled * other.area));
        match order {
            StageOrder::Solver => Ordering::Equal,
            StageOrder::Size => size.then(density),
            StageOrder::Density => density.then(size),
        }
    }
}

impl Cut {
    /// Moves the tree by `(dx, dy)`.
    fn shift(&mut self, dx: Length, dy: Length) {
        self.x += dx;
        self.y += dy;
        if let Content::Split { parts, .. } = &mut self.content {
            parts.iter_mut().for_each(|part| part.shift(dx, dy));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::guillotine::{FirstCuts, GuillotineSettings, check, solve_with};
    use crate::sheet::{RectItem, SheetStock};
    use crate::{Bin, rng::Rng};

    fn leaf(x: Length, y: Length, length: Length, width: Length, content: Content) -> Cut {
        Cut { x, y, length, width, content }
    }

    /// A strip of 100 × 30: a piece of 20, an offcut of 10, a stack of 50 a third full, a piece
    /// of 20.
    fn strip(order: StageOrder) -> (Instance<Guillotine>, Solution<Guillotine>) {
        let item = |length, width| RectItem { length, width, copies: 1, rotate: false };
        let instance = Instance {
            stock: vec![SheetStock::format(100, 30)],
            spacing: 0,
            margin: 0,
            keep: None,
            items: vec![item(20, 30), item(50, 10), item(20, 30)],
            rules: Guillotine { order, ..Guillotine::default() },
        };
        let piece = |item| Content::Piece { item, turned: false };
        let stack = Content::Split { along_x: false, parts: vec![leaf(30, 0, 50, 10, piece(1)), leaf(30, 10, 50, 20, Content::Offcut)] };
        let parts = vec![
            leaf(0, 0, 20, 30, piece(0)),
            leaf(20, 0, 10, 30, Content::Offcut),
            leaf(30, 0, 50, 30, stack),
            leaf(80, 0, 20, 30, piece(2)),
        ];
        let solution = Solution { bins: vec![Bin { stock: 0, layout: leaf(0, 0, 100, 30, Content::Split { along_x: true, parts }) }] };
        (instance, solution)
    }

    /// The parts of the root: their start, and a piece's item or the stack's first piece.
    fn parts(solution: &Solution<Guillotine>) -> Vec<(Length, Option<usize>)> {
        let Content::Split { parts, .. } = &solution.bins[0].layout.content else { unreachable!() };
        parts.iter().map(|p| (p.x, p.placements().first().map(|q| q.item))).collect()
    }

    #[test]
    fn by_size_the_largest_first() {
        let (instance, mut solution) = strip(StageOrder::Size);
        order_stages(&instance, &mut solution);
        check(&instance, &solution).unwrap();
        assert_eq!(parts(&solution), vec![(0, Some(1)), (50, Some(0)), (70, Some(2)), (90, None)]);
        // The stack's piece moved with it.
        assert_eq!(solution.bins[0].layout.placements()[0].x, 0);
    }

    #[test]
    fn by_density_the_fullest_first() {
        let (instance, mut solution) = strip(StageOrder::Density);
        order_stages(&instance, &mut solution);
        check(&instance, &solution).unwrap();
        assert_eq!(parts(&solution), vec![(0, Some(0)), (20, Some(2)), (40, Some(1)), (90, None)]);
    }

    #[test]
    fn as_found_by_the_solver() {
        let (instance, mut solution) = strip(StageOrder::Solver);
        let found = solution.clone();
        order_stages(&instance, &mut solution);
        assert_eq!(solution, found);
    }

    #[test]
    fn ordered_solutions_stay_valid_and_cut_alike() {
        let mut rng = Rng(23);
        let quick = GuillotineSettings {
            budget: 20_000,
            stall: 100,
            strips_budget: 20_000,
            gather_budget: 10_000,
            ..GuillotineSettings::default()
        };
        for _ in 0..60 {
            let (length, width, margin) = (rng.range(50, 300), rng.range(50, 300), rng.range(0, 2));
            let items = (0..rng.range(1, 15))
                .map(|_| RectItem {
                    length: rng.range(1, length - 2 * margin),
                    width: rng.range(1, width - 2 * margin),
                    copies: rng.range(1, 4) as u32,
                    rotate: rng.range(0, 1) == 1,
                })
                .collect();
            let first_cuts = [FirstCuts::Any, FirstCuts::AcrossLength, FirstCuts::AcrossWidth][rng.range(0, 2) as usize];
            let stages = [Some(2), Some(3), None][rng.range(0, 2) as usize];
            let instance = Instance {
                stock: vec![SheetStock::format(length, width)],
                spacing: rng.range(0, 3),
                margin,
                keep: [None, Some((0, 0))][rng.range(0, 1) as usize],
                items,
                rules: Guillotine { stages, first_cuts, ..Guillotine::default() },
            };
            let found = solve_with(&instance, &quick).unwrap();
            for order in [StageOrder::Size, StageOrder::Density] {
                let instance = Instance { rules: Guillotine { order, ..instance.rules }, ..instance.clone() };
                let mut ordered = found.clone();
                order_stages(&instance, &mut ordered);
                check(&instance, &ordered).unwrap();
                for (a, b) in found.bins.iter().zip(&ordered.bins) {
                    assert_eq!(a.layout.cuts().len(), b.layout.cuts().len());
                }
            }
        }
    }
}
