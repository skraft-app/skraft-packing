//! Sequential value correction over sheets: the bars' method (`linear/svc.rs`) with sheet
//! patterns, for cut lists where the copies count — few kinds of pieces, many of each
//! (docs/model/packing.md#sheets).
//!
//! A pattern is one sheet cut into strips across it (stage 1), each strip into stacks
//! (stage 2), each stack a pile of pieces of one kind (stage 3; one piece in two stages, freed
//! from its waste by a recut). Each strip is filled by a bounded knapsack of stacks; the strips
//! are chosen one at a time, the one giving the most value per depth, or at once by a knapsack
//! over the depths, whichever pattern is worth more. A pattern is used as many times as the
//! demand and the stock allow; the values are corrected from pass to pass as for bars.

use super::{Content, Cut, FirstCuts, Sheet, SheetInstance, SheetPlan, SheetSettings};
use crate::rng::Rng;
use crate::{Cost, Length, knapsack};

/// Pieces of one size and grain: interchangeable.
struct Kind {
    length: Length,
    width: Length,
    rotate: bool,
    items: Vec<usize>,
}

impl Kind {
    fn area(&self) -> f64 {
        self.length as f64 * self.width as f64
    }

    /// Its sizes along `x` and `y`, turned or not.
    fn size(&self, turned: bool) -> (Length, Length) {
        if turned { (self.width, self.length) } else { (self.length, self.width) }
    }

    fn orientations(&self) -> impl Iterator<Item = bool> {
        let turn = self.rotate && self.length != self.width;
        [false, true].into_iter().filter(move |&turned| !turned || turn)
    }
}

fn kinds(instance: &SheetInstance) -> Vec<Kind> {
    let mut kinds: Vec<Kind> = Vec::new();
    for (i, item) in instance.items.iter().enumerate().filter(|(_, item)| item.copies > 0) {
        let same = kinds.iter().position(|k| (k.length, k.width, k.rotate) == (item.length, item.width, item.rotate));
        let k = same.unwrap_or_else(|| {
            kinds.push(Kind { length: item.length, width: item.width, rotate: item.rotate, items: Vec::new() });
            kinds.len() - 1
        });
        kinds[k].items.extend(std::iter::repeat_n(i, item.copies as usize));
    }
    kinds
}

/// Whether the method is worth it: the copies count, two pieces a kind on average.
pub(super) fn worth_it(instance: &SheetInstance) -> bool {
    instance.number_of_pieces() >= 2 * kinds(instance).len() as u64
}

/// A stack: `count` pieces of a kind, one past the other across the strip.
#[derive(Clone)]
struct Stack {
    kind: usize,
    turned: bool,
    count: u64,
}

#[derive(Clone)]
struct Strip {
    /// Across the strip.
    depth: Length,
    stacks: Vec<Stack>,
}

#[derive(Clone)]
struct Pattern {
    stock: usize,
    /// The strips lie one past the other along `y` (the first cuts across the width), else
    /// along `x`.
    along_y: bool,
    strips: Vec<Strip>,
    /// Pieces of each kind.
    counts: Vec<u64>,
}

