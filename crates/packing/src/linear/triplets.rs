//! Triplets filling bars exactly: when a solution at the lower bound must fill every bar to the
//! unit, three pieces each, a depth-first search builds it one bar at a time — the exact cover
//! of the pieces by triplets (docs/model/packing.md#lengths).
//!
//! Each bar takes the piece with the fewest pairs completing it, so that a piece no pair
//! completes any more ends the branch at once; its pairs are tried the one with the rarest
//! piece first, a little shaken. A descent that goes on too long restarts, shaken otherwise.

use super::group::{Bar, Bars, Group};
use super::stock::Stocks;
use crate::Length;
use crate::rng::Rng;

/// How much the order of a piece's pairs is shaken, against one completion more or less (16).
const SHAKE: i64 = 16;

/// The bars of a solution of triplets that fills each exactly, if the pieces call for one and the
/// search finds it within `budget` groups looked at, restarting every `nodes` nodes; `None`
/// otherwise — which proves nothing.
pub(super) fn perfect(groups: &[Group], stocks: &Stocks, budget: u64, nodes: u32, seed: u64) -> Option<Bars> {
    let (&[capacity], &[None]) = (stocks.capacity.as_slice(), stocks.copies.as_slice()) else { return None };
    let pieces: u64 = groups.iter().map(|g| g.demand).sum();
    let total: i128 = groups.iter().map(|g| g.length as i128 * g.demand as i128).sum();
    if pieces == 0 || !pieces.is_multiple_of(3) || total != capacity as i128 * (pieces / 3) as i128 {
        return None;
    }
    let mut rng = Rng(seed | 1);
    let mut spent = 0u64;
    while spent < budget {
        let mut search = Search {
            capacity,
            lengths: groups.iter().map(|g| g.length).collect(),
            left: groups.iter().map(|g| g.demand).collect(),
            bars: Vec::new(),
            nodes,
            budget: budget - spent,
            work: 0,
        };
        match search.dfs(pieces / 3, &mut rng) {
            Outcome::Found => return Some(search.bars.iter().map(|&t| Bar { stock: 0, groups: t.to_vec() }).collect()),
            // The whole tree seen: no solution of triplets, whatever the order.
            Outcome::None => return None,
            Outcome::CutOff => spent += search.work.max(1),
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Found,
    None,
    CutOff,
}

struct Search {
    capacity: Length,
    /// Per group, longest first.
    lengths: Vec<Length>,
    left: Vec<u64>,
    bars: Vec<[usize; 3]>,
    /// Nodes left before a restart.
    nodes: u32,
    budget: u64,
    work: u64,
}

impl Search {
    fn dfs(&mut self, bars: u64, rng: &mut Rng) -> Outcome {
        if bars == 0 {
            return Outcome::Found;
        }
        if self.nodes == 0 || self.work >= self.budget {
            return Outcome::CutOff;
        }
        self.nodes -= 1;
        // How many pairs complete each piece; the fewest, then the longest piece.
        let mut counts = vec![0u64; self.lengths.len()];
        let mut chosen: Option<usize> = None;
        for g in 0..self.lengths.len() {
            if self.left[g] > 0 {
                self.pairs(g, |_, _| counts[g] += 1);
                if counts[g] == 0 {
                    return Outcome::None;
                }
                if chosen.is_none_or(|c| counts[g] < counts[c]) {
                    chosen = Some(g);
                }
            }
        }
        let Some(g) = chosen else { return Outcome::None };
        let mut pairs = Vec::new();
        self.pairs(g, |b, c| pairs.push((b, c)));
        pairs.sort_by_cached_key(|&(b, c)| counts[b].min(counts[c]) * 16 + rng.range(0, SHAKE - 1) as u64);
        for (b, c) in pairs {
            for k in [g, b, c] {
                self.left[k] -= 1;
            }
            self.bars.push([g, b, c]);
            let outcome = self.dfs(bars - 1, rng);
            if outcome != Outcome::None {
                return outcome;
            }
            self.bars.pop();
            for k in [g, b, c] {
                self.left[k] += 1;
            }
        }
        Outcome::None
    }

    /// The pairs of pieces left that fill a bar exactly with one of `g`, each once.
    fn pairs(&mut self, g: usize, mut found: impl FnMut(usize, usize)) {
        let need = self.capacity - self.lengths[g];
        self.left[g] -= 1;
        self.work += self.lengths.len() as u64;
        // `b` from the longest, `c` from the shortest.
        let (mut b, mut end) = (0, self.lengths.len());
        while b < end {
            let c = end - 1;
            let sum = self.lengths[b] + self.lengths[c];
            if sum > need {
                b += 1;
            } else if sum < need {
                end -= 1;
            } else {
                if self.left[b] > 0 && self.left[c] > 0 && (b != c || self.left[b] > 1) {
                    found(b, c);
                }
                b += 1;
                end -= 1;
            }
        }
        self.left[g] += 1;
    }
}
