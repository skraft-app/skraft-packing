# skraft-packing

The cutting and packing solvers of [Skraft](https://github.com/skraft-app/skraft): lengths laid on
bars, parts on sheets by guillotine cuts, their bounds, a checker, and the bench that measures them
against the literature and against OpenCutList's (PackingSolver's) solutions of real cut lists. Pure
Rust, no dependency (`serde` optional), native and WebAssembly. How it works:
[docs/model/packing.md](docs/model/packing.md); what was tried:
[docs/experiments.md](docs/experiments.md); why our own solver: [docs/decisions/](docs/decisions/).

## Build, run, test

- `cargo build --workspace`, `cargo test --workspace`. The solvers are built optimised in the dev
  profile too: the bench's times mean something without `--release`.
- `scripts/packing-data.sh` fetches the literature's instances into `target/packing-data`;
  `scripts/packing-ocl.sh` harvests real cut lists from SketchUp models (OpenCutList and the
  Claude Bridge extension) into `target/packing-data/ocl` — they are the user's: never commit
  them, nor any model, material, part or client name.
- `target/debug/skraft-packing-bench [set…]`: the bench (`--first`, `--split train|test`,
  `--jobs <n>`, `--guillotine name=value`, …: the head of `apps/packing-bench/src/main.rs`). It
  solves one instance per core: the same solutions, but times only with `--jobs 1`.
- `scripts/packing-tune.py`: races the sheets' settings on the training half.

## Skraft depends on it

Skraft takes the crate `skraft-packing` by a git dependency pinned to a commit. Its public API
(`linear`, `sheet` and its `guillotine` and `rectangle`: instances, settings, `solve`, solutions and
cut trees, `cuts`, `offcuts`, `check`, `unplaced`, the bounds) changes only with Skraft in mind: a
breaking change says so in its commit, and Skraft moves its pin in the same breath. Prices and standard sizes
are the material's, in Skraft's model (its decision 0064): here, a stock has one integer cost,
nothing more.

**Its version is its own**, never aligned with Skraft's: semver from `0.0.1`. While the API is
explored and not yet made public, it stays at `0.0.x`, the patch going up when the public API
breaks. Skraft's numbers mean other things (`0.0.x` its testers' builds, `0.1.0` its file format
locked) that a solver library never passes through. No tags while Skraft pins a commit and the crate
is not published: Skraft's commit `Packing: take the solvers at <rev>` says which solvers ship in
which build.

## Experiments

An idea for the solvers is an experiment until the bench says otherwise:

- **Measure before and after**, on the bench's training half (`--split train`), with two seeds:
  quality first (the excess over the reference; on the real cut lists, then the largest
  offcut, then the cuts), time as a limit. Never judge on a few instances per set: twice, 36
  per set picked a loser the whole half put last.
- **A change meant to be neutral keeps the solutions identical**: compare per instance.
- **The test half (`--split test`) only confirms** a winner; nothing is tuned on it.
- **Times need a quiet machine and `--jobs 1`**: check `uptime` before trusting them.
- **What does not gain is dropped**: its code goes to a branch `attempt/<name>`, one commit
  whose message gives the measures; the work goes back to `main`.
- **Every experiment, kept or dropped, gets its entry** in `docs/experiments.md`: the idea, the
  measures, the decision, its commit or branch. A kept one also updates the design page
  (present state, with a short *Why*), in the same change.

## Conventions

- Docs and code comments in English. Code comments cite the design page by its path
  (`docs/model/packing.md#sheets`).
- Integers for lengths and costs; no clock in the solvers: work budgets and a seed, so that a
  run always gives the same solution.
- Commits: `Area: what changes` (`Packing:`, `Bench:`, `Scripts:`, `Docs:`), at most 72
  characters, present tense, one change per commit; a body for the why, never the diff
  retold. No attribution line of any assistant.
