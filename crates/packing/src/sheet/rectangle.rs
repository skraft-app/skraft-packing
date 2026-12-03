//! Parts laid freely on sheets, not cut through: a CNC router's or a laser's solution
//! (docs/model/packing.md#free-placement, decision 0003).
//!
//! The sheets, the items and the placements are every rectangle's (`sheet`); a solution is each
//! sheet's placements, no cut tree. Two pieces are at least the spacing apart along `x` or
//! along `y`, every piece at least the margin from the sheet's edges — what OpenCutList gives
//! PackingSolver as `fake_spacing` and `fake_trimming`.
//!
//! The solver lays guillotine solutions: one is a free solution, and the best known guillotine
//! costs are the free ones on all but about 2 % of the literature's instances (decision 0003). Which
//! search would lay parts freely is left to the decision shared with the nesting.

use super::guillotine::{self, FirstCuts, Guillotine, GuillotineSettings};
use super::{Placement, RectItem, SheetStock};
use crate::{Bin, Cost, Instance, Length, PackingError, Problem, Solution};

/// Parts laid freely on sheets: no rules of its own. Two pieces are at least the spacing apart
/// along `x` or along `y`: a tool's diameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Rectangle;

impl Problem for Rectangle {
    type Stock = SheetStock;
    type Item = RectItem;
    /// Its length and width either way, handed to the guillotine solver, which prefers the solution
    /// keeping the largest.
    type Keep = (Length, Length);
    /// The sheet's pieces.
    type Layout = Vec<Placement>;
    type Settings = RectangleSettings;

    fn validate(instance: &Instance<Rectangle>) -> Result<(), PackingError> {
        instance.guillotine().validate()
    }

    fn solve_with(instance: &Instance<Rectangle>, settings: &RectangleSettings) -> Result<Solution<Rectangle>, PackingError> {
        solve_with(instance, settings)
    }

    fn check(instance: &Instance<Rectangle>, solution: &Solution<Rectangle>) -> Result<(), PackingError> {
        check(instance, solution)
    }

    fn lower_bound(instance: &Instance<Rectangle>) -> u64 {
        lower_bound(instance)
    }

    fn cost_bound(instance: &Instance<Rectangle>) -> Cost {
        cost_bound(instance)
    }

    fn filled(instance: &Instance<Rectangle>, layout: &Vec<Placement>) -> i64 {
        super::area(&instance.items, layout)
    }
}

/// How long the search goes on: the guillotine solver's, whose solutions are this problem's for now
/// (decision 0005). A search laying parts freely would add its own.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectangleSettings {
    pub guillotine: GuillotineSettings,
}

impl Instance<Rectangle> {
    /// The guillotine instance whose solutions are this one's: the same stock, spacing, margin and
    /// items, no limit of stages.
    pub fn guillotine(&self) -> Instance<Guillotine> {
        Instance {
            stock: self.stock.clone(),
            spacing: self.spacing,
            margin: self.margin,
            keep: self.keep,
            items: self.items.clone(),
            rules: Guillotine { stages: None, first_cuts: FirstCuts::Any, skip_first_stage: false, ..Guillotine::default() },
        }
    }
}

/// A guillotine solution is a free one: each tree gives its placements.
impl From<Solution<Guillotine>> for Solution<Rectangle> {
    fn from(solution: Solution<Guillotine>) -> Self {
        Solution { bins: solution.bins.iter().map(|bin| Bin { stock: bin.stock, layout: bin.placements() }).collect() }
    }
}

/// `solve_with` with the default settings.
#[cfg(test)]
fn solve(instance: &Instance<Rectangle>) -> Result<Solution<Rectangle>, PackingError> {
    solve_with(instance, &RectangleSettings::default())
}

/// The solution of `instance`: its guillotine solution, each sheet's placements.
fn solve_with(instance: &Instance<Rectangle>, settings: &RectangleSettings) -> Result<Solution<Rectangle>, PackingError> {
    Ok(guillotine::solve_with(&instance.guillotine(), &settings.guillotine)?.into())
}

/// The fewest sheets of one format any solution takes: every rectangle's bounds
/// (docs/model/packing.md#free-placement).
fn lower_bound(instance: &Instance<Rectangle>) -> u64 {
    super::bound::lower_bound(instance)
}

/// The least any solution costs, as `guillotine::cost_bound`.
fn cost_bound(instance: &Instance<Rectangle>) -> Cost {
    guillotine::cost_bound(&instance.guillotine())
}

