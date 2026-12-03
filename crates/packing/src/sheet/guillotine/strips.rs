//! A tree search over strips (after Fontan and Libralesso's PackingSolver): the pieces laid one
//! by one, sheet after sheet, each in the stack being piled, in a new stack of the strip, in a
//! new strip or on a new sheet (docs/model/packing.md#sheets).
//!
//! What is behind the front — the strips closed, the stacks closed, the pile — takes no more
//! pieces: its waste is known, and a node wasting more than the sheets aimed at can spare is
//! dropped. The denser the sheets, the fewer the nodes. An iterated beam: the nodes with as many
//! pieces laid compared by a guide, the best kept, the beam twice as wide each time, until a
//! solution or the budget's end.

use std::collections::HashSet;

use super::svc::{Kind, Layout, Pattern, Pile, Stack, Strip, in_strip, kinds, materialise};
use super::{FirstCuts, Guillotine};
use crate::hash::QuickHash;
use crate::rng::Rng;
use crate::{Cost, Length};
use crate::{Instance, Solution};

/// Takes sheets off `solution`, one at a time, while the search finds how within `budget` children
/// looked at each time, down to the cost `bound`. One format only.
pub(super) fn fewer_sheets(instance: &Instance<Guillotine>, solution: &mut Solution<Guillotine>, budget: u64, bound: Cost) {
    while instance.stock.len() == 1 && instance.cost(solution) > bound {
        match on_sheets(instance, solution.bins.len() as u64 - 1, budget) {
            Some(fewer) => *solution = fewer,
            None => break,
        }
    }
}

/// The instance's pieces on at most `sheets` sheets of its only format, if the search finds how
/// within `budget` children looked at.
fn on_sheets(instance: &Instance<Guillotine>, sheets: u64, budget: u64) -> Option<Solution<Guillotine>> {
    let kinds = kinds(instance);
    let (layouts, _) = search(instance, &kinds, sheets, None, &mut 0, budget)?;
    Some(solution_of(instance, &kinds, layouts))
}

fn solution_of(instance: &Instance<Guillotine>, kinds: &[Kind], layouts: Vec<Layout>) -> Solution<Guillotine> {
    let uses: Vec<(Pattern, u64)> =
        layouts.into_iter().map(|layout| (Pattern { stock: 0, layout, counts: vec![0; kinds.len()] }, 1)).collect();
    materialise(instance, kinds, &uses)
}

/// A solution of as many sheets as `solution` whose last one takes the least the search finds, the
/// rest of it one offcut from edge to edge: it looks for a last sheet taking less than `solution`'s
/// largest offcut leaves, then less again, within `budget` children looked at in all. One format
/// only.
pub(super) fn gathered(instance: &Instance<Guillotine>, solution: &Solution<Guillotine>, budget: u64) -> Option<Solution<Guillotine>> {
    if instance.stock.len() != 1 || solution.bins.is_empty() {
        return None;
    }
    let (inner, k) = (instance.inner(0), instance.spacing);
    let room = (inner.l + k) as i128 * (inner.w + k) as i128;
    let mut largest = 0i128;
    for sheet in &solution.bins {
        sheet.layout.offcuts(&mut |c| largest = largest.max(c.length as i128 * c.width as i128));
    }
    let kinds = kinds(instance);
    let mut limit = room - largest - 1;
    let mut spent = 0u64;
    let mut best = None;
    while let Some((layouts, taken)) = search(instance, &kinds, solution.bins.len() as u64, Some(limit), &mut spent, budget) {
        best = Some(layouts);
        limit = taken - 1;
    }
    best.map(|layouts| solution_of(instance, &kinds, layouts))
}

/// Where a node lays its next piece. All lengths have the spacing.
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

impl Front {
    /// The front once a piece of `kind`, `la` along the strip and `lc` across it, is laid.
    fn laid(&self, kind: usize, (la, lc): (Length, Length), begins: Begins, along_y: bool) -> Front {
        let f = *self;
        let mut front = match begins {
            Begins::Nothing => Front { pile: f.pile + lc, ..f },
            Begins::Stack => Front { stack: f.stack + f.width, width: la, pile: lc, ..f },
            Begins::Strip => Front { strip: f.strip + f.depth, depth: 0, stack: 0, width: la, pile: lc, ..f },
            Begins::Sheet => Front { sheets: f.sheets + 1, along_y, strip: 0, depth: 0, stack: 0, width: la, pile: lc, ..f },
        };
        front.depth = front.depth.max(front.pile);
        (front.last, front.last_width) = (kind, la);
        front
    }
}

/// No step: the root's parent.
const NONE: u32 = u32::MAX;

