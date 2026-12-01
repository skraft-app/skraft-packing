//! Sequential value correction over sheets: the bars' method (`linear/svc.rs`) with sheet
//! patterns, for cut lists where the copies count — few kinds of pieces, many of each
//! (docs/model/packing.md#sheets).
//!
//! A pattern is one sheet cut into strips across it (stage 1), each strip into stacks
//! (stage 2), each stack a pile of pieces of one kind topped up with narrower ones (stage 3;
//! one piece in two stages), a piece narrower than its stack freed from its waste by a recut. Each strip is filled by a bounded knapsack of stacks; the strips
//! are chosen one at a time, the one giving the most value per depth, or at once by a knapsack
//! over the depths, whichever pattern is worth more. A pattern is used as many times as the
//! demand and the stock allow, its wastes filled again in unlimited stages; the values are
//! corrected from pass to pass as for bars.

use super::{Content, Cut, FirstCuts, Sheet, SheetInstance, SheetPlan, SheetSettings};
use crate::power::Powers;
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

/// A stack: piles of pieces one past the other across the strip, each pile `count` pieces of
/// a kind; a piece narrower than the stack is freed from its waste by a recut.
#[derive(Clone)]
struct Stack {
    /// Along the strip.
    width: Length,
    piles: Vec<Pile>,
    /// What fills the waste past its piles, in unlimited stages.
    under: Option<Box<Layout>>,
    /// What fills the waste beside each piece narrower than the stack, in their order, in
    /// unlimited stages.
    beside: Vec<Option<Box<Layout>>>,
}

#[derive(Clone)]
struct Pile {
    kind: usize,
    turned: bool,
    count: u64,
}

#[derive(Clone)]
struct Strip {
    /// Across the strip.
    depth: Length,
    stacks: Vec<Stack>,
    /// What fills the waste past its stacks, in unlimited stages.
    tail: Option<Box<Layout>>,
}

/// Strips across a rectangle.
#[derive(Clone)]
struct Layout {
    /// The strips lie one past the other along `y` (cut across the width), else along `x`.
    along_y: bool,
    strips: Vec<Strip>,
    /// What fills the waste past its strips, in unlimited stages.
    rest: Option<Box<Layout>>,
}

#[derive(Clone)]
struct Pattern {
    stock: usize,
    layout: Layout,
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

