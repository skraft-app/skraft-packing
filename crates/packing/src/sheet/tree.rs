//! An anytime tree search over the sheets, after Fontan and Libralesso's: an iterated beam search,
//! its width doubled at each round, on plans built one piece at a time
//! (docs/model/packing.md#sheets).
//!
//! A node is a plan begun: the sheets closed, the free rectangles of the current sheet, the
//! pieces left. A child lays a kind of piece, in one orientation, in the free rectangle the
//! greedy's area rule prefers, the rest of that rectangle cut across its length or its width.
//! A free rectangle no piece left fits is waste; when no piece fits the current sheet any more,
//! the sheet is closed and a new one begun. The beam keeps the nodes with the least waste per
//! area laid, and drops those whose bound reaches the best plan's sheets.

use std::rc::Rc;

use super::{Placement, Rect, SheetInstance, SheetPlan, SheetSettings};
use crate::Length;

/// Pieces of one size and grain: they are interchangeable.
struct Kind {
    length: Length,
    width: Length,
    rotate: bool,
    items: Vec<usize>,
}

impl Kind {
    fn sizes(&self) -> impl Iterator<Item = (bool, Length, Length)> + '_ {
        let turn = self.rotate && self.length != self.width;
        [(false, self.length, self.width), (true, self.width, self.length)].into_iter().filter(move |&(turned, _, _)| !turned || turn)
    }

    fn fits(&self, rect: &Rect) -> bool {
        self.sizes().any(|(_, l, w)| l <= rect.l && w <= rect.w)
    }

    fn area(&self) -> i128 {
        self.length as i128 * self.width as i128
    }
}

/// A piece laid, linked to those before it: nodes share their history.
struct Step {
    kind: usize,
    sheet: u32,
    x: Length,
    y: Length,
    turned: bool,
    before: Option<Rc<Step>>,
}

#[derive(Clone)]
struct Node {
    /// Sheets closed before the current one.
    closed: u32,
    free: Vec<Rect>,
    left: Vec<u32>,
    left_area: i128,
    waste: i128,
    laid: i128,
    steps: Option<Rc<Step>>,
}

/// A child not built yet: which node, which kind and how.
struct Move {
    node: usize,
    kind: usize,
    turned: bool,
    rect: usize,
    across_length: bool,
    guide: f64,
}

/// The best plan the search finds with fewer than `best` sheets, if any.
pub(super) fn tree_search(instance: &SheetInstance, settings: &SheetSettings, bound: u64, best: usize) -> Option<SheetPlan> {
    let kinds = kinds(instance);
    let sheet_area = instance.length as i128 * instance.width as i128;
    let full = Rect { x: 0, y: 0, l: instance.length, w: instance.width };
    let left: Vec<u32> = kinds.iter().map(|k| k.items.len() as u32).collect();
    let root = Node {
        closed: 0,
        free: vec![full],
        left_area: kinds.iter().zip(&left).map(|(k, &n)| k.area() * n as i128).sum(),
        left,
        waste: 0,
        laid: 0,
        steps: None,
    };
    let mut best_sheets = best as u64;
    let mut best_steps: Option<Rc<Step>> = None;
    let mut spent = 0u64;
    let mut width = 1usize;

    'rounds: while spent < settings.tree_budget && best_sheets > bound {
        let mut beam = vec![root.clone()];
        // A round that never had to drop a child has seen the whole tree: no wider one helps.
        let mut dropped = false;
        while !beam.is_empty() {
            // Every child, scored without being built.
            let mut moves = Vec::new();
            for (n, node) in beam.iter().enumerate() {
                for (k, kind) in kinds.iter().enumerate() {
                    if node.left[k] == 0 {
                        continue;
                    }
                    for (turned, l, w) in kind.sizes() {
                        for r in (0..node.free.len()).filter(|&r| l <= node.free[r].l && w <= node.free[r].w) {
                            let rect = node.free[r];
                            for across_length in [true, false] {
                                spent += 1;
                                let (waste, laid) = child_waste(node, &kinds, k, &rect, l, w, across_length, instance.kerf);
                                moves.push(Move { node: n, kind: k, turned, rect: r, across_length, guide: waste as f64 / laid as f64 });
                            }
                        }
                    }
                }
            }
            if spent >= settings.tree_budget {
                break 'rounds;
            }
            if moves.len() > width {
                dropped = true;
                moves.select_nth_unstable_by(width, |a, b| a.guide.total_cmp(&b.guide));
                moves.truncate(width);
            }
            let mut next = Vec::with_capacity(moves.len());
            for m in moves {
                spent += kinds.len() as u64;
                let child = build(&beam[m.node], &m, &kinds, instance, full);
                if child.left_area == 0 {
                    let sheets = u64::from(child.closed) + 1;
                    if sheets < best_sheets {
                        best_sheets = sheets;
                        best_steps = child.steps.clone();
                        if best_sheets <= bound {
                            break 'rounds;
                        }
                    }
                    continue;
                }
                // Room left on the current sheet, then whole sheets.
                let room: i128 = child.free.iter().map(|r| r.l as i128 * r.w as i128).sum();
                let more = (child.left_area - room).max(0);
                let at_least = u64::from(child.closed) + 1 + ((more + sheet_area - 1) / sheet_area) as u64;
                if at_least < best_sheets {
                    next.push(child);
                }
            }
            beam = next;
        }
        if !dropped {
            break;
        }
        width = width.saturating_mul(2);
    }
    best_steps.map(|steps| plan(&kinds, steps))
}

