//! Parts laid freely on sheets, not cut through: a CNC router's or a laser's plan
//! (docs/model/packing.md#free-placement, decision 0003).
//!
//! The sheets, the items and the placements are every rectangle's (`sheet`); a plan is each
//! sheet's placements, no cut tree. Two pieces are at least the spacing apart along `x` or
//! along `y`, every piece at least the margin from the sheet's edges — what OpenCutList gives
//! PackingSolver as `fake_spacing` and `fake_trimming`.
//!
//! The solver lays guillotine plans: one is a free plan, and the best known guillotine costs
//! are the free ones on all but about 2 % of the literature's instances (decision 0003). Which
//! search would lay parts freely is left to the decision shared with the nesting.

use super::guillotine::{self, FirstCuts, GuillotineSettings, SheetInstance};
use super::{Placement, RectItem, SheetStock};
use crate::{Cost, Length, PackingError};

/// Parts to lay on sheets taken from the stock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RectangleInstance {
    /// The sheets that may be used: formats and offcuts.
    pub stock: Vec<SheetStock>,
    /// The least length between two pieces, along `x` or along `y`: a tool's diameter.
    pub spacing: Length,
    /// The least length between an edge of a sheet and its pieces.
    pub margin: Length,
    /// The smallest offcut worth keeping, as `SheetInstance::keep`: handed to the guillotine
    /// solver, which prefers the plan keeping the largest.
    pub keep: Option<(Length, Length)>,
    pub items: Vec<RectItem>,
}

/// The sheets used, each its pieces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RectanglePlan {
    pub sheets: Vec<RectangleSheet>,
}

/// A sheet used: which stock, and its pieces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RectangleSheet {
    pub stock: usize,
    pub placements: Vec<Placement>,
}

/// How long the search goes on: the guillotine solver's, whose plans are this problem's for now
/// (decision 0005). A search laying parts freely would add its own.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RectangleSettings {
    pub guillotine: GuillotineSettings,
}

impl RectangleInstance {
    /// The guillotine instance whose plans are this one's: the same stock, spacing, margin and
    /// items, no limit of stages.
    pub fn guillotine(&self) -> SheetInstance {
        SheetInstance {
            stock: self.stock.clone(),
            spacing: self.spacing,
            margin: self.margin,
            stages: None,
            first_cuts: FirstCuts::Any,
            skip_first_stage: false,
            keep: self.keep,
            items: self.items.clone(),
        }
    }

    /// What a plan costs: its sheets' stocks.
    pub fn cost(&self, plan: &RectanglePlan) -> Cost {
        plan.sheets.iter().map(|s| self.stock[s.stock].cost()).sum()
    }
}

/// The plan of `instance`: its guillotine plan, each sheet's placements.
pub fn solve(instance: &RectangleInstance) -> Result<RectanglePlan, PackingError> {
    solve_with(instance, &RectangleSettings::default())
}

/// `solve` with its settings.
pub fn solve_with(instance: &RectangleInstance, settings: &RectangleSettings) -> Result<RectanglePlan, PackingError> {
    let plan = guillotine::solve_with(&instance.guillotine(), &settings.guillotine)?;
    Ok(RectanglePlan { sheets: plan.sheets.iter().map(|s| RectangleSheet { stock: s.stock, placements: s.placements() }).collect() })
}

/// The fewest sheets of one format any plan takes: the guillotine's bounds, none of which
/// assumes the guillotine (docs/model/packing.md#free-placement).
pub fn lower_bound(instance: &RectangleInstance) -> u64 {
    guillotine::lower_bound(&instance.guillotine())
}

/// The least any plan costs, as `guillotine::cost_bound`.
pub fn cost_bound(instance: &RectangleInstance) -> Cost {
    guillotine::cost_bound(&instance.guillotine())
}

/// Checks `plan` lays exactly the instance's pieces on its sheets: each sheet from a stock with
/// a copy left, each piece within the margin, turned only if its item may be, and two pieces of
/// a sheet at least the spacing apart along `x` or along `y`.
pub fn check(instance: &RectangleInstance, plan: &RectanglePlan) -> Result<(), PackingError> {
    instance.guillotine().validate()?;
    let mut placed = vec![0u64; instance.items.len()];
    let mut used = vec![0u64; instance.stock.len()];
    for (s, sheet) in plan.sheets.iter().enumerate() {
        let stock = instance.stock.get(sheet.stock).ok_or(PackingError::UnknownStock(sheet.stock))?;
        used[sheet.stock] += 1;
        // Each piece's rectangle: x, y, its far corner.
        let mut rects = Vec::with_capacity(sheet.placements.len());
        for p in &sheet.placements {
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

    fn instance(spacing: Length, margin: Length, items: &[(Length, Length, u32)]) -> RectangleInstance {
        RectangleInstance {
            stock: vec![SheetStock::format(100, 50)],
            spacing,
            margin,
            keep: None,
            items: items.iter().map(|&(length, width, copies)| RectItem { length, width, copies, rotate: false }).collect(),
        }
    }

    fn one_sheet(placements: &[(usize, Length, Length)]) -> RectanglePlan {
        let placements = placements.iter().map(|&(item, x, y)| Placement { item, x, y, turned: false }).collect();
        RectanglePlan { sheets: vec![RectangleSheet { stock: 0, placements }] }
    }

    #[test]
    fn solved_plans_are_valid_and_as_cheap_as_the_guillotine() {
        let inst = instance(3, 5, &[(40, 20, 3), (25, 15, 4), (60, 30, 1)]);
        let plan = solve(&inst).unwrap();
        check(&inst, &plan).unwrap();
        let guillotine = guillotine::solve(&inst.guillotine()).unwrap();
        assert_eq!(inst.cost(&plan), inst.guillotine().cost(&guillotine));
        assert!(plan.sheets.len() as u64 >= lower_bound(&inst));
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
        let inst = RectangleInstance {
            stock: vec![SheetStock::format(40, 40)],
            spacing: 0,
            margin: 0,
            keep: None,
            items: vec![RectItem { length: 30, width: 10, copies: 4, rotate: true }],
        };
        let at = |x, y, turned| Placement { item: 0, x, y, turned };
        let plan = RectanglePlan {
            sheets: vec![RectangleSheet {
                stock: 0,
                placements: vec![at(0, 0, false), at(30, 0, true), at(10, 30, false), at(0, 10, true)],
            }],
        };
        assert_eq!(check(&inst, &plan), Ok(()));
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