    let mut powers = Powers::new(settings.svc_passes, crate::power::SHEET_TOP);
    for pass in 0..settings.svc_passes {
        if spent >= settings.svc_budget {
            break;
        }
        let power = powers.of(pass, &mut rng);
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
            let Some((_, mut pattern)) = chosen else { break };
            refill(instance, &kinds, &values, &mut pattern, &left_demand, &mut spent);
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
            powers.best(power);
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
    ///
    /// The stacks worth trying: per kind, its best pile; with piles, per width, the most
    /// valuable mix of the pieces no wider (a knapsack across the strip). A knapsack along the
    /// strip chooses among them; a kind two stacks share is then cut down to what is left.
    fn strip(&self, h: Length, left: &[u64], spent: &mut u64) -> Option<(Strip, Vec<u64>, f64)> {
        let (kinds, kerf) = (self.kinds, self.kerf);
        let mut stacks: Vec<Stack> = Vec::new();
        for j in (0..kinds.len()).filter(|&j| left[j] > 0) {
            let best = kinds[j]
                .orientations()
                .filter_map(|o| {
                    let (a, c) = in_strip(&kinds[j], o, self.along_y);
                    (a <= self.length && c <= h).then(|| {
                        let count = if self.piles { ((h + kerf) / (c + kerf)) as u64 } else { 1 }.min(left[j]);
                        (
                            count as f64 * self.values[j] / (a + kerf) as f64,
                            Stack { width: a, piles: vec![Pile { kind: j, turned: o, count }], under: None, beside: Vec::new() },
                        )
                    })
                })
                .max_by(|x, y| x.0.total_cmp(&y.0));
            stacks.extend(best.map(|(_, s)| s));
        }
        if self.piles {
            let topped: Vec<Stack> = stacks.iter().filter_map(|s| self.topped(s, h, left, spent)).collect();
            stacks.extend(topped);
        }
        let value_of = |s: &Stack| s.piles.iter().map(|p| p.count as f64 * self.values[p.kind]).sum::<f64>();
        let lengths: Vec<Length> = stacks.iter().map(|s| s.width + kerf).collect();
        let stack_values: Vec<f64> = stacks.iter().map(value_of).collect();
        let most: Vec<u64> = stacks.iter().map(|s| s.piles.iter().map(|p| left[p.kind] / p.count).min().unwrap_or(0)).collect();
        let (counts, value, nodes) = knapsack::solve(&lengths, &stack_values, &most, self.length + kerf, 20_000);
        *spent += u64::from(nodes);
        if value <= 0.0 {
            return None;
        }
        // The densest first, each cut down to the pieces left.
        let mut order: Vec<usize> = (0..stacks.len()).filter(|&s| counts[s] > 0).collect();
        order.sort_by(|&a, &b| (stack_values[b] / lengths[b] as f64).total_cmp(&(stack_values[a] / lengths[a] as f64)));
        let mut rest = left.to_vec();
        let mut chosen: Vec<Stack> = Vec::new();
        for s in order {
            for _ in 0..counts[s] {
                let mut stack = stacks[s].clone();
                for pile in &mut stack.piles {
                    pile.count = pile.count.min(rest[pile.kind]);
                    rest[pile.kind] -= pile.count;
                }
                stack.piles.retain(|p| p.count > 0);
                if let Some(width) = stack.piles.iter().map(|p| in_strip(&kinds[p.kind], p.turned, self.along_y).0).max() {
                    stack.width = width;
                    chosen.push(stack);
                }
            }
        }
        if chosen.is_empty() {
            return None;
        }
        let deep = chosen
            .iter()
            .map(|s| {
                s.piles.iter().map(|p| p.count as Length * (in_strip(&kinds[p.kind], p.turned, self.along_y).1 + kerf)).sum::<Length>()
                    - kerf
            })
            .max()
            .unwrap_or(h);
        let taken: Vec<u64> = left.iter().zip(&rest).map(|(&l, &r)| l - r).collect();
        let value = taken.iter().zip(self.values).map(|(&n, &v)| n as f64 * v).sum();
        Some((Strip { depth: deep, stacks: chosen, tail: None }, taken, value))
    }

    /// A one-kind stack topped up, in the depth its pile leaves, with the most valuable mix of
    /// the pieces no wider, each kind in its orientation taking the least depth; `None` when
    /// nothing fits.
    fn topped(&self, stack: &Stack, h: Length, left: &[u64], spent: &mut u64) -> Option<Stack> {
        let (kinds, kerf) = (self.kinds, self.kerf);
        let pile = &stack.piles[0];
        let used = pile.count as Length * (in_strip(&kinds[pile.kind], pile.turned, self.along_y).1 + kerf);
        let room = h + kerf - used;
        let fits: Vec<(usize, bool, Length)> = (0..kinds.len())
            .filter(|&j| j != pile.kind && left[j] > 0)
            .filter_map(|j| {
                kinds[j]
                    .orientations()
                    .map(|o| (o, in_strip(&kinds[j], o, self.along_y)))
                    .filter(|&(_, (a, c))| a <= stack.width && c + kerf <= room)
                    .min_by_key(|&(_, (_, c))| c)
                    .map(|(o, (_, c))| (j, o, c))
            })
            .collect();
        if fits.is_empty() {
            return None;
        }
        let lengths: Vec<Length> = fits.iter().map(|f| f.2 + kerf).collect();
        let values: Vec<f64> = fits.iter().map(|f| self.values[f.0]).collect();
        let most: Vec<u64> = fits.iter().map(|f| left[f.0]).collect();
        let (counts, _, nodes) = knapsack::solve(&lengths, &values, &most, room, 2_000);
        *spent += u64::from(nodes);
        let mut topped = stack.clone();
        topped.piles.extend(fits.iter().zip(&counts).filter(|&(_, &n)| n > 0).map(|(&(kind, turned, _), &count)| Pile {
            kind,
            turned,
            count,
        }));
        (topped.piles.len() >= 2).then_some(topped)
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
            if strips.is_empty() {
                return None;
            }
            let layout = Layout { along_y, strips, rest: None };
            let counts = demand.iter().zip(&left).map(|(&d, &l)| d - l).collect();
            Some(Pattern { stock: t, layout, counts })
        })
        .max_by(|a, b| value(a).total_cmp(&value(b)))
}

