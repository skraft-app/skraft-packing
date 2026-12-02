# Cutting plans: our own solver in Rust, measured against PackingSolver

- Status: accepted (2026-12-02: step 2's thresholds fixed and met on the real cut lists;
  amended 2026-12-02: the yardstick as built, budgets of work, the methods kept, what is not
  built yet, step 3 to its own decisions); proposed 2026-11-30
- Design: [Cutting plans](../model/packing.md)
- Imported from Skraft's decision 0062 on 2026-12-01, when the solvers got their repository

## Context

The cut list's next step is the cutting plan: laying the parts on the stock — boards for
lengths, panels for sheets — with the saw kerf, the trims, the grain and the offcuts kept.
OpenCutList does it with **PackingSolver** (Florian Fontan, MIT), through `Packy`, a C API over
JSON, linked from a fork (`lairdubois/fontanf-packingsolver`) built without CLP. OpenCutList
uses four of its problem types: `onedimensional`, `rectangleguillotine`, `rectangle` and
`irregular`, in `NotAnytimeDeterministic` mode except `irregular` (`Anytime`).

What PackingSolver is (its sources as of 2026-11-26):

- **Large and broad**: about 100 000 lines of C++ for the three problem types Skraft would need
  first and their shared algorithms and solvers (`rectangleguillotine` 26k, `rectangle` 27k,
  `onedimensional` 11.5k, `algorithms` 6k, Fontan's tree-search, knapsack, subset-sum,
  local-search and column-generation libraries about 33k); 165 000 with `irregular` and its
  geometry library `shape`.
- **A portfolio, not one algorithm**: for `rectangleguillotine` alone, `optimize.cpp` chooses
  among a dozen methods (tree search, maximal spaces, hypergraph, column generation, sequential
  value correction, sequential single knapsack, dichotomic search, Benders) by the objective,
  the number of bins, copies and constraints, with thresholds tuned on benchmarks.
- **HiGHS** (MIT, 178 000 lines) solves the linear programs of the column generation, used for
  bin packing with many copies — the common cut list.
- **Moving fast**: 609 commits since May 2026.
- **Built with CMake ≥ 3.28**, its dependencies fetched at configure time (Boost, HiGHS, ten
  repositories). It has an official **WebAssembly build**, with Emscripten and threads: it needs
  `SharedArrayBuffer`, so pages served with COOP/COEP headers, which GitHub Pages — where the
  web app is served — cannot set.

Skraft is 100 % Rust, native and web; the web UI is built for `wasm32-unknown-unknown`, which
links no C++ (no libc++, no exceptions, no threads).

## Decision

**Skraft gets its own cutting-plan solver, in Rust, written from the published methods** — not a
port of PackingSolver's code. **PackingSolver is its yardstick**: run on the same instances, in
development and benchmarks only, never shipped.

**Why**: Skraft's problem is narrower than PackingSolver's, and what matters in a workshop is
not only material.

- **The scope**: lengths (1D) and guillotine sheets (2D), later non-guillotine sheets for CNC;
  the kerf, trims, grain (rotation allowed or not), several stock sizes, offcuts in stock and
  offcuts kept; objectives bin packing and bin packing with leftovers. A few thousand lines, not
  a hundred thousand.
- **Workshop criteria in the cost**: few cuts and homogeneous strips, a cutting order one can
  follow, offcuts large and rectangular rather than scattered waste, and a plan that does not
  shuffle when one part changes. A black box minimising material cannot be steered there.
- **Interaction**: a first plan at once, then better ones as they come; a part or a sheet pinned
  and the rest solved again; one sheet solved again alone. That is where Skraft can do better
  than OpenCutList rather than the same. (Amended 2026-12-02: not built yet; the plans come
  whole, a run being deterministic.)
