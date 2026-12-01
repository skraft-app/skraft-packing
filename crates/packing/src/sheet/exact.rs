//! Whether a few pieces fit one sheet, by a complete search over guillotine cuts (after the
//! recursive normal-pattern methods of Christofides and Whitlock, and Beasley), within the
//! stages, the first cuts' way, the recut, the kerf and the turns the instance allows
//! (docs/model/packing.md#sheets). The lower bound asks it when the others say one sheet: a
//! proof that the pieces do not fit makes it two.
//!
//! A rectangle holds one piece, or is cut into a series of parts one past the other. The first
//! part holds the first kind of pieces left (the parts' order does not matter) and is not cut
//! again the same way (else its parts would be the series'); it is as long as the least of the
//! sums of its pieces' sizes that holds them. Pieces of a size and grain are one kind, counted:
//! the search does not tell them apart. What it found, and what it did not, is remembered per
//! rectangle, pieces and stage.

use std::collections::HashMap;

use super::{Content, Cut, SheetInstance};
use crate::Length;

/// What the search found of some pieces on one sheet.
#[derive(Debug)]
pub(crate) enum Fit {
    /// Laid out, as this tree: the bound needs only the answer, the tests check the tree, which
    /// shows the search cuts by the checker's rules.
    Laid(#[cfg_attr(not(test), allow(dead_code))] Cut),
    /// They do not fit, however cut.
    Impossible,
    /// The search visited its budget's rectangles without knowing.
    Unknown,
}

/// The pieces `items` on one sheet of stock `t`, the search visiting at most `budget`
/// rectangles.
pub(crate) fn fit(instance: &SheetInstance, items: &[usize], t: usize, budget: u64) -> Fit {
    let mut kinds: Vec<(Length, Length, bool)> = Vec::new();
    let mut ids: Vec<Vec<usize>> = Vec::new();
    for &i in items {
        let it = &instance.items[i];
        let key = (it.length, it.width, it.rotate);
        match kinds.iter().position(|&k| k == key) {
            Some(k) => ids[k].push(i),
            None => {
                kinds.push(key);
                ids.push(vec![i]);
            }
        }
    }
    if ids.iter().any(|v| v.len() > u8::MAX as usize) {
        return Fit::Unknown;
    }
    let counts: Vec<u8> = ids.iter().map(|v| v.len() as u8).collect();
    let inner = instance.inner(t);
    let mut search = Search {
        kinds,
        kerf: instance.kerf,
        limited: instance.stages.is_some(),
        last: instance.last_stage(),
        first_cuts: instance.first_cuts,
        memo: HashMap::new(),
        visited: 0,
        budget,
    };
    let found = search.rect(inner.l, inner.w, &counts, None, 0);
    // Once the budget is spent, every rectangle answers no: a no means nothing then.
    let Some(mut cut) = found else {
        return if search.visited >= search.budget { Fit::Unknown } else { Fit::Impossible };
    };
    // The kinds' pieces handed out item by item, the tree moved onto the sheet.
    let mut next = vec![0usize; ids.len()];
    place(&mut cut, inner.x, inner.y, &mut |k| {
        next[k] += 1;
        ids[k][next[k] - 1]
    });
    Fit::Laid(cut)
}

/// Moves a tree found at the origin by `(dx, dy)`, its kinds made items, a split into one part
/// as large as itself (no cut) replaced by that part.
fn place(cut: &mut Cut, dx: Length, dy: Length, item: &mut dyn FnMut(usize) -> usize) {
    while let Content::Split { parts, .. } = &mut cut.content
        && let [part] = parts.as_mut_slice()
        && (part.length, part.width) == (cut.length, cut.width)
    {
        cut.content = std::mem::replace(&mut part.content, Content::Offcut);
    }
    cut.x += dx;
    cut.y += dy;
    match &mut cut.content {
        Content::Piece { item: kind, .. } => *kind = item(*kind),
        Content::Offcut => {}
        Content::Split { parts, .. } => {
            for part in parts {
                place(part, dx, dy, item);
            }
        }
    }
}

/// What a rectangle is asked to hold: its sizes, the pieces of each kind, and the series it is
/// part of (its way, its stage), or `None` for the sheet; `series` tells a series' rest from a
/// part.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    l: Length,
    w: Length,
    counts: Vec<u8>,
    way: Option<bool>,
    stage: u32,
    /// A series' parts from its start (`Some(true)`) or its rest (`Some(false)`), else a part.
    series: Option<bool>,
}