/// In unlimited stages, the wastes of the pattern chosen filled again from the pieces `demand`
/// leaves (only the chosen one: filling every candidate would take most of the budget).
fn refill(instance: &SheetInstance, kinds: &[Kind], values: &[f64], pattern: &mut Pattern, demand: &[u64], spent: &mut u64) {
    if instance.stages.is_some() {
        return;
    }
    let inner = instance.inner(pattern.stock);
    let mut left: Vec<u64> = demand.iter().zip(&pattern.counts).map(|(&d, &n)| d - n).collect();
    let before = left.clone();
    Filler { kinds, values, kerf: instance.kerf }.refill(&mut pattern.layout, (inner.l, inner.w), &mut left, REFILLS, spent);
    for (n, (b, l)) in pattern.counts.iter_mut().zip(before.iter().zip(&left)) {
        *n += b - l;
    }
}

/// How deep the wastes are filled again within one another.
const REFILLS: u32 = 2;

/// Fills a pattern's wastes again, in unlimited stages: each a rectangle of its own, laid in
/// strips either way.
struct Filler<'a> {
    kinds: &'a [Kind],
    values: &'a [f64],
    kerf: Length,
}

impl Filler<'_> {
    /// The most valuable strips across a rectangle of `size` (along `x`, along `y`) from the
    /// pieces `left`, either way, their wastes filled again `levels - 1` deep; `None` if no piece
    /// fits.
    fn layout(&self, size: (Length, Length), left: &mut [u64], levels: u32, spent: &mut u64) -> Option<Box<Layout>> {
        let fits = (0..self.kinds.len()).any(|j| {
            left[j] > 0
                && self.kinds[j].orientations().any(|o| {
                    let (l, w) = self.kinds[j].size(o);
                    l <= size.0 && w <= size.1
                })
        });
        if !fits {
            return None;
        }
        let value = |taken: &[u64]| taken.iter().zip(self.values).map(|(&n, &v)| n as f64 * v).sum::<f64>();
        let mut best: Option<(f64, Layout, Vec<u64>)> = None;
        for along_y in [true, false] {
            let (length, depth) = if along_y { size } else { (size.1, size.0) };
            let frame = Frame { kinds: self.kinds, values: self.values, along_y, length, kerf: self.kerf, piles: true };
            let mut rest = left.to_vec();
            let mut room = depth + self.kerf;
            let mut strips = Vec::new();
            frame.fill(&mut strips, &mut rest, &mut room, spent);
            if strips.is_empty() {
                continue;
            }
            let mut layout = Layout { along_y, strips, rest: None };
            if levels > 1 {
                self.refill(&mut layout, size, &mut rest, levels - 1, spent);
            }
            let taken: Vec<u64> = left.iter().zip(&rest).map(|(&l, &r)| l - r).collect();
            let v = value(&taken);
            if best.as_ref().is_none_or(|b| v > b.0) {
                best = Some((v, layout, rest));
            }
        }
        let (_, layout, rest) = best?;
        left.copy_from_slice(&rest);
        Some(Box::new(layout))
    }

    /// Fills the wastes of `layout`, across a rectangle of `size`: under each stack's piles, past
    /// each strip's stacks, past the strips.
    fn refill(&self, layout: &mut Layout, size: (Length, Length), left: &mut [u64], levels: u32, spent: &mut u64) {
        let kerf = self.kerf;
        let along_y = layout.along_y;
        let (length, depth) = if along_y { size } else { (size.1, size.0) };
        // A rectangle's size from the strips' frame (along, across) to the sheet's.
        let sheet = |a: Length, c: Length| if along_y { (a, c) } else { (c, a) };
        let mut b = 0;
        for strip in &mut layout.strips {
            let mut a = 0;
            for stack in &mut strip.stacks {
                let used: Length =
                    stack.piles.iter().map(|p| p.count as Length * (in_strip(&self.kinds[p.kind], p.turned, along_y).1 + kerf)).sum();
                if used < strip.depth {
                    stack.under = self.layout(sheet(stack.width, strip.depth - used), left, levels, spent);
                }
                let mut beside = Vec::new();
                for pile in &stack.piles {
                    let (la, lc) = in_strip(&self.kinds[pile.kind], pile.turned, along_y);
                    for _ in 0..pile.count {
                        if la + kerf < stack.width {
                            beside.push(self.layout(sheet(stack.width - la - kerf, lc), left, levels, spent));
                        }
                    }
                }
                stack.beside = beside;
                a += stack.width + kerf;
            }
            if a < length {
                strip.tail = self.layout(sheet(length - a, strip.depth), left, levels, spent);
            }
            b += strip.depth + kerf;
        }
        if b < depth {
            layout.rest = self.layout(sheet(length, depth - b), left, levels, spent);
        }
    }
}