/// A place in a table, on 32 bits: the tables are many, and memory ends first.
fn place(n: usize) -> u32 {
    u32::try_from(n).expect("a table short of 2^32")
}

/// A piece laid, after its parent's.
#[derive(Clone, Copy)]
struct Step {
    /// The step before, or `NONE`.
    parent: u32,
    kind: u32,
    turned: bool,
    begins: Begins,
    along_y: bool,
}

/// A node; the pieces it has left, per kind, are in the beam's table, in its row.
struct Node {
    /// Its last step, `NONE` for the root.
    step: u32,
    front: Front,
    /// Of the pieces left, for the copies of a node.
    hash: u64,
    /// The area of the pieces laid.
    area: i128,
}

/// A node's child: its guide, then its place among the level's, and how it is laid. Its front
/// and its pieces left are worked out only if the beam looks at it: there are many more children
/// than nodes.
struct Child {
    guide: f64,
    rank: u32,
    /// Its parent's place in the beam.
    parent: u32,
    kind: u32,
    turned: bool,
    begins: Begins,
    along_y: bool,
}

/// Children by their guide, then in their order: what a stable sort by the guide gives.
fn by_guide(a: &Child, b: &Child) -> std::cmp::Ordering {
    a.guide.total_cmp(&b.guide).then(a.rank.cmp(&b.rank))
}