struct Search {
    kinds: Vec<(Length, Length, bool)>,
    kerf: Length,
    /// Whether the stages are limited, to `last`.
    limited: bool,
    last: u32,
    first_cuts: super::FirstCuts,
    memo: HashMap<Key, Option<Cut>>,
    visited: u64,
    budget: u64,
}

impl Search {
    /// A kind's sizes along `x` and `y`, turned or not.
    fn sizes(&self, k: usize) -> impl Iterator<Item = (bool, Length, Length)> {
        let (l, w, rotate) = self.kinds[k];
        let turn = rotate && l != w;
        [(false, l, w), (true, w, l)].into_iter().filter(move |&(turned, _, _)| !turned || turn)
    }

    fn area(&self, counts: &[u8]) -> i128 {
        counts.iter().enumerate().map(|(k, &n)| n as i128 * self.kinds[k].0 as i128 * self.kinds[k].1 as i128).sum()
    }

    /// The tree of an `l` × `w` rectangle at the origin holding `counts`, a part of the series
    /// `way` at `stage` (`None`: the sheet).
    fn rect(&mut self, l: Length, w: Length, counts: &[u8], way: Option<bool>, stage: u32) -> Option<Cut> {
        if self.area(counts) > l as i128 * w as i128 {
            return None;
        }
        // In unlimited stages, the stage changes nothing.
        let stage = if self.limited { stage } else { 0 };
        let key = Key { l, w, counts: counts.to_vec(), way, stage, series: None };
        if let Some(found) = self.memo.get(&key) {
            return found.clone();
        }
        if self.visited >= self.budget {
            return None;
        }
        self.visited += 1;
        let found = self.rect_anew(l, w, counts, way, stage);
        self.memo.insert(key, found.clone());
        found
    }

    fn rect_anew(&mut self, l: Length, w: Length, counts: &[u8], way: Option<bool>, stage: u32) -> Option<Cut> {
        // One piece the rectangle's size.
        if counts.iter().map(|&n| n as u32).sum::<u32>() == 1 {
            let k = counts.iter().position(|&n| n == 1).expect("one piece");
            if let Some((turned, _, _)) = self.sizes(k).find(|&(_, a, b)| (a, b) == (l, w)) {
                return Some(Cut { x: 0, y: 0, length: l, width: w, content: Content::Piece { item: k, turned } });
            }
        }
        for along_x in [true, false] {
            // A part is not cut again the way of its series.
            if way == Some(along_x) {
                continue;
            }
            let next = match way {
                None => self.first_cuts.root_stage(along_x),
                Some(_) => stage + 1,
            };
            if self.limited && next > self.last + 1 {
                continue;
            }
            let (length, across) = if along_x { (l, w) } else { (w, l) };
            if let Some(parts) = self.series(length, across, counts, along_x, next, true) {
                return Some(Cut { x: 0, y: 0, length: l, width: w, content: Content::Split { along_x, parts } });
            }
        }
        None
    }