/// The pieces `items` on one sheet of stock `t` by the most valuable pattern of them, if it holds
/// them all: strips, stacks and piles, whose cuts the pieces share (sheet/polish.rs).
pub(super) fn lay_out(instance: &SheetInstance, t: usize, items: &[usize]) -> Option<Cut> {
    let kinds = kinds(instance);
    let kind_of = |item: usize| kinds.iter().position(|k| k.items.contains(&item)).expect("a kind per item");
    let mut queues: Vec<Vec<usize>> = vec![Vec::new(); kinds.len()];
    for &item in items {
        queues[kind_of(item)].push(item);
    }
    let demand: Vec<u64> = queues.iter().map(|q| q.len() as u64).collect();
    let values: Vec<f64> = kinds.iter().map(Kind::area).collect();
    let mut spent = 0;
    let mut pattern = pattern(instance, t, &kinds, &values, &demand, &mut spent)?;
    refill(instance, &kinds, &values, &mut pattern, &demand, &mut spent);
    if pattern.counts != demand {
        return None;
    }
    let inner = instance.inner(t);
    Some(build(&kinds, instance.kerf, &pattern.layout, (inner.x, inner.y), (inner.l, inner.w), &mut |k| {
        queues[k].pop().expect("a piece of the kind")
    }))
}

/// The pieces `items` on one sheet of stock `t` by shelves, if they all fit: strips across the
/// sheet as deep as their deepest piece, each cut into stacks, a stack piling pieces no wider —
/// as wide first — so that they share its cuts (docs/model/packing.md#sheets). Of both ways the
/// first cuts may run and two orders, the layout with the fewest cuts.
pub(super) fn shelves(instance: &SheetInstance, t: usize, items: &[usize]) -> Vec<Cut> {
    // A kind per item of the sheet: its pieces are interchangeable.
    let mut ids: Vec<usize> = items.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let kinds: Vec<Kind> = ids
        .iter()
        .map(|&i| {
            let it = &instance.items[i];
            Kind { length: it.length, width: it.width, rotate: it.rotate, items: Vec::new() }
        })
        .collect();
    let pieces: Vec<usize> = items.iter().map(|i| ids.binary_search(i).expect("its kind")).collect();
    let inner = instance.inner(t);
    let ways: &[bool] = match instance.first_cuts {
        FirstCuts::AcrossWidth => &[true],
        FirstCuts::AcrossLength => &[false],
        FirstCuts::Any => &[true, false],
    };
    let piles = instance.stages.is_none_or(|n| n >= 3);
    let mut found: Vec<Cut> = Vec::new();
    for &along_y in ways {
        let (length, depth) = if along_y { (inner.l, inner.w) } else { (inner.w, inner.l) };
        for variant in 0..16 {
            let (by_area, standing, deep, tight) = (variant & 1 == 1, variant & 2 == 2, variant & 4 == 4, variant & 8 == 8);
            if deep && !piles {
                continue;
            }
            let Some(layout) =
                shelve(&kinds, &pieces, along_y, length, depth, instance.kerf, piles, Shelving { by_area, standing, deep, tight })
            else {
                continue;
            };
            let cut = build(&kinds, instance.kerf, &layout, (inner.x, inner.y), (inner.l, inner.w), &mut |k| ids[k]);
            if !found.contains(&cut) {
                found.push(cut);
            }
        }
    }
    found
}

