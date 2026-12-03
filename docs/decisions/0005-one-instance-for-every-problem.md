# One instance for every problem, the sheets' problems under `sheet`

- Status: proposed 2026-12-03
- Design: [Cutting plans, the crate](../model/packing.md#the-crate)
- Follows [0003](0003-rectangle-guillotine-plans-first.md)

## Context

The crate has three problems, named along two axes. `linear` and `sheet` were named together,
by the stock: bars and sheets, when the one way to fill a sheet was a panel saw's. `rectangle`
came with 0003, named by the way the parts are laid, as PackingSolver's and Skraft's type.
`sheet` now means « guillotine », though every problem but `linear` is on sheets, the nesting
(`irregular`) included.

**Guillotine is Rectangle with one more constraint**: every cut runs straight across the
piece it splits. A free plan asks only that no two pieces overlap or come closer than the
spacing; its pieces may interlock, in steps or a pinwheel, where no straight cut crosses the
sheet without cutting a piece, the tool following each piece's outline. Every guillotine plan
is therefore a free plan, not the other way (0003: a sheet fewer on about 0.1 % of the
literature's sheets). What only a saw needs follows from that constraint: the stages, the way
of the first cuts, the recut, the saw's cuts, the cut tree, its offcuts as its uncut leaves.

What the problems share today, and whose it is:

- **Every problem**: an instance with a stock, items, a spacing, a margin, the offcuts to keep;
  a plan whose bins each name their stock; a lower bound, a cost bound, a checker, a solver
  with its settings; `PackingError`. Each module writes them again, under its own names.
- **Every sheet**: the stock (`SheetStock`: its sizes, copies, cost, offcut or not), the cost
  bound by area.
- **Rectangles on sheets**, guillotine or free: the items (`SheetItem`, a quarter turn allowed
  or not), the placements, the bounds (`sheet/bound.rs`: area, L2, the dual feasible functions,
  none of which assumes a cut). The nesting's items will be outlines, turned by other angles.
- **The guillotine alone**: the rules above, the cut tree, the saw's cuts, the offcuts, and
  the whole search (`svc`, `ruin`, `last`, `strips`, `polish`).

`rectangle` borrows the guillotine's search for convenience: its plans are guillotine ones
(0003). Its API shows it, `rectangle::solve_with` taking `SheetSettings`: a caller of
« Rectangle » depends on how it is solved today.

## Decision

**One instance and one plan for every problem, generic over the problem; the problems on sheets
under `sheet`.**

```rust
/// What a problem type brings to the common instance and plan.
pub trait Problem {
    type Stock;     // LinearStock | SheetStock
    type Item;      // LinearItem | RectItem | (the nesting's outline)
    type Keep;      // Length | (Length, Length)
    type Layout;    // a bin's content: pieces at offsets | a cut tree | placements
    type Settings;  // its solver's
}

pub struct Instance<P: Problem> {
    pub stock: Vec<P::Stock>,
    pub items: Vec<P::Item>,
    pub spacing: Length,
    pub margin: Length,
    pub keep: Option<P::Keep>,
    /// The problem's own rules: the guillotine's stages and first cuts, nothing for the others.
    pub rules: P,
}

pub struct Plan<P: Problem> { pub bins: Vec<Bin<P>> }
pub struct Bin<P: Problem> { pub stock: usize, pub layout: P::Layout }
```

- **The common structure and functions at the crate's root**: `Problem`, `Instance`, `Plan`,
  `Bin`; `solve`, `solve_with`, `check`, `lower_bound`, `cost_bound`, generic over `P`, each
  problem implementing them. What only one problem has stays its own: the guillotine's
  `offcuts`, `cuts`, greedy and orders; the bars' `fit_decreasing`.
- **The modules by stock, then by the way of laying the parts**:

  ```
  linear              Linear: bars
  sheet               SheetStock, RectItem, Placement, the bounds of rectangles on sheets
  ├── guillotine      Guillotine: its rules, the cut tree, its search
  ├── rectangle       Rectangle: placements, solved through the guillotine for now
  └── irregular       later
  ```

  The rectangles' types stay in `sheet` under names that say rectangle (`SheetItem` becomes
  `RectItem`); the nesting brings its own beside them.
- **Rectangle owns its settings**: `RectangleSettings { guillotine: GuillotineSettings }`,
  the strategy it uses today. A guillotine plan becomes a free one by a conversion of its own
  (`Plan<Guillotine>` to `Plan<Rectangle>`, each tree giving its placements), which is how
  `rectangle::solve` answers, and how a guillotine plan is checked as a free one.
- **The names keep their problem's prefix** (`GuillotineSettings`, `LinearStock`): the bench
  and Skraft import several problems side by side.

**Why**:

- **One axis per level**: the stock first, a bar or a sheet; then, on sheets, how the parts are
  laid, PackingSolver's and Skraft's problem types. A fourth problem finds its place without a
  name to bend.
- **What is common is written once**: a caller builds every instance the same way, and the
  bench runs every problem through the same functions.
- **The compiler keeps the problems apart**: an outline cannot reach a bar, a guillotine rule
  a free plan. Each solver sees only its own types.
- **Guillotine as a special case is visible**: same stock, items and bounds as Rectangle, its
  rules added; the plan converted, not the API shared. When 0004 brings a free search, if any,
  `RectangleSettings` gains its fields and nothing breaks.

**In steps**, each a change meant to be neutral, its plans compared per instance on the bench,
both merged before Skraft moves its pin once:

1. **The modules**: `sheet` becomes `sheet::guillotine`, what every sheet and every rectangle
   shares moving up to `sheet`; `RectangleSettings`.
2. **The common structure**: `Problem`, `Instance`, `Plan`, `Bin`; `linear`, `guillotine` and
   `rectangle` onto it.

## Alternatives considered

- **Flat modules** (`linear`, `guillotine`, `rectangle`, a common one): shorter paths, but the
  stock and the way of laying the parts on one level again.
- **One instance as an enum** (`problem: Guillotine { … } | Rectangle | …`), as PackingSolver's
  JSON: a single entry, but an item of the wrong shape refused only when it runs, and each
  solver unpacking the cases of the others. If Skraft wants one entry across the web worker,
  such an enum sits on top of the generic types.
- **A common base by composition** (`GuillotineInstance { base: SheetProblem, stages, … }`):
  shares the fields between the sheets alone, and leaves the bars and the plans as they are.
- **A generic stock** (`Stock<Size> { size, copies, cost, offcut }`) shared by bars and
  sheets: four fields written once, against every caller writing `stock.size.length`; the
  stock types stay the problems'.
- **Rectangle taking the guillotine's settings**: honest about today's solver, but binds every
  caller to it.

## Consequences

- The largest break of the public API so far: Skraft builds its instances and reads its plans
  anew (`plan.bins`, `bin.layout`), once, for both steps. The version goes up one patch
  (`0.0.x` while the API is explored).
- The bench runs every problem through the common functions; its `--sheet` settings become the
  guillotine's, `scripts/packing-tune.py` with them.
- The design page describes the common instance and plan once, then each problem by its own;
  `lib.rs` and the CLAUDE.md name the modules anew.
- `PackingError` stays one enum for every problem, some variants the guillotine's alone.
- A need the format holds as it is: a worktop sold as a bar, its pieces of widths of their own,
  one across its width, trimmed at its ends alone. It is Linear, its stock and items given a
  width each: a piece goes only on a bar at least as wide, never turned, the strip ripped off
  it lost. The solver's part, the fit of a piece to a stock in the searches and the bounds,
  comes with its own change.