/// Pieces grouped by size and grain.
fn kinds(instance: &SheetInstance) -> Vec<Kind> {
    let mut kinds: Vec<Kind> = Vec::new();
    for (i, item) in instance.items.iter().enumerate() {
        if item.copies == 0 {
            continue;
        }
        let same = kinds.iter_mut().find(|k| k.length == item.length && k.width == item.width && k.rotate == item.rotate);
        let kind = match same {
            Some(kind) => kind,
            None => {
                kinds.push(Kind { length: item.length, width: item.width, rotate: item.rotate, items: Vec::new() });
                kinds.last_mut().expect("just pushed")
            }
        };
        kind.items.extend(std::iter::repeat_n(i, item.copies as usize));
    }
    kinds
}

/// The free rectangle that leaves the least area around an `l × w` piece.
fn best_rect(free: &[Rect], l: Length, w: Length) -> Option<usize> {
    (0..free.len())
        .filter(|&r| l <= free[r].l && w <= free[r].w)
        .min_by_key(|&r| (free[r].l as i128 * free[r].w as i128, free[r].l.min(free[r].w)))
}

/// The two rectangles left beside an `l × w` piece in the corner of `rect`, the kerf taken.
fn split(rect: &Rect, l: Length, w: Length, across_length: bool, kerf: Length) -> [Rect; 2] {
    let (beyond_y_l, beyond_x_w) = if across_length { (rect.l, w) } else { (l, rect.w) };
    [
        Rect { x: rect.x, y: rect.y + w + kerf, l: beyond_y_l, w: rect.w - w - kerf },
        Rect { x: rect.x + l + kerf, y: rect.y, l: rect.l - l - kerf, w: beyond_x_w },
    ]
}

/// A child's waste and area laid, its new rectangles judged against the pieces left.
#[allow(clippy::too_many_arguments)]
fn child_waste(node: &Node, kinds: &[Kind], k: usize, rect: &Rect, l: Length, w: Length, across: bool, kerf: Length) -> (i128, i128) {
    let laid = node.laid + kinds[k].area();
    let mut waste = node.waste;
    let area = |r: &Rect| if r.l > 0 && r.w > 0 { r.l as i128 * r.w as i128 } else { 0 };
    // The kerf and what is too thin to be a rectangle.
    waste += area(rect) - l as i128 * w as i128;
    for r in split(rect, l, w, across, kerf) {
        if r.l > 0 && r.w > 0 {
            waste -= area(&r);
            let alive = kinds.iter().enumerate().any(|(j, kind)| {
                let left = node.left[j] - u32::from(j == k);
                left > 0 && kind.fits(&r)
            });
            if !alive {
                waste += area(&r);
            }
        }
    }
    (waste, laid)
}

