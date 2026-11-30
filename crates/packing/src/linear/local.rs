//! Emptying bars by exchanges (after Levine and Ducatelle's local search): the pieces of the
//! least filled bars are set free, then each other bar takes some of them in exchange for
//! fewer, shorter ones of its own — up to two out, up to two in —, as long as it ends fuller.
//! What is freed shrinks at each exchange; when what is left fits on fewer bars than were
//! emptied, the plan has lost a bar (docs/model/packing.md#lengths).

use super::group::Bars;
use crate::Length;

/// How many of the least filled bars an attempt empties, at most.
const MOST_EMPTIED: usize = 3;

/// Empties bars of `bars` while it can, down to `target` at least, until `budget` units of work
/// are spent; returns the work spent.
pub(super) fn eliminate(bars: &mut Bars, lengths: &[Length], capacity: Length, target: u64, budget: u64) -> u64 {
    let mut spent = 0u64;
    'outer: while bars.len() as u64 > target && spent < budget {
        for emptied in 1..=MOST_EMPTIED.min(bars.len()) {
            let mut work = bars.clone();
            // The least filled bars, set free.
            work.sort_by_key(|bar| fill(bar, lengths));
            let mut free: Vec<usize> = work.drain(..emptied).flatten().collect();
            spent += descend(&mut work, &mut free, lengths, capacity, budget.saturating_sub(spent));
            let rest = first_fit_decreasing(&free, lengths, capacity);
            if rest.len() < emptied {
                work.extend(rest);
                *bars = work;
                continue 'outer;
            }
            if spent >= budget {
                break;
            }
        }
        break;
    }
    spent
}

fn fill(bar: &[usize], lengths: &[Length]) -> Length {
    bar.iter().map(|&g| lengths[g]).sum()
}

/// Exchanges between the bars and the free pieces while one makes a bar fuller — or, a few
/// times, leaves it as full but takes in a free piece longer than any it gives out: the free
/// pieces then get shorter, easier to place.
fn descend(bars: &mut Bars, free: &mut Vec<usize>, lengths: &[Length], capacity: Length, budget: u64) -> u64 {
    let mut spent = 0u64;
    let mut sideways = 0u32;
    loop {
        let mut improved = false;
        for bar in bars.iter_mut() {
            if free.is_empty() || spent >= budget {
                return spent;
            }
            let ins = subsets(free, lengths, true);
            let room = capacity - fill(bar, lengths);
            let outs = subsets(bar, lengths, false);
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
                let shorter = longest(inn, free, lengths) - longest(out, bar, lengths);
                let allowed = gain > 0 || (gain == 0 && shorter > 0 && sideways < SIDEWAYS);
                if allowed && best.as_ref().is_none_or(|b| (gain, shorter) > b.0) {
                    best = Some(((gain, shorter), out.clone(), inn.clone()));
                }
            }
            if let Some(((gain, _), out, inn)) = best {
                if gain == 0 {
                    sideways += 1;
                }
                apply(bar, free, &out, &inn);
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

/// The free pieces on as few new bars as first fit decreasing finds.
fn first_fit_decreasing(free: &[usize], lengths: &[Length], capacity: Length) -> Bars {
    let mut pieces = free.to_vec();
    pieces.sort_by_key(|&g| std::cmp::Reverse(lengths[g]));
    let mut bars: Bars = Vec::new();
    let mut fills: Vec<Length> = Vec::new();
    for g in pieces {
        match fills.iter().position(|&f| f + lengths[g] <= capacity) {
            Some(b) => {
                bars[b].push(g);
                fills[b] += lengths[g];
            }
            None => {
                bars.push(vec![g]);
                fills.push(lengths[g]);
            }
        }
    }
    bars
}
