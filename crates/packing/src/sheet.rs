//! Parts cut from sheets of one size by guillotine cuts — each cut straight across the piece
//! it splits, as a panel saw does (docs/model/packing.md#sheets).
//!
//! `x` runs along the sheet's length, `y` along its width. A part may be turned a quarter turn
//! when its grain allows it (`SheetItem::rotate`). A plan is each sheet's cut tree
//! (decision 0063): the placements follow from it.

mod bound;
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
    /// What is cut off every edge of a sheet before its pieces, the cut's kerf included.
    pub trim: Length,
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

/// The sheets used, each its cut tree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetPlan {
    /// Each sheet's tree, its root the sheet within its trims.
    pub sheets: Vec<Cut>,
}

/// A rectangle of a sheet, and what becomes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cut {
    pub x: Length,
    pub y: Length,
    pub length: Length,
    pub width: Length,
    pub content: Content,
}

/// What becomes of a rectangle of a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// A piece, exactly the rectangle.
    Piece { item: usize, turned: bool },
    /// Left uncut: an offcut, or waste.
    Offcut,
    /// Cut by parallel cuts into parts side by side, along `x` (the cuts across the length) or
    /// along `y`. Each part spans the whole rectangle the other way; the kerf between two; what
    /// lies past the last one, thinner than a part, is lost.
    Split { along_x: bool, parts: Vec<Cut> },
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

impl Cut {
    /// The pieces of the tree.
    pub fn placements(&self) -> Vec<Placement> {
        let mut placements = Vec::new();
        self.collect(&mut placements);
        placements
    }

    fn collect(&self, placements: &mut Vec<Placement>) {
        match &self.content {
            Content::Piece { item, turned } => placements.push(Placement { item: *item, x: self.x, y: self.y, turned: *turned }),
            Content::Offcut => {}
            Content::Split { parts, .. } => parts.iter().for_each(|part| part.collect(placements)),
        }
    }

    /// Turns the `n`-th piece of the tree (in the order of `placements`) into an offcut;
    /// returns its item.
    pub(crate) fn take_piece(&mut self, n: usize) -> Option<usize> {
        fn walk(cut: &mut Cut, n: &mut usize) -> Option<usize> {
            match &mut cut.content {
                Content::Piece { item, .. } => {
                    if *n == 0 {
                        let item = *item;
                        cut.content = Content::Offcut;
                        return Some(item);
                    }
                    *n -= 1;
                    None
                }
                Content::Offcut => None,
                Content::Split { parts, .. } => parts.iter_mut().find_map(|part| walk(part, n)),
            }
        }
        walk(self, &mut { n })
    }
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
        let inner = self.inner();
        if self.length <= 0 || self.width <= 0 || self.kerf < 0 || self.trim < 0 || inner.l <= 0 || inner.w <= 0 {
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

    /// The part of a sheet the pieces may take: within its trims.
    fn inner(&self) -> Rect {
        Rect { x: self.trim, y: self.trim, l: self.length - 2 * self.trim, w: self.width - 2 * self.trim }
    }

    fn fits(&self, (l, w): (Length, Length)) -> bool {
        let inner = self.inner();
        l <= inner.l && w <= inner.w
    }

    /// How many pieces in all.
    pub fn number_of_pieces(&self) -> u64 {
        self.items.iter().map(|item| u64::from(item.copies)).sum()
    }
}

/// The fewest sheets any plan needs: the best of Martello and Vigo's projections and L2, and
/// of the area bounds through Fekete and Schepers' dual feasible functions (`sheet/bound.rs`).
pub fn lower_bound(instance: &SheetInstance) -> u64 {
    bound::lower_bound(instance)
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: Length,
    y: Length,
    l: Length,
    w: Length,
}

/// A cut tree being built: its nodes in an arena, the free ones leaves.
struct Tree {
    nodes: Vec<Node>,
}

struct Node {
    rect: Rect,
    content: Building,
}

enum Building {
    Free,
    Piece {
        item: usize,
        turned: bool,
    },
    /// A part cut off, then the rest if any: a node is split in two at most.
    Split {
        along_x: bool,
        first: usize,
        rest: Option<usize>,
    },
}

impl Tree {
    fn add(&mut self, rect: Rect) -> usize {
        self.nodes.push(Node { rect, content: Building::Free });
        self.nodes.len() - 1
    }

