//! A tree search over strips (after Fontan and Libralesso's PackingSolver): the pieces laid one
//! by one, sheet after sheet, each in the stack being piled, in a new stack of the strip, in a
//! new strip or on a new sheet (docs/model/packing.md#sheets).
//!
//! What is behind the front — the strips closed, the stacks closed, the pile — takes no more
//! pieces: its waste is known, and a node wasting more than the sheets aimed at can spare is
//! dropped. The denser the sheets, the fewer the nodes. An iterated beam: the nodes with as many
//! pieces laid compared by a guide, the best kept, the beam twice as wide each time, until a plan
//! or the budget's end.

use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};

use super::svc::{Kind, Layout, Pattern, Pile, Stack, Strip, in_strip, kinds, materialise};
use super::{FirstCuts, SheetInstance, SheetPlan};
use crate::rng::Rng;
use crate::{Cost, Length};

/// Takes sheets off `plan`, one at a time, while the search finds how within `budget` children
/// looked at each time, down to the cost `bound`. One format only.
pub(super) fn fewer_sheets(instance: &SheetInstance, plan: &mut SheetPlan, budget: u64, bound: Cost) {
    while instance.stock.len() == 1 && instance.cost(plan) > bound {
        match on_sheets(instance, plan.sheets.len() as u64 - 1, budget) {
            Some(fewer) => *plan = fewer,
            None => break,
        }
    }
}

/// The instance's pieces on at most `sheets` sheets of its only format, if the search finds how
/// within `budget` children looked at.
fn on_sheets(instance: &SheetInstance, sheets: u64, budget: u64) -> Option<SheetPlan> {
    let kinds = kinds(instance);
    let (layouts, _) = search(instance, &kinds, sheets, None, &mut 0, budget)?;
    Some(plan_of(instance, &kinds, layouts))
}

fn plan_of(instance: &SheetInstance, kinds: &[Kind], layouts: Vec<Layout>) -> SheetPlan {
    let uses: Vec<(Pattern, u64)> =
        layouts.into_iter().map(|layout| (Pattern { stock: 0, layout, counts: vec![0; kinds.len()] }, 1)).collect();
    materialise(instance, kinds, &uses)
}

/// A plan of as many sheets as `plan` whose last one takes the least the search finds, the rest
/// of it one offcut from edge to edge: it looks for a last sheet taking less than `plan`'s
/// largest offcut leaves, then less again, within `budget` children looked at in all. One format
/// only.
pub(super) fn gathered(instance: &SheetInstance, plan: &SheetPlan, budget: u64) -> Option<SheetPlan> {
    if instance.stock.len() != 1 || plan.sheets.is_empty() {
        return None;
    }
    let (inner, k) = (instance.inner(0), instance.kerf);
    let room = (inner.l + k) as i128 * (inner.w + k) as i128;
    let mut largest = 0i128;
    for sheet in &plan.sheets {
        sheet.cut.offcuts(&mut |c| largest = largest.max(c.length as i128 * c.width as i128));
    }
    let kinds = kinds(instance);
    let mut limit = room - largest - 1;
    let mut spent = 0u64;
    let mut best = None;
    while let Some((layouts, taken)) = search(instance, &kinds, plan.sheets.len() as u64, Some(limit), &mut spent, budget) {
        best = Some(layouts);
        limit = taken - 1;
    }
    best.map(|layouts| plan_of(instance, &kinds, layouts))
}

/// Where a node lays its next piece. All lengths have the kerf.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Front {
    /// Sheets begun.
    sheets: u64,
    /// The way the sheet's strips lie.
    along_y: bool,
    /// The strip's start across the sheet, and its depth so far.
    strip: Length,
    depth: Length,
    /// The stack's start along the strip, its width, and how much of the depth it piles.
    stack: Length,
    width: Length,
    pile: Length,
    /// The stack's last piece's kind: a pile's pieces go the widest first, then by kind.
    last: usize,
    /// The last piece's length along the strip.
    last_width: Length,
}

