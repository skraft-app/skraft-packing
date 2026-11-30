//! Emptying bars by exchanges (after Levine and Ducatelle's local search): the pieces of the
//! least filled bars are set free, then each other bar takes some of them in exchange for
//! fewer, shorter ones of its own — up to two out, up to two in —, as long as it ends fuller.
//! What is freed shrinks at each exchange; when what is left goes on new bars costing less than
//! those emptied, the plan is cheaper (docs/model/packing.md#lengths).

use super::group::Bars;
use super::stock::Stocks;
use crate::{Cost, Length};

/// How many of the least filled bars an attempt empties, at most.
const MOST_EMPTIED: usize = 3;

/// Empties bars of `bars` while the plan gets cheaper, down to `target` at least, until `budget`
/// units of work are spent; returns the work spent.
pub(super) fn eliminate(bars: &mut Bars, lengths: &[Length], stocks: &Stocks, target: Cost, budget: u64) -> u64 {
    let mut spent = 0u64;
    'outer: while stocks.total(bars) > target && spent < budget {
        for emptied in 1..=MOST_EMPTIED.min(bars.len()) {
            let mut work = bars.clone();
            // The least filled bars, for their length, set free.
            work.sort_by(|a, b| {
                let (fa, fb) = (a.fill(lengths) as i128, b.fill(lengths) as i128);
                (fa * stocks.capacity[b.stock] as i128).cmp(&(fb * stocks.capacity[a.stock] as i128))
            });
            let mut free: Vec<usize> = work.drain(..emptied).flat_map(|bar| bar.groups).collect();
            spent += descend(&mut work, &mut free, lengths, stocks, budget.saturating_sub(spent));
            let mut left = stocks.left(&work);
            if let Some(rest) = stocks.first_fit(&free, lengths, &mut left) {
                work.extend(rest);
                stocks.downsize(&mut work, lengths);
                if stocks.total(&work) < stocks.total(bars) {
                    *bars = work;
                    continue 'outer;
                }
            }
            if spent >= budget {
                break;
            }
        }
        break;
    }
    spent
}

/// Exchanges between the bars and the free pieces while one makes a bar fuller — or, a few
/// times, leaves it as full but takes in a free piece longer than any it gives out: the free
/// pieces then get shorter, easier to place.
fn descend(bars: &mut Bars, free: &mut Vec<usize>, lengths: &[Length], stocks: &Stocks, budget: u64) -> u64 {
    let mut spent = 0u64;
    let mut sideways = 0u32;
    loop {
        let mut improved = false;
        for bar in bars.iter_mut() {
            if free.is_empty() || spent >= budget {
                return spent;
            }
            let ins = subsets(free, lengths, true);
            let room = stocks.capacity[bar.stock] - bar.fill(lengths);
            let outs = subsets(&bar.groups, lengths, false);
            spent += (ins.len() + outs.len()) as u64;
            // The exchange that fills the bar most: for each set taken out, the fullest set put
            // in that still fits; on a tie, the one shortening the free pieces most.
            let mut best: Option<((Length, Length), Subset, Subset)> = None;
            for out in &outs {
                let most = out.length + room;
                let k = ins.partition_point(|s| s.length <= most);
                if k == 0 {
                    continue;
                }
                let inn = &ins[k - 1];
                let gain = inn.length - out.length;
                let shorter = longest(inn, free, lengths) - longest(out, &bar.groups, lengths);
                let allowed = gain > 0 || (gain == 0 && shorter > 0 && sideways < SIDEWAYS);
                if allowed && best.as_ref().is_none_or(|b| (gain, shorter) > b.0) {
                    best = Some(((gain, shorter), out.clone(), inn.clone()));
                }
            }
            if let Some(((gain, _), out, inn)) = best {
                if gain == 0 {
                    sideways += 1;
                }
                apply(&mut bar.groups, free, &out, &inn);
                improved = true;
            }
        }
        if !improved || free.is_empty() {
            return spent;
        }
    }
}

/// How many exchanges leaving a bar as full one descent may make: they do not shrink what is
/// free, so they could go round in circles.
const SIDEWAYS: u32 = 200;

/// The longest piece of a subset.
fn longest(subset: &Subset, pieces: &[usize], lengths: &[Length]) -> Length {
    subset.positions[..subset.count].iter().map(|&p| lengths[pieces[p]]).max().unwrap_or(0)
}

