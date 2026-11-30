//! Parts cut from sheets of one size by guillotine cuts — each cut straight across the piece
//! it splits, as a panel saw does (docs/model/packing.md#sheets).
//!
//! `x` runs along the sheet's length, `y` along its width. A part may be turned a quarter turn
//! when its grain allows it (`SheetItem::rotate`).

mod ruin;

use crate::{Length, PackingError};

/// Parts to cut from sheets, as many sheets as needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetInstance {
    /// The sheets' length (along `x`).
    pub length: Length,
    /// The sheets' width (along `y`).
    pub width: Length,
    /// The width of a cut, lost between two pieces.
    pub kerf: Length,
    pub items: Vec<SheetItem>,
}

/// A rectangle wanted, `copies` times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetItem {
    pub length: Length,
    pub width: Length,
    pub copies: u32,
    /// Whether it may be turned, its length along the sheet's width.
    pub rotate: bool,
}

/// The sheets used, each with its pieces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetPlan {
    pub sheets: Vec<Vec<Placement>>,
}

/// A piece of a sheet: which item, its corner nearest the sheet's origin, turned or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub item: usize,
    pub x: Length,
    pub y: Length,
    /// The item's length along `y`.
    pub turned: bool,
}

impl SheetItem {
    /// Its sizes along `x` and `y`, turned or not.
    pub fn size(&self, turned: bool) -> (Length, Length) {
        if turned { (self.width, self.length) } else { (self.length, self.width) }
    }

    /// The orientations it may take (one for a square).
    fn orientations(&self) -> impl Iterator<Item = bool> {
        let turn = self.rotate && self.length != self.width;
        [false, true].into_iter().filter(move |&turned| !turned || turn)
    }
}

impl SheetInstance {
    /// Checks the instance can be solved: positive sizes, every item on a sheet.
    pub fn validate(&self) -> Result<(), PackingError> {
        if self.length <= 0 || self.width <= 0 || self.kerf < 0 {
            return Err(PackingError::InvalidStock);
        }
        for (i, item) in self.items.iter().enumerate() {
            if item.length <= 0 || item.width <= 0 {
                return Err(PackingError::InvalidItem(i));
            }
            if !item.orientations().any(|turned| self.fits(item.size(turned))) {
                return Err(PackingError::ItemTooLarge(i));
            }
        }
        Ok(())
    }

    fn fits(&self, (l, w): (Length, Length)) -> bool {
        l <= self.length && w <= self.width
    }

    /// How many pieces in all.
    pub fn number_of_pieces(&self) -> u64 {
        self.items.iter().map(|item| u64::from(item.copies)).sum()
    }
}

/// The fewest sheets any plan needs: the better of the area bound (sizes grown by the kerf)
/// and the count of pieces too large, both ways, to share a sheet with one another.
pub fn lower_bound(instance: &SheetInstance) -> u64 {
    let k = instance.kerf;
    let sheet = (instance.length + k) as i128 * (instance.width + k) as i128;
    let mut area = 0i128;
    let mut large = 0u64;
    for item in instance.items.iter().filter(|item| item.copies > 0) {
        area += (item.length + k) as i128 * (item.width + k) as i128 * i128::from(item.copies);
        let alone = item.orientations().all(|turned| {
            let (l, w) = item.size(turned);
            2 * l > instance.length - k && 2 * w > instance.width - k
        });
        if alone {
            large += u64::from(item.copies);
        }
    }
    (((area + sheet - 1) / sheet) as u64).max(large)
}

/// The order the greedy places the pieces in, largest first by this measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Area,
    LongerSide,
    ShorterSide,
    Perimeter,
    Length,
    Width,
}

/// Which free rectangle a piece goes in: the one it leaves the least of, by this measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The area left.
    Area,
    /// The shorter leftover side.
    ShortSide,
    /// The longer leftover side.
    LongSide,
}

/// How the rest of a free rectangle is cut once a piece is in its corner: across its whole
/// length (`true`, the piece's strip along `x` first) or across its whole width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Split {
    ShorterLeftover,
    LongerLeftover,
    MinimizeArea,
    MaximizeArea,
    ShorterAxis,
    LongerAxis,
}

pub const ORDERS: [Order; 6] = [Order::Area, Order::LongerSide, Order::ShorterSide, Order::Perimeter, Order::Length, Order::Width];
pub const CHOICES: [Choice; 3] = [Choice::Area, Choice::ShortSide, Choice::LongSide];
pub const SPLITS: [Split; 6] =
    [Split::ShorterLeftover, Split::LongerLeftover, Split::MinimizeArea, Split::MaximizeArea, Split::ShorterAxis, Split::LongerAxis];