/// The child of a move: the piece laid, the dead rectangles to waste, the sheet closed when
/// nothing fits it any more.
fn build(parent: &Node, m: &Move, kinds: &[Kind], instance: &SheetInstance, full: Rect) -> Node {
    let mut node = parent.clone();
    let kind = &kinds[m.kind];
    let (l, w) = if m.turned { (kind.width, kind.length) } else { (kind.length, kind.width) };
    let rect = node.free.swap_remove(m.rect);
    node.steps =
        Some(Rc::new(Step { kind: m.kind, sheet: node.closed, x: rect.x, y: rect.y, turned: m.turned, before: node.steps.take() }));
    node.left[m.kind] -= 1;
    node.left_area -= kind.area();
    node.laid += kind.area();
    node.waste += rect.l as i128 * rect.w as i128 - l as i128 * w as i128;
    for r in split(&rect, l, w, m.across_length, instance.kerf) {
        if r.l > 0 && r.w > 0 {
            node.free.push(r);
            node.waste -= r.l as i128 * r.w as i128;
        }
    }
    // What no piece left fits is waste.
    let alive = |r: &Rect, left: &[u32]| kinds.iter().zip(left).any(|(kind, &n)| n > 0 && kind.fits(r));
    let (keep, dead): (Vec<Rect>, Vec<Rect>) = node.free.iter().partition(|r| alive(r, &node.left));
    node.waste += dead.iter().map(|r| r.l as i128 * r.w as i128).sum::<i128>();
    node.free = keep;
    if node.free.is_empty() && node.left_area > 0 {
        node.closed += 1;
        node.free.push(full);
    }
    node
}

/// The plan of a complete node's steps, each kind's pieces handed out item by item.
fn plan(kinds: &[Kind], last: Rc<Step>) -> SheetPlan {
    let mut steps = Vec::new();
    let mut at = Some(last);
    while let Some(step) = at {
        at = step.before.clone();
        steps.push(step);
    }
    steps.reverse();
    let mut next = vec![0usize; kinds.len()];
    let mut plan = SheetPlan::default();
    for step in steps {
        let sheet = step.sheet as usize;
        if plan.sheets.len() <= sheet {
            plan.sheets.resize(sheet + 1, Vec::new());
        }
        let item = kinds[step.kind].items[next[step.kind]];
        next[step.kind] += 1;
        plan.sheets[sheet].push(Placement { item, x: step.x, y: step.y, turned: step.turned });
    }
    plan
}

#[cfg(test)]
mod probe {
    #[test]
    #[ignore]
    fn probe() {
        let base = std::env::var("PROBE").unwrap();
        let read = |suffix: &str| -> Vec<Vec<i64>> {
            std::fs::read_to_string(format!("{base}{suffix}"))
                .unwrap()
                .lines()
                .skip(1)
                .map(|l| l.split(',').map(|v| v.trim().parse().unwrap()).collect())
                .collect()
        };
        let bins = read("_bins.csv");
        let items = read("_items.csv");
        let rotate = std::env::var("ROTATE").is_ok();
        let inst = super::SheetInstance {
            length: bins[0][1],
            width: bins[0][2],
            kerf: 0,
            items: items.iter().map(|r| super::super::SheetItem { length: r[1], width: r[2], copies: 1, rotate }).collect(),
        };
        let bound = super::super::lower_bound(&inst);
        let greedy = super::super::best_greedy(&inst).unwrap().sheets.len();
        for budget in [1_000_000u64, 20_000_000, 200_000_000] {
            let settings = super::SheetSettings { tree_budget: budget, ..Default::default() };
            let t = std::time::Instant::now();
            let tree = super::tree_search(&inst, &settings, bound, 1000).map(|p| p.sheets.len());
            eprintln!("bound {bound} greedy {greedy} tree({budget}) {tree:?} in {:?}", t.elapsed());
        }
    }
}
