#!/usr/bin/env python3
"""Tunes the sheets' search settings on the cutting-plan bench (docs/model/packing.md#bench).

    cargo build --workspace
    scripts/packing-tune.py [--configs 24] [--seeds 2] [--workers 4] [--rounds 4,12,36,0] [--test-first 0]

Racing by successive halving: random settings around the defaults (the defaults among them) run
on the bench's training half (`--split train`: the even instances of each set), a few instances
per set first; after each round the better half goes on, on three times as many (0: all). The
winner and the defaults then run on the test half (`--split test`), which tuning never saw.

The defaults are ranked with the survivors every round, eliminated or not (a round of four
instances per set put them out by luck in the first race, when they were the best of all on
the whole training half). A configuration is better by, in order: its mean excess over the reference (each instance's
relative excess; the literature's sets and the real cut lists weigh the same); on the real cut
lists, its largest offcuts (larger) then its saw cuts (fewer). One more than twice as slow as the
defaults on the same instances is out. Each configuration runs with every seed, its results
pooled: the plans of one seed would tune the settings to its luck.

The bench's binary is run as built (target/debug/skraft-packing-bench); the rounds' CSVs and the
summary go to target/packing-tune/. A developer tool, its output in English.
"""

import argparse
import csv
import json
import math
import os
import random
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "target", "debug", "skraft-packing-bench")
OUT = os.path.join(ROOT, "target", "packing-tune")

# The training sets: the literature's sheets and the real cut lists (bars apart, for now).
LITERATURE = [
    "sheet-uo", "sheet-ur", "sheet-3nho", "sheet-3nhr",
    "sheet-3h-cintra", "sheet-3h-imahori", "sheet-3h-alvarez", "sheet-3h-others",
    "sheet-cintra-2nho", "sheet-cintra-2nhr",
]
REAL = ["ocl-sheets"]

# The settings tuned, their default and how a random one is drawn around it.
DEFAULTS = {
    "stall": 10000, "stall_at_bound": 300, "svc_passes": 50,
    "blink": 0.05, "ruin_share": 0.1, "ruin_most": 8, "shake": 0.3,
    "power_sweep": 10, "power_top": 2.0, "power_jitter": 0.3,
    "last_most": 6, "last_draws": 50, "polish_tolerance": 0.03,
}


def draw(rng):
    """A random configuration: integers on a log scale, shares and powers uniform."""
    log = lambda lo, hi: int(round(math.exp(rng.uniform(math.log(lo), math.log(hi)))))
    return {
        "stall": log(3000, 30000),
        "stall_at_bound": log(100, 2000),
        "svc_passes": log(25, 120),
        "blink": round(rng.uniform(0.0, 0.15), 3),
        "ruin_share": round(rng.uniform(0.04, 0.25), 3),
        "ruin_most": rng.randint(3, 16),
        "shake": round(rng.uniform(0.0, 0.7), 3),
        "power_sweep": rng.randint(4, 20),
        "power_top": round(rng.uniform(1.3, 3.0), 2),
        "power_jitter": round(rng.uniform(0.05, 0.6), 2),
        "last_most": rng.randint(3, 8),
        "last_draws": rng.randint(0, 120),
        "polish_tolerance": round(rng.uniform(0.0, 0.06), 3),
    }


def run(config, seed, first, split, tag):
    """The bench on `split`, `first` instances per set (0: all), with `config` and `seed`: its
    rows and the real cut lists' workshop rows, keyed by (set, instance)."""
    out = os.path.join(OUT, f"{tag}-s{seed}.csv")
    args = [BENCH, "--split", split, "--out", out, "--sheet", f"seed={seed}"]
    if first:
        args += ["--first", str(first)]
    for name, value in config.items():
        args += ["--sheet", f"{name}={value}"]
    args += LITERATURE + REAL
    done = subprocess.run(args, cwd=ROOT, capture_output=True, text=True)
    if done.returncode != 0:
        raise RuntimeError(f"{tag}: {done.stderr.strip()[-500:]}")
    rows = {(r["set"], r["instance"]): r for r in csv.DictReader(open(out))}
    workshop_path = out[: -len(".csv")] + "-workshop.csv"
    workshop = {r["instance"]: r for r in csv.DictReader(open(workshop_path))} if os.path.exists(workshop_path) else {}
    return rows, workshop