/// The best plan of at most `svc_passes` passes — the cheapest, then the one keeping most —, or
/// `None` if none beats `best`. Stops at `bound` when there is nothing to keep, or once the
/// knapsacks have visited `svc_budget` nodes.
pub(super) fn sequential_value_correction(
    instance: &SheetInstance,
    settings: &SheetSettings,
    bound: Cost,
    best: &SheetPlan,
) -> Option<SheetPlan> {
    let kinds = kinds(instance);
    let demand: Vec<u64> = kinds.iter().map(|k| k.items.len() as u64).collect();
    let types = instance.stock.len();
    let area = |t: usize| instance.inner(t).l as f64 * instance.inner(t).w as f64;
    let paid_rate = (0..types)
        .filter(|&t| instance.stock[t].cost() > 0)
        .map(|t| instance.stock[t].cost() as f64 / area(t))
        .fold(f64::INFINITY, f64::min);
    let paid_rate = if paid_rate.is_finite() { paid_rate } else { 1.0 };
    let charged = |t: usize| if instance.stock[t].cost() > 0 { instance.stock[t].cost() as f64 } else { area(t) * paid_rate };
    let k = instance.kerf as i128;
    let grown: Vec<i128> = kinds.iter().map(|kind| (kind.length as i128 + k) * (kind.width as i128 + k)).collect();

    let mut rng = Rng(settings.seed | 1);
    let mut values: Vec<f64> = kinds.iter().map(Kind::area).collect();
    let mut best_cost = instance.cost(best);
    let mut best_kept = instance.kept_value(best);
    let mut best_plan: Option<SheetPlan> = None;
    let mut spent = 0u64;

    for _ in 0..settings.svc_passes {
        if spent >= settings.svc_budget {
            break;
        }
        let power = 1.0 + 0.15 * rng.unit();
        let mut weights: Vec<f64> = demand.iter().map(|&d| d as f64).collect();
        let mut left_demand = demand.clone();
        let mut left_stock = instance.copies();
        let mut cost: Cost = 0;
        let mut uses: Vec<(Pattern, u64)> = Vec::new();
        while left_demand.iter().any(|&d| d > 0) {
            let left_area: i128 = (0..kinds.len()).map(|j| grown[j] * left_demand[j] as i128).sum();
            if cost + super::fractional(instance, left_area, &left_stock) > best_cost {
                break;
            }
            // Each stock's pattern; the best for its cost, a free one first.
            let mut chosen: Option<((bool, f64), Pattern)> = None;
            for t in (0..types).filter(|&t| left_stock[t].is_none_or(|n| n > 0)) {
                let Some(pattern) = pattern(instance, t, &kinds, &values, &left_demand, &mut spent) else { continue };
                let value: f64 = pattern.counts.iter().zip(&values).map(|(&n, &v)| n as f64 * v).sum();
                let cost_t = instance.stock[t].cost();
                let key = if cost_t == 0 { (true, value) } else { (false, value / cost_t as f64) };
                if chosen.as_ref().is_none_or(|c| (key.0 & !c.0.0) || (key.0 == c.0.0 && key.1 > c.0.1)) {
                    chosen = Some((key, pattern));
                }
            }
            let Some((_, pattern)) = chosen else { break };
            let t = pattern.stock;
            let times = (0..kinds.len())
                .filter(|&j| pattern.counts[j] > 0)
                .map(|j| left_demand[j] / pattern.counts[j])
                .min()
                .unwrap_or(0)
                .min(left_stock[t].unwrap_or(u64::MAX));
            debug_assert!(times > 0, "a pattern takes pieces left");
            // Charge the sheet to the pattern's pieces, by area^power.
            let share: f64 = (0..kinds.len()).map(|j| kinds[j].area().powf(power) * pattern.counts[j] as f64).sum();
            for j in (0..kinds.len()).filter(|&j| pattern.counts[j] > 0) {
                let charge = kinds[j].area().powf(power) * charged(t) / share;
                let w = (pattern.counts[j] * times) as f64;
                values[j] = (weights[j] * values[j] + w * charge) / (weights[j] + w);
                weights[j] += w;
                left_demand[j] -= pattern.counts[j] * times;
            }
            if let Some(n) = &mut left_stock[t] {
                *n -= times;
            }
            cost += instance.stock[t].cost() * times as Cost;
            uses.push((pattern, times));
        }
        if left_demand.iter().any(|&d| d > 0) {
            continue;
        }
        let plan = materialise(instance, &kinds, &uses);
        let kept = instance.kept_value(&plan);
        if cost < best_cost || (cost == best_cost && kept > best_kept) {
            (best_cost, best_kept) = (cost, kept);
            best_plan = Some(plan);
            if best_cost <= bound && instance.keep.is_none() {
                break;
            }
        }
    }
    best_plan
}