#[derive(Debug, Clone, Copy)]
struct Rect {
    x: Length,
    y: Length,
    l: Length,
    w: Length,
}

/// Places the pieces one by one in the order `order`, each in the free rectangle of any sheet
/// opened that `choice` prefers, a new sheet when none has room; the rest of the rectangle is
/// cut in two by `split`. Every cut runs across the rectangle it splits, so the plan is a
/// guillotine one (Jylänki's « guillotine » heuristic, the global best fit).
pub fn greedy(instance: &SheetInstance, order: Order, choice: Choice, split: Split) -> Result<SheetPlan, PackingError> {
    instance.validate()?;
    Ok(pack(instance, &pieces(instance, order), choice, split, usize::MAX).expect("no limit on the sheets"))
}

/// The greedy on the pieces of `sequence`, in its order; `None` when they need more than
/// `most` sheets.
pub(crate) fn pack(instance: &SheetInstance, sequence: &[usize], choice: Choice, split: Split, most: usize) -> Option<SheetPlan> {
    let kerf = instance.kerf;
    let mut plan = SheetPlan::default();
    let mut free: Vec<Vec<Rect>> = Vec::new();
    for &item in sequence {
        let spec = &instance.items[item];
        // The best (score, sheet, rectangle, turned) over the sheets opened.
        let mut best: Option<((Length, Length), usize, usize, bool)> = None;
        for (s, rects) in free.iter().enumerate() {
            for (r, rect) in rects.iter().enumerate() {
                for turned in spec.orientations() {
                    let (l, w) = spec.size(turned);
                    if l <= rect.l && w <= rect.w {
                        let score = score(choice, rect, l, w);
                        if best.is_none_or(|b| score < b.0) {
                            best = Some((score, s, r, turned));
                        }
                    }
                }
            }
        }
        let (s, r, turned) = match best {
            Some((_, s, r, turned)) => (s, r, turned),
            None => {
                if free.len() >= most {
                    return None;
                }
                let rect = Rect { x: 0, y: 0, l: instance.length, w: instance.width };
                let turned = spec
                    .orientations()
                    .filter(|&t| instance.fits(spec.size(t)))
                    .min_by_key(|&t| {
                        let (l, w) = spec.size(t);
                        score(choice, &rect, l, w)
                    })
                    .expect("validated: the item fits a sheet");
                free.push(vec![rect]);
                plan.sheets.push(Vec::new());
                (free.len() - 1, 0, turned)
            }
        };
        let rect = free[s].swap_remove(r);
        let (l, w) = spec.size(turned);
        plan.sheets[s].push(Placement { item, x: rect.x, y: rect.y, turned });
        // What is left beyond the piece along x and along y, the kerf taken.
        let left_l = rect.l - l - kerf;
        let left_w = rect.w - w - kerf;
        let across_length = match split {
            Split::ShorterLeftover => rect.l - l <= rect.w - w,
            Split::LongerLeftover => rect.l - l > rect.w - w,
            Split::MinimizeArea => l as i128 * (rect.w - w) as i128 > (rect.l - l) as i128 * w as i128,
            Split::MaximizeArea => l as i128 * (rect.w - w) as i128 <= (rect.l - l) as i128 * w as i128,
            Split::ShorterAxis => rect.l <= rect.w,
            Split::LongerAxis => rect.l > rect.w,
        };
        // Across the length: the strip beyond y spans the whole length, the one beyond x only
        // the piece's width; across the width, the other way round.
        let (beyond_y_l, beyond_x_w) = if across_length { (rect.l, w) } else { (l, rect.w) };
        for next in [
            Rect { x: rect.x, y: rect.y + w + kerf, l: beyond_y_l, w: left_w },
            Rect { x: rect.x + l + kerf, y: rect.y, l: left_l, w: beyond_x_w },
        ] {
            if next.l > 0 && next.w > 0 {
                free[s].push(next);
            }
        }
    }
    Some(plan)
}

fn score(choice: Choice, rect: &Rect, l: Length, w: Length) -> (Length, Length) {
    let (dl, dw) = (rect.l - l, rect.w - w);
    match choice {
        Choice::Area => (rect.l * rect.w - l * w, dl.min(dw)),
        Choice::ShortSide => (dl.min(dw), dl.max(dw)),
        Choice::LongSide => (dl.max(dw), dl.min(dw)),
    }
}

