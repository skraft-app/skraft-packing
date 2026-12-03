//! Parts on sheets: what every problem on sheets shares, the stock, and what those laying
//! rectangles share, the items, their placements and their lower bound (decision 0005). Each
//! problem is a module of its own: cut by guillotine cuts (`guillotine`), laid freely
//! (`rectangle`).
//!
//! `x` runs along the sheet's length, `y` along its width.

mod bound;
pub mod guillotine;
pub mod rectangle;

use crate::{Cost, Item, Length, Stock};

/// A sheet on the shelves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SheetStock {
    /// Along `x`.
    pub length: Length,
    /// Along `y`.
    pub width: Length,
    /// How many there are; `None`: as many as needed.
    pub copies: Option<u32>,
    /// What one costs; `None`: its area for a format, nothing for an offcut.
    pub cost: Option<Cost>,
    /// An offcut kept from an earlier solution rather than a format bought.
    pub offcut: bool,
}

impl SheetStock {
    /// A format of this size, as many as needed, costing its area.
    pub fn format(length: Length, width: Length) -> SheetStock {
        SheetStock { length, width, copies: None, cost: None, offcut: false }
    }

    /// What one costs.
    pub fn cost(&self) -> Cost {
        self.cost.unwrap_or(if self.offcut { 0 } else { self.length * self.width })
    }
}

impl Stock for SheetStock {
    fn cost(&self) -> Cost {
        SheetStock::cost(self)
    }

    fn copies(&self) -> Option<u32> {
        self.copies
    }

    fn is_offcut(&self) -> bool {
        self.offcut
    }
}

/// A rectangle wanted, `copies` times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct RectItem {
    pub length: Length,
    pub width: Length,
    pub copies: u32,
    /// Whether it may be turned, its length along the sheet's width.
    pub rotate: bool,
}

impl Item for RectItem {
    fn copies(&self) -> u32 {
        self.copies
    }

    fn with_copies(self, copies: u32) -> Self {
        RectItem { copies, ..self }
    }
}

/// Whether a sheet `stock`, within its margin, holds the item in some orientation allowed.
pub(crate) fn holds(stock: &SheetStock, margin: Length, item: &RectItem) -> bool {
    let (l, w) = (stock.length - 2 * margin, stock.width - 2 * margin);
    item.orientations().any(|turned| {
        let (il, iw) = item.size(turned);
        il <= l && iw <= w
    })
}

/// The area the placed pieces take.
pub(crate) fn area(items: &[RectItem], placements: &[Placement]) -> i64 {
    placements.iter().map(|p| items[p.item].length * items[p.item].width).sum()
}

impl RectItem {
    /// Its sizes along `x` and `y`, turned or not.
    pub fn size(&self, turned: bool) -> (Length, Length) {
        if turned { (self.width, self.length) } else { (self.length, self.width) }
    }

    /// The orientations it may take (one for a square).
    pub(crate) fn orientations(&self) -> impl Iterator<Item = bool> {
        let turn = self.rotate && self.length != self.width;
        [false, true].into_iter().filter(move |&turned| !turned || turn)
    }
}

/// A piece of a sheet: which item, its corner nearest the sheet's origin, turned or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Placement {
    pub item: usize,
    pub x: Length,
    pub y: Length,
    /// The item's length along `y`.
    pub turned: bool,
}
