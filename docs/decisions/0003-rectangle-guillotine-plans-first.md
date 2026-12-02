# Rectangle: guillotine plans first, the search left to the nesting's measure

- Status: accepted (2026-12-02: step 1 met 0001's thresholds on the real cut lists laid freely, 182
  of 185 at OpenCutList's cost); proposed 2026-12-02
- Design: [Cutting plans, free placement](../model/packing.md#free-placement)
- Follows [0001](0001-our-own-solver-measured-against-packingsolver.md), its step 3

## Context

Skraft's [0067](https://github.com/skraft-app/skraft/blob/main/docs/decisions/0067-presets-and-action-boxes.md)
plans a « Rectangle » type in its box: rectangles placed freely on a sheet and not cut through,
as a CNC router or a laser does, offered once its solver exists. OpenCutList offers it through
PackingSolver's `rectangle`: no cut type nor stage, a spacing between parts (the tool) and a
trim at the edges, both made by enlarging the parts and the sheet (`fake_spacing`,
`fake_trimming`), and a leftover mode. Our solvers have none: `sheet` lays guillotine plans,
each a cut tree.

What PackingSolver's `rectangle` is (its sources at d6cdb196, 2026-11-05, 27 000 lines):

- **A skyline tree search** (`tree_search.cpp`): a node holds the front of the last bin, the
  segments not yet covered (`UncoveredItem`); a child lays a piece, turned or not, against one of
  them, or opens a bin along x or along y. Guides on the area wasted behind the front, dominance
  between nodes, identical pieces in a fixed order, an iterated beam.
- **The same portfolio as the guillotine's** for bin packing (`optimize.cpp`): the tree search,
  and by the copies per bin a sequential single knapsack or the sequential value correction with
  column generation.
- **Much for loading trucks**: axle weights, unloading order, groups, resources.

**Free placement saves little.** A guillotine plan is a valid free plan. On the 500 instances
of Berkey and Wang, Martello and Vigo, the best known value without guillotine (PackingSolver's
`data_bin_packing_oriented.csv`, `_rotation.csv`) is one sheet below the guillotine one on 9
without rotation and 11 with: 0.11 and 0.14 % of the sheets. (One instance each is the other
way: those best known values are not optimal.)

**The search for free placement is the nesting's question.** Fontan, PackingSolver's author,
describes his `irregular` as an evolution of `rectangle`, and its sources agree: the same
branching scheme on a front of trapezoids (`UncoveredTrapezoid`), plus by default a local search
removing overlaps. A skyline search written for rectangles would be worth most as the nesting's
base. But on the literature's 13 nesting instances (ESICUP, strip packing: the density of a
strip of free length), PackingSolver's own table (`data/irregular/data_literature.csv`) gives
Sparrow (`jagua-rs`' authors) the best known value on 12, PackingSolver 2 to 10 points of
density behind on those (albano 89.5 / 85.0 %, mao 86.4 / 75.9 %, swim 78.4 / 71.4 %); ahead on
`blaz` only. A workshop packs sheets of fixed size, not a strip: the table does not settle it,
but the skyline's road is no given.

## Decision

**« Rectangle » lays guillotine plans**: `sheet`'s solver, with the spacing as the kerf, the
trim as the trims, no limit of stages, its plan given as placements. **Which search lays parts
freely — a skyline after PackingSolver's, extended to trapezoids, or `jagua-rs` / Sparrow — is
decided for « Rectangle » and « Imbriqué » together, by measure, in a decision of its own
(0004)**, before any such search is written.

**Why**:

- **The guillotine plan is nearly the free optimum**: within 0.14 % of the best known free
  values on the literature, at no cost, never worse than the guillotine since it is one. What a
  free search would add to « Rectangle » alone is that.
- **The free search is worth deciding once**: its value is in the nesting, where the two roads
  part — the skyline over trapezoids, Sparrow's overlap minimisation. Building the skyline for
  rectangles first would judge it where it gains least, and bind the nesting before it is
  measured.
- **Skraft can offer the type sooner**: as soon as the yardstick says the guillotine plans meet
  [0001](0001-our-own-solver-measured-against-packingsolver.md)'s thresholds (on the real cut
  lists: at PackingSolver's cost on at least 98 %, never more than one sheet above, under 2 s
  each).

**The workshop's terms**: a spacing between parts and a trim at the sheet's edges, as
OpenCutList's; the grain as a quarter turn allowed or not; no stages. A plan is each sheet's
placements, no cut tree: the toolpaths are the CAM's. The checker: every piece within the trims,
no two closer than the spacing, whoever laid them. The offcuts: rectangles left free, the
largest wanted as large as can be ([0002](0002-workshop-criteria.md)); how they are measured
against OpenCutList's leftovers comes with step 2.

**In steps**:

1. **The yardstick**: the best known values without guillotine, oriented and with rotation,
   fetched by `scripts/packing-data.sh`; the real sheet cut lists harvested again by OpenCutList
   as `rectangle` (`scripts/packing-ocl.sh` given the problem type), PackingSolver's plans for
   reference; the instance and plan types, the checker; the guillotine plan measured against them.
2. **The offcuts and the spacing's details** (a spacing larger than the trim, an edge cut or
   not) against OpenCutList's plans.
3. **The free search**, if 0004 decides one: it replaces or follows the guillotine plan, kept
   only where the bench says it gains.

**0004's measure**, sketched here: the real cut lists harvested by OpenCutList as `irregular`
(its outlines read in SketchUp, so not waiting for Skraft's), the 13 ESICUP instances and
PackingSolver's `data_opencutlist.csv`; `jagua-rs` / Sparrow run on them as they are, their
licences and their bin packing checked; PackingSolver's plans as reference, harvested with a
fixed time limit (OpenCutList runs `irregular` anytime, to a time limit: its plans are not
deterministic).

## Alternatives considered

- **A skyline search for « Rectangle » now**, its engine kept apart for the nesting (the first
  draft of this decision): judged on rectangles, where it can gain 0.14 % at best, and written
  before knowing whether the nesting takes it.
- **Maxrects with ruin and recreate**: good on rectangles, but no road to irregular shapes, and
  little to gain over the guillotine plan.
- **A port of PackingSolver's `rectangle`**: 27 000 lines, much of them for trucks; 0001's
  objection.

## Consequences

- A module beside `linear` and `sheet` (`rectangle`, as PackingSolver's and Skraft's type), its
  instance and plan types new, the solving `sheet`'s: an addition to the crate's API, nothing
  breaks for Skraft.
- The bench gains the free sets and the harvested `rectangle` lists, new harvests from the same
  models kept out of the repository as the others.
- On the few instances where only a free plan saves a sheet, « Rectangle » takes one more until
  0004's search, if any, is built.
