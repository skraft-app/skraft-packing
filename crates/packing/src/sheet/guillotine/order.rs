//! The parts of each split put in the order the rules ask (`StageOrder`), once the solution is
//! found, by PackingSolver's criteria (its `sort_subplates`; docs/model/packing.md#sheets). The
//! parts of a split span its rectangle the other way: laid again one after the other from its
//! start, in any order, the cuts stay guillotine, at the same stages, as many. One exception to
//! PackingSolver: a part holding an offcut along the far edge stays there.

use std::cmp::Ordering;

use super::{Content, Cut, Guillotine, StageOrder};
use crate::{Instance, Length, Solution};

/// Every sheet's splits in the rules' order, the offcuts last.
pub(super) fn order_stages(instance: &Instance<Guillotine>, solution: &mut Solution<Guillotine>) {
    let order = instance.rules.order;
    if order == StageOrder::Solver {
        return;
    }
    for bin in &mut solution.bins {
        let inner = instance.inner(bin.stock);
        order_cut(instance, order, (inner.x + inner.l, inner.y + inner.w), &mut bin.layout);
    }
}

/// What a part is ordered by, PackingSolver's: its pieces' extent along `x` and `y` — a piece's
/// own, a split's the sum of its parts' along it and the largest across, an offcut none —, its
/// waste and its area.
#[derive(Clone, Copy)]
struct Measure {
    x: Length,
    y: Length,
    /// Its offcuts' areas, and what its splits leave past their last part, the cut before it
    /// not counted.
    waste: i128,
    area: i128,
}

/// Whether the tree holds an offcut reaching `far` along `x` (`along_x`) or `y`.
fn offcut_at(cut: &Cut, along_x: bool, far: Length) -> bool {
    match &cut.content {
        Content::Offcut => (if along_x { cut.x + cut.length } else { cut.y + cut.width }) == far,
        Content::Piece { .. } => false,
        Content::Split { parts, .. } => parts.iter().any(|p| offcut_at(p, along_x, far)),
    }
}