/// The most valuable pattern on a sheet of stock `t`, the first stage's cuts either way when
/// both are allowed.
fn pattern(instance: &SheetInstance, t: usize, kinds: &[Kind], values: &[f64], demand: &[u64], spent: &mut u64) -> Option<Pattern> {
    let ways: &[bool] = match instance.first_cuts {
        FirstCuts::AcrossWidth => &[true],
        FirstCuts::AcrossLength => &[false],
        FirstCuts::Any => &[true, false],
    };
    let value = |p: &Pattern| p.counts.iter().zip(values).map(|(&n, &v)| n as f64 * v).sum::<f64>();
    ways.iter()
        .filter_map(|&along_y| pattern_way(instance, t, along_y, kinds, values, demand, spent))
        .max_by(|a, b| value(a).total_cmp(&value(b)))
}

/// A kind's sizes in a strip's frame: along it, across it.
fn in_strip(kind: &Kind, turned: bool, along_y: bool) -> (Length, Length) {
    let (l, w) = kind.size(turned);
    if along_y { (l, w) } else { (w, l) }
}

/// The frame a pattern's strips are laid in, and what fills them.
struct Frame<'a> {
    kinds: &'a [Kind],
    values: &'a [f64],
    along_y: bool,
    /// Along a strip.
    length: Length,
    kerf: Length,
    /// Whether a stack may pile pieces (three stages or more).
    piles: bool,
}

