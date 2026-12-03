# skraft-packing

Cutting and packing solvers in Rust: lengths laid on bars, parts on sheets by guillotine cuts —
spacing, margins, 2, 3 or unlimited stages, several stocks at a cost, grain, offcuts kept — with
lower bounds, a checker for every solution, and a bench. Written for
[Skraft](https://github.com/skraft-app/skraft), a 3D modeller on real solids whose parts list it
lays out; pure Rust without dependencies (`serde` as an
optional feature), native and WebAssembly.

On the literature's guillotine bin packing sets it reaches the best known value on 84-92 % of
the instances; on real cut lists from OpenCutList it uses as many sheets as PackingSolver, in
tens of milliseconds. The measures and everything tried: [docs/experiments.md](docs/experiments.md).

```sh
cargo test --workspace
scripts/packing-data.sh                    # the literature's instances, into target/packing-data
target/debug/skraft-packing-bench sheet-ur # after cargo build --workspace
```

How the solvers work: [docs/model/packing.md](docs/model/packing.md). Why our own:
[docs/decisions/](docs/decisions/).

Licensed under the GNU General Public License, version 3 or later ([LICENSE](LICENSE)).