/// The layouts of at most `sheets` sheets, and the area the last one's strips take, while the
/// children looked at, added to `spent`, are fewer than `budget`. With a `limit` on that area,
/// the solution of the last beam whose last sheet takes the least; else its first by the guide.
fn search(
    instance: &Instance<Guillotine>,
    kinds: &[Kind],
    sheets: u64,
    limit: Option<i128>,
    spent: &mut u64,
    budget: u64,
) -> Option<(Vec<Layout>, i128)> {
    let k = instance.spacing;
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
    let ways: &[bool] = match instance.rules.first_cuts {
        FirstCuts::AcrossWidth => &[true],
        FirstCuts::AcrossLength => &[false],
        FirstCuts::Any => &[true, false],
    };
    let piles = instance.rules.stages.is_none_or(|n| n >= 3);
    // Each kind's ways of lying, with the spacing: turned, its lengths along and across the strip;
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
    // Reused from one level to the next: the children, the nodes seen, and the pieces the nodes
    // have left, a row per node.
    let mut children: Vec<Child> = Vec::new();
    let mut seen: HashSet<(u64, Front), QuickHash> = HashSet::default();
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
            let mut nodes = vec![Node { step: NONE, front, hash: 0, area: 0 }];
            let mut whole = true;
            for laid in 1..=pieces {
                children.clear();
                for (n, node) in nodes.iter().enumerate() {
                    let left = &left[n * count..(n + 1) * count];
                    let mut lay = |kind: usize, (turned, la, lc): (bool, Length, Length), begins: Begins, along_y: bool| {
                        *spent += 1;
                        let (along, across) = if along_y { (length, width) } else { (width, length) };
                        let front = node.front.laid(kind, (la, lc), begins, along_y);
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
                        let rank = place(children.len());
                        children.push(Child { guide, rank, parent: place(n), kind: place(kind), turned, begins, along_y });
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
                seen.clear();
                next_left.clear();
                let mut next: Vec<Node> = Vec::with_capacity(beam.min(children.len()));
                // Only the first are needed, a few more for the twins: sorted a part at a time.
                let mut sorted = 0;
                for at in 0..children.len() {
                    if next.len() == beam {
                        whole = false;
                        break;
                    }
                    if at == sorted {
                        let part = (2 * beam).min(children.len() - at);
                        let rest = &mut children[at..];
                        if part < rest.len() {
                            rest.select_nth_unstable_by(part, by_guide);
                        }
                        rest[..part].sort_unstable_by(by_guide);
                        sorted += part;
                    }
                    let &Child { parent, kind, turned, begins, along_y, .. } = &children[at];
                    let (p, kind) = (parent as usize, kind as usize);
                    let parent = &nodes[p];
                    let (la, lc) = in_strip(&kinds[kind], turned, along_y);
                    let front = parent.front.laid(kind, (la + k, lc + k), begins, along_y);
                    let hash = parent.hash.wrapping_add(keys[kind]);
                    if !seen.insert((hash, front)) {
                        continue;
                    }
                    let row = next_left.len();
                    next_left.extend_from_slice(&left[p * count..(p + 1) * count]);
                    next_left[row + kind] -= 1;
                    steps.push(Step { parent: parent.step, kind: place(kind), turned, begins, along_y });
                    next.push(Node { step: place(steps.len() - 1), front, hash, area: parent.area + areas[kind] });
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
            // Every node seen: no such solution of strips.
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
fn layouts(kinds: &[Kind], k: Length, steps: &[Step], mut last: u32) -> Vec<Layout> {
    let mut path = Vec::new();
    while last != NONE {
        let step = steps[last as usize];
        path.push(step);
        last = step.parent;
    }
    let mut layouts: Vec<Layout> = Vec::new();
    for step in path.into_iter().rev() {
        let kind = step.kind as usize;
        let width = in_strip(&kinds[kind], step.turned, step.along_y).0;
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
        stack.piles.push(Pile { kind, turned: step.turned, count: 1 });
        let pile: Length = stack.piles.iter().map(|p| in_strip(&kinds[p.kind], p.turned, step.along_y).1 + k).sum();
        strip.depth = strip.depth.max(pile - k);
    }
    layouts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::guillotine::{Choice, Opening, Split, check, pack};
    use crate::sheet::{RectItem, SheetStock};

    #[test]
    fn strips_of_stacks_fill_a_sheet() {
        // Two strips of 60 and 36 across 100, the spacing of 4 between them: 60 × 60 beside two
        // 36 × 28 piled, and 100 × 36. No waste but the spacings.
        let instance = Instance {
            stock: vec![SheetStock::format(100, 100)],
            spacing: 4,
            margin: 0,
            rules: Guillotine { stages: Some(3), first_cuts: FirstCuts::AcrossWidth, skip_first_stage: false, ..Guillotine::default() },
            keep: None,
            items: vec![
                RectItem { length: 60, width: 60, copies: 1, rotate: false },
                RectItem { length: 36, width: 28, copies: 2, rotate: false },
                RectItem { length: 100, width: 36, copies: 1, rotate: false },
            ],
        };
        let solution = on_sheets(&instance, 1, 100_000).expect("one sheet holds them");
        assert_eq!(solution.bins.len(), 1);
        assert_eq!(check(&instance, &solution), Ok(()));
    }

    #[test]
    fn the_waste_gathers_on_the_last_sheet() {
        // Six 50 × 50 pieces on 100 × 100 sheets, three on each: four fill one, two are left on
        // the other, half of it one offcut.
        let instance = Instance {
            stock: vec![SheetStock::format(100, 100)],
            spacing: 0,
            margin: 0,
            rules: Guillotine { stages: Some(3), first_cuts: FirstCuts::Any, skip_first_stage: false, ..Guillotine::default() },
            keep: Some((0, 0)),
            items: vec![RectItem { length: 50, width: 50, copies: 3, rotate: false }; 2],
        };
        let three = |item| {
            let open = Opening::only(&instance, 0);
            pack(&instance, &[item; 3], Choice::Area, Split::ShorterLeftover, &open).expect("a sheet").bins.remove(0)
        };
        let spread = Solution { bins: vec![three(0), three(1)] };
        assert_eq!(check(&instance, &spread), Ok(()));
        let solution = gathered(&instance, &spread, 100_000).expect("the waste on one sheet");
        assert_eq!(check(&instance, &solution), Ok(()));
        assert_eq!(solution.bins.len(), 2);
        assert!(instance.kept_value(&solution) > instance.kept_value(&spread));
        // Nothing less to take: no solution.
        assert_eq!(gathered(&instance, &solution, 100_000), None);
    }

    #[test]
    fn random_solutions_are_valid() {
        let mut rng = Rng(13);
        let mut found = 0;
        for round in 0..200 {
            let (length, width, margin) = (rng.range(40, 100), rng.range(40, 100), rng.range(0, 3));
            let items = (0..rng.range(1, 8))
                .map(|_| RectItem {
                    length: rng.range(1, length - 2 * margin),
                    width: rng.range(1, width - 2 * margin),
                    copies: rng.range(1, 3) as u32,
                    rotate: rng.range(0, 1) == 1,
                })
                .collect();
            let instance = Instance {
                stock: vec![SheetStock::format(length, width)],
                spacing: rng.range(0, 4),
                margin,
                rules: Guillotine {
                    stages: [Some(2), Some(3), None][round % 3],
                    first_cuts: [FirstCuts::Any, FirstCuts::AcrossLength, FirstCuts::AcrossWidth][round / 3 % 3],
                    skip_first_stage: false,
                    ..Guillotine::default()
                },
                keep: None,
                items,
            };
            let sheets = instance.number_of_pieces();
            if let Some(solution) = on_sheets(&instance, sheets, 20_000) {
                assert_eq!(check(&instance, &solution), Ok(()));
                assert!(solution.bins.len() as u64 <= sheets);
                found += 1;
            }
        }
        assert!(found > 100, "{found} solutions found");
    }
}