impl Frame<'_> {
    /// The strips' depths worth trying: the sizes across of the pieces `left`, within `room`.
    fn depths(&self, left: &[u64], room: Length) -> Vec<Length> {
        let mut depths: Vec<Length> = (0..self.kinds.len())
            .filter(|&j| left[j] > 0)
            .flat_map(|j| self.kinds[j].orientations().map(move |o| in_strip(&self.kinds[j], o, self.along_y)))
            .filter(|&(a, c)| a <= self.length && c + self.kerf <= room)
            .map(|(_, c)| c)
            .collect();
        depths.sort_unstable();
        depths.dedup();
        depths
    }

    /// The most valuable strip at most `h` deep from the pieces `left`, brought down to its
    /// deepest stack: the strip, the pieces it takes of each kind, its value.
    fn strip(&self, h: Length, left: &[u64], spent: &mut u64) -> Option<(Strip, Vec<u64>, f64)> {
        let (kinds, kerf) = (self.kinds, self.kerf);
        // Per kind, its best stack in a strip this deep.
        let stacks: Vec<Option<Stack>> = (0..kinds.len())
            .map(|j| {
                (left[j] > 0)
                    .then(|| {
                        kinds[j]
                            .orientations()
                            .filter_map(|o| {
                                let (a, c) = in_strip(&kinds[j], o, self.along_y);
                                (a <= self.length && c <= h).then(|| {
                                    let count = if self.piles { ((h + kerf) / (c + kerf)) as u64 } else { 1 }.min(left[j]);
                                    (count as f64 * self.values[j] / (a + kerf) as f64, Stack { kind: j, turned: o, count })
                                })
                            })
                            .max_by(|x, y| x.0.total_cmp(&y.0))
                            .map(|(_, s)| s)
                    })
                    .flatten()
            })
            .collect();
        let lengths: Vec<Length> =
            stacks.iter().map(|s| s.as_ref().map_or(1, |s| in_strip(&kinds[s.kind], s.turned, self.along_y).0 + kerf)).collect();
        let stack_values: Vec<f64> = stacks.iter().map(|s| s.as_ref().map_or(0.0, |s| s.count as f64 * self.values[s.kind])).collect();
        let most: Vec<u64> = stacks.iter().map(|s| s.as_ref().map_or(0, |s| left[s.kind] / s.count)).collect();
        let (counts, value, nodes) = knapsack::solve(&lengths, &stack_values, &most, self.length + kerf, 20_000);
        *spent += u64::from(nodes);
        if value <= 0.0 {
            return None;
        }
        let chosen: Vec<Stack> = stacks
            .iter()
            .zip(&counts)
            .filter_map(|(s, &n)| s.as_ref().map(|s| std::iter::repeat_n(s.clone(), n as usize)))
            .flatten()
            .collect();
        let deep = chosen
            .iter()
            .map(|s| {
                let c = in_strip(&kinds[s.kind], s.turned, self.along_y).1;
                s.count as Length * (c + kerf) - kerf
            })
            .max()
            .unwrap_or(h);
        let mut taken = vec![0u64; kinds.len()];
        for s in &chosen {
            taken[s.kind] += s.count;
        }
        Some((Strip { depth: deep, stacks: chosen }, taken, value))
    }

    /// Strips added one at a time into `room`, the one giving the most value per depth first.
    fn fill(&self, strips: &mut Vec<Strip>, left: &mut [u64], room: &mut Length, spent: &mut u64) {
        loop {
            let mut best: Option<(f64, Strip, Vec<u64>)> = None;
            for h in self.depths(left, *room) {
                let Some((strip, taken, value)) = self.strip(h, left, spent) else { continue };
                let density = value / (strip.depth + self.kerf) as f64;
                if best.as_ref().is_none_or(|b| density > b.0) {
                    best = Some((density, strip, taken));
                }
            }
            let Some((_, strip, taken)) = best else { break };
            for (l, n) in left.iter_mut().zip(&taken) {
                *l -= n;
            }
            *room -= strip.depth + self.kerf;
            strips.push(strip);
        }
    }

    /// The strips chosen at once: a knapsack over the best strip of each depth, each as many
    /// times as its pieces allow, then laid the densest first, each filled again from the
    /// pieces still left; the room left filled one strip at a time.
    fn at_once(&self, strips: &mut Vec<Strip>, left: &mut [u64], room: &mut Length, spent: &mut u64) {
        let candidates: Vec<(Strip, Vec<u64>, f64)> =
            self.depths(left, *room).into_iter().filter_map(|h| self.strip(h, left, spent)).collect();
        let lengths: Vec<Length> = candidates.iter().map(|c| c.0.depth + self.kerf).collect();
        let values: Vec<f64> = candidates.iter().map(|c| c.2).collect();
        let most: Vec<u64> =
            candidates.iter().map(|c| (0..left.len()).filter(|&j| c.1[j] > 0).map(|j| left[j] / c.1[j]).min().unwrap_or(0)).collect();
        let (counts, _, nodes) = knapsack::solve(&lengths, &values, &most, *room, 20_000);
        *spent += u64::from(nodes);
        let mut chosen: Vec<usize> = (0..candidates.len()).filter(|&c| counts[c] > 0).collect();
        chosen.sort_by(|&a, &b| (values[b] / lengths[b] as f64).total_cmp(&(values[a] / lengths[a] as f64)));
        for c in chosen {
            for _ in 0..counts[c] {
                let h = candidates[c].0.depth;
                if h + self.kerf > *room {
                    break;
                }
                let Some((strip, taken, _)) = self.strip(h, left, spent) else { break };
                for (l, n) in left.iter_mut().zip(&taken) {
                    *l -= n;
                }
                *room -= strip.depth + self.kerf;
                strips.push(strip);
            }
        }
        self.fill(strips, left, room, spent);
    }
}

