//! Parts cut from sheets by guillotine cuts — each cut straight across the piece it splits, as
//! a panel saw does (docs/model/packing.md#sheets).
//!
//! A part may be turned a quarter turn when its grain allows it (`RectItem::rotate`). A solution is
//! each sheet's cut tree (decision 0002): the placements follow from it.

mod last;
mod order;
mod polish;
mod ruin;
mod strips;
mod svc;

use std::collections::HashSet;

use super::{Placement, RectItem, SheetStock};
use crate::hash::QuickHash;
use crate::{Bin, Cost, Instance, Length, PackingError, Problem, Solution};

/// Parts cut from sheets by guillotine cuts, and the rules of the cuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Guillotine {
    /// How many stages of cuts a sheet may take, `None` for no limit. A piece shorter than its
    /// part at the last stage is freed from its waste by one more cut (a recut).
    pub stages: Option<u32>,
    /// Which way the first stage's cuts run.
    pub first_cuts: FirstCuts,
    /// Whether a sheet may leave the first stage without a cut when `first_cuts` sets its way,
    /// its first cuts then running the other way: the literature's convention, PackingSolver's.
    /// Off, the first cuts run the way set, unless a piece spans the whole sheet across them —
    /// no such cut could leave it whole (docs/model/packing.md#sheets).
    pub skip_first_stage: bool,
    /// The order of the parts of each split, at every stage, once the solution is found.
    pub order: StageOrder,
}

/// The order of the parts side by side at each stage of a sheet's tree (OpenCutList's « levels
/// sorting »), the offcuts always last (docs/model/packing.md#sheets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum StageOrder {
    /// As the solver laid them.
    #[default]
    Solver,
    /// The largest first by their pieces' extent along the split, then across it (PackingSolver's
    /// `l1,l2`).
    Size,
    /// The densest first (the least waste over the part's area), then the largest across the
    /// split, then along it (PackingSolver's `d,l2,l1`).
    Density,
}

impl Problem for Guillotine {
    type Stock = SheetStock;
    type Item = RectItem;
    /// Its length and width either way. A workshop's cut list keeps every offcut, `Some((0, 0))`,
    /// so that the largest is made as large as can be.
    type Keep = (Length, Length);
    /// The sheet's cut tree, its root the sheet within its trims.
    type Layout = Cut;
    type Settings = GuillotineSettings;

    fn validate(instance: &Instance<Guillotine>) -> Result<(), PackingError> {
        instance.solvable()
    }

    fn solve_with(instance: &Instance<Guillotine>, settings: &GuillotineSettings) -> Result<Solution<Guillotine>, PackingError> {
        let mut solution = solve_with(instance, settings)?;
        order::order_stages(instance, &mut solution);
        Ok(solution)
    }

    fn check(instance: &Instance<Guillotine>, solution: &Solution<Guillotine>) -> Result<(), PackingError> {
        check(instance, solution)
    }

    fn lower_bound(instance: &Instance<Guillotine>) -> u64 {
        lower_bound(instance)
    }

    fn cost_bound(instance: &Instance<Guillotine>) -> Cost {
        cost_bound(instance)
    }

    fn filled(instance: &Instance<Guillotine>, layout: &Cut) -> i64 {
        super::area(&instance.items, &layout.placements())
    }

    fn pieces(layout: &Cut) -> Vec<usize> {
        layout.placements().iter().map(|p| p.item).collect()
    }

    fn holds(instance: &Instance<Guillotine>, t: usize, i: usize) -> bool {
        super::holds(&instance.stock[t], instance.margin, &instance.items[i])
    }
}

/// Which way the first stage's cuts run (decision 0002). « Across » a side means severing it: the
/// cuts run along the other side, one after the other along this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FirstCuts {
    /// Either way.
    #[default]
    Any,
    /// Across the sheet's length: the cuts run along `y`, the width, and the first parts lie side
    /// by side along `x`, each as wide as the sheet.
    AcrossLength,
    /// Across the sheet's width: the cuts run along `x`, the length, and the first parts lie one
    /// above the other along `y`, each as long as the sheet.
    AcrossWidth,
}

impl FirstCuts {
    /// Whether a series of cuts along `x` (or `y`) runs the way set.
    fn allows(self, along_x: bool) -> bool {
        match self {
            FirstCuts::Any => true,
            FirstCuts::AcrossLength => along_x,
            FirstCuts::AcrossWidth => !along_x,
        }
    }
}

impl Bin<Guillotine> {
    /// The pieces of its tree.
    pub fn placements(&self) -> Vec<Placement> {
        self.layout.placements()
    }
}

/// A rectangle of a sheet, and what becomes of it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Cut {
    pub x: Length,
    pub y: Length,
    pub length: Length,
    pub width: Length,
    pub content: Content,
}

/// What becomes of a rectangle of a sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Content {
    /// A piece, exactly the rectangle.
    Piece { item: usize, turned: bool },
    /// Left uncut: an offcut, or waste.
    Offcut,
    /// Cut by parallel cuts into parts side by side, along `x` (the cuts running along `y`, across
    /// the length) or along `y`. Each part spans the whole rectangle the other way; the spacing between two; what
    /// lies past the last one, thinner than a part, is lost.
    Split { along_x: bool, parts: Vec<Cut> },
}

/// An offcut of a sheet: a rectangle its solution leaves uncut, reaching the sheet's edges past the
/// trims opposite its origin when it touches them (docs/model/packing.md#sheets).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offcut {
    pub sheet: usize,
    pub x: Length,
    pub y: Length,
    pub length: Length,
    pub width: Length,
}

/// Every rectangle a solution leaves uncut, worth keeping or not.
pub fn offcuts(instance: &Instance<Guillotine>, solution: &Solution<Guillotine>) -> Vec<Offcut> {
    let mut all = Vec::new();
    for (s, sheet) in solution.bins.iter().enumerate() {
        sheet.layout.offcuts(&mut |c| all.push(instance.reach(s, sheet.stock, c)));
    }
    all
}

/// A cut of the saw: where it starts, how long it runs, which way, and its stage (1: the first
/// cuts across the sheet's usable rectangle). The trims' cuts are not among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SawCut {
    pub x: Length,
    pub y: Length,
    pub length: Length,
    /// Runs along `y`, cutting across the length (parts side by side along `x`).
    pub across_x: bool,
    pub stage: u32,
}

/// The offcuts of a solution worth keeping: the trees' offcuts at least `keep`, either way.
pub fn kept_offcuts(instance: &Instance<Guillotine>, solution: &Solution<Guillotine>) -> Vec<Offcut> {
    let mut kept = Vec::new();
    for (s, sheet) in solution.bins.iter().enumerate() {
        sheet.layout.offcuts(&mut |c| {
            let offcut = instance.reach(s, sheet.stock, c);
            if instance.worth_keeping(&offcut) {
                kept.push(offcut);
            }
        });
    }
    kept
}

impl Cut {
    /// The pieces of the tree.
    pub fn placements(&self) -> Vec<Placement> {
        let mut placements = Vec::new();
        self.collect(&mut placements);
        placements
    }

    /// The saw's cuts of the tree, parents first: one past each part of a split, unless the
    /// part reaches the end of the split's rectangle.
    pub fn cuts(&self) -> Vec<SawCut> {
        fn walk(cut: &Cut, series: Option<(bool, u32)>, found: &mut Vec<SawCut>) {
            let Content::Split { along_x, parts } = &cut.content else { return };
            let along_x = *along_x;
            let stage = match series {
                None => 1,
                Some((way, stage)) if way == along_x => stage,
                Some((_, stage)) => stage + 1,
            };
            for part in parts {
                let (end, limit) =
                    if along_x { (part.x + part.length, cut.x + cut.length) } else { (part.y + part.width, cut.y + cut.width) };
                if end < limit {
                    found.push(if along_x {
                        SawCut { x: end, y: cut.y, length: cut.width, across_x: true, stage }
                    } else {
                        SawCut { x: cut.x, y: end, length: cut.length, across_x: false, stage }
                    });
                }
            }
            for part in parts {
                walk(part, Some((along_x, stage)), found);
            }
        }
        let mut found = Vec::new();
        walk(self, None, &mut found);
        found
    }

