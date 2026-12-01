//! An adaptive choice among a search's moves (after Ropke and Pisinger's adaptive large
//! neighbourhood search): each drawn by its weight, scored by what its attempts gave — a new best
//! plan, a better current one, one accepted —, and every `segment` attempts each weight moves
//! towards its mean score by `reaction` (docs/model/packing.md#sheets).

use crate::rng::Rng;

/// The scores of an attempt: a new best plan, a better current one, one accepted.
pub(crate) const BEST: f64 = 33.0;
pub(crate) const BETTER: f64 = 9.0;
pub(crate) const ACCEPTED: f64 = 3.0;

pub(crate) struct Roulette {
    weights: Vec<f64>,
    scores: Vec<f64>,
    uses: Vec<u32>,
    segment: u32,
    reaction: f64,
    /// Attempts since the weights last moved.
    since: u32,
    /// Drawn by weight (else uniformly, every move alike).
    adaptive: bool,
    /// The moves that may be drawn.
    allowed: Vec<bool>,
}

impl Roulette {
    pub fn new(moves: usize, adaptive: bool, segment: u32, reaction: f64) -> Roulette {
        Roulette {
            weights: vec![1.0; moves],
            scores: vec![0.0; moves],
            uses: vec![0; moves],
            segment: segment.max(1),
            reaction,
            since: 0,
            adaptive,
            allowed: vec![true; moves],
        }
    }

    /// Only the moves whose bit is set in `mask` drawn (the first if none is).
    pub fn only(mut self, mask: u32) -> Roulette {
        self.allowed = (0..self.weights.len()).map(|i| mask & (1 << i) != 0).collect();
        if !self.allowed.contains(&true) {
            self.allowed[0] = true;
        }
        self
    }

    /// A move, by its weight.
    pub fn pick(&self, rng: &mut Rng) -> usize {
        let weight = |i: usize| {
            if !self.allowed[i] {
                0.0
            } else if self.adaptive {
                self.weights[i]
            } else {
                1.0
            }
        };
        let total: f64 = (0..self.weights.len()).map(weight).sum();
        let mut left = rng.unit() * total;
        for i in 0..self.weights.len() {
            left -= weight(i);
            if left <= 0.0 && self.allowed[i] {
                return i;
            }
        }
        (0..self.weights.len()).rev().find(|&i| self.allowed[i]).expect("a move allowed")
    }

    /// What move `i` gave in an attempt.
    pub fn score(&mut self, i: usize, score: f64) {
        self.scores[i] += score;
        self.uses[i] += 1;
    }

    /// One attempt more: at the end of a segment, the weights move towards the moves' mean
    /// scores, a move unused keeping its weight; none falls to nothing.
    pub fn tick(&mut self) {
        self.since += 1;
        if self.since < self.segment {
            return;
        }
        self.since = 0;
        for i in 0..self.weights.len() {
            if self.uses[i] > 0 {
                let mean = self.scores[i] / f64::from(self.uses[i]);
                self.weights[i] = ((1.0 - self.reaction) * self.weights[i] + self.reaction * mean).max(0.05);
            }
            self.scores[i] = 0.0;
            self.uses[i] = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_that_pays_is_drawn_more() {
        let mut rng = Rng(7);
        let mut roulette = Roulette::new(2, true, 10, 0.5);
        for _ in 0..200 {
            let i = roulette.pick(&mut rng);
            roulette.score(i, if i == 1 { BEST } else { 0.0 });
            roulette.tick();
        }
        let ones = (0..1000).filter(|_| roulette.pick(&mut rng) == 1).count();
        assert!(ones > 900, "the paying move drawn {ones} times in 1000");
    }
}
