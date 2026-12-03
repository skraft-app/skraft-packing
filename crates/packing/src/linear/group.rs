//! Pieces of one length are one group: the searches work on groups, the solution hands each group's
//! pieces out item by item.

use super::{Linear, Piece};
use crate::Length;
use crate::{Bin, Instance, Solution};

/// Pieces of one length.
pub(super) struct Group {
    /// With the spacing.
    pub length: Length,
    pub demand: u64,
    /// The instance's items of this length.
    pub items: Vec<usize>,
}

/// A bar as the searches see it: its stock, and each piece its group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Bar {
    pub stock: usize,
    pub groups: Vec<usize>,
}

impl Bar {
    /// The length its pieces take, each with the spacing.
    pub fn fill(&self, lengths: &[Length]) -> Length {
        self.groups.iter().map(|&g| lengths[g]).sum()
    }
}

pub(super) type Bars = Vec<Bar>;

/// The instance's groups, longest first.
pub(super) fn groups(instance: &Instance<Linear>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let mut order: Vec<usize> = (0..instance.items.len()).filter(|&i| instance.items[i].copies > 0).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(instance.items[i].length), i));
    for i in order {
        let item = instance.items[i];
        let length = item.length + instance.spacing;
        match groups.last_mut() {
            Some(g) if g.length == length => {
                g.demand += u64::from(item.copies);
                g.items.push(i);
            }
            _ => groups.push(Group { length, demand: u64::from(item.copies), items: vec![i] }),
        }
    }
    groups
}

/// The bars of `solution`, each piece its group among `groups` (which hold every item it places).
pub(super) fn to_bars(groups: &[Group], solution: &Solution<Linear>) -> Bars {
    let mut group = Vec::new();
    for (g, gr) in groups.iter().enumerate() {
        for &i in &gr.items {
            if group.len() <= i {
                group.resize(i + 1, usize::MAX);
            }
            group[i] = g;
        }
    }
    solution.bins.iter().map(|bin| Bar { stock: bin.stock, groups: bin.layout.iter().map(|piece| group[piece.item]).collect() }).collect()
}

/// The solution of bars by group, each group's pieces handed out item by item, longest first on
/// each bar, the first after the margin.
pub(super) fn to_solution(instance: &Instance<Linear>, groups: &[Group], bars: &Bars) -> Solution<Linear> {
    // Per group, the item being handed out and how many of it are left.
    let mut next: Vec<(usize, u64)> = groups.iter().map(|g| (0, u64::from(instance.items[g.items[0]].copies))).collect();
    let solution = bars
        .iter()
        .map(|bar| {
            let mut sorted = bar.groups.clone();
            sorted.sort_unstable();
            let mut offset = instance.margin;
            let pieces = sorted
                .into_iter()
                .map(|g| {
                    let (k, left) = &mut next[g];
                    while *left == 0 {
                        *k += 1;
                        *left = u64::from(instance.items[groups[g].items[*k]].copies);
                    }
                    *left -= 1;
                    let item = groups[g].items[*k];
                    let piece = Piece { item, offset };
                    offset += instance.items[item].length + instance.spacing;
                    piece
                })
                .collect();
            Bin { stock: bar.stock, layout: pieces }
        })
        .collect();
    Solution { bins: solution }
}