    /// Calls `found` on each offcut of the tree.
    fn offcuts(&self, found: &mut impl FnMut(&Cut)) {
        match &self.content {
            Content::Offcut => found(self),
            Content::Piece { .. } => {}
            Content::Split { parts, .. } => parts.iter().for_each(|part| part.offcuts(found)),
        }
    }

    fn collect(&self, placements: &mut Vec<Placement>) {
        match &self.content {
            Content::Piece { item, turned } => placements.push(Placement { item: *item, x: self.x, y: self.y, turned: *turned }),
            Content::Offcut => {}
            Content::Split { parts, .. } => parts.iter().for_each(|part| part.collect(placements)),
        }
    }

    /// Turns the `n`-th piece of the tree (in the order of `placements`) into an offcut, and a
    /// split left with offcuts only into one; returns its item.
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
                Content::Split { parts, .. } => {
                    let item = parts.iter_mut().find_map(|part| walk(part, n));
                    // Cuts between offcuts only are no cuts: the rectangle is one offcut.
                    if item.is_some() && parts.iter().all(|part| part.content == Content::Offcut) {
                        cut.content = Content::Offcut;
                    }
                    item
                }
            }
        }
        walk(self, &mut { n })
    }
}

impl Instance<Guillotine> {
    /// Checks the instance can be solved: a stock, positive sizes.
    fn solvable(&self) -> Result<(), PackingError> {
        let stages_ok = self.rules.stages.is_none_or(|n| n >= 2);
        if self.stock.is_empty() || self.spacing < 0 || self.margin < 0 || !stages_ok {
            return Err(PackingError::InvalidStock);
        }
        for t in 0..self.stock.len() {
            let inner = self.inner(t);
            if inner.l <= 0 || inner.w <= 0 || self.stock[t].cost.is_some_and(|c| c < 0) {
                return Err(PackingError::InvalidStock);
            }
        }
        for (i, item) in self.items.iter().enumerate() {
            if item.length <= 0 || item.width <= 0 {
                return Err(PackingError::InvalidItem(i));
            }
        }
        Ok(())
    }

    /// The part of a sheet of stock `t` the pieces may take: within its trims.
    fn inner(&self, t: usize) -> Rect {
        let stock = &self.stock[t];
        Rect { x: self.margin, y: self.margin, l: stock.length - 2 * self.margin, w: stock.width - 2 * self.margin }
    }

    fn fits(&self, t: usize, (l, w): (Length, Length)) -> bool {
        let inner = self.inner(t);
        l <= inner.l && w <= inner.w
    }

    /// The offcut an uncut rectangle `c` of sheet `sheet` (of stock `t`) makes: the four trims
    /// are cut off, but those opposite the origin only where a piece reaches them — an offcut
    /// touching the usable rectangle's far edge runs on to the sheet's.
    fn reach(&self, sheet: usize, t: usize, c: &Cut) -> Offcut {
        let inner = self.inner(t);
        let far = |start: Length, size: Length, end: Length| if start + size == end { size + self.margin } else { size };
        Offcut { sheet, x: c.x, y: c.y, length: far(c.x, c.length, inner.x + inner.l), width: far(c.y, c.width, inner.y + inner.w) }
    }

    /// Whether an offcut is large enough to keep.
    fn worth_keeping(&self, o: &Offcut) -> bool {
        self.keep.is_some_and(|(l, w)| (o.length >= l && o.width >= w) || (o.length >= w && o.width >= l))
    }

    /// The value of a sheet's kept offcuts: the sum of their areas squared (decision 0002).
    fn kept(&self, sheet: &Bin<Guillotine>) -> i128 {
        let mut value = 0i128;
        if self.keep.is_some() {
            sheet.layout.offcuts(&mut |c| {
                let offcut = self.reach(0, sheet.stock, c);
                if self.worth_keeping(&offcut) {
                    let area = offcut.length as i128 * offcut.width as i128;
                    value += area * area;
                }
            });
        }
        value
    }

    /// The value of a solution's kept offcuts.
    pub fn kept_value(&self, solution: &Solution<Guillotine>) -> i128 {
        solution.bins.iter().map(|sheet| self.kept(sheet)).sum()
    }

    /// The stocks a new sheet is taken from, in turn: the cheapest per area first, then the
    /// largest.
    fn opening_order(&self) -> Vec<usize> {
        let area = |t: usize| self.inner(t).l as i128 * self.inner(t).w as i128;
        let mut order: Vec<usize> = (0..self.stock.len()).collect();
        order.sort_by(|&a, &b| {
            (self.stock[a].cost() as i128 * area(b))
                .cmp(&(self.stock[b].cost() as i128 * area(a)))
                .then(area(b).cmp(&area(a)))
                .then(a.cmp(&b))
        });
        order
    }

    /// The copies of each stock; `None`: as many as needed.
    fn copies(&self) -> Vec<Option<u64>> {
        self.stock.iter().map(|s| s.copies.map(u64::from)).collect()
    }

    /// How many pieces in all.
    pub fn number_of_pieces(&self) -> u64 {
        self.items.iter().map(|item| u64::from(item.copies)).sum()
    }
}