/// The most valuable of the two ways of choosing the strips: one at a time, or at once.
#[allow(clippy::too_many_arguments)]
fn pattern_way(
    instance: &SheetInstance,
    t: usize,
    along_y: bool,
    kinds: &[Kind],
    values: &[f64],
    demand: &[u64],
    spent: &mut u64,
) -> Option<Pattern> {
    let inner = instance.inner(t);
    let kerf = instance.kerf;
    let (length, depth) = if along_y { (inner.l, inner.w) } else { (inner.w, inner.l) };
    let frame = Frame { kinds, values, along_y, length, kerf, piles: instance.stages.is_none_or(|n| n >= 3) };
    let value = |p: &Pattern| p.counts.iter().zip(values).map(|(&n, &v)| n as f64 * v).sum::<f64>();
    [false, true]
        .into_iter()
        .filter_map(|at_once| {
            let mut left = demand.to_vec();
            let mut room = depth + kerf;
            let mut strips = Vec::new();
            if at_once {
                frame.at_once(&mut strips, &mut left, &mut room, spent);
            } else {
                frame.fill(&mut strips, &mut left, &mut room, spent);
            }
            (!strips.is_empty()).then(|| {
                let counts = demand.iter().zip(&left).map(|(&d, &l)| d - l).collect();
                Pattern { stock: t, along_y, strips, counts }
            })
        })
        .max_by(|a, b| value(a).total_cmp(&value(b)))
}

/// The sheets of the patterns used, each kind's pieces handed out item by item.
fn materialise(instance: &SheetInstance, kinds: &[Kind], uses: &[(Pattern, u64)]) -> SheetPlan {
    let mut next = vec![0usize; kinds.len()];
    let mut sheets = Vec::new();
    for (pattern, times) in uses {
        for _ in 0..*times {
            let cut = build(instance, kinds, pattern, &mut |kind| {
                let item = kinds[kind].items[next[kind]];
                next[kind] += 1;
                item
            });
            sheets.push(Sheet { stock: pattern.stock, cut });
        }
    }
    SheetPlan { sheets }
}

/// A pattern's cut tree: strips, stacks, pieces, an offcut past each series of cuts.
fn build(instance: &SheetInstance, kinds: &[Kind], pattern: &Pattern, item: &mut impl FnMut(usize) -> usize) -> Cut {
    let inner = instance.inner(pattern.stock);
    let kerf = instance.kerf;
    let along_y = pattern.along_y;
    let (length, depth) = if along_y { (inner.l, inner.w) } else { (inner.w, inner.l) };
    // A rectangle from the strip's frame (along, across) to the sheet's.
    let rect = |a: Length, b: Length, da: Length, db: Length, content: Content| {
        if along_y {
            Cut { x: inner.x + a, y: inner.y + b, length: da, width: db, content }
        } else {
            Cut { x: inner.x + b, y: inner.y + a, length: db, width: da, content }
        }
    };
    // Parts one past the other along the strips' direction are split along `x` when the strips
    // lie along `y`.
    let along_strip = along_y;
    let across_strip = !along_y;
    let mut strips = Vec::new();
    let mut b = 0;
    for strip in &pattern.strips {
        let mut stacks = Vec::new();
        let mut a = 0;
        for stack in &strip.stacks {
            let (pa, pc) = in_strip(&kinds[stack.kind], stack.turned, along_y);
            let piece = |c: Length| rect(a, c, pa, pc, Content::Piece { item: 0, turned: stack.turned });
            let content = if stack.count == 1 && pc == strip.depth {
                Content::Piece { item: item(stack.kind), turned: stack.turned }
            } else {
                let mut parts = Vec::new();
                let mut c = b;
                for _ in 0..stack.count {
                    let mut p = piece(c);
                    p.content = Content::Piece { item: item(stack.kind), turned: stack.turned };
                    parts.push(p);
                    c += pc + kerf;
                }
                if c < b + strip.depth {
                    parts.push(rect(a, c, pa, b + strip.depth - c, Content::Offcut));
                }
                Content::Split { along_x: across_strip, parts }
            };
            stacks.push(rect(a, b, pa, strip.depth, content));
            a += pa + kerf;
        }
        if a < length {
            stacks.push(rect(a, b, length - a, strip.depth, Content::Offcut));
        }
        strips.push(rect(0, b, length, strip.depth, Content::Split { along_x: along_strip, parts: stacks }));
        b += strip.depth + kerf;
    }
    if b < depth {
        strips.push(rect(0, b, length, depth - b, Content::Offcut));
    }
    rect(0, 0, length, depth, Content::Split { along_x: across_strip, parts: strips })
}
