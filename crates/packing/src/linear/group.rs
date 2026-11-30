//! Pieces of one length are one group: the searches work on groups, the plan hands each group's
//! pieces out item by item.

use super::{LinearInstance, LinearPlan, Piece};
use crate::Length;

/// Pieces of one length.
pub(super) struct Group {
    /// With the kerf.
    pub length: Length,
    pub demand: u64,
    /// The instance's items of this length.
    pub items: Vec<usize>,
}

/// The bars as the searches see them: each piece its group.
pub(super) type Bars = Vec<Vec<usize>>;

/// The instance's groups, longest first.
pub(super) fn groups(instance: &LinearInstance) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let mut order: Vec<usize> = (0..instance.items.len()).filter(|&i| instance.items[i].copies > 0).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(instance.items[i].length), i));
    for i in order {
        let item = instance.items[i];
        let length = item.length + instance.kerf;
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

/// A plan's bars by group.
pub(super) fn to_bars(instance: &LinearInstance, groups: &[Group], plan: &LinearPlan) -> Bars {
    let mut group_of = vec![usize::MAX; instance.items.len()];
    for (g, group) in groups.iter().enumerate() {
        for &i in &group.items {
            group_of[i] = g;
        }
    }
    plan.bars.iter().map(|bar| bar.iter().map(|p| group_of[p.item]).collect()).collect()
}

/// The plan of bars by group, each group's pieces handed out item by item, longest first on
/// each bar.
pub(super) fn to_plan(instance: &LinearInstance, groups: &[Group], bars: &Bars) -> LinearPlan {
    // Per group, the item being handed out and how many of it are left.
    let mut next: Vec<(usize, u64)> = groups.iter().map(|g| (0, u64::from(instance.items[g.items[0]].copies))).collect();
    let plan = bars
        .iter()
        .map(|bar| {
            let mut bar = bar.clone();
            bar.sort_unstable();
            let mut offset = instance.trim;
            bar.into_iter()
                .map(|g| {
                    let (k, left) = &mut next[g];
                    while *left == 0 {
                        *k += 1;
                        *left = u64::from(instance.items[groups[g].items[*k]].copies);
                    }
                    *left -= 1;
                    let item = groups[g].items[*k];
                    let piece = Piece { item, offset };
                    offset += instance.items[item].length + instance.kerf;
                    piece
                })
                .collect()
        })
        .collect();
    LinearPlan { bars: plan }
}