/// How a shelving lays its pieces: the largest first rather than the deepest, standing as deep
/// as they may rather than lying, strips as deep as a pile of the pieces alike.
#[derive(Clone, Copy)]
struct Shelving {
    by_area: bool,
    standing: bool,
    deep: bool,
    /// Each piece where it leaves the least, rather than in the first place it fits.
    tight: bool,
}

/// The shelves of `pieces` (their kinds), the strips along `length` one past the other within
/// `depth`; `None` if one does not fit. The deepest pieces first (or the largest, `by_area`),
/// each lying as shallow as it may: piled in a stack as wide, else in a wider one, else in a new
/// stack of a strip, else in a new strip as deep as it.
#[allow(clippy::too_many_arguments)]
fn shelve(
    kinds: &[Kind],
    pieces: &[usize],
    along_y: bool,
    length: Length,
    depth: Length,
    kerf: Length,
    piles: bool,
    Shelving { by_area, standing, deep, tight }: Shelving,
) -> Option<Layout> {
    // Each piece lying as shallow as it may (or standing as deep), as long as it fits.
    let mut laid: Vec<(usize, bool, Length, Length)> = Vec::with_capacity(pieces.len());
    for &k in pieces {
        let (turned, (a, c)) = kinds[k]
            .orientations()
            .map(|o| (o, in_strip(&kinds[k], o, along_y)))
            .filter(|&(_, (a, c))| a <= length && c <= depth)
            .min_by_key(|&(_, (a, c))| if standing { (-c, a) } else { (c, -a) })?;
        laid.push((k, turned, a, c));
    }
    if by_area {
        laid.sort_by_key(|&(k, _, a, c)| (std::cmp::Reverse(a as i128 * c as i128), k));
    } else {
        laid.sort_by_key(|&(k, _, a, c)| (std::cmp::Reverse(c), std::cmp::Reverse(a), k));
    }
    // Each strip with the length its stacks take, each stack with the depth its piles take.
    let mut strips: Vec<(Strip, Length, Vec<Length>)> = Vec::new();
    let mut room = depth + kerf;
    for (n, &(k, turned, a, c)) in laid.iter().enumerate() {
        // Piled: in a stack as wide, else the narrowest wider one.
        let pile = if piles {
            strips
                .iter()
                .enumerate()
                .flat_map(|(s, (strip, _, used))| {
                    strip.stacks.iter().enumerate().filter_map(move |(i, stack)| {
                        (a <= stack.width && used[i] + kerf + c <= strip.depth).then_some((
                            stack.width - a,
                            if tight { strip.depth - used[i] - kerf - c } else { 0 },
                            s,
                            i,
                        ))
                    })
                })
                .min()
        } else {
            None
        };
        if let Some((_, _, s, i)) = pile {
            let (strip, _, used) = &mut strips[s];
            let stack = &mut strip.stacks[i];
            match stack.piles.last_mut() {
                Some(p) if p.kind == k && p.turned == turned => p.count += 1,
                _ => stack.piles.push(Pile { kind: k, turned, count: 1 }),
            }
            used[i] += kerf + c;
            continue;
        }
        // A new stack in the first strip with the length and the depth for it (`tight`: the
        // strip it leaves the least depth over, then the least length).
        let stack = Stack { width: a, piles: vec![Pile { kind: k, turned, count: 1 }], under: None, beside: Vec::new() };
        let fitting = strips.iter_mut().filter(|(strip, taken, _)| c <= strip.depth && *taken + kerf + a <= length);
        let chosen =
            if tight { fitting.min_by_key(|(strip, taken, _)| (strip.depth - c, length - *taken)) } else { fitting.into_iter().next() };
        if let Some((strip, taken, used)) = chosen {
            strip.stacks.push(stack);
            *taken += kerf + a;
            used.push(c);
            continue;
        }
        // A new strip as deep as the piece; or, `deep`, as deep as the pieces left as wide take
        // piled, spread over as many stacks as the strip holds.
        if c + kerf > room {
            return None;
        }
        let mut strip_depth = c;
        if deep {
            let piled: Length = laid[n..].iter().filter(|p| p.2 == a).map(|p| p.3 + kerf).sum();
            let per_row = ((length + kerf) / (a + kerf)).max(1);
            strip_depth = ((piled + per_row - 1) / per_row - kerf).clamp(c, room - kerf);
        }
        room -= strip_depth + kerf;
        strips.push((Strip { depth: strip_depth, stacks: vec![stack], tail: None }, a, vec![c]));
    }
    Some(Layout { along_y, strips: strips.into_iter().map(|(strip, _, _)| strip).collect(), rest: None })
}