    /// Cuts `size` off the start of free node `n`, along `x` or `y`: the part cut off and the
    /// rest, if anything is left past the kerf. When `size` is the whole node, it is the part.
    fn divide(&mut self, n: usize, along_x: bool, size: Length, kerf: Length) -> (usize, Option<usize>) {
        let r = self.nodes[n].rect;
        let whole = if along_x { r.l } else { r.w };
        if size == whole {
            return (n, None);
        }
        let first = if along_x { Rect { l: size, ..r } } else { Rect { w: size, ..r } };
        let left = whole - size - kerf;
        let rest = (left > 0)
            .then(|| if along_x { Rect { x: r.x + size + kerf, l: left, ..r } } else { Rect { y: r.y + size + kerf, w: left, ..r } });
        let first = self.add(first);
        let rest = rest.map(|rect| self.add(rect));
        self.nodes[n].content = Building::Split { along_x, first, rest };
        (first, rest)
    }

    fn cut(&self, n: usize) -> Cut {
        let node = &self.nodes[n];
        let content = match &node.content {
            Building::Free => Content::Offcut,
            Building::Piece { item, turned } => Content::Piece { item: *item, turned: *turned },
            Building::Split { along_x, first, rest } => {
                // A rest split again the same way carries on the same series of cuts.
                let mut parts = vec![self.cut(*first)];
                let mut rest = *rest;
                while let Some(r) = rest {
                    match &self.nodes[r].content {
                        Building::Split { along_x: same, first, rest: more } if same == along_x => {
                            parts.push(self.cut(*first));
                            rest = *more;
                        }
                        _ => {
                            parts.push(self.cut(r));
                            rest = None;
                        }
                    }
                }
                Content::Split { along_x: *along_x, parts }
            }
        };
        Cut { x: node.rect.x, y: node.rect.y, length: node.rect.l, width: node.rect.w, content }
    }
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
    let mut tree = Tree { nodes: Vec::with_capacity(4 * sequence.len() + 1) };
    let mut roots: Vec<usize> = Vec::new();
    // Each sheet's free nodes.
    let mut free: Vec<Vec<usize>> = Vec::new();
    for &item in sequence {
        let spec = &instance.items[item];
        // The best (score, sheet, free node's place, turned) over the sheets opened.
        let mut best: Option<((Length, Length), usize, usize, bool)> = None;
        for (s, nodes) in free.iter().enumerate() {
            for (f, &n) in nodes.iter().enumerate() {
                let rect = &tree.nodes[n].rect;
                for turned in spec.orientations() {
                    let (l, w) = spec.size(turned);
                    if l <= rect.l && w <= rect.w {
                        let score = score(choice, rect, l, w);
                        if best.is_none_or(|b| score < b.0) {
                            best = Some((score, s, f, turned));
                        }
                    }
                }
            }
        }
        let (s, f, turned) = match best {
            Some((_, s, f, turned)) => (s, f, turned),
            None => {
                if free.len() >= most {
                    return None;
                }
                let rect = instance.inner();
                let turned = spec
                    .orientations()
                    .filter(|&t| instance.fits(spec.size(t)))
                    .min_by_key(|&t| {
                        let (l, w) = spec.size(t);
                        score(choice, &rect, l, w)
                    })
                    .expect("validated: the item fits a sheet");
                roots.push(tree.add(rect));
                free.push(vec![*roots.last().expect("just pushed")]);
                (free.len() - 1, 0, turned)
            }
        };
        let n = free[s].swap_remove(f);
        let rect = tree.nodes[n].rect;
        let (l, w) = spec.size(turned);
        let across_length = match split {
            Split::ShorterLeftover => rect.l - l <= rect.w - w,
            Split::LongerLeftover => rect.l - l > rect.w - w,
            Split::MinimizeArea => l as i128 * (rect.w - w) as i128 > (rect.l - l) as i128 * w as i128,
            Split::MaximizeArea => l as i128 * (rect.w - w) as i128 <= (rect.l - l) as i128 * w as i128,
            Split::ShorterAxis => rect.l <= rect.w,
            Split::LongerAxis => rect.l > rect.w,
        };
        // Across the length: first the strip as wide as the piece over the whole length, then
        // the piece off the strip; across the width, the other way round.
        let (piece, rests) = if across_length {
            let (strip, beyond_y) = tree.divide(n, false, w, kerf);
            let (piece, beyond_x) = tree.divide(strip, true, l, kerf);
            (piece, [beyond_y, beyond_x])
        } else {
            let (strip, beyond_x) = tree.divide(n, true, l, kerf);
            let (piece, beyond_y) = tree.divide(strip, false, w, kerf);
            (piece, [beyond_x, beyond_y])
        };
        tree.nodes[piece].content = Building::Piece { item, turned };
        free[s].extend(rests.into_iter().flatten());
    }
    Some(SheetPlan { sheets: roots.iter().map(|&root| tree.cut(root)).collect() })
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
    /// Attempts in a row without progress — neither a sheet fewer nor the least filled sheet
    /// emptier — after which the search stops.
    pub stall: u32,
    pub seed: u64,
}

impl Default for SheetSettings {
    fn default() -> Self {
        SheetSettings { budget: 5_000_000, stall: 10_000, seed: 0x5eed }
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
                let key = (plan.sheets.len(), plan.sheets.last().map_or(0, |sheet| pieces_area(instance, sheet)));
                if best.as_ref().is_none_or(|b| key < b.0) {
                    best = Some((key, plan));
                }
            }
        }
    }
    Ok(best.map(|b| b.1).unwrap_or_default())
}

