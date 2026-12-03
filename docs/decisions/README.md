# Decisions

The structuring decisions about the solvers, with the alternatives weighed. A decision is not
rewritten: it is amended (dated, in its status) or replaced by a later one. The next is 0007,
0004 being kept by 0003 for the search laying parts freely.

| # | Decision | Status |
|---|---|---|
| 0001 | [Our own solver in Rust, measured against PackingSolver](0001-our-own-solver-measured-against-packingsolver.md) | accepted (2026-12-02: step 2's thresholds fixed and met; amended 2026-12-02); Skraft's 0062 |
| 0002 | [A cut tree, stages, stock at a cost, offcuts kept](0002-workshop-criteria.md) | accepted (2026-11-30; built; amended 2026-12-01); Skraft's 0063 |
| 0003 | [Rectangle: guillotine plans first, the search left to the nesting's measure](0003-rectangle-guillotine-plans-first.md) | accepted (2026-12-02: step 1 met 0001's thresholds) |
| 0005 | [One instance for every problem, the sheets' problems under `sheet`](0005-one-instance-for-every-problem.md) | accepted (2026-12-03: built) |
| 0006 | [Short stock: the solution places what it can and says what is left](0006-short-stock-places-what-it-can.md) | accepted (2026-12-03: step 1 built) |

Skraft's own decisions (its model, its interface, the parts list that calls the solvers) stay in
[its repository](https://github.com/skraft-app/skraft/tree/main/docs/decisions).