/// The sheets of the patterns used, each kind's pieces handed out item by item.
fn materialise(instance: &SheetInstance, kinds: &[Kind], uses: &[(Pattern, u64)]) -> SheetPlan {
    let mut next = vec![0usize; kinds.len()];
    let mut sheets = Vec::new();
    for (pattern, times) in uses {
        for _ in 0..*times {
            let inner = instance.inner(pattern.stock);
            let cut = build(kinds, instance.kerf, &pattern.layout, (inner.x, inner.y), (inner.l, inner.w), &mut |kind| {
                let item = kinds[kind].items[next[kind]];
                next[kind] += 1;
                item
            });
            sheets.push(Sheet { stock: pattern.stock, cut });
        }
    }
    SheetPlan { sheets }
}

/// A layout's cut tree across the rectangle at `origin` of `size`: strips, stacks, pieces, an
/// offcut past each series of cuts, unless a layout fills it.
fn build(
    kinds: &[Kind],
    kerf: Length,
    layout: &Layout,
    origin: (Length, Length),
    size: (Length, Length),
    item: &mut dyn FnMut(usize) -> usize,
) -> Cut {
    let along_y = layout.along_y;
    let (length, depth) = if along_y { size } else { (size.1, size.0) };
    // A rectangle's origin and size from the strips' frame (along, across) to the sheet's.
    let at = |a: Length, b: Length| if along_y { (origin.0 + a, origin.1 + b) } else { (origin.0 + b, origin.1 + a) };
    let sized = |da: Length, db: Length| if along_y { (da, db) } else { (db, da) };
    let rect = |a: Length, b: Length, da: Length, db: Length, content: Content| {
        let ((x, y), (l, w)) = (at(a, b), sized(da, db));
        Cut { x, y, length: l, width: w, content }
    };
    // A waste, or the layout filling it.
    let waste = |a: Length, b: Length, da: Length, db: Length, fill: &Option<Box<Layout>>, item: &mut dyn FnMut(usize) -> usize| match fill
    {
        Some(fill) => build(kinds, kerf, fill, at(a, b), sized(da, db), item),
        None => rect(a, b, da, db, Content::Offcut),
    };
    // Parts one past the other along the strips' direction are split along `x` when the strips
    // lie along `y`.
    let along_strip = along_y;
    let across_strip = !along_y;
    let mut strips = Vec::new();
    let mut b = 0;
    for strip in &layout.strips {
        let mut stacks = Vec::new();
        let mut a = 0;
        for stack in &strip.stacks {
            let pa = stack.width;
            let single = match stack.piles.as_slice() {
                [pile] if pile.count == 1 => Some(pile),
                _ => None,
            };
            let content = match single {
                Some(pile) if in_strip(&kinds[pile.kind], pile.turned, along_y) == (pa, strip.depth) => {
                    Content::Piece { item: item(pile.kind), turned: pile.turned }
                }
                _ => {
                    let mut parts = Vec::new();
                    let mut c = b;
                    let mut beside = stack.beside.iter();
                    for pile in &stack.piles {
                        let (la, lc) = in_strip(&kinds[pile.kind], pile.turned, along_y);
                        for _ in 0..pile.count {
                            let piece = rect(a, c, la, lc, Content::Piece { item: item(pile.kind), turned: pile.turned });
                            // Narrower than the stack: a recut frees it from its waste.
                            parts.push(if la < pa {
                                let mut recut = vec![piece];
                                if la + kerf < pa {
                                    let fill = beside.next().unwrap_or(&None);
                                    recut.push(waste(a + la + kerf, c, pa - la - kerf, lc, fill, item));
                                }
                                rect(a, c, pa, lc, Content::Split { along_x: along_strip, parts: recut })
                            } else {
                                piece
                            });
                            c += lc + kerf;
                        }
                    }
                    if c < b + strip.depth {
                        parts.push(waste(a, c, pa, b + strip.depth - c, &stack.under, item));
                    }
                    Content::Split { along_x: across_strip, parts }
                }
            };
            stacks.push(rect(a, b, pa, strip.depth, content));
            a += pa + kerf;
        }
        if a < length {
            stacks.push(waste(a, b, length - a, strip.depth, &strip.tail, item));
        }
        strips.push(rect(0, b, length, strip.depth, Content::Split { along_x: along_strip, parts: stacks }));
        b += strip.depth + kerf;
    }
    if b < depth {
        strips.push(waste(0, b, length, depth - b, &layout.rest, item));
    }
    rect(0, 0, length, depth, Content::Split { along_x: across_strip, parts: strips })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::{SheetItem, SheetStock, check};

    #[test]
    fn a_pile_is_topped_up_with_narrower_pieces() {
        // An 11 × 10 sheet, three stages, the strips along the length: a 5 × 10 piece takes the
        // whole depth; beside it, a 5 × 6 piece leaves 3 (with the kerf), which a 4 × 3 piece
        // takes, freed by a recut. Without the top-up, the 4 × 3 piece needs a strip of its own.
        let instance = SheetInstance {
            stock: vec![SheetStock::format(11, 10)],
            kerf: 1,
            trim: 0,
            stages: Some(3),
            first_cuts: FirstCuts::AcrossWidth,
            keep: None,
            items: [(5, 6), (4, 3), (5, 10)].map(|(length, width)| SheetItem { length, width, copies: 1, rotate: false }).to_vec(),
        };
        let kinds = kinds(&instance);
        let values: Vec<f64> = kinds.iter().map(Kind::area).collect();
        let mut spent = 0;
        let pattern = pattern(&instance, 0, &kinds, &values, &[1, 1, 1], &mut spent).expect("a pattern");
        assert_eq!(pattern.counts, vec![1, 1, 1]);
        assert_eq!(pattern.layout.strips.len(), 1);
        assert_eq!(pattern.layout.strips[0].stacks.len(), 2);
        let plan = materialise(&instance, &kinds, &[(pattern, 1)]);
        assert_eq!(check(&instance, &plan), Ok(()));
    }

    #[test]
    fn a_waste_is_filled_again_in_unlimited_stages() {
        // A 9 × 7 sheet filled exactly, the strips along the length: a 3 × 7 piece takes the whole
        // depth, so one strip; beside it a 6 × 4 piece leaves a 6 × 3 waste, which two 3 × 3
        // pieces fill side by side. A pile takes only one of them.
        let instance = SheetInstance {
            stock: vec![SheetStock::format(9, 7)],
            kerf: 0,
            trim: 0,
            stages: None,
            first_cuts: FirstCuts::AcrossWidth,
            keep: None,
            items: [(6, 4, 1), (3, 7, 1), (3, 3, 2)]
                .map(|(length, width, copies)| SheetItem { length, width, copies, rotate: false })
                .to_vec(),
        };
        let kinds = kinds(&instance);
        let values: Vec<f64> = kinds.iter().map(Kind::area).collect();
        let mut spent = 0;
        let mut pattern = pattern(&instance, 0, &kinds, &values, &[1, 1, 2], &mut spent).expect("a pattern");
        refill(&instance, &kinds, &values, &mut pattern, &[1, 1, 2], &mut spent);
        assert_eq!(pattern.counts, vec![1, 1, 2]);
        let plan = materialise(&instance, &kinds, &[(pattern, 1)]);
        assert_eq!(check(&instance, &plan), Ok(()));
    }

    #[test]
    fn shelves_pile_pieces_alike_to_share_cuts() {
        // Ten 477 × 378 pieces on a 2520 × 1850 sheet, trimmed by 15, a kerf of 5: one strip
        // two pieces deep, five stacks of two — OpenCutList's plan, 11 cuts (two strips of five
        // side by side would take 12).
        let instance = SheetInstance {
            stock: vec![SheetStock::format(2520, 1850)],
            kerf: 5,
            trim: 15,
            stages: Some(3),
            first_cuts: FirstCuts::Any,
            keep: None,
            items: vec![SheetItem { length: 477, width: 378, copies: 10, rotate: true }],
        };
        let cut = shelves(&instance, 0, &[0; 10]).into_iter().min_by_key(|c| c.cuts().len()).expect("they fit");
        assert_eq!(check(&instance, &SheetPlan { sheets: vec![Sheet { stock: 0, cut: cut.clone() }] }), Ok(()));
        let cuts = cut.cuts();
        let by_stage = |n: u32| cuts.iter().filter(|c| c.stage == n).count();
        assert_eq!((by_stage(1), by_stage(2), by_stage(3)), (1, 5, 5));
    }
}