/// Checks `solution` lays exactly the instance's pieces on its sheets: each sheet from a stock with
/// a copy left, each piece within the margin, turned only if its item may be, and two pieces of
/// a sheet at least the spacing apart along `x` or along `y`.
fn check(instance: &Instance<Rectangle>, solution: &Solution<Rectangle>) -> Result<(), PackingError> {
    instance.validate()?;
    let mut placed = vec![0u64; instance.items.len()];
    let mut used = vec![0u64; instance.stock.len()];
    for (s, sheet) in solution.bins.iter().enumerate() {
        let stock = instance.stock.get(sheet.stock).ok_or(PackingError::UnknownStock(sheet.stock))?;
        used[sheet.stock] += 1;
        // Each piece's rectangle: x, y, its far corner.
        let mut rects = Vec::with_capacity(sheet.layout.len());
        for p in &sheet.layout {
            let item = instance.items.get(p.item).ok_or(PackingError::UnknownItem(p.item))?;
            let (l, w) = item.size(p.turned);
            let m = instance.margin;
            if (p.turned && !item.rotate) || p.x < m || p.y < m || p.x + l > stock.length - m || p.y + w > stock.width - m {
                return Err(PackingError::OutOfStock { bin: s, item: p.item });
            }
            placed[p.item] += 1;
            rects.push((p.x, p.y, p.x + l, p.y + w));
        }
        let k = instance.spacing;
        let apart = |a: &(Length, Length, Length, Length), b: &(Length, Length, Length, Length)| {
            a.2 + k <= b.0 || b.2 + k <= a.0 || a.3 + k <= b.1 || b.3 + k <= a.1
        };
        for (i, a) in rects.iter().enumerate() {
            if rects[i + 1..].iter().any(|b| !apart(a, b)) {
                return Err(PackingError::NotSeparable { bin: s });
            }
        }
    }
    for (t, stock) in instance.stock.iter().enumerate() {
        if stock.copies.is_some_and(|n| used[t] > u64::from(n)) {
            return Err(PackingError::StockExceeded(t));
        }
    }
    for (i, item) in instance.items.iter().enumerate() {
        if placed[i] != u64::from(item.copies) {
            return Err(PackingError::WrongCount { item: i, placed: placed[i], copies: u64::from(item.copies) });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(spacing: Length, margin: Length, items: &[(Length, Length, u32)]) -> Instance<Rectangle> {
        Instance {
            stock: vec![SheetStock::format(100, 50)],
            spacing,
            margin,
            keep: None,
            items: items.iter().map(|&(length, width, copies)| RectItem { length, width, copies, rotate: false }).collect(),
            rules: Rectangle,
        }
    }

    fn one_sheet(placements: &[(usize, Length, Length)]) -> Solution<Rectangle> {
        let placements = placements.iter().map(|&(item, x, y)| Placement { item, x, y, turned: false }).collect();
        Solution { bins: vec![Bin { stock: 0, layout: placements }] }
    }

    #[test]
    fn solved_solutions_are_valid_and_as_cheap_as_the_guillotine() {
        let inst = instance(3, 5, &[(40, 20, 3), (25, 15, 4), (60, 30, 1)]);
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        let guillotine = guillotine::solve(&inst.guillotine()).unwrap();
        assert_eq!(inst.cost(&solution), inst.guillotine().cost(&guillotine));
        assert!(solution.bins.len() as u64 >= lower_bound(&inst));
    }

    #[test]
    fn pieces_keep_the_spacing_along_one_axis_at_least() {
        let inst = instance(2, 0, &[(10, 10, 2)]);
        // Side by side, 2 apart: valid; 1 apart: not.
        assert_eq!(check(&inst, &one_sheet(&[(0, 0, 0), (0, 12, 0)])), Ok(()));
        assert_eq!(check(&inst, &one_sheet(&[(0, 0, 0), (0, 11, 0)])), Err(PackingError::NotSeparable { bin: 0 }));
        // Diagonal: apart along y is enough, though they overlap along x.
        assert_eq!(check(&inst, &one_sheet(&[(0, 0, 0), (0, 5, 12)])), Ok(()));
    }

    #[test]
    fn a_free_layout_no_saw_could_cut_is_valid() {
        // The pinwheel: four 30 × 10 pieces around a 20 × 20 hole, in a 40 × 40 square. No cut
        // runs across it, yet the pieces do not overlap.
        let inst = Instance {
            stock: vec![SheetStock::format(40, 40)],
            spacing: 0,
            margin: 0,
            keep: None,
            items: vec![RectItem { length: 30, width: 10, copies: 4, rotate: true }],
            rules: Rectangle,
        };
        let at = |x, y, turned| Placement { item: 0, x, y, turned };
        let solution =
            Solution { bins: vec![Bin { stock: 0, layout: vec![at(0, 0, false), at(30, 0, true), at(10, 30, false), at(0, 10, true)] }] };
        assert_eq!(check(&inst, &solution), Ok(()));
    }

    #[test]
    fn pieces_stay_within_the_margin() {
        let inst = instance(0, 5, &[(10, 10, 1)]);
        assert_eq!(check(&inst, &one_sheet(&[(0, 5, 5)])), Ok(()));
        assert_eq!(check(&inst, &one_sheet(&[(0, 4, 5)])), Err(PackingError::OutOfStock { bin: 0, item: 0 }));
        assert_eq!(check(&inst, &one_sheet(&[(0, 86, 5)])), Err(PackingError::OutOfStock { bin: 0, item: 0 }));
        assert_eq!(check(&inst, &one_sheet(&[(0, 85, 35)])), Ok(()));
    }

    #[test]
    fn every_copy_is_laid_once() {
        let inst = instance(0, 0, &[(10, 10, 2)]);
        assert_eq!(check(&inst, &one_sheet(&[(0, 0, 0)])), Err(PackingError::WrongCount { item: 0, placed: 1, copies: 2 }));
    }
}