/// Up to two pieces of a bar or of the free ones, by their positions; the empty set too when
/// `nonempty` is false. Sorted by length, one subset per length.
#[derive(Clone)]
struct Subset {
    length: Length,
    positions: [usize; 2],
    count: usize,
}

fn subsets(pieces: &[usize], lengths: &[Length], nonempty: bool) -> Vec<Subset> {
    let mut all = Vec::new();
    if !nonempty {
        all.push(Subset { length: 0, positions: [0; 2], count: 0 });
    }
    for i in 0..pieces.len() {
        all.push(Subset { length: lengths[pieces[i]], positions: [i, 0], count: 1 });
        for j in i + 1..pieces.len() {
            all.push(Subset { length: lengths[pieces[i]] + lengths[pieces[j]], positions: [i, j], count: 2 });
        }
    }
    // One per length: the one with fewer pieces.
    all.sort_by_key(|s| (s.length, s.count));
    all.dedup_by_key(|s| s.length);
    all
}

/// Swaps `out` (positions in `bar`) and `inn` (positions in `free`).
fn apply(bar: &mut Vec<usize>, free: &mut Vec<usize>, out: &Subset, inn: &Subset) {
    let taken_out: Vec<usize> = out.positions[..out.count].iter().map(|&p| bar[p]).collect();
    let taken_in: Vec<usize> = inn.positions[..inn.count].iter().map(|&p| free[p]).collect();
    remove_positions(bar, &out.positions[..out.count]);
    remove_positions(free, &inn.positions[..inn.count]);
    bar.extend(taken_in);
    free.extend(taken_out);
}

fn remove_positions(pieces: &mut Vec<usize>, positions: &[usize]) {
    let mut positions = positions.to_vec();
    positions.sort_unstable_by(|a, b| b.cmp(a));
    for p in positions {
        pieces.swap_remove(p);
    }
}

/// Moves and swaps of one piece between two bars while they raise the value of the offcuts
/// kept: the waste gathers on fewer bars, in longer offcuts. A bar left empty is dropped, the
/// plan then cheaper. Stops when no move helps or `budget` units of work are spent; returns the
/// work spent.
pub(super) fn concentrate(bars: &mut Bars, lengths: &[Length], stocks: &Stocks, budget: u64) -> u64 {
    let mut spent = 0u64;
    loop {
        let mut improved = false;
        'pairs: for a in 0..bars.len() {
            for b in (0..bars.len()).filter(|&b| b != a) {
                let before = stocks.kept(&[bars[a].clone(), bars[b].clone()], lengths);
                let room_b = stocks.capacity[bars[b].stock] - bars[b].fill(lengths);
                let room_a = stocks.capacity[bars[a].stock] - bars[a].fill(lengths);
                for i in 0..bars[a].groups.len() {
                    let g = bars[a].groups[i];
                    spent += 1;
                    // The piece from a to b.
                    if lengths[g] <= room_b {
                        let (mut na, mut nb) = (bars[a].clone(), bars[b].clone());
                        na.groups.swap_remove(i);
                        nb.groups.push(g);
                        if na.groups.is_empty() || stocks.kept(&[na.clone(), nb.clone()], lengths) > before {
                            bars[b] = nb;
                            if na.groups.is_empty() {
                                bars.remove(a);
                            } else {
                                bars[a] = na;
                            }
                            improved = true;
                            break 'pairs;
                        }
                    }
                    // The piece for one of b's.
                    for j in 0..bars[b].groups.len() {
                        let h = bars[b].groups[j];
                        spent += 1;
                        let d = lengths[h] - lengths[g];
                        if d == 0 || d > room_a || -d > room_b {
                            continue;
                        }
                        let (mut na, mut nb) = (bars[a].clone(), bars[b].clone());
                        na.groups[i] = h;
                        nb.groups[j] = g;
                        if stocks.kept(&[na.clone(), nb.clone()], lengths) > before {
                            bars[a] = na;
                            bars[b] = nb;
                            improved = true;
                            break 'pairs;
                        }
                    }
                }
            }
            if spent >= budget {
                return spent;
            }
        }
        if !improved || spent >= budget {
            return spent;
        }
    }
}