    /// The parts of a series along `x` (or `y`) at `stage` holding `counts` in `length` (with
    /// the cut before it, if any) by `across`, laid from 0, an offcut past them; from its start
    /// (`start`), one part the whole length would be no cut, so it is not tried.
    fn series(&mut self, length: Length, across: Length, counts: &[u8], along_x: bool, stage: u32, start: bool) -> Option<Vec<Cut>> {
        let at = |a: Length, da: Length, content: Content| {
            if along_x {
                Cut { x: a, y: 0, length: da, width: across, content }
            } else {
                Cut { x: 0, y: a, length: across, width: da, content }
            }
        };
        if counts.iter().all(|&n| n == 0) {
            return Some(if length > 0 { vec![at(0, length, Content::Offcut)] } else { Vec::new() });
        }
        if self.area(counts) > length as i128 * across as i128 {
            return None;
        }
        let key = Key { l: length, w: across, counts: counts.to_vec(), way: Some(along_x), stage, series: Some(start) };
        if let Some(found) = self.memo.get(&key) {
            return found.as_ref().map(|cut| match &cut.content {
                Content::Split { parts, .. } => parts.clone(),
                _ => unreachable!("a series is remembered as a split"),
            });
        }
        if self.visited >= self.budget {
            return None;
        }
        self.visited += 1;
        let found = self.series_anew(length, across, counts, along_x, stage, start);
        let remembered = found.clone().map(|parts| Cut { x: 0, y: 0, length: 0, width: 0, content: Content::Split { along_x, parts } });
        self.memo.insert(key, remembered);
        found
    }

    fn series_anew(&mut self, length: Length, across: Length, counts: &[u8], along_x: bool, stage: u32, start: bool) -> Option<Vec<Cut>> {
        let kerf = self.kerf;
        // Past the last stage, only a recut: one piece across the whole, then an offcut.
        let recut = self.limited && stage == self.last + 1;
        let first = counts.iter().position(|&n| n > 0).expect("pieces left");
        // The first part: some pieces of each kind, at least one of the first.
        let mut part = vec![0u8; counts.len()];
        part[first] = 1;
        loop {
            let pieces: u32 = part.iter().map(|&n| n as u32).sum();
            if !recut || pieces == 1 {
                let rest: Vec<u8> = counts.iter().zip(&part).map(|(&c, &p)| c - p).collect();
                if !recut || rest.iter().all(|&n| n == 0) {
                    for extent in self.extents(&part, along_x, length) {
                        if start && extent == length && rest.iter().all(|&n| n == 0) {
                            continue;
                        }
                        let (pl, pw) = if along_x { (extent, across) } else { (across, extent) };
                        let Some(cut) = self.rect(pl, pw, &part, Some(along_x), stage) else { continue };
                        if recut && !matches!(cut.content, Content::Piece { .. }) {
                            continue;
                        }
                        let left = length - extent - kerf;
                        let tail = if left > 0 {
                            self.series(left, across, &rest, along_x, stage, false)
                        } else if rest.iter().all(|&n| n == 0) {
                            Some(Vec::new())
                        } else {
                            None
                        };
                        if let Some(mut tail) = tail {
                            for t in &mut tail {
                                if along_x {
                                    t.x += extent + kerf;
                                } else {
                                    t.y += extent + kerf;
                                }
                                shift_parts(t, along_x, extent + kerf);
                            }
                            let mut parts = vec![cut];
                            parts.extend(tail);
                            return Some(parts);
                        }
                        // A longer part only leaves less to the rest.
                        break;
                    }
                }
            }
            // The next first part, as an odometer over the counts.
            let mut k = 0;
            loop {
                if k == counts.len() {
                    return None;
                }
                let floor = u8::from(k == first);
                if part[k] < counts[k] {
                    part[k] += 1;
                    break;
                }
                part[k] = floor;
                k += 1;
            }
        }
    }

    /// The lengths the part `part` may take along the series, ascending, up to `length`: the
    /// sums of its pieces' sizes that way, each past a cut.
    fn extents(&self, part: &[u8], along_x: bool, length: Length) -> Vec<Length> {
        let mut sums: Vec<Length> = vec![0];
        for (k, &n) in part.iter().enumerate() {
            let sizes: Vec<Length> = self.sizes(k).map(|(_, a, b)| if along_x { a } else { b }).collect();
            for _ in 0..n {
                let mut more: Vec<Length> = sums.clone();
                for &s in &sums {
                    for &d in &sizes {
                        let t = s + d + self.kerf;
                        if t <= length + self.kerf {
                            more.push(t);
                        }
                    }
                }
                more.sort_unstable();
                more.dedup();
                sums = more;
            }
        }
        sums.into_iter().filter(|&s| s > 0).map(|s| s - self.kerf).collect()
    }
}