#[cfg(test)]
mod probe_dense {
    use super::*;
    use crate::sheet::{SheetItem, SheetStock};

    #[test]
    fn probe_dense_sheet() {
        let kinds = [
            (1500, 1500, 20),
            (2000, 1200, 20),
            (2644, 1200, 2),
            (2682, 1200, 2),
            (2743, 1200, 2),
            (2808, 1200, 2),
            (2871, 1200, 14),
            (2936, 1200, 2),
            (3009, 1200, 2),
            (3098, 1200, 2),
            (3198, 1200, 2),
            (3860, 1500, 10),
        ];
        let instance = SheetInstance {
            stock: vec![SheetStock::format(25000, 12500)],
            kerf: 50,
            trim: 150,
            stages: Some(3),
            first_cuts: FirstCuts::Any,
            keep: Some((0, 0)),
            items: kinds.iter().map(|&(length, width, copies)| SheetItem { length, width, copies, rotate: true }).collect(),
        };
        let items: Vec<usize> = (0..kinds.len()).flat_map(|i| std::iter::repeat_n(i, kinds[i].2 as usize)).collect();
        let area: i64 = kinds.iter().map(|k| k.0 * k.1 * k.2 as i64).sum();
        eprintln!("fill {:.3}", area as f64 / (24700.0 * 12200.0));
        eprintln!("shelves: {:?}", shelves(&instance, 0, &items).iter().map(|c| c.cuts().len()).collect::<Vec<_>>());
        eprintln!("patterns: {:?}", lay_out(&instance, 0, &items).map(|c| c.cuts().len()));
        let plan = crate::sheet::solve(&instance).unwrap();
        let cuts = plan.sheets[0].cut.cuts();
        eprintln!(
            "solve: sheets {} cuts {} by stage {:?}",
            plan.sheets.len(),
            cuts.len(),
            (1..=4).map(|s| cuts.iter().filter(|c| c.stage == s).count()).collect::<Vec<_>>()
        );
    }
}
