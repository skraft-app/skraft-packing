"""A/B of configurations (settings and environment) on the bench's training half, `first` per set."""
import importlib.util, sys, math, json, os, subprocess, csv
from concurrent.futures import ThreadPoolExecutor
spec = importlib.util.spec_from_file_location("tune", sys.argv[1])
tune = importlib.util.module_from_spec(spec); spec.loader.exec_module(tune)
os.makedirs(tune.OUT, exist_ok=True)
first = int(sys.argv[2]); configs = json.loads(sys.argv[3])
seeds = [0x5EED, 0x5EEE]
def run(name, seed):
    c = configs[name]; out = os.path.join(tune.OUT, f"ab2-{name}-s{seed}.csv")
    args = [tune.BENCH, "--split", "train", "--out", out, "--sheet", f"seed={seed}"] + (["--first", str(first)] if first else [])
    for k, v in c.get("settings", {}).items(): args += ["--sheet", f"{k}={v}"]
    args += tune.LITERATURE + tune.REAL
    env = dict(os.environ, **{k: str(v) for k, v in c.get("env", {}).items()})
    d = subprocess.run(args, cwd=tune.ROOT, capture_output=True, text=True, env=env)
    if d.returncode: raise RuntimeError(d.stderr[-400:])
    rows = {(r["set"], r["instance"]): r for r in csv.DictReader(open(out))}
    w = out[:-4] + "-workshop.csv"
    return rows, ({r["instance"]: r for r in csv.DictReader(open(w))} if os.path.exists(w) else {})
jobs = [(n, s) for n in configs for s in seeds]
with ThreadPoolExecutor(4) as pool: done = list(pool.map(lambda j: run(*j), jobs))
res = {n: [done[jobs.index((n, s))] for s in seeds] for n in configs}
base = list(configs)[0]; base_ms = tune.score(res[base], math.inf)[4]
for n in configs:
    k = tune.score(res[n], math.inf)
    print(f"{n:16} excess {k[1]:.5f} offcut {-k[2]:.4f} cuts {k[3]:.4f} time {k[4]/1000:7.1f} s ({k[4]/base_ms:.2f}x)", flush=True)