def score(results, slow_limit):
    """A configuration's results over its seeds as a key, smaller better: out if too slow, the
    mean excess, then minus the largest offcuts, then the cuts."""
    excess = {"literature": [], "real": []}
    offcut, cuts, millis = [], [], 0.0
    for rows, workshop in results:
        for (s, _), r in rows.items():
            ref, ours = float(r["best_known"] or r["bound"]), float(r["ours"])
            excess["real" if s in REAL else "literature"].append((ours - ref) / ref if ref else 0.0)
            millis += float(r["millis"])
        for w in workshop.values():
            if float(w["ocl_largest_m2"]) > 0:
                offcut.append(float(w["largest_m2"]) / float(w["ocl_largest_m2"]))
            if int(w["ocl_cuts"]) > 0:
                cuts.append(int(w["cuts"]) / int(w["ocl_cuts"]))
    mean = lambda v: sum(v) / len(v) if v else 0.0
    quality = mean([mean(v) for v in excess.values() if v])
    return (millis > slow_limit, round(quality, 5), -round(mean(offcut), 4), round(mean(cuts), 4), millis)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--configs", type=int, default=24)
    parser.add_argument("--seeds", type=int, default=2)
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--rounds", default="4,12,36,0", help="instances per set in each round, 0: all")
    parser.add_argument("--test-first", type=int, default=0, help="instances per set in the test, 0: all")
    parser.add_argument("--rng", type=int, default=1)
    a = parser.parse_args()
    if not os.path.exists(BENCH):
        sys.exit(f"no bench at {BENCH}: cargo build --workspace first")
    os.makedirs(OUT, exist_ok=True)
    rng = random.Random(a.rng)
    configs = [dict(DEFAULTS)] + [draw(rng) for _ in range(a.configs - 1)]
    alive = list(range(len(configs)))
    seeds = [0x5EED + i for i in range(a.seeds)]
    rounds = [int(r) for r in a.rounds.split(",")]
    log = []

    def evaluate(indices, first, split, label):
        jobs = [(c, s) for c in indices for s in seeds]
        with ThreadPoolExecutor(a.workers) as pool:
            done = list(pool.map(lambda job: run(configs[job[0]], job[1], first, split, f"{label}-c{job[0]}"), jobs))
        return {c: [done[jobs.index((c, s))] for s in seeds] for c in indices}

    for r, first in enumerate(rounds):
        # The defaults run every round: the time limit and the comparison need them.
        round_configs = sorted(set(alive) | {0})
        results = evaluate(round_configs, first, "train", f"r{r}")
        default_ms = score(results[0], math.inf)[4]
        keys = {c: score(results[c], 2.0 * default_ms) for c in round_configs}
        # The defaults are ranked every round, eliminated or not: a small round's luck may put
        # them out, and the winner must beat them on the whole training half.
        ranked = sorted(round_configs, key=lambda c: keys[c])
        print(f"round {r} ({first or 'all'} per set, {len(alive)} configs):", flush=True)
        for c in ranked:
            k = keys[c]
            print(f"  c{c:<3}{'*' if c == 0 else ' '}{'SLOW ' if k[0] else ''}excess {k[1]:.5f} offcut {-k[2]:.4f} cuts {k[3]:.4f} {k[4] / 1000:7.1f} s", flush=True)
        log.append({"round": r, "first": first, "keys": {str(c): keys[c] for c in round_configs}})
        if r < len(rounds) - 1:
            alive = ranked[: max(1, len(ranked) // 2)]
        else:
            alive = ranked[:1]
    if alive[0] == 0:
        print("the defaults win on training: nothing to test", flush=True)
        json.dump({"configs": configs, "best": 0, "rounds": log}, open(os.path.join(OUT, "summary.json"), "w"), indent=2)
        return
    best = alive[0]
    print(f"best on training: c{best} {json.dumps(configs[best])}", flush=True)

    tested = evaluate(sorted({best, 0}), a.test_first, "test", "test")
    default_ms = score(tested[0], math.inf)[4]
    for c in sorted({0, best}):
        k = score(tested[c], math.inf)
        print(f"test c{c}{' (defaults)' if c == 0 else ''}: excess {k[1]:.5f} offcut {-k[2]:.4f} cuts {k[3]:.4f} "
              f"time {k[4] / 1000:.1f} s ({k[4] / default_ms:.2f}x the defaults)", flush=True)
    summary = {"configs": configs, "best": best, "rounds": log,
               "test": {str(c): score(tested[c], math.inf) for c in tested}}
    json.dump(summary, open(os.path.join(OUT, "summary.json"), "w"), indent=2)


if __name__ == "__main__":
    main()