/// The fewest sheets any solution needs: the best of Martello and Vigo's projections and L2, and
/// of the area bounds through Fekete and Schepers' dual feasible functions (`sheet/bound.rs`).
pub(crate) fn lower_bound(instance: &Instance<Guillotine>) -> u64 {
    super::bound::lower_bound(instance)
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
    /// rest, if anything is left past the spacing. When `size` is the whole node, it is the part.
    fn divide(&mut self, n: usize, along_x: bool, size: Length, spacing: Length) -> (usize, Option<usize>) {
        let r = self.nodes[n].rect;
        let whole = if along_x { r.l } else { r.w };
        if size == whole {
            return (n, None);
        }
        let first = if along_x { Rect { l: size, ..r } } else { Rect { w: size, ..r } };
        let left = whole - size - spacing;
        let rest = (left > 0)
            .then(|| if along_x { Rect { x: r.x + size + spacing, l: left, ..r } } else { Rect { y: r.y + size + spacing, w: left, ..r } });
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
/// cut in two by `split`. Every cut runs across the rectangle it splits, so the solution is a
/// guillotine one (Jylänki's « guillotine » heuristic, the global best fit).
///
/// A new sheet is cut from the cheapest stock per area that takes the piece, the piece left out
/// when none has a copy left; at the end, each sheet moves to the cheapest stock its pieces still
/// fit (`downsize`).
pub fn greedy(instance: &Instance<Guillotine>, order: Order, choice: Choice, split: Split) -> Result<Solution<Guillotine>, PackingError> {
    instance.validate()?;
    let mut solution = pack_what_fits(instance, &pieces(instance, order), choice, split, &Opening::new(instance));
    downsize(instance, &mut solution, &mut 0, &mut Failed::default());
    Ok(solution)
}

/// The greedy's settings a single sheet's pieces are laid out again with, tried in turn until
/// one takes them all.
const LAYOUT_ORDERS: [Order; 2] = [Order::Area, Order::LongerSide];
const LAYOUT_SPLITS: [Split; 4] = [Split::ShorterLeftover, Split::LongerLeftover, Split::MinimizeArea, Split::MaximizeArea];

/// The pieces `items` on one sheet of stock `t`, by the first of the greedy's settings that lays
/// them all out; counts the pieces laid in `spent`.
pub(crate) fn lay_out(instance: &Instance<Guillotine>, items: &mut [usize], t: usize, spent: &mut u64, failed: &mut Failed) -> Option<Cut> {
    if failed.has(items, t) {
        *spent += (LAYOUT_ORDERS.len() * CHOICES.len() * LAYOUT_SPLITS.len() * items.len()) as u64;
        return None;
    }
    let open = Opening::only(instance, t);
    for order in LAYOUT_ORDERS {
        items.sort_by(|&a, &b| order_key(&instance.items[b], order).cmp(&order_key(&instance.items[a], order)).then(a.cmp(&b)));
        for choice in CHOICES {
            for split in LAYOUT_SPLITS {
                *spent += items.len() as u64;
                if let Some(mut solution) = pack(instance, items, choice, split, &open) {
                    return Some(solution.bins.remove(0).layout);
                }
            }
        }
    }
    failed.add_last();
    None
}

/// The pieces `lay_out` could not lay out on a sheet of a stock, in one solve: the searches ask
/// again and again, and its answer depends on nothing else. One found here counts the same work
/// as it took, so that the searches stop where they would have. Each failure takes 24 times its
/// pieces off the budgets: they bound how many there are.
#[derive(Default)]
pub(crate) struct Failed {
    /// Each the stock, then the pieces' items in order: the whole, not its hash alone.
    sets: HashSet<Box<[usize]>, QuickHash>,
    /// The last one looked for.
    last: Vec<usize>,
}

impl Failed {
    fn has(&mut self, items: &[usize], t: usize) -> bool {
        self.last.clear();
        self.last.push(t);
        self.last.extend_from_slice(items);
        self.last[1..].sort_unstable();
        self.sets.contains(self.last.as_slice())
    }

    /// Adds the last one looked for.
    fn add_last(&mut self) {
        self.sets.insert(self.last.as_slice().into());
    }
}

/// Each sheet moved to a cheaper stock with a copy left, the cheapest its pieces still fit, the
/// fullest sheets first.
pub(crate) fn downsize(instance: &Instance<Guillotine>, solution: &mut Solution<Guillotine>, spent: &mut u64, failed: &mut Failed) {
    if instance.stock.len() < 2 {
        return;
    }
    let mut left = instance.copies();
    for sheet in &solution.bins {
        if let Some(n) = &mut left[sheet.stock] {
            *n -= 1;
        }
    }
    let area = |t: usize| instance.inner(t).l as i128 * instance.inner(t).w as i128;
    let mut order: Vec<usize> = (0..solution.bins.len()).collect();
    order.sort_by_key(|&s| std::cmp::Reverse(pieces_area(instance, &solution.bins[s].layout)));
    let mut cheaper: Vec<usize> = (0..instance.stock.len()).collect();
    cheaper.sort_by_key(|&t| (instance.stock[t].cost(), t));
    for s in order {
        let current = solution.bins[s].stock;
        let needed = pieces_area(instance, &solution.bins[s].layout);
        for &t in &cheaper {
            if instance.stock[t].cost() >= instance.stock[current].cost() {
                break;
            }
            if left[t] == Some(0) || area(t) < needed {
                continue;
            }
            let mut items: Vec<usize> = solution.bins[s].placements().iter().map(|p| p.item).collect();
            if let Some(cut) = lay_out(instance, &mut items, t, spent, failed) {
                if let Some(n) = &mut left[current] {
                    *n += 1;
                }
                if let Some(n) = &mut left[t] {
                    *n -= 1;
                }
                solution.bins[s] = Bin { stock: t, layout: cut };
                break;
            }
        }
    }
}

/// A free node of a sheet being laid out, with the series of cuts that made it: its way and
/// its stage (`None` for a sheet's root).
#[derive(Clone, Copy)]
struct Slot {
    node: usize,
    /// The node's, at hand for the searches through the slots.
    rect: Rect,
    series: Option<(bool, u32)>,
}

/// How a piece goes into a slot: the stages of its two series of cuts — the strip off the slot,
/// then the piece off the strip —, each if it cuts anything.
#[derive(Clone, Copy)]
struct Layout {
    across_length: bool,
    first: Option<u32>,
    second: Option<u32>,
}

impl Instance<Guillotine> {
    /// The last stage, recuts aside.
    fn last_stage(&self) -> u32 {
        self.rules.stages.unwrap_or(u32::MAX / 2)
    }

    /// The stage a series of cuts along `x` (or `y`) at a sheet's root makes: 1 if the first
    /// stage runs its way, else 2, the first stage then having no cut — allowed with
    /// `skip_first_stage`, or when the series cuts off a piece (`frees`): spanning the whole sheet
    /// across the series, it forbids any first cut. `None`: not allowed.
    fn root_stage(&self, along_x: bool, frees: bool) -> Option<u32> {
        if self.rules.first_cuts.allows(along_x) {
            Some(1)
        } else if self.rules.skip_first_stage || frees {
            Some(2)
        } else {
            None
        }
    }

    /// The stage of a series of cuts along `x` (or `y`) in `slot`: on with the series that made
    /// the slot if it runs the same way, else the next stage; at the root, `root_stage`.
    fn stage_in(&self, slot: Slot, along_x: bool, frees: bool) -> Option<u32> {
        match slot.series {
            None => self.root_stage(along_x, frees),
            Some((way, stage)) => Some(if way == along_x { stage } else { stage + 1 }),
        }
    }

    /// An `l × w` piece in the corner of `slot` (rectangle `rect`), cut across the length first
    /// or across the width; `None` if that needs more stages than allowed. The second series
    /// may be one stage past the last: a recut, its rest then waste.
    fn layout(&self, slot: Slot, rect: &Rect, l: Length, w: Length, across_length: bool) -> Option<Layout> {
        // Across the length, the strip is cut along y first, then the piece along x.
        let (first_way, first_cuts) = if across_length { (false, w < rect.w) } else { (true, l < rect.l) };
        let second_cuts = if across_length { l < rect.l } else { w < rect.w };
        // A series frees the piece when no other cuts it off its part.
        let first = if first_cuts { Some(self.stage_in(slot, first_way, !second_cuts)?) } else { None };
        let second = match (second_cuts, first) {
            (false, _) => None,
            (true, Some(stage)) => Some(stage + 1),
            (true, None) => Some(self.stage_in(slot, !first_way, true)?),
        };
        let last = self.last_stage();
        if first.is_some_and(|s| s > last) || second.is_some_and(|s| s > last + 1) {
            return None;
        }
        Some(Layout { across_length, first, second })
    }
}

/// Where a piece may go: its score, the sheet, the free slot's place, turned or not, how.
type Candidate = ((Length, Length), usize, usize, bool, Layout);

/// Which stock a new sheet may be taken from: the first in `order` with a copy `left` that
/// takes the piece.
pub(crate) struct Opening {
    order: Vec<usize>,
    left: Vec<Option<u64>>,
}

impl Opening {
    /// Every stock, the cheapest per area first, its copies.
    pub(crate) fn new(instance: &Instance<Guillotine>) -> Opening {
        Opening { order: instance.opening_order(), left: instance.copies() }
    }

    /// Every stock, the copies the sheets of stocks `used` leave.
    pub(crate) fn left_after(instance: &Instance<Guillotine>, used: &[usize]) -> Opening {
        let mut open = Opening::new(instance);
        for &t in used {
            if let Some(n) = &mut open.left[t] {
                *n = n.saturating_sub(1);
            }
        }
        open
    }

    /// One sheet of stock `t`, whatever its copies.
    pub(crate) fn only(instance: &Instance<Guillotine>, t: usize) -> Opening {
        let mut left = vec![Some(0); instance.stock.len()];
        left[t] = Some(1);
        Opening { order: vec![t], left }
    }
}

/// The greedy on the pieces of `sequence`, in its order; `None` when the stock `open` allows
/// runs out.
pub(crate) fn pack(
    instance: &Instance<Guillotine>,
    sequence: &[usize],
    choice: Choice,
    split: Split,
    open: &Opening,
) -> Option<Solution<Guillotine>> {
    lay_pieces(instance, sequence, choice, split, open, false)
}

/// `pack`, a piece left out when the stock `open` allows runs out for it (decision 0006).
pub(crate) fn pack_what_fits(
    instance: &Instance<Guillotine>,
    sequence: &[usize],
    choice: Choice,
    split: Split,
    open: &Opening,
) -> Solution<Guillotine> {
    lay_pieces(instance, sequence, choice, split, open, true).unwrap_or_default()
}

/// `pack`, or with `partial` `pack_what_fits`.
fn lay_pieces(
    instance: &Instance<Guillotine>,
    sequence: &[usize],
    choice: Choice,
    split: Split,
    open: &Opening,
    partial: bool,
) -> Option<Solution<Guillotine>> {
    let spacing = instance.spacing;
    let mut left = open.left.clone();
    let mut tree = Tree { nodes: Vec::with_capacity(4 * sequence.len() + 1) };
    // Each sheet's root and stock.
    let mut roots: Vec<(usize, usize)> = Vec::new();
    // Each sheet's free nodes, and their greatest length and width: a piece larger either way
    // goes on none of them, and full sheets are passed over at once.
    let mut free: Vec<Vec<Slot>> = Vec::new();
    let mut most: Vec<(Length, Length)> = Vec::new();
    // The layout `split` prefers for an `l × w` piece in a slot, else the other way, if either
    // keeps within the stages.
    let lay = |slot: Slot, rect: &Rect, l: Length, w: Length| -> Option<Layout> {
        let preferred = match split {
            Split::ShorterLeftover => rect.l - l <= rect.w - w,
            Split::LongerLeftover => rect.l - l > rect.w - w,
            Split::MinimizeArea => l as i128 * (rect.w - w) as i128 > (rect.l - l) as i128 * w as i128,
            Split::MaximizeArea => l as i128 * (rect.w - w) as i128 <= (rect.l - l) as i128 * w as i128,
            Split::ShorterAxis => rect.l <= rect.w,
            Split::LongerAxis => rect.l > rect.w,
        };
        instance.layout(slot, rect, l, w, preferred).or_else(|| instance.layout(slot, rect, l, w, !preferred))
    };
    for &item in sequence {
        let spec = &instance.items[item];
        // The best (score, sheet, free slot's place, turned, layout) over the sheets opened.
        let mut best: Option<Candidate> = None;
        for (s, slots) in free.iter().enumerate() {
            let within = |(l, w): (Length, Length)| l <= most[s].0 && w <= most[s].1;
            if !spec.orientations().any(|turned| within(spec.size(turned))) {
                continue;
            }
            for (f, &slot) in slots.iter().enumerate() {
                let rect = &slot.rect;
                for turned in spec.orientations() {
                    let (l, w) = spec.size(turned);
                    if l <= rect.l && w <= rect.w {
                        let score = score(choice, rect, l, w);
                        if best.as_ref().is_none_or(|b| score < b.0)
                            && let Some(layout) = lay(slot, rect, l, w)
                        {
                            best = Some((score, s, f, turned, layout));
                        }
                    }
                }
            }
        }
        let (s, f, turned, layout) = match best {
            Some((_, s, f, turned, layout)) => (s, f, turned, layout),
            None => {
                // A new sheet: the first stock with a copy left that takes the piece.
                let opened = open.order.iter().copied().filter(|&t| left[t].is_none_or(|n| n > 0)).find_map(|t| {
                    let rect = instance.inner(t);
                    let root = Slot { node: usize::MAX, rect, series: None };
                    spec.orientations()
                        .filter(|&turned| instance.fits(t, spec.size(turned)))
                        .filter_map(|turned| {
                            let (l, w) = spec.size(turned);
                            lay(root, &rect, l, w).map(|layout| (score(choice, &rect, l, w), turned, layout))
                        })
                        .min_by_key(|&(score, ..)| score)
                        .map(|(_, turned, layout)| (t, rect, turned, layout))
                });
                let Some((stock, rect, turned, layout)) = opened else {
                    if partial {
                        continue;
                    }
                    return None;
                };
                if let Some(n) = &mut left[stock] {
                    *n -= 1;
                }
                let root = Slot { node: tree.add(rect), rect, series: None };
                roots.push((root.node, stock));
                free.push(vec![root]);
                most.push((rect.l, rect.w));
                (free.len() - 1, 0, turned, layout)
            }
        };
        let slot = free[s].swap_remove(f);
        let (l, w) = spec.size(turned);
        // Across the length: first the strip as wide as the piece over the whole length, then
        // the piece off the strip; across the width, the other way round.
        let first_way = !layout.across_length;
        let (strip, first_rest) = tree.divide(slot.node, first_way, if first_way { l } else { w }, spacing);
        let (piece, second_rest) = tree.divide(strip, !first_way, if first_way { w } else { l }, spacing);
        tree.nodes[piece].content = Building::Piece { item, turned };
        if let (Some(rest), Some(stage)) = (first_rest, layout.first) {
            free[s].push(Slot { node: rest, rect: tree.nodes[rest].rect, series: Some((first_way, stage)) });
        }
        // Past the last stage, a recut's rest is waste.
        if let (Some(rest), Some(stage)) = (second_rest, layout.second)
            && stage <= instance.last_stage()
        {
            free[s].push(Slot { node: rest, rect: tree.nodes[rest].rect, series: Some((!first_way, stage)) });
        }
        most[s] = free[s].iter().fold((0, 0), |(l, w), slot| (l.max(slot.rect.l), w.max(slot.rect.w)));
    }
    Some(Solution { bins: roots.iter().map(|&(root, stock)| Bin { stock, layout: tree.cut(root) }).collect() })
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
pub(crate) fn order_key(item: &RectItem, order: Order) -> (i128, i128) {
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
fn pieces(instance: &Instance<Guillotine>, order: Order) -> Vec<usize> {
    let mut items: Vec<usize> = (0..instance.items.len()).collect();
    items.sort_by(|&a, &b| order_key(&instance.items[b], order).cmp(&order_key(&instance.items[a], order)).then(a.cmp(&b)));
    items.into_iter().flat_map(|i| std::iter::repeat_n(i, instance.items[i].copies as usize)).collect()
}

/// How long the sheets' search goes on. Its work is counted, not timed: no clock, and a run
/// gives the same solution every time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GuillotineSettings {
    /// Pieces the ruin and recreate may lay, all its attempts together.
    pub budget: u64,
    /// Attempts in a row without progress — neither a sheet fewer nor the least filled sheet
    /// emptier — after which the search stops.
    pub stall: u32,
    /// The same once the solution is at the cost bound, with offcuts to keep: only they are left to
    /// improve, and the polish does most of it.
    pub stall_at_bound: u32,
    /// Passes of the value correction over sheets, each a whole solution.
    pub svc_passes: u32,
    /// Nodes its knapsacks may visit, all passes together.
    pub svc_budget: u64,
    /// Pieces the search emptying the last sheets may lay, all its tries together.
    pub last_budget: u64,
    /// Children the search over strips may look at, for each sheet it tries to take off.
    pub strips_budget: u64,
    /// Children it may look at, in all, to gather the waste on the last sheet, with offcuts to
    /// keep.
    pub gather_budget: u64,
    pub seed: u64,

    // How the searches search: each tuned on the bench (docs/model/packing.md#bench).
    /// The ruin and recreate: the share of the attempts a sheet is passed over though it would
    /// take the piece; the share of the pieces taken off other sheets, at most `ruin_most`; how
    /// much the pieces' areas are shaken before they are laid back, largest first.
    pub blink: f64,
    pub ruin_share: f64,
    pub ruin_most: u32,
    pub shake: f64,
    /// The value correction's power (`power.rs`): swept from 1 to `power_top` over the first
    /// `power_sweep` passes, then drawn within `power_jitter` around the best solution's.
    pub power_sweep: u32,
    pub power_top: f64,
    pub power_jitter: f64,
    /// The last sheets' search: at most `last_most` sheets dealt again, `last_draws` groups drawn
    /// at random, each searched within `last_draw_budget` pieces laid.
    pub last_most: u32,
    pub last_draws: u32,
    pub last_draw_budget: u64,
    /// How much offcut value the polish gives up for fewer cuts.
    pub polish_tolerance: f64,
}

impl Default for GuillotineSettings {
    fn default() -> Self {
        GuillotineSettings {
            budget: 5_000_000,
            stall: 10_000,
            stall_at_bound: 300,
            svc_passes: 50,
            svc_budget: 20_000_000,
            last_budget: 2_000_000,
            strips_budget: 20_000_000,
            gather_budget: 2_000_000,
            seed: 0x5eed,
            blink: 0.05,
            ruin_share: 0.1,
            ruin_most: 8,
            shake: 0.3,
            power_sweep: 10,
            power_top: 2.0,
            power_jitter: 0.3,
            last_most: 6,
            last_draws: 50,
            last_draw_budget: 20_000,
            polish_tolerance: 0.03,
        }
    }
}

/// `solve_with` with the default settings.
#[cfg(test)]
pub(crate) fn solve(instance: &Instance<Guillotine>) -> Result<Solution<Guillotine>, PackingError> {
    solve_with(instance, &GuillotineSettings::default())
}

/// The best solution of the solvers: the greedy over every order, choice and split; then, while
/// above the cost bound, the value correction over sheets when the copies count, ruin and
/// recreate from the best so far, a complete search emptying the last sheets, and a search over
/// strips for fewer sheets. When the greedy leaves pieces out, the searches improve its solution
/// of the pieces it places, then those left out are laid on the stock left (decision 0006).
pub(crate) fn solve_with(instance: &Instance<Guillotine>, settings: &GuillotineSettings) -> Result<Solution<Guillotine>, PackingError> {
    let best = best_greedy(instance)?;
    if instance.complete(&best) {
        return Ok(improve(instance, settings, best));
    }
    let mut best = improve(&instance.reduced_to(&best), settings, best);
    lay_left_out(instance, &mut best);
    Ok(best)
}

/// The pieces `solution` leaves out laid on new sheets of the stock it leaves, each where it fits:
/// after the searches, which may free a sheet.
fn lay_left_out(instance: &Instance<Guillotine>, solution: &mut Solution<Guillotine>) {
    let left = instance.left_out(solution);
    let mut items: Vec<usize> = (0..instance.items.len()).filter(|&i| left[i] > 0).collect();
    items.sort_by(|&a, &b| order_key(&instance.items[b], Order::Area).cmp(&order_key(&instance.items[a], Order::Area)).then(a.cmp(&b)));
    let sequence: Vec<usize> = items.into_iter().flat_map(|i| std::iter::repeat_n(i, left[i] as usize)).collect();
    let used: Vec<usize> = solution.bins.iter().map(|sheet| sheet.stock).collect();
    let more = pack_what_fits(instance, &sequence, Choice::Area, Split::ShorterLeftover, &Opening::left_after(instance, &used));
    solution.bins.extend(more.bins);
}

/// The searches from the greedy's solution `best`, which places every piece of `instance`.
fn improve(instance: &Instance<Guillotine>, settings: &GuillotineSettings, mut best: Solution<Guillotine>) -> Solution<Guillotine> {
    let bound = cost_bound(instance);
    let done = |solution: &Solution<Guillotine>| instance.cost(solution) <= bound && instance.keep.is_none();
    // No piece, no sheet: nothing to improve, even with offcuts to keep.
    if best.bins.is_empty() || done(&best) {
        return best;
    }
    if svc::worth_it(instance)
        && let Some(solution) = svc::sequential_value_correction(instance, settings, bound, &best)
    {
        best = solution;
        if done(&best) {
            return best;
        }
    }
    // One sheet at the bound: nothing to deal between sheets, the polish lays it out.
    let mut failed = Failed::default();
    let alone = best.bins.len() == 1 && instance.cost(&best) <= bound;
    let best = if alone { best } else { ruin::ruin_and_recreate(instance, best, settings, bound, &mut failed) };
    let mut best = last::empty_sheets(instance, best, settings, bound, &mut failed);
    strips::fewer_sheets(instance, &mut best, settings.strips_budget, bound);
    polish::polish(instance, &mut best, settings.polish_tolerance);
    if instance.keep.is_some()
        && let Some(mut gathered) = strips::gathered(instance, &best, settings.gather_budget)
    {
        polish::polish(instance, &mut gathered, settings.polish_tolerance);
        if instance.cost(&gathered) <= instance.cost(&best) && instance.kept_value(&gathered) > instance.kept_value(&best) {
            best = gathered;
        }
    }
    best
}

/// The least any solution costs: with one format alone, its cost times the fewest sheets; else the
/// cheapest stock per area first, the pieces' areas (grown by the spacing) split at will.
pub(crate) fn cost_bound(instance: &Instance<Guillotine>) -> Cost {
    if let [only] = instance.stock.as_slice()
        && only.copies.is_none()
    {
        return only.cost() * lower_bound(instance) as Cost;
    }
    let k = instance.spacing as i128;
    let area: i128 = instance.items.iter().map(|i| (i.length as i128 + k) * (i.width as i128 + k) * i128::from(i.copies)).sum();
    fractional(instance, area, &instance.copies())
}

/// The least that `area` more (sizes grown by the spacing) could cost, cut from the copies `left`,
/// pieces split at will: the cheapest stock per area first.
fn fractional(instance: &Instance<Guillotine>, mut area: i128, left: &[Option<u64>]) -> Cost {
    let k = instance.spacing as i128;
    let capacity = |t: usize| (instance.inner(t).l as i128 + k) * (instance.inner(t).w as i128 + k);
    let mut cost = 0i128;
    for t in instance.opening_order() {
        if area <= 0 {
            break;
        }
        let room = match left[t] {
            Some(n) => (i128::from(n) * capacity(t)).min(area),
            None => area,
        };
        cost += (room * instance.stock[t].cost() as i128 + capacity(t) - 1) / capacity(t);
        area -= room;
    }
    cost.min(Cost::MAX as i128) as Cost
}

/// The best solution of the greedy over every order, choice and split: the one placing the most
/// area (decision 0006), then the cheapest, then the one keeping most, then the least used on the
/// last sheet (the largest offcut).
pub fn best_greedy(instance: &Instance<Guillotine>) -> Result<Solution<Guillotine>, PackingError> {
    instance.validate()?;
    // (area placed reversed, cost, kept value reversed, last sheet's area): the smaller the better.
    type Key = (std::cmp::Reverse<i128>, Cost, std::cmp::Reverse<i128>, i128);
    let mut best: Option<(Key, Solution<Guillotine>)> = None;
    for order in ORDERS {
        for choice in CHOICES {
            for split in SPLITS {
                let solution = greedy(instance, order, choice, split)?;
                let last = solution.bins.last().map_or(0, |sheet| pieces_area(instance, &sheet.layout));
                let placed = solution.bins.iter().map(|sheet| pieces_area(instance, &sheet.layout)).sum();
                let key = (std::cmp::Reverse(placed), instance.cost(&solution), std::cmp::Reverse(instance.kept_value(&solution)), last);
                if best.as_ref().is_none_or(|b| key < b.0) {
                    best = Some((key, solution));
                }
            }
        }
    }
    Ok(best.map(|b| b.1).unwrap_or_default())
}

/// The area of a sheet's pieces.
fn pieces_area(instance: &Instance<Guillotine>, sheet: &Cut) -> i128 {
    sheet.placements().iter().map(|p| instance.items[p.item].length as i128 * instance.items[p.item].width as i128).sum()
}

/// Checks `solution` cuts the instance's pieces from its sheets, as many as `crate::check_counts`
/// asks: each sheet from a stock
/// with a copy left, each tree's root the sheet within its trims, each split's parts side by side across it with the spacing between them, each
/// piece exactly its rectangle and turned only if its item may be.
pub(crate) fn check(instance: &Instance<Guillotine>, solution: &Solution<Guillotine>) -> Result<(), PackingError> {
    instance.validate()?;
    let mut placed = vec![0u64; instance.items.len()];
    let mut used = vec![0u64; instance.stock.len()];
    for (s, sheet) in solution.bins.iter().enumerate() {
        if sheet.stock >= instance.stock.len() {
            return Err(PackingError::UnknownStock(sheet.stock));
        }
        used[sheet.stock] += 1;
        let inner = instance.inner(sheet.stock);
        let cut = &sheet.layout;
        if (cut.x, cut.y, cut.length, cut.width) != (inner.x, inner.y, inner.l, inner.w) {
            return Err(PackingError::NotSeparable { bin: s });
        }
        check_cut(instance, cut, None, s, &mut placed)?;
    }
    crate::check_counts(instance, &placed, &used)
}

/// `series`: the way and stage of the series of cuts `cut` is a part of, `None` for a root.
fn check_cut(
    instance: &Instance<Guillotine>,
    cut: &Cut,
    series: Option<(bool, u32)>,
    bin: usize,
    placed: &mut [u64],
) -> Result<(), PackingError> {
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
            let stage = match series {
                None => {
                    let frees = parts.iter().any(|p| matches!(p.content, Content::Piece { .. }));
                    instance.root_stage(*along_x, frees).ok_or(PackingError::WrongFirstCuts { bin })?
                }
                Some((way, stage)) => {
                    if way == *along_x {
                        stage
                    } else {
                        stage + 1
                    }
                }
            };
            // One stage past the last, only a recut: a piece and its waste.
            let recut = matches!(parts.first(), Some(Cut { content: Content::Piece { .. }, .. }))
                && parts.len() <= 2
                && parts.get(1).is_none_or(|p| p.content == Content::Offcut);
            let last = instance.last_stage();
            if stage > last + 1 || (stage == last + 1 && !recut) {
                return Err(PackingError::TooManyStages { bin });
            }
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
                next = s + l + instance.spacing;
                check_cut(instance, part, Some((*along_x, stage)), bin, placed)?;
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

    fn instance(length: Length, width: Length, spacing: Length, items: &[(Length, Length, u32, bool)]) -> Instance<Guillotine> {
        Instance {
            stock: vec![SheetStock::format(length, width)],
            spacing,
            margin: 0,
            rules: Guillotine { stages: None, first_cuts: FirstCuts::Any, skip_first_stage: false, ..Guillotine::default() },
            keep: None,
            items: items.iter().map(|&(length, width, copies, rotate)| RectItem { length, width, copies, rotate }).collect(),
        }
    }

    /// Short searches, for the many random instances.
    fn quick() -> GuillotineSettings {
        GuillotineSettings {
            budget: 50_000,
            stall: 200,
            stall_at_bound: 200,
            svc_passes: 5,
            svc_budget: 200_000,
            last_budget: 20_000,
            strips_budget: 100_000,
            gather_budget: 20_000,
            seed: 1,
            ..GuillotineSettings::default()
        }
    }

    /// A solution of these trees, each a sheet of the first stock.
    fn solution(cuts: Vec<Cut>) -> Solution<Guillotine> {
        Solution { bins: cuts.into_iter().map(|cut| Bin { stock: 0, layout: cut }).collect() }
    }

    fn leaf(x: Length, y: Length, length: Length, width: Length, content: Content) -> Cut {
        Cut { x, y, length, width, content }
    }

    #[test]
    fn a_failure_remembered_answers_and_counts_as_one_worked_out() {
        let mut rng = crate::rng::Rng(17);
        let (mut again, mut repeated) = (Failed::default(), 0);
        let items: Vec<(Length, Length, u32, bool)> =
            (0..6).map(|_| (rng.range(20, 60), rng.range(20, 60), 1, rng.range(0, 1) == 1)).collect();
        let inst = Instance { stock: vec![SheetStock::format(100, 80), SheetStock::format(80, 60)], ..instance(100, 80, 3, &items) };
        for _ in 0..2_000 {
            let t = rng.range(0, 1) as usize;
            let mut pieces: Vec<usize> = (0..rng.range(1, 5)).map(|_| rng.range(0, 5) as usize).collect();
            let (mut spent, mut spent_again) = (0, 0);
            let first = lay_out(&inst, &mut pieces.clone(), t, &mut spent, &mut Failed::default());
            repeated += u32::from(again.has(&pieces, t));
            assert_eq!(lay_out(&inst, &mut pieces, t, &mut spent_again, &mut again), first);
            assert_eq!(spent_again, spent);
        }
        assert!(repeated > 100, "{repeated} failures remembered");
    }

    #[test]
    fn sheets_the_fullest_first() {
        // Three pieces of 90 × 90 take a sheet each, the small one a fourth: it comes last.
        let inst = instance(100, 100, 0, &[(60, 40, 1, false), (90, 90, 3, false)]);
        let solution = crate::solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        let fills: Vec<Length> = solution.bins.iter().map(|b| Guillotine::filled(&inst, &b.layout)).collect();
        assert_eq!(fills, vec![8100, 8100, 8100, 2400]);
    }

    #[test]
    fn no_piece_takes_no_sheet() {
        for keep in [None, Some((0, 0))] {
            let stock = vec![SheetStock::format(1000, 500)];
            let inst = Instance {
                stock,
                spacing: 4,
                margin: 10,
                rules: Guillotine { stages: None, first_cuts: FirstCuts::Any, skip_first_stage: false, ..Guillotine::default() },
                keep,
                items: Vec::new(),
            };
            assert!(solve(&inst).unwrap().bins.is_empty());
        }
    }

    #[test]
    fn four_quarters_fill_a_sheet_with_the_spacing() {
        // 2 × 48 + 4 = 100 both ways.
        let inst = instance(100, 100, 4, &[(48, 48, 4, false)]);
        let solution = solve(&inst).unwrap();
        assert_eq!(solution.bins.len(), 1);
        check(&inst, &solution).unwrap();
        assert_eq!(lower_bound(&inst), 1);
    }

    #[test]
    fn rotation_lets_a_part_fit() {
        let inst = instance(100, 50, 0, &[(40, 90, 1, true)]);
        let solution = solve(&inst).unwrap();
        assert!(solution.bins[0].placements()[0].turned);
        check(&inst, &solution).unwrap();
        let grain = instance(100, 50, 0, &[(40, 90, 1, false)]);
        let solution = solve(&grain).unwrap();
        assert!(solution.bins.is_empty());
        assert_eq!(crate::unplaced(&grain, &solution), vec![crate::Unplaced { item: 0, copies: 1, reason: crate::Reason::TooLarge }]);
    }

    #[test]
    fn large_parts_take_a_sheet_each() {
        let inst = instance(100, 100, 0, &[(51, 51, 3, true)]);
        assert_eq!(lower_bound(&inst), 3);
        assert_eq!(solve(&inst).unwrap().bins.len(), 3);
    }

    #[test]
    fn margins_frame_every_sheet() {
        // 100 − 2 × 5 = 90: two pieces of 45 side by side, from the margin on.
        let inst = Instance { margin: 5, ..instance(100, 50, 0, &[(45, 40, 2, false)]) };
        let solution = solve(&inst).unwrap();
        assert_eq!(solution.bins.len(), 1);
        check(&inst, &solution).unwrap();
        assert!(solution.bins[0].placements().iter().all(|p| p.x >= 5 && p.y == 5));
        let too_long = Instance { margin: 5, ..instance(100, 50, 0, &[(91, 40, 1, false), (40, 40, 1, false)]) };
        let solution = solve(&too_long).unwrap();
        check(&too_long, &solution).unwrap();
        assert_eq!(solution.bins.len(), 1);
        assert_eq!(crate::unplaced(&too_long, &solution).iter().map(|u| u.item).collect::<Vec<_>>(), vec![0]);
    }

    #[test]
    fn the_tree_gives_the_cuts() {
        // A sheet 100 × 30, two pieces of 40 × 30 cut across its length, the rest an offcut.
        let inst = instance(100, 30, 2, &[(40, 30, 2, false)]);
        let piece = |x| leaf(x, 0, 40, 30, Content::Piece { item: 0, turned: false });
        let tree = |parts| solution(vec![leaf(0, 0, 100, 30, Content::Split { along_x: true, parts })]);
        let good = tree(vec![piece(0), piece(42), leaf(84, 0, 16, 30, Content::Offcut)]);
        check(&inst, &good).unwrap();
        assert_eq!(good.bins[0].placements().iter().map(|p| p.x).collect::<Vec<_>>(), vec![0, 42]);
        // No spacing between the pieces.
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
        let mut solution = solve(&inst).unwrap();
        let item = solution.bins[0].layout.take_piece(1);
        assert_eq!(item, Some(0));
        assert_eq!(solution.bins[0].placements().len(), 2);
        // The last pieces taken, no cut is left.
        solution.bins[0].layout.take_piece(0);
        solution.bins[0].layout.take_piece(0);
        assert_eq!(solution.bins[0].layout.content, Content::Offcut);
    }

    #[test]
    fn stages_bound_the_tree() {
        // A sheet 100 × 100, pieces cut in strips across the width (stage 1), then along each
        // strip (stage 2), then one piece split across (stage 3).
        let inst = |stages| Instance {
            rules: Guillotine { stages, first_cuts: FirstCuts::AcrossWidth, ..Guillotine::default() },
            ..instance(100, 100, 0, &[(50, 50, 2, false), (50, 25, 2, false)])
        };
        let piece = |x, y, l, w, item| leaf(x, y, l, w, Content::Piece { item, turned: false });
        let split = |x, y, l, w, along_x, parts| leaf(x, y, l, w, Content::Split { along_x, parts });
        let three = solution(vec![split(
            0,
            0,
            100,
            100,
            false,
            vec![
                split(0, 0, 100, 50, true, vec![piece(0, 0, 50, 50, 0), piece(50, 0, 50, 50, 0)]),
                split(
                    0,
                    50,
                    100,
                    50,
                    true,
                    vec![
                        split(0, 50, 50, 50, false, vec![piece(0, 50, 50, 25, 1), piece(0, 75, 50, 25, 1)]),
                        leaf(50, 50, 50, 50, Content::Offcut),
                    ],
                ),
            ],
        )]);
        check(&inst(Some(3)), &three).unwrap();
        check(&inst(None), &three).unwrap();
        // Two stages: the last split is a third stage, and not a recut (two pieces).
        assert_eq!(check(&inst(Some(2)), &three), Err(PackingError::TooManyStages { bin: 0 }));
        // The first cuts across the length instead: not the way of the root, which no piece
        // spanning the sheet forces.
        let other_way = Instance { rules: Guillotine { first_cuts: FirstCuts::AcrossLength, ..inst(Some(3)).rules }, ..inst(Some(3)) };
        assert_eq!(check(&other_way, &three), Err(PackingError::WrongFirstCuts { bin: 0 }));
        // As the literature counts, the first stage without a cut: every stage one later.
        let skipped = Instance { rules: Guillotine { skip_first_stage: true, ..other_way.rules }, ..other_way };
        assert_eq!(check(&skipped, &three), Err(PackingError::TooManyStages { bin: 0 }));
    }

    #[test]
    fn a_piece_spanning_the_sheet_forbids_the_first_cuts() {
        // First cuts across the width, but a piece as wide as the sheet: no cut across the width
        // leaves it whole, so the root is cut across the length, the first stage without a cut.
        let inst = Instance {
            rules: Guillotine { stages: Some(3), first_cuts: FirstCuts::AcrossWidth, ..Guillotine::default() },
            ..instance(100, 100, 0, &[(40, 100, 1, false), (60, 50, 2, false)])
        };
        let piece = |x, y, l, w, item| leaf(x, y, l, w, Content::Piece { item, turned: false });
        let columns = solution(vec![leaf(
            0,
            0,
            100,
            100,
            Content::Split {
                along_x: true,
                parts: vec![
                    piece(0, 0, 40, 100, 0),
                    leaf(40, 0, 60, 100, Content::Split { along_x: false, parts: vec![piece(40, 0, 60, 50, 1), piece(40, 50, 60, 50, 1)] }),
                ],
            },
        )]);
        check(&inst, &columns).unwrap();
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(solution.bins.len(), 1);
    }

    #[test]
    fn the_first_cuts_run_the_way_set() {
        // Skraft's issue #25: a sheet 2440 × 1220, a margin of 10 and a kerf of 3.2 (in tenths),
        // parts that may not turn. With the first stage free to have no cut, the solutions cut the
        // sheets in columns first; the first cuts across the width must run across the width.
        let parts = [(4000, 5000, 6, false), (1000, 5000, 6, false), (5000, 5000, 6, false)];
        for items in [&parts[..2], &parts[..]] {
            let inst = Instance {
                margin: 100,
                rules: Guillotine { stages: Some(3), first_cuts: FirstCuts::AcrossWidth, ..Guillotine::default() },
                keep: Some((0, 0)),
                ..instance(24400, 12200, 32, items)
            };
            let solution = solve(&inst).unwrap();
            check(&inst, &solution).unwrap();
            for sheet in &solution.bins {
                assert!(matches!(sheet.layout.content, Content::Split { along_x: false, .. }), "{:?}", sheet.layout);
            }
        }
    }

    #[test]
    fn a_recut_frees_a_piece_past_the_last_stage() {
        // Two stages: a strip 100 × 40 across the width, a piece 30 × 40 off it, then the piece
        // 30 × 25 freed from its waste by a third, last cut.
        let inst = Instance {
            rules: Guillotine { stages: Some(2), first_cuts: FirstCuts::AcrossWidth, ..Guillotine::default() },
            ..instance(100, 100, 0, &[(30, 25, 1, false)])
        };
        let recut = |rest: Content| {
            solution(vec![leaf(
                0,
                0,
                100,
                100,
                Content::Split {
                    along_x: false,
                    parts: vec![
                        leaf(
                            0,
                            0,
                            100,
                            40,
                            Content::Split {
                                along_x: true,
                                parts: vec![
                                    leaf(
                                        0,
                                        0,
                                        30,
                                        40,
                                        Content::Split {
                                            along_x: false,
                                            parts: vec![
                                                leaf(0, 0, 30, 25, Content::Piece { item: 0, turned: false }),
                                                leaf(0, 25, 30, 15, rest),
                                            ],
                                        },
                                    ),
                                    leaf(30, 0, 70, 40, Content::Offcut),
                                ],
                            },
                        ),
                        leaf(0, 40, 100, 60, Content::Offcut),
                    ],
                },
            )])
        };
        check(&inst, &recut(Content::Offcut)).unwrap();
        // Past the last stage, the rest may not be cut again.
        let cut_again = Content::Split { along_x: true, parts: vec![leaf(0, 25, 10, 15, Content::Offcut)] };
        assert_eq!(check(&inst, &recut(cut_again)), Err(PackingError::TooManyStages { bin: 0 }));
    }

    #[test]
    fn random_staged_instances_give_valid_solutions() {
        let mut rng = crate::rng::Rng(13);
        for _ in 0..100 {
            let (length, width) = (rng.range(50, 300), rng.range(50, 300));
            let items: Vec<_> = (0..rng.range(1, 20))
                .map(|_| (rng.range(1, length), rng.range(1, width), rng.range(1, 4) as u32, rng.range(0, 1) == 1))
                .collect();
            let first_cuts = [FirstCuts::Any, FirstCuts::AcrossLength, FirstCuts::AcrossWidth][rng.range(0, 2) as usize];
            let stages = Some(rng.range(2, 4) as u32);
            let inst = Instance {
                rules: Guillotine { stages, first_cuts, ..Guillotine::default() },
                ..instance(length, width, rng.range(0, 3), &items)
            };
            let solution = solve_with(&inst, &quick()).unwrap();
            check(&inst, &solution).unwrap();
            assert!(solution.bins.len() as u64 >= lower_bound(&inst));
        }
    }

    #[test]
    fn offcuts_on_the_shelf_go_first() {
        // A free offcut 50 × 50 and sheets of 100 × 100: the piece 40 × 40 takes the offcut,
        // the piece 90 × 90 a sheet.
        let offcut = SheetStock { length: 50, width: 50, copies: Some(1), cost: None, offcut: true };
        let inst = Instance {
            stock: vec![SheetStock::format(100, 100), offcut],
            ..instance(100, 100, 0, &[(90, 90, 1, false), (40, 40, 1, false)])
        };
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(inst.cost(&solution), 10_000);
        assert_eq!(solution.bins.iter().filter(|s| s.stock == 1).count(), 1);
    }

    #[test]
    fn the_cheaper_mix_of_formats_wins() {
        // Two pieces 45 × 45: a sheet of 100 × 50 (5000) beats one of 100 × 100 (10 000).
        let inst = Instance {
            stock: vec![SheetStock::format(100, 100), SheetStock::format(100, 50)],
            ..instance(100, 100, 0, &[(45, 45, 2, false)])
        };
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(inst.cost(&solution), 5_000);
        // At a price, the large sheet is cheaper.
        let mut priced = inst.clone();
        priced.stock[0].cost = Some(1_000);
        let solution = solve(&priced).unwrap();
        check(&priced, &solution).unwrap();
        assert_eq!(priced.cost(&solution), 1_000);
    }

    #[test]
    fn offcuts_worth_keeping_gather() {
        // A sheet 100 × 100, two pieces 50 × 50 and two 50 × 20: one sheet either way. Kept from
        // 50 × 50, the solution leaves the square 50 × 50 corner free in one piece.
        let inst = Instance { keep: Some((50, 50)), ..instance(100, 100, 0, &[(50, 50, 2, false), (50, 20, 2, false)]) };
        let solution = solve(&inst).unwrap();
        check(&inst, &solution).unwrap();
        assert_eq!(solution.bins.len(), 1);
        let kept = kept_offcuts(&inst, &solution);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].length >= 50 && kept[0].width >= 50);
    }

    #[test]
    fn sheet_copies_are_counted() {
        let one = SheetStock { copies: Some(1), ..SheetStock::format(100, 100) };
        let inst = Instance { stock: vec![one], ..instance(100, 100, 0, &[(60, 60, 2, false)]) };
        let solved = solve(&inst).unwrap();
        check(&inst, &solved).unwrap();
        assert_eq!(solved.bins.len(), 1);
        assert_eq!(crate::unplaced(&inst, &solved), vec![crate::Unplaced { item: 0, copies: 1, reason: crate::Reason::OutOfStock }]);
        // Left out while a sheet is left: not a solution.
        assert_eq!(check(&inst, &solution(Vec::new())), Err(PackingError::WrongCount { item: 0, placed: 0, copies: 2 }));
        let free = Cut { x: 0, y: 0, length: 100, width: 100, content: Content::Offcut };
        let two = solution(vec![free.clone(), free]);
        let empty = Instance { items: Vec::new(), ..inst };
        assert_eq!(check(&empty, &two), Err(PackingError::StockExceeded(0)));
    }

    #[test]
    fn random_stocks_give_valid_solutions_above_the_cost_bound() {
        let mut rng = crate::rng::Rng(17);
        for _ in 0..60 {
            let (length, width) = (rng.range(80, 300), rng.range(80, 300));
            let mut stock = vec![SheetStock::format(length, width)];
            for _ in 0..rng.range(0, 3) {
                let offcut = rng.range(0, 1) == 1;
                let copies = if offcut { Some(rng.range(1, 3) as u32) } else { None };
                let (l, w) = (rng.range(20, length), rng.range(20, width));
                let cost = (rng.range(0, 1) == 1).then(|| rng.range(0, 2 * l * w));
                stock.push(SheetStock { length: l, width: w, copies, cost, offcut });
            }
            let items: Vec<_> = (0..rng.range(1, 15))
                .map(|_| (rng.range(1, length), rng.range(1, width), rng.range(1, 3) as u32, rng.range(0, 1) == 1))
                .collect();
            let inst = Instance {
                stock,
                rules: Guillotine { stages: [None, Some(2), Some(3)][rng.range(0, 2) as usize], ..Guillotine::default() },
                keep: (rng.range(0, 1) == 1).then(|| (rng.range(1, length), rng.range(1, width))),
                ..instance(length, width, rng.range(0, 3), &items)
            };
            let solution = solve_with(&inst, &quick()).unwrap();
            check(&inst, &solution).unwrap();
            assert!(inst.cost(&solution) >= cost_bound(&inst));
        }
    }

    #[test]
    fn random_short_stocks_leave_out_only_what_no_sheet_left_holds() {
        let mut rng = crate::rng::Rng(23);
        let (mut short, mut whole) = (0, 0);
        for _ in 0..60 {
            let stock: Vec<SheetStock> = (0..rng.range(1, 3))
                .map(|_| SheetStock { copies: Some(rng.range(1, 4) as u32), ..SheetStock::format(rng.range(80, 200), rng.range(80, 200)) })
                .collect();
            let items: Vec<_> = (0..rng.range(1, 10))
                .map(|_| (rng.range(10, 210), rng.range(10, 120), rng.range(1, 3) as u32, rng.range(0, 1) == 1))
                .collect();
            let inst = Instance {
                stock,
                rules: Guillotine { stages: [None, Some(2), Some(3)][rng.range(0, 2) as usize], ..Guillotine::default() },
                keep: (rng.range(0, 1) == 1).then_some((0, 0)),
                ..instance(100, 100, rng.range(0, 3), &items)
            };
            let solution = crate::solve_with(&inst, &quick()).unwrap();
            check(&inst, &solution).unwrap();
            let unplaced = crate::unplaced(&inst, &solution);
            if unplaced.is_empty() {
                whole += 1
            } else {
                short += 1
            }
            for u in unplaced {
                let held = (0..inst.stock.len()).any(|t| Guillotine::holds(&inst, t, u.item));
                assert_eq!(u.reason == crate::Reason::OutOfStock, held);
            }
        }
        assert!(short > 20 && whole > 5, "{short} short, {whole} whole");
    }

    #[test]
    fn random_instances_give_valid_solutions_above_the_bound() {
        let mut rng = crate::rng::Rng(11);
        for _ in 0..100 {
            let (length, width) = (rng.range(50, 300), rng.range(50, 300));
            let spacing = rng.range(0, 4);
            let margin = rng.range(0, 5);
            let items: Vec<_> = (0..rng.range(1, 20))
                .map(|_| {
                    (rng.range(1, length - 2 * margin), rng.range(1, width - 2 * margin), rng.range(1, 4) as u32, rng.range(0, 1) == 1)
                })
                .collect();
            let inst = Instance { margin, ..instance(length, width, spacing, &items) };
            let solution = solve_with(&inst, &quick()).unwrap();
            check(&inst, &solution).unwrap();
            assert!(solution.bins.len() as u64 >= lower_bound(&inst));
        }
    }

    #[test]
    fn a_tree_tells_its_saw_cuts_and_its_offcuts() {
        // A 10 × 10 sheet, a spacing of 1: a 4-wide strip, then a 5-wide offcut; the strip cut
        // across into a 4 × 6 piece and a 4 × 3 offcut.
        let piece = Cut { x: 0, y: 0, length: 4, width: 6, content: Content::Piece { item: 0, turned: false } };
        let below = Cut { x: 0, y: 7, length: 4, width: 3, content: Content::Offcut };
        let strip = Cut { x: 0, y: 0, length: 4, width: 10, content: Content::Split { along_x: false, parts: vec![piece, below] } };
        let rest = Cut { x: 5, y: 0, length: 5, width: 10, content: Content::Offcut };
        let sheet = Cut { x: 0, y: 0, length: 10, width: 10, content: Content::Split { along_x: true, parts: vec![strip, rest] } };
        assert_eq!(
            sheet.cuts(),
            vec![SawCut { x: 4, y: 0, length: 10, across_x: true, stage: 1 }, SawCut { x: 0, y: 6, length: 4, across_x: false, stage: 2 },]
        );
        let solution = Solution { bins: vec![Bin { stock: 0, layout: sheet }] };
        let inst = instance(10, 10, 1, &[(4, 6, 1, false)]);
        let areas: Vec<Length> = offcuts(&inst, &solution).iter().map(|o| o.length * o.width).collect();
        assert_eq!(areas, vec![12, 50]);
    }

    #[test]
    fn an_offcut_runs_on_over_the_far_trims() {
        // A 10 × 10 sheet trimmed by 1: a 4 × 8 piece at the origin, the 4 × 8 rest beside it
        // reaching the usable rectangle's far edges, so the sheet's past both far trims.
        let inst = Instance { margin: 1, ..instance(10, 10, 0, &[(4, 8, 1, false)]) };
        let piece = Cut { x: 1, y: 1, length: 4, width: 8, content: Content::Piece { item: 0, turned: false } };
        let rest = Cut { x: 5, y: 1, length: 4, width: 8, content: Content::Offcut };
        let cut = Cut { x: 1, y: 1, length: 8, width: 8, content: Content::Split { along_x: true, parts: vec![piece, rest] } };
        let solution = Solution { bins: vec![Bin { stock: 0, layout: cut }] };
        assert_eq!(check(&inst, &solution), Ok(()));
        assert_eq!(offcuts(&inst, &solution), vec![Offcut { sheet: 0, x: 5, y: 1, length: 5, width: 9 }]);
        let keep = Instance { keep: Some((5, 9)), ..inst };
        assert_eq!(kept_offcuts(&keep, &solution).len(), 1);
    }
}