- **One toolchain, both platforms**: the solver runs off the UI thread natively and in a web
  worker, as the kernel does ([Skraft's 0001](https://github.com/skraft-app/skraft/blob/main/docs/decisions/0001-asynchronous-kernel.md)); no Emscripten, no COOP/COEP,
  no binary to sign.

**The methods, from the literature**:

- **1D**: first-fit and best-fit decreasing as the baseline; sequential value correction
  (Belov, Scheithauer); Gilmore–Gomory column generation only if the measures call for it, with
  a Rust LP (`clarabel`). (Amended 2026-12-02: the measures did not call for it: the value
  correction with exchanges, and an exact search by triplets where three pieces fill a bar,
  reach the references; no LP.)
- **2D guillotine**: the classic constructive heuristics (guillotine, maxrects, skyline —
  Jylänki's survey) for the first plan; the anytime tree search of Fontan and Libralesso, from
  its paper, for the better ones. (Amended 2026-12-02: a generic anytime beam gained nothing
  and was dropped; kept are the value correction by patterns, and a search over strips after
  PackingSolver's tree search, for one sheet fewer and to gather the waste on the last sheet.)
- **Improvement**: ruin and recreate (Schrimpf; Christiaens) over the constructive plan:
  simple, anytime, parallel natively.
- **Bounds** — area, L2 (Martello, Vigo) — to stop when the plan is proven optimal or within
  one bin of the bound, rather than searching for nothing. (Amended 2026-12-02: with
  Fekete and Schepers' dual feasible functions, and the pieces no two of which share a sheet.)
- **Irregular shapes**, later and on their own: built on `jagua-rs` / `sparrow`, not written
  here (licences and objectives to check then). (Amended 2026-12-02: this holds until
  « Imbriqué »'s own decision, step 3 below.)

**The solver's shape**:

- **A crate `packing`**: instances (items, stock, kerf, trims, rotation), plans, the solver; no
  document, no GPU. The model builds an instance from the cut list; the solver never reads the
  document. (Amended 2026-12-02: the crate `skraft-packing`, in its own repository since
  2026-12-01, pure Rust without dependency; Skraft takes it pinned to a commit.)
- **Anytime from the start**: a constructive plan, then improvements published as they come;
  stopped by a bound, a time budget or the user; a fixed seed, so a run is reproducible.
  (Amended 2026-12-02: no clock in the solvers: budgets of work and a seed, so that a run
  always gives the same plan, on any machine; the time is the caller's, through the budgets.
  The improvements published as they come, and the stop by the user: not built yet.)
- **One instance format with PackingSolver's**: its JSON instance and solution, so the yardstick
  reads our instances as they are — and PackingSolver can come back as an engine if one problem
  type needs it. (Amended 2026-12-02: only the bench reads it — the input OpenCutList gave
  PackingSolver; the crate has its own types.)

**In steps, the first deciding the rest**:

1. **A corpus and the yardstick**: instances from real cut lists (OpenCutList projects) and from
   the literature; PackingSolver's results stored with each instance, so the tests and benches
   compare without building C++ — only refreshing them needs the PackingSolver CLI. A first
   baseline: first-fit decreasing in 1D, a greedy guillotine in 2D, and a table of the gaps
   (bins more, waste, time). (Amended 2026-12-02: the yardstick is PackingSolver as OpenCutList
   runs it: its plans of real cut lists, harvested with the input it got from SketchUp models
   through OpenCutList's own worker; and the literature's best known values. The PackingSolver
   CLI is not used.)
2. **Kept if the gap can close**: the step goes on with the improvement and the bounds until, on
   the corpus, the solver uses as many bins as PackingSolver on the great majority of instances
   and never more than one more, in a budget of seconds. These thresholds are the proposal's, to
   fix once step 1's table is read.

   (Amended 2026-12-02, the thresholds fixed.) Judged on the real cut lists, the literature a
   guide only: **at PackingSolver's cost on at least 98 % of them, never more than one bin
   above, under 2 s each** at the default budgets. Met at af0f0a0 (seed 1, a developer's
   laptop):

   | | n | at the reference | one above | more | mean / max time |
   |---|---|---|---|---|---|
   | real sheet cut lists | 210 | 209 | 1 | 0 | 0.10 / 1.34 s |
   | real bar cut lists | 51 | 51 | 0 | 0 | 0.003 / 0.08 s |
   | UO, UR, 3NHO, 3NHR | 2000 | 1837 | 163 | 0 | 0.13 / 1.10 s |
   | Imahori, 3 stages and unlimited | 120 | 49 | 32 | 39 | 3.0 / 14.9 s |

   The reference is PackingSolver's cost on the real lists, the best known value on the
   literature's. The one real list above is 92 % full in PackingSolver's plan, proven optimal.
   As foreseen, PackingSolver stays ahead on the hard instances (Imahori's); real cut lists
   are not those. The workshop's figures, at as many sheets, against OpenCutList's: saw cuts
   equal, the largest offcuts −0.3 % in all, smaller on 55 lists and larger on 24 — what is
   left to win, in [the experiments](../experiments.md#open).
3. Non-guillotine sheets; irregular shapes on their own. (Amended 2026-12-02: each problem
   type gets its own decision, « Rectangle » first, before its solver is written.)

**If step 1 or 2 fails** — a gap that does not close on common cut lists —, this decision is
superseded by one that ships PackingSolver (native out of process; on the web as its
WebAssembly module, once served with COOP/COEP).

## Alternatives considered

- **PackingSolver linked into the app** (a `-sys` crate over CMake, a C API like `Packy`): every
  developer and the CI need a C++ toolchain and CMake on three systems; a clean build fetches
  Boost and HiGHS; a solver crash takes the app down; and it does not build for the web target.
- **PackingSolver as a separate executable natively, its WebAssembly module on the web**: the
  most capable at once, and the fallback above; but a binary to build, package and sign per
  system, Emscripten beside wasm-bindgen, COOP/COEP headers GitHub Pages cannot serve (a service
  worker to fake them, or another host), and a black box: no workshop criteria, no pinned
  parts, no re-solve of one sheet.
- **A port of PackingSolver to Rust**: 100 000 lines for parity without `irregular`, 165 000
  with it; the quality comes from the portfolio and its tuning, so a partial port is a worse
  solver, not a smaller one; and the source moves fast — a port freezes a snapshot.
- **A remote service**: Skraft works offline and keeps the user's models on their machine.
- **Our own solver without a yardstick**: optimisation has no floor; without a measure against
  the best known plans, there is no telling when it is good enough, nor what a change costs.

## Consequences

- PackingSolver stays out of the shipped app and out of `cargo build`: refreshing the
  yardstick's results is a script that needs CMake and a C++ compiler. (Amended 2026-12-02:
  refreshing them is harvesting OpenCutList's plans, `scripts/packing-ocl.sh`, which needs
  SketchUp, OpenCutList and the Claude Bridge extension; no C++.)
- On hard instances (many part types, many copies), PackingSolver will stay ahead; the bet is
  that they are rare in cut lists, and step 1 checks it. (Amended 2026-12-02: it held — step
  2's table.)
- The corpus holds real projects' dimensions: what goes in the repository is to be chosen
  (anonymised instances: sizes and counts only). (Amended 2026-12-02: none of it: the real cut
  lists stay on the developer's machine, in `target/packing-data/ocl`; only their measures are
  written down.)
- A design page for cutting plans comes with step 1, under `docs/model/` (the solver) and
  `docs/ui/` (its workspace). (Amended 2026-12-02: [the solver's](../model/packing.md) is here;
  the workspace's is Skraft's.)