/// An item's size by `order`: the larger first.
pub(crate) fn order_key(item: &SheetItem, order: Order) -> (i128, i128) {
    let (l, w) = (item.length as i128, item.width as i128);
    match order {
        Order::Area => (l * w, l.max(w)),
        Order::LongerSide => (l.max(w), l.min(w)),
        Order::ShorterSide => (l.min(w), l.max(w)),
        Order::Perimeter => (l + w, l.max(w)),
        Order::Length => (l, w),
        Order::Width => (w, l),
    }
}

/// The pieces one by one, largest first by `order` (ties by item, so the order is reproducible).
fn pieces(instance: &SheetInstance, order: Order) -> Vec<usize> {
    let mut items: Vec<usize> = (0..instance.items.len()).collect();
    items.sort_by(|&a, &b| order_key(&instance.items[b], order).cmp(&order_key(&instance.items[a], order)).then(a.cmp(&b)));
    items.into_iter().flat_map(|i| std::iter::repeat_n(i, instance.items[i].copies as usize)).collect()
}

/// How long the sheets' search goes on. Its work is counted, not timed: no clock, and a run
/// gives the same plan every time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetSettings {
    /// Pieces the ruin and recreate may lay, all its attempts together.
    pub budget: u64,
    pub seed: u64,
}

impl Default for SheetSettings {
    fn default() -> Self {
        SheetSettings { budget: 5_000_000, seed: 0x5eed }
    }
}

/// The best plan of the solvers: the greedy over every order, choice and split, then, while
/// above the lower bound, ruin and recreate.
pub fn solve(instance: &SheetInstance) -> Result<SheetPlan, PackingError> {
    solve_with(instance, &SheetSettings::default())
}

/// `solve` with its settings.
pub fn solve_with(instance: &SheetInstance, settings: &SheetSettings) -> Result<SheetPlan, PackingError> {
    let greedy = best_greedy(instance)?;
    let bound = lower_bound(instance);
    if greedy.sheets.len() as u64 <= bound {
        return Ok(greedy);
    }
    Ok(ruin::ruin_and_recreate(instance, greedy, settings, bound))
}

/// The best plan of the greedy over every order, choice and split: the fewest sheets, then the
/// least used on the last sheet (the largest offcut).
pub fn best_greedy(instance: &SheetInstance) -> Result<SheetPlan, PackingError> {
    instance.validate()?;
    let mut best: Option<((usize, i128), SheetPlan)> = None;
    for order in ORDERS {
        for choice in CHOICES {
            for split in SPLITS {
                let plan = greedy(instance, order, choice, split)?;
                let key = (plan.sheets.len(), last_sheet_area(instance, &plan));
                if best.as_ref().is_none_or(|b| key < b.0) {
                    best = Some((key, plan));
                }
            }
        }
    }
    Ok(best.map(|b| b.1).unwrap_or_default())
}

fn last_sheet_area(instance: &SheetInstance, plan: &SheetPlan) -> i128 {
    plan.sheets.last().map_or(0, |sheet| {
        sheet
            .iter()
            .map(|p| {
                let (l, w) = instance.items[p.item].size(p.turned);
                l as i128 * w as i128
            })
            .sum()
    })
}

/// Checks `plan` cuts exactly the instance's pieces from its sheets, by guillotine cuts the
/// kerf wide.
pub fn check(instance: &SheetInstance, plan: &SheetPlan) -> Result<(), PackingError> {
    instance.validate()?;
    let mut placed = vec![0u64; instance.items.len()];
    for (s, sheet) in plan.sheets.iter().enumerate() {
        let mut rects = Vec::with_capacity(sheet.len());
        for p in sheet {
            let item = instance.items.get(p.item).ok_or(PackingError::UnknownItem(p.item))?;
            let (l, w) = item.size(p.turned);
            let turned_badly = p.turned && !item.rotate;
            if turned_badly || p.x < 0 || p.y < 0 || p.x + l > instance.length || p.y + w > instance.width {
                return Err(PackingError::OutOfStock { bin: s, item: p.item });
            }
            placed[p.item] += 1;
            rects.push(Rect { x: p.x, y: p.y, l, w });
        }
        if !guillotine_separable(&mut rects, instance.kerf) {
            return Err(PackingError::NotSeparable { bin: s });
        }
    }
    for (i, item) in instance.items.iter().enumerate() {
        if placed[i] != u64::from(item.copies) {
            return Err(PackingError::WrongCount { item: i, placed: placed[i], copies: u64::from(item.copies) });
        }
    }
    Ok(())
}