/// Moves the parts inside a cut moved along the series by `by`.
fn shift_parts(cut: &mut Cut, along_x: bool, by: Length) {
    if let Content::Split { parts, .. } = &mut cut.content {
        for part in parts {
            if along_x {
                part.x += by;
            } else {
                part.y += by;
            }
            shift_parts(part, along_x, by);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::{FirstCuts, Sheet, SheetItem, SheetPlan, SheetStock, check};

    fn instance(
        l: Length,
        w: Length,
        kerf: Length,
        stages: Option<u32>,
        first_cuts: FirstCuts,
        items: &[(Length, Length, u32, bool)],
    ) -> SheetInstance {
        SheetInstance {
            stock: vec![SheetStock::format(l, w)],
            kerf,
            trim: 0,
            stages,
            first_cuts,
            keep: None,
            items: items.iter().map(|&(length, width, copies, rotate)| SheetItem { length, width, copies, rotate }).collect(),
        }
    }

    /// Every piece of the instance, one item a copy.
    fn all(instance: &SheetInstance) -> Vec<usize> {
        instance.items.iter().enumerate().flat_map(|(i, it)| std::iter::repeat_n(i, it.copies as usize)).collect()
    }

    fn valid(instance: &SheetInstance, cut: Cut) {
        assert_eq!(check(instance, &SheetPlan { sheets: vec![Sheet { stock: 0, cut }] }), Ok(()));
    }

    #[test]
    fn four_squares_fill_a_sheet() {
        let instance = instance(4, 4, 0, None, FirstCuts::Any, &[(2, 2, 4, false)]);
        let Fit::Laid(cut) = fit(&instance, &all(&instance), 0, 10_000) else { panic!("they fit") };
        valid(&instance, cut);
    }

    #[test]
    fn a_pinwheel_is_not_guillotine() {
        // Four 6 × 4 pieces turned about a 2 × 2 hole fill a 10 × 10 sheet, but no cut runs
        // across it.
        let instance = instance(10, 10, 0, None, FirstCuts::Any, &[(6, 4, 2, false), (4, 6, 2, false)]);
        assert!(matches!(fit(&instance, &all(&instance), 0, 1_000_000), Fit::Impossible));
    }

    #[test]
    fn the_stages_the_recut_and_the_kerf_are_kept() {
        // Two stages, the first cuts across the width, a kerf of 1: strips 3 and 4 deep, each
        // holding pieces side by side, the narrower freed by a recut.
        let instance = instance(11, 8, 1, Some(2), FirstCuts::AcrossWidth, &[(5, 3, 2, false), (5, 4, 1, false), (5, 2, 1, true)]);
        let Fit::Laid(cut) = fit(&instance, &all(&instance), 0, 100_000) else { panic!("they fit") };
        valid(&instance, cut);
    }
}

#[cfg(test)]
mod probe {
    use super::*;
    use crate::sheet::{FirstCuts, SheetItem, SheetStock};

    #[test]
    fn probe_budget() {
        let items = [(15650, 7770, 1), (8460, 6160, 1), (7200, 6160, 1), (11670, 4180, 1), (7770, 4180, 1), (6160, 4180, 1), (13060, 2700, 1), (11670, 2600, 1), (11670, 2085, 2)];
        let instance = SheetInstance {
            stock: vec![SheetStock::format(31000, 15300)],
            kerf: 50,
            trim: 150,
            stages: Some(3),
            first_cuts: FirstCuts::AcrossWidth,
            keep: None,
            items: items.iter().map(|&(length, width, copies)| SheetItem { length, width, copies, rotate: false }).collect(),
        };
        let pieces: Vec<usize> = (0..items.len()).flat_map(|i| std::iter::repeat_n(i, items[i].2 as usize)).collect();
        for budget in [200_000u64, 1_000_000] {
            let t = std::time::Instant::now();
            let f = fit(&instance, &pieces, 0, budget);
            eprintln!("budget {budget}: {:?} in {:.0} ms", std::mem::discriminant(&f), t.elapsed().as_secs_f64() * 1e3);
            eprintln!("  {}", match f { Fit::Laid(_) => "laid", Fit::Impossible => "impossible", Fit::Unknown => "unknown" });
        }
    }
}