/// Orders the tree under `cut`, its parts' trees first; returns its measure. `far`: the usable
/// rectangle's far edges, along `x` and `y`. The last part of a split, when it holds an offcut
/// along the far edge, stays last where it is: the offcut keeps running on through the trim, and
/// the sheet's leftover stays whole at its end (PackingSolver drops the offcuts and lays them past
/// the last part, but our trees may hold one in a strip).
fn order_cut(instance: &Instance<Guillotine>, order: StageOrder, far: (Length, Length), cut: &mut Cut) -> Measure {
    let area = i128::from(cut.length) * i128::from(cut.width);
    let (origin_x, origin_y) = (cut.x, cut.y);
    let Content::Split { along_x, parts } = &mut cut.content else {
        return match cut.content {
            Content::Piece { .. } => Measure { x: cut.length, y: cut.width, waste: 0, area },
            _ => Measure { x: 0, y: 0, waste: area, area },
        };
    };
    let along_x = *along_x;
    let along = |c: &Cut| if along_x { c.length } else { c.width };
    let start = |c: &Cut| if along_x { c.x } else { c.y };
    let (size, across) = if along_x { (cut.length, cut.width) } else { (cut.width, cut.length) };
    let edge = if along_x { far.0 } else { far.1 };
    let kept =
        parts.last().filter(|last| last.content != Content::Offcut && start(last) + along(last) == edge && offcut_at(last, along_x, edge));
    let kept = kept.is_some() && parts.len() > 1;
    let mut keyed: Vec<(Measure, bool, Cut)> = parts
        .drain(..)
        .map(|mut part| {
            let measure = order_cut(instance, order, far, &mut part);
            let offcut = part.content == Content::Offcut;
            (measure, offcut, part)
        })
        .collect();
    let used: Length = keyed.iter().map(|(_, _, p)| along(p)).sum::<Length>() + instance.spacing * (keyed.len() as Length - 1);
    let tail = (size - used - instance.spacing).max(0);
    let mut measure = Measure { x: 0, y: 0, waste: i128::from(tail) * i128::from(across), area };
    for (m, _, _) in &keyed {
        if along_x {
            measure.x += m.x;
            measure.y = measure.y.max(m.y);
        } else {
            measure.y += m.y;
            measure.x = measure.x.max(m.x);
        }
        measure.waste += m.waste;
    }
    let last = if kept { keyed.pop() } else { None };
    // Lengths 1 and 2: along the split and across it. Stable: on a tie, the solver's order.
    let lengths = |m: &Measure| if along_x { (m.x, m.y) } else { (m.y, m.x) };
    keyed.sort_by(|(a, a_off, _), (b, b_off, _)| {
        let (a1, a2) = lengths(a);
        let (b1, b2) = lengths(b);
        // The denser first: waste / area smaller, by cross products.
        let density = (a.waste * b.area).cmp(&(b.waste * a.area));
        a_off.cmp(b_off).then_with(|| match order {
            StageOrder::Solver => Ordering::Equal,
            StageOrder::Size => b1.cmp(&a1).then(b2.cmp(&a2)),
            StageOrder::Density => density.then(b2.cmp(&a2)).then(b1.cmp(&a1)),
        })
    });
    let mut next = if along_x { origin_x } else { origin_y };
    for (_, _, mut part) in keyed {
        let at = start(&part);
        if along_x {
            part.shift(next - at, 0);
        } else {
            part.shift(0, next - at);
        }
        next += along(&part) + instance.spacing;
        parts.push(part);
    }
    // Where it was, against the edge: a gap the others leave is before it.
    parts.extend(last.map(|(_, _, part)| part));
    measure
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
    fn by_size_the_pieces_not_their_part() {
        // On a sheet of 100 × 30, a strip 20 deep holding a piece 30 × 5 and offcuts, then a strip
        // 10 deep, one piece: by its pieces, the first is 5 deep, PackingSolver's measure; it
        // goes after.
        let item = |length, width| RectItem { length, width, copies: 1, rotate: false };
        let instance = Instance {
            stock: vec![SheetStock::format(100, 30)],
            spacing: 0,
            margin: 0,
            keep: None,
            items: vec![item(30, 5), item(100, 10)],
            rules: Guillotine { order: StageOrder::Size, ..Guillotine::default() },
        };
        let piece = |item| Content::Piece { item, turned: false };
        let recut = Content::Split { along_x: false, parts: vec![leaf(0, 0, 30, 5, piece(0)), leaf(0, 5, 30, 15, Content::Offcut)] };
        let strip = Content::Split { along_x: true, parts: vec![leaf(0, 0, 30, 20, recut), leaf(30, 0, 70, 20, Content::Offcut)] };
        let parts = vec![leaf(0, 0, 100, 20, strip), leaf(0, 20, 100, 10, piece(1))];
        let mut solution = Solution { bins: vec![Bin { stock: 0, layout: leaf(0, 0, 100, 30, Content::Split { along_x: false, parts }) }] };
        order_stages(&instance, &mut solution);
        check(&instance, &solution).unwrap();
        let at: Vec<_> = solution.bins[0].layout.placements().iter().map(|p| (p.item, p.y)).collect();
        assert_eq!(at, vec![(1, 0), (0, 10)]);
    }

    #[test]
    fn an_offcut_along_the_far_edge_stays_there() {
        // A sheet of 1020 × 520, margin 10: a piece 400 × 500, then a stack of 600 holding a piece
        // 600 × 200 and an offcut against the far edges. By size the stack would go first; it
        // stays last, its offcut 610 × 310 through the trims.
        let item = |length, width| RectItem { length, width, copies: 1, rotate: false };
        let instance = Instance {
            stock: vec![SheetStock::format(1020, 520)],
            spacing: 0,
            margin: 10,
            keep: Some((0, 0)),
            items: vec![item(400, 500), item(600, 200)],
            rules: Guillotine { order: StageOrder::Size, ..Guillotine::default() },
        };
        let piece = |item| Content::Piece { item, turned: false };
        let stack =
            Content::Split { along_x: false, parts: vec![leaf(410, 10, 600, 200, piece(1)), leaf(410, 210, 600, 300, Content::Offcut)] };
        let parts = vec![leaf(10, 10, 400, 500, piece(0)), leaf(410, 10, 600, 500, stack)];
        let found = Solution { bins: vec![Bin { stock: 0, layout: leaf(10, 10, 1000, 500, Content::Split { along_x: true, parts }) }] };
        let mut ordered = found.clone();
        order_stages(&instance, &mut ordered);
        check(&instance, &ordered).unwrap();
        assert_eq!(ordered, found);
        assert_eq!(instance.kept_value(&ordered), instance.kept_value(&found));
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
                // The offcuts along the far edges stay there: none loses its trims.
                assert!(instance.kept_value(&ordered) >= instance.kept_value(&found));
                for (a, b) in found.bins.iter().zip(&ordered.bins) {
                    assert_eq!(a.layout.cuts().len(), b.layout.cuts().len());
                }
            }
        }
    }
}