/// Whether the rectangles can be cut apart by guillotine cuts the kerf wide. A cut found is as
/// good as any: the rectangles on either side of a cut of a guillotine set are guillotine sets.
fn guillotine_separable(rects: &mut [Rect], kerf: Length) -> bool {
    if rects.len() <= 1 {
        return true;
    }
    type Span = fn(&Rect) -> (Length, Length);
    let along_x: Span = |r| (r.x, r.x + r.l);
    let along_y: Span = |r| (r.y, r.y + r.w);
    for span in [along_x, along_y] {
        rects.sort_by_key(span);
        let mut end = Length::MIN;
        for i in 0..rects.len() - 1 {
            end = end.max(span(&rects[i]).1);
            if end + kerf <= span(&rects[i + 1]).0 {
                let (before, after) = rects.split_at_mut(i + 1);
                return guillotine_separable(before, kerf) && guillotine_separable(after, kerf);
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(length: Length, width: Length, kerf: Length, items: &[(Length, Length, u32, bool)]) -> SheetInstance {
        SheetInstance {
            length,
            width,
            kerf,
            items: items.iter().map(|&(length, width, copies, rotate)| SheetItem { length, width, copies, rotate }).collect(),
        }
    }

    #[test]
    fn four_quarters_fill_a_sheet_with_the_kerf() {
        // 2 × 48 + 4 = 100 both ways.
        let inst = instance(100, 100, 4, &[(48, 48, 4, false)]);
        let plan = solve(&inst).unwrap();
        assert_eq!(plan.sheets.len(), 1);
        check(&inst, &plan).unwrap();
        assert_eq!(lower_bound(&inst), 1);
    }

    #[test]
    fn rotation_lets_a_part_fit() {
        let inst = instance(100, 50, 0, &[(40, 90, 1, true)]);
        let plan = solve(&inst).unwrap();
        assert!(plan.sheets[0][0].turned);
        check(&inst, &plan).unwrap();
        let grain = instance(100, 50, 0, &[(40, 90, 1, false)]);
        assert_eq!(solve(&grain), Err(PackingError::ItemTooLarge(0)));
    }

    #[test]
    fn large_parts_take_a_sheet_each() {
        let inst = instance(100, 100, 0, &[(51, 51, 3, true)]);
        assert_eq!(lower_bound(&inst), 3);
        assert_eq!(solve(&inst).unwrap().sheets.len(), 3);
    }

    #[test]
    fn the_checker_refuses_a_pinwheel() {
        // Four pieces of 2 × 1 turning about a square in the middle of a 3 × 3 sheet: no cut
        // runs across.
        let inst = instance(3, 3, 0, &[(2, 1, 4, true), (1, 1, 1, false)]);
        let at = |item, x, y, turned| Placement { item, x, y, turned };
        let pinwheel = SheetPlan {
            sheets: vec![vec![at(0, 0, 0, false), at(0, 2, 0, true), at(0, 1, 2, false), at(0, 0, 1, true), at(1, 1, 1, false)]],
        };
        assert_eq!(check(&inst, &pinwheel), Err(PackingError::NotSeparable { bin: 0 }));
    }

    #[test]
    fn the_checker_wants_the_kerf_between_pieces() {
        let inst = instance(110, 10, 3, &[(50, 10, 2, false)]);
        let at = |x| Placement { item: 0, x, y: 0, turned: false };
        let touching = SheetPlan { sheets: vec![vec![at(0), at(50)]] };
        assert_eq!(check(&inst, &touching), Err(PackingError::NotSeparable { bin: 0 }));
        let cut = SheetPlan { sheets: vec![vec![at(0), at(53)]] };
        check(&inst, &cut).unwrap();
        let beyond = SheetPlan { sheets: vec![vec![at(0), at(61)]] };
        assert_eq!(check(&inst, &beyond), Err(PackingError::OutOfStock { bin: 0, item: 0 }));
    }

    #[test]
    fn random_instances_give_valid_plans_above_the_bound() {
        let mut rng = crate::rng::Rng(11);
        for _ in 0..100 {
            let (length, width) = (rng.range(50, 300), rng.range(50, 300));
            let kerf = rng.range(0, 4);
            let items: Vec<_> = (0..rng.range(1, 20))
                .map(|_| (rng.range(1, length), rng.range(1, width), rng.range(1, 4) as u32, rng.range(0, 1) == 1))
                .collect();
            let inst = instance(length, width, kerf, &items);
            let plan = solve(&inst).unwrap();
            check(&inst, &plan).unwrap();
            assert!(plan.sheets.len() as u64 >= lower_bound(&inst));
        }
    }
}
