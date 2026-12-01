# Cutting plans: a cut tree, stages, stock at a cost, offcuts kept

- Status: accepted (2026-11-30; built: cut tree, trims, stages, stock at a cost, offcuts kept;
  amended 2026-12-01: the far trims, every offcut kept by default, prices from Skraft's 0064)
- Design: [Cutting plans](../model/packing.md)
- Follows [0001](0001-our-own-solver-measured-against-packingsolver.md)
- Imported from Skraft's decision 0063 on 2026-12-01, when the solvers got their repository

## Context

The solvers of [0001](0001-our-own-solver-measured-against-packingsolver.md)
answer the literature's question: as few bins of one size as possible, unlimited. A workshop
asks more. It has several stock sizes and offcuts on its shelves, each at a price. It trims the
edges of a panel before cutting it. Its saw cuts in a given number of stages. It reads the plan
as cuts to make, in order. And it keeps the offcuts large enough to serve again. OpenCutList
offers all of these through PackingSolver: standard and scrap bins with quantities, a common
trimming, the cut type and number of stages, the first stage's orientation, offcut sizes to
keep, objectives with leftovers.

Today a sheet plan is a list of placements, and its cuts can only be guessed from them.

## Decision

**A sheet plan is its cut tree.** A sheet is cut into strips, a strip into pieces, and so on.
Each node is a rectangle of the sheet, and its children are what one series of parallel cuts
makes of it. Each leaf is a piece, an offcut or waste. The placements are derived from the
tree. **Why:** the workshop needs the cuts themselves (their order, their lengths, their stage),
the stage limit is a constraint on the tree's depth, and an offcut is a leaf. The solvers already
build their layouts by guillotine splits: they produce the tree instead of forgetting it. The
checker checks the tree.

**Stages configurable**: 2, 3 or unlimited, with the first stage's orientation (along the length
or the width). With 2 or 3 stages, a **recut** is allowed: a piece shorter than its strip at the
last stage is freed from its waste by one more cut outside the stages, like OpenCutList's
« non exact » cut type, its default. Exact cuts are not offered.

**Stock at a cost**: several formats and offcuts, each with its sizes, its quantity (unlimited for
a format by default) and its cost. **The solver minimises the total cost** of the stock used.
Without a price, a format costs its area (a bar its length) and an offcut in stock nothing: offcuts
are used first.

**One common trim** all around every sheet, and at both ends of every bar, offcuts included, like
OpenCutList's trimming. A trimmed edge is not cut again. The four trims are deducted, but an
offcut touching an edge opposite the origin runs on to the sheet's edge: that trim is cut only
where a piece reaches it (amended 2026-12-01, as OpenCutList's plans).

**Offcuts kept**: a minimal length and width define an offcut worth keeping. At equal cost, the
solver prefers the plan whose kept offcuts are largest: the sum of their areas squared, as
PackingSolver's leftover value. A kept offcut never makes a plan more expensive. A workshop's
cut list keeps every offcut by default (a minimum of 0 × 0), so that at equal cost the largest
is made as large as can be, as OpenCutList's « bin packing with leftovers »; the literature's
sets keep none, counting sheets alone (amended 2026-12-01: on OpenCutList's real cut lists,
equal in sheets, its largest offcut was larger on 46 of 47).

**In steps**, each measured on the bench (the literature's sets keep their meaning: one format,
no trim, unlimited stages):

1. The cut tree and the trim, sheets and bars.
2. Stages: 2, 3 or unlimited, the first stage's orientation, the recut.
3. Several stock types, quantities and costs.
4. Offcuts kept.

## Alternatives considered

- **Placements, the tree rebuilt after**: a guillotine layout may have several trees, and the
  stage limit could not be enforced while solving, only checked after.
- **Unlimited stages only, a maximum later**: most panel saws cut in two or three stages, and a
  plan they cannot cut is no plan; the solvers must respect it from the start.
- **Exact cuts, or both**: an option few would use, a constraint on every solver.
- **The number of sheets as the objective**: with several formats, two small sheets may cost less
  than a large one, and an offcut on the shelf costs nothing.
- **A price required on every stock**: a first plan should come without filling in prices.
- **Area for offcuts too**: an offcut would only be taken when it saves material, while the
  workshop wants its shelves emptied.
- **Trims per format**: closer to a workshop with offcuts already trimmed, but one more setting
  per stock for a rare case; OpenCutList's single trim has served.
- **A value per kept offcut, traded against cost**: it lets the solver take a sheet more for a
  better offcut, which surprises; at equal cost only, it never does.

## Consequences

- Every sheet solver produces a tree: the greedy's free rectangles carry their parent cut, the
  ruin and recreate lays a sheet out again as a tree.
- Stage-limited plans need solvers built by strips (a stage at a time), unlike the free
  rectangles' unlimited splits.
- The lower bounds become bounds on cost; with offcuts free, they weaken.
- The bench keeps the literature's measure; workshop instances (OpenCutList cut lists) will be
  needed to judge the rest.
- The prices and standard formats are the material's
  ([Skraft's 0064](https://github.com/skraft-app/skraft/blob/main/docs/decisions/0064-material-standards-and-parts-list-groups.md)): a format's cost is its price,
  looked up and converted by the model, the solver seeing one integer cost per stock; offcuts
  on the shelf, quantities, kerf, trim, stages and offcut sizes are the plan's settings.