/// The area of a sheet's pieces.
fn pieces_area(instance: &SheetInstance, sheet: &Cut) -> i128 {
    sheet.placements().iter().map(|p| instance.items[p.item].length as i128 * instance.items[p.item].width as i128).sum()
}

/// Checks `plan` cuts exactly the instance's pieces from its sheets: each tree's root the sheet
/// within its trims, each split's parts side by side across it with the kerf between them, each
/// piece exactly its rectangle and turned only if its item may be.
pub fn check(instance: &SheetInstance, plan: &SheetPlan) -> Result<(), PackingError> {
    instance.validate()?;
    let mut placed = vec![0u64; instance.items.len()];
    let inner = instance.inner();
    for (s, sheet) in plan.sheets.iter().enumerate() {
        if (sheet.x, sheet.y, sheet.length, sheet.width) != (inner.x, inner.y, inner.l, inner.w) {
            return Err(PackingError::NotSeparable { bin: s });
        }
        check_cut(instance, sheet, s, &mut placed)?;
    }
    for (i, item) in instance.items.iter().enumerate() {
        if placed[i] != u64::from(item.copies) {
            return Err(PackingError::WrongCount { item: i, placed: placed[i], copies: u64::from(item.copies) });
        }
    }
    Ok(())
}

fn check_cut(instance: &SheetInstance, cut: &Cut, bin: usize, placed: &mut [u64]) -> Result<(), PackingError> {
    match &cut.content {
        Content::Piece { item, turned } => {
            let spec = instance.items.get(*item).ok_or(PackingError::UnknownItem(*item))?;
            if (*turned && !spec.rotate) || spec.size(*turned) != (cut.length, cut.width) {
                return Err(PackingError::OutOfStock { bin, item: *item });
            }
            placed[*item] += 1;
        }
        Content::Offcut => {}
        Content::Split { along_x, parts } => {
            // (start, size) along the split, then across it.
            let along = |c: &Cut| if *along_x { (c.x, c.length) } else { (c.y, c.width) };
            let across = |c: &Cut| if *along_x { (c.y, c.width) } else { (c.x, c.length) };
            let (start, size) = along(cut);
            let mut next = start;
            for (p, part) in parts.iter().enumerate() {
                let (s, l) = along(part);
                let fits = if p == 0 { s == start } else { s >= next };
                if !fits || l <= 0 || s + l > start + size || across(part) != across(cut) {
                    return Err(PackingError::NotSeparable { bin });
                }
                next = s + l + instance.kerf;
                check_cut(instance, part, bin, placed)?;
            }
            if parts.is_empty() {
                return Err(PackingError::NotSeparable { bin });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn instance(length: Length, width: Length, kerf: Length, items: &[(Length, Length, u32, bool)]) -> SheetInstance {
        SheetInstance {
            length,
            width,
            kerf,
            trim: 0,
            items: items.iter().map(|&(length, width, copies, rotate)| SheetItem { length, width, copies, rotate }).collect(),
        }
    }

    fn leaf(x: Length, y: Length, length: Length, width: Length, content: Content) -> Cut {
        Cut { x, y, length, width, content }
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
        assert!(plan.sheets[0].placements()[0].turned);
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
    fn trims_frame_every_sheet() {
        // 100 − 2 × 5 = 90: two pieces of 45 side by side, from the trim on.
        let inst = SheetInstance { trim: 5, ..instance(100, 50, 0, &[(45, 40, 2, false)]) };
        let plan = solve(&inst).unwrap();
        assert_eq!(plan.sheets.len(), 1);
        check(&inst, &plan).unwrap();
        assert!(plan.sheets[0].placements().iter().all(|p| p.x >= 5 && p.y == 5));
        let too_long = SheetInstance { trim: 5, ..instance(100, 50, 0, &[(91, 40, 1, false)]) };
        assert_eq!(solve(&too_long), Err(PackingError::ItemTooLarge(0)));
    }

    #[test]
    fn the_tree_gives_the_cuts() {
        // A sheet 100 × 30, two pieces of 40 × 30 cut across its length, the rest an offcut.
        let inst = instance(100, 30, 2, &[(40, 30, 2, false)]);
        let piece = |x| leaf(x, 0, 40, 30, Content::Piece { item: 0, turned: false });
        let tree = |parts| SheetPlan { sheets: vec![leaf(0, 0, 100, 30, Content::Split { along_x: true, parts })] };
        let good = tree(vec![piece(0), piece(42), leaf(84, 0, 16, 30, Content::Offcut)]);
        check(&inst, &good).unwrap();
        assert_eq!(good.sheets[0].placements().iter().map(|p| p.x).collect::<Vec<_>>(), vec![0, 42]);
        // No kerf between the pieces.
        assert_eq!(check(&inst, &tree(vec![piece(0), piece(40)])), Err(PackingError::NotSeparable { bin: 0 }));
        // A part not across the whole sheet.
        let short = leaf(84, 0, 16, 20, Content::Offcut);
        assert_eq!(check(&inst, &tree(vec![piece(0), piece(42), short])), Err(PackingError::NotSeparable { bin: 0 }));
        // A piece not its rectangle.
        let loose = leaf(0, 0, 45, 30, Content::Piece { item: 0, turned: false });
        assert_eq!(check(&inst, &tree(vec![loose, piece(47)])), Err(PackingError::OutOfStock { bin: 0, item: 0 }));
    }

    #[test]
    fn a_piece_taken_becomes_an_offcut() {
        let inst = instance(100, 100, 0, &[(30, 30, 3, false)]);
        let mut plan = solve(&inst).unwrap();
        let item = plan.sheets[0].take_piece(1);
        assert_eq!(item, Some(0));
        assert_eq!(plan.sheets[0].placements().len(), 2);
    }

    #[test]
    fn random_instances_give_valid_plans_above_the_bound() {
        let mut rng = crate::rng::Rng(11);
        for _ in 0..100 {
            let (length, width) = (rng.range(50, 300), rng.range(50, 300));
            let kerf = rng.range(0, 4);
            let trim = rng.range(0, 5);
            let items: Vec<_> = (0..rng.range(1, 20))
                .map(|_| (rng.range(1, length - 2 * trim), rng.range(1, width - 2 * trim), rng.range(1, 4) as u32, rng.range(0, 1) == 1))
                .collect();
            let inst = SheetInstance { trim, ..instance(length, width, kerf, &items) };
            let plan = solve(&inst).unwrap();
            check(&inst, &plan).unwrap();
            assert!(plan.sheets.len() as u64 >= lower_bound(&inst));
        }
    }
}