/// What a piece begins.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Begins {
    Nothing,
    Stack,
    Strip,
    Sheet,
}

/// A piece laid, after its parent's.
#[derive(Clone, Copy)]
struct Step {
    parent: usize,
    kind: usize,
    turned: bool,
    begins: Begins,
    along_y: bool,
}

/// A node; the pieces it has left, per kind, are in the beam's table, in its row.
struct Node {
    /// Its last step, `usize::MAX` for the root.
    step: usize,
    front: Front,
    /// Of the pieces left, for the copies of a node.
    hash: u64,
    /// The area of the pieces laid.
    area: i128,
}

struct Child {
    parent: usize,
    step: Step,
    front: Front,
    hash: u64,
    guide: f64,
}

/// A quick hasher for the nodes seen: multiplied and rotated words, as rustc's. Only which nodes
/// are in the set matters, never their order.
#[derive(Default)]
struct QuickHasher(u64);

impl Hasher for QuickHasher {
    fn finish(&self) -> u64 {
        // The table takes the top bits and the low ones: mixed once more.
        self.0 ^ (self.0 >> 32)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u64(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_i64(&mut self, word: i64) {
        self.write_u64(word as u64);
    }

    fn write_usize(&mut self, word: usize) {
        self.write_u64(word as u64);
    }
}

/// Children by their guide, then in their order: what a stable sort by the guide gives.
fn by_guide(a: &(f64, usize), b: &(f64, usize)) -> std::cmp::Ordering {
    a.0.total_cmp(&b.0).then(a.1.cmp(&b.1))
}

/// The layouts of at most `sheets` sheets, and the area the last one's strips take, while the
/// children looked at, added to `spent`, are fewer than `budget`. With a `limit` on that area,
/// the plan of the last beam whose last sheet takes the least; else its first by the guide.
fn search(
    instance: &SheetInstance,
    kinds: &[Kind],
    sheets: u64,
    limit: Option<i128>,
    spent: &mut u64,
    budget: u64,
) -> Option<(Vec<Layout>, i128)> {
    let k = instance.kerf;
    let inner = instance.inner(0);
    let (length, width) = (inner.l + k, inner.w + k);
    let room = length as i128 * width as i128;
    let areas: Vec<i128> = kinds.iter().map(|kind| (kind.length + k) as i128 * (kind.width + k) as i128).collect();
    let pieces: usize = kinds.iter().map(|kind| kind.items.len()).sum();
    let total: i128 = kinds.iter().zip(&areas).map(|(kind, a)| kind.items.len() as i128 * a).sum();
    let spare = (sheets as i128 - 1) * room + limit.unwrap_or(room) - total;
    if spare < 0 || pieces == 0 {
        return None;
    }
    let ways: &[bool] = match instance.first_cuts {
        FirstCuts::AcrossWidth => &[true],
        FirstCuts::AcrossLength => &[false],
        FirstCuts::Any => &[true, false],
    };
    let piles = instance.stages.is_none_or(|n| n >= 3);
    // Each kind's ways of lying, with the kerf: turned, its lengths along and across the strip;
    // strips along `x` (`along_y`), then along `y`.
    type Lying = Vec<(bool, Length, Length)>;
    let lying: Vec<[Lying; 2]> = kinds
        .iter()
        .map(|kind| {
            [true, false].map(|along_y| {
                let sized = |turned| in_strip(kind, turned, along_y);
                kind.orientations().map(|turned| (turned, sized(turned).0 + k, sized(turned).1 + k)).collect()
            })
        })
        .collect();
    let mut rng = Rng(0x57a1_5eed);
    let keys: Vec<u64> = kinds.iter().map(|_| rng.range(1, i64::MAX - 1) as u64).collect();

    let taken = |f: &Front| (f.strip + f.depth) as i128 * if f.along_y { length } else { width } as i128;
    let count = kinds.len();
    // Reused from one level to the next: the children, their order, the nodes seen, and the
    // pieces the nodes have left, a row per node.
    let mut children: Vec<Child> = Vec::new();
    let mut order: Vec<(f64, usize)> = Vec::new();
    let mut seen: HashSet<(u64, Front), BuildHasherDefault<QuickHasher>> = HashSet::default();
    let mut left: Vec<u32> = Vec::new();
    let mut next_left: Vec<u32> = Vec::new();
    let mut beam = 32usize;
    while *spent < budget {
        // Both guides in turn: the share wasted, then over the pieces' mean area.
        for by_size in [true, false] {
            let mut steps: Vec<Step> = Vec::new();
            let front = Front { sheets: 0, along_y: true, strip: 0, depth: 0, stack: 0, width: 0, pile: 0, last: 0, last_width: 0 };
            left.clear();
            left.extend(kinds.iter().map(|kind| kind.items.len() as u32));
            let mut nodes = vec![Node { step: usize::MAX, front, hash: 0, area: 0 }];
            let mut whole = true;
            for laid in 1..=pieces {
                children.clear();
                for (n, node) in nodes.iter().enumerate() {
                    let left = &left[n * count..(n + 1) * count];
                    let mut lay = |kind: usize, (turned, la, lc): (bool, Length, Length), begins: Begins, along_y: bool| {
                        *spent += 1;
                        let (along, across) = if along_y { (length, width) } else { (width, length) };
                        let f = node.front;
                        let mut front = match begins {
                            Begins::Nothing => Front { pile: f.pile + lc, ..f },
                            Begins::Stack => Front { stack: f.stack + f.width, width: la, pile: lc, ..f },
                            Begins::Strip => Front { strip: f.strip + f.depth, depth: 0, stack: 0, width: la, pile: lc, ..f },
                            Begins::Sheet => {
                                Front { sheets: f.sheets + 1, along_y, strip: 0, depth: 0, stack: 0, width: la, pile: lc, ..f }
                            }
                        };
                        front.depth = front.depth.max(front.pile);
                        (front.last, front.last_width) = (kind, la);
                        if front.stack + front.width > along || front.strip + front.depth > across {
                            return;
                        }
                        if front.sheets == sheets && limit.is_some_and(|limit| taken(&front) > limit) {
                            return;
                        }
                        let area = node.area + areas[kind];
                        let used = (front.sheets - 1) as i128 * room
                            + front.strip as i128 * along as i128
                            + front.stack as i128 * front.depth as i128
                            + front.width as i128 * front.pile as i128;
                        let waste = used - area;
                        if waste > spare {
                            return;
                        }
                        let share = waste as f64 / used as f64;
                        let guide = if by_size { (0.01 + share) / (area as f64 / laid as f64) } else { share };
                        let step = Step { parent: node.step, kind, turned, begins, along_y };
                        children.push(Child { parent: n, step, front, hash: node.hash.wrapping_add(keys[kind]), guide });
                    };
                    for (kind, _) in left.iter().enumerate().filter(|&(_, &left)| left > 0) {
                        if node.front.sheets == 0 {
                            break;
                        }
                        let along_y = node.front.along_y;
                        for &lies in &lying[kind][usize::from(!along_y)] {
                            let la = lies.1;
                            let f = &node.front;
                            if piles && (la < f.last_width || (la == f.last_width && kind >= f.last)) {
                                lay(kind, lies, Begins::Nothing, along_y);
                            }
                            lay(kind, lies, Begins::Stack, along_y);
                            lay(kind, lies, Begins::Strip, along_y);
                        }
                    }
                    // A new sheet only when no piece left goes on this one.
                    if node.front.sheets < sheets && (node.front.sheets == 0 || !fits(&node.front, kinds, left, (length, width), k, piles))
                    {
                        for (kind, _) in left.iter().enumerate().filter(|&(_, &left)| left > 0) {
                            for &along_y in ways {
                                for &lies in &lying[kind][usize::from(!along_y)] {
                                    lay(kind, lies, Begins::Sheet, along_y);
                                }
                            }
                        }
                    }
                }
                if children.is_empty() {
                    nodes.clear();
                    break;
                }
                order.clear();
                order.extend(children.iter().enumerate().map(|(c, child)| (child.guide, c)));
                seen.clear();
                next_left.clear();
                let mut next: Vec<Node> = Vec::with_capacity(beam.min(order.len()));
                // Only the first are needed, a few more for the twins: sorted a part at a time.
                let mut sorted = 0;
                for at in 0..order.len() {
                    if next.len() == beam {
                        whole = false;
                        break;
                    }
                    if at == sorted {
                        let part = (2 * beam).min(order.len() - at);
                        let rest = &mut order[at..];
                        if part < rest.len() {
                            rest.select_nth_unstable_by(part, by_guide);
                        }
                        rest[..part].sort_unstable_by(by_guide);
                        sorted += part;
                    }
                    let child = &children[order[at].1];
                    if !seen.insert((child.hash, child.front)) {
                        continue;
                    }
                    let parent = &nodes[child.parent];
                    let row = next_left.len();
                    next_left.extend_from_slice(&left[child.parent * count..(child.parent + 1) * count]);
                    next_left[row + child.step.kind] -= 1;
                    let area = parent.area + areas[child.step.kind];
                    steps.push(child.step);
                    next.push(Node { step: steps.len() - 1, front: child.front, hash: child.hash, area });
                }
                nodes = next;
                std::mem::swap(&mut left, &mut next_left);
                if *spent >= budget && laid < pieces {
                    return None;
                }
            }
            let found = if limit.is_some() { nodes.iter().min_by_key(|n| (n.front.sheets, taken(&n.front))) } else { nodes.first() };
            if let Some(node) = found {
                return Some((layouts(kinds, k, &steps, node.step), taken(&node.front)));
            }
            // Every node seen: no such plan of strips.
            if whole {
                return None;
            }
        }
        beam *= 2;
    }
    None
}

/// Whether a piece left goes on the front's sheet.
fn fits(f: &Front, kinds: &[Kind], left: &[u32], (length, width): (Length, Length), k: Length, piles: bool) -> bool {
    let (along, across) = if f.along_y { (length, width) } else { (width, length) };
    kinds.iter().enumerate().filter(|&(kind, _)| left[kind] > 0).any(|(kind, spec)| {
        spec.orientations().any(|turned| {
            let (la, lc) = in_strip(spec, turned, f.along_y);
            let (la, lc) = (la + k, lc + k);
            let piled = piles && (la < f.last_width || (la == f.last_width && kind >= f.last)) && f.strip + f.pile + lc <= across;
            piled || (f.stack + f.width + la <= along && f.strip + lc <= across) || (la <= along && f.strip + f.depth + lc <= across)
        })
    })
}

/// The sheets' layouts, from the steps up to `last`.
fn layouts(kinds: &[Kind], k: Length, steps: &[Step], mut last: usize) -> Vec<Layout> {
    let mut path = Vec::new();
    while last != usize::MAX {
        path.push(steps[last]);
        last = steps[last].parent;
    }
    let mut layouts: Vec<Layout> = Vec::new();
    for step in path.into_iter().rev() {
        let width = in_strip(&kinds[step.kind], step.turned, step.along_y).0;
        if step.begins == Begins::Sheet {
            layouts.push(Layout { along_y: step.along_y, strips: Vec::new(), rest: None });
        }
        let layout = layouts.last_mut().expect("a sheet begun");
        if matches!(step.begins, Begins::Sheet | Begins::Strip) {
            layout.strips.push(Strip { depth: 0, stacks: Vec::new(), tail: None });
        }
        let strip = layout.strips.last_mut().expect("a strip begun");
        if step.begins != Begins::Nothing {
            strip.stacks.push(Stack { width, piles: Vec::new(), under: None, beside: Vec::new() });
        }
        let stack = strip.stacks.last_mut().expect("a stack begun");
        stack.piles.push(Pile { kind: step.kind, turned: step.turned, count: 1 });
        let pile: Length = stack.piles.iter().map(|p| in_strip(&kinds[p.kind], p.turned, step.along_y).1 + k).sum();
        strip.depth = strip.depth.max(pile - k);
    }
    layouts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::{Choice, Opening, SheetItem, SheetStock, Split, check, pack};

    #[test]
    fn strips_of_stacks_fill_a_sheet() {
        // Two strips of 60 and 36 across 100, the kerf of 4 between them: 60 × 60 beside two
        // 36 × 28 piled, and 100 × 36. No waste but the kerfs.
        let instance = SheetInstance {
            stock: vec![SheetStock::format(100, 100)],
            kerf: 4,
            trim: 0,
            stages: Some(3),
            first_cuts: FirstCuts::AcrossWidth,
            keep: None,
            items: vec![
                SheetItem { length: 60, width: 60, copies: 1, rotate: false },
                SheetItem { length: 36, width: 28, copies: 2, rotate: false },
                SheetItem { length: 100, width: 36, copies: 1, rotate: false },
            ],
        };
        let plan = on_sheets(&instance, 1, 100_000).expect("one sheet holds them");
        assert_eq!(plan.sheets.len(), 1);
        assert_eq!(check(&instance, &plan), Ok(()));
    }

    #[test]
    fn the_waste_gathers_on_the_last_sheet() {
        // Six 50 × 50 pieces on 100 × 100 sheets, three on each: four fill one, two are left on
        // the other, half of it one offcut.
        let instance = SheetInstance {
            stock: vec![SheetStock::format(100, 100)],
            kerf: 0,
            trim: 0,
            stages: Some(3),
            first_cuts: FirstCuts::Any,
            keep: Some((0, 0)),
            items: vec![SheetItem { length: 50, width: 50, copies: 3, rotate: false }; 2],
        };
        let three = |item| {
            let open = Opening::only(&instance, 0);
            pack(&instance, &[item; 3], Choice::Area, Split::ShorterLeftover, &open).expect("a sheet").sheets.remove(0)
        };
        let spread = SheetPlan { sheets: vec![three(0), three(1)] };
        assert_eq!(check(&instance, &spread), Ok(()));
        let plan = gathered(&instance, &spread, 100_000).expect("the waste on one sheet");
        assert_eq!(check(&instance, &plan), Ok(()));
        assert_eq!(plan.sheets.len(), 2);
        assert!(instance.kept_value(&plan) > instance.kept_value(&spread));
        // Nothing less to take: no plan.
        assert_eq!(gathered(&instance, &plan, 100_000), None);
    }

    #[test]
    fn random_plans_are_valid() {
        let mut rng = Rng(13);
        let mut found = 0;
        for round in 0..200 {
            let (length, width, trim) = (rng.range(40, 100), rng.range(40, 100), rng.range(0, 3));
            let items = (0..rng.range(1, 8))
                .map(|_| SheetItem {
                    length: rng.range(1, length - 2 * trim),
                    width: rng.range(1, width - 2 * trim),
                    copies: rng.range(1, 3) as u32,
                    rotate: rng.range(0, 1) == 1,
                })
                .collect();
            let instance = SheetInstance {
                stock: vec![SheetStock::format(length, width)],
                kerf: rng.range(0, 4),
                trim,
                stages: [Some(2), Some(3), None][round % 3],
                first_cuts: [FirstCuts::Any, FirstCuts::AcrossLength, FirstCuts::AcrossWidth][round / 3 % 3],
                keep: None,
                items,
            };
            let sheets = instance.number_of_pieces();
            if let Some(plan) = on_sheets(&instance, sheets, 20_000) {
                assert_eq!(check(&instance, &plan), Ok(()));
                assert!(plan.sheets.len() as u64 <= sheets);
                found += 1;
            }
        }
        assert!(found > 100, "{found} plans found");
    }
}
