//! The bounded knapsack the pattern searches solve: as many of each item as allowed, within a
//! capacity, the most value. Depth-first search with the fractional bound, the items by value per
//! length, cut off after so many nodes, the best found kept (docs/model/packing.md).

use crate::Length;

/// The most valuable choice: how many of each item (in the order given), its value, and the
/// nodes visited. Items with no copy allowed or no room are left out.
pub(crate) fn solve(lengths: &[Length], values: &[f64], most: &[u64], capacity: Length, limit: u32) -> (Vec<u64>, f64, u32) {
    let mut order: Vec<usize> = (0..lengths.len()).filter(|&i| most[i] > 0 && lengths[i] <= capacity && values[i] > 0.0).collect();
    order.sort_by(|&a, &b| {
        let ra = values[a] / lengths[a] as f64;
        let rb = values[b] / lengths[b] as f64;
        rb.total_cmp(&ra).then(lengths[b].cmp(&lengths[a])).then(a.cmp(&b))
    });
    let mut search = Search {
        lengths: order.iter().map(|&i| lengths[i]).collect(),
        values: order.iter().map(|&i| values[i]).collect(),
        most: order.iter().map(|&i| most[i]).collect(),
        current: vec![0; order.len()],
        best: vec![0; order.len()],
        best_value: 0.0,
        nodes: 0,
        limit,
    };
    if !order.is_empty() {
        search.dfs(0, capacity, 0.0);
    }
    let mut counts = vec![0; lengths.len()];
    for (k, &i) in order.iter().enumerate() {
        counts[i] = search.best[k];
    }
    (counts, search.best_value, search.nodes)
}

struct Search {
    lengths: Vec<Length>,
    values: Vec<f64>,
    most: Vec<u64>,
    current: Vec<u64>,
    best: Vec<u64>,
    best_value: f64,
    nodes: u32,
    limit: u32,
}

impl Search {
    fn dfs(&mut self, i: usize, room: Length, value: f64) {
        self.nodes += 1;
        if value > self.best_value {
            self.best_value = value;
            self.best.copy_from_slice(&self.current);
        }
        if i == self.lengths.len() || self.nodes > self.limit || value + self.bound(i, room) <= self.best_value * (1.0 + 1e-12) {
            return;
        }
        let most = self.most[i].min((room / self.lengths[i]) as u64);
        for n in (0..=most).rev() {
            self.current[i] = n;
            self.dfs(i + 1, room - n as Length * self.lengths[i], value + n as f64 * self.values[i]);
            if self.nodes > self.limit {
                break;
            }
        }
        self.current[i] = 0;
    }

    /// What the rest could add at most: the items from `i` taken by value per length, the last
    /// one in part.
    fn bound(&self, i: usize, mut room: Length) -> f64 {
        let mut value = 0.0;
        for j in i..self.lengths.len() {
            let n = self.most[j].min((room / self.lengths[j]) as u64);
            value += n as f64 * self.values[j];
            room -= n as Length * self.lengths[j];
            if n < self.most[j] {
                return value + room as f64 * self.values[j] / self.lengths[j] as f64;
            }
        }
        value
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_most_valuable_fill() {
        // Capacity 10: 7 + 3 (value 9 + 3) beats 4 + 3 + 3 (11), 2 × 4 (10) and 3 × 3 (9).
        let (counts, value, _) = super::solve(&[4, 7, 3], &[5.0, 9.0, 3.0], &[2, 1, 3], 10, 1_000);
        assert_eq!(counts, vec![0, 1, 1]);
        assert_eq!(value, 12.0);
    }
}
