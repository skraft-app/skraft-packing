"""A/B of named configurations on the bench, scored as scripts/packing-tune.py does."""
import importlib.util, sys, math, json
from concurrent.futures import ThreadPoolExecutor
spec = importlib.util.spec_from_file_location("tune", sys.argv[1])
tune = importlib.util.module_from_spec(spec); spec.loader.exec_module(tune)
import os; os.makedirs(tune.OUT, exist_ok=True)
split = sys.argv[2]
configs = json.loads(sys.argv[3])
seeds = [0x5EED, 0x5EEE]
jobs = [(name, s) for name in configs for s in seeds]
with ThreadPoolExecutor(4) as pool:
    done = list(pool.map(lambda j: tune.run(configs[j[0]], j[1], 0, split, f"ab-{split}-{j[0]}"), jobs))
res = {name: [done[jobs.index((name, s))] for s in seeds] for name in configs}
base = list(configs)[0]
base_ms = tune.score(res[base], math.inf)[4]
for name in configs:
    k = tune.score(res[name], math.inf)
    print(f"{name:10} excess {k[1]:.5f} offcut {-k[2]:.4f} cuts {k[3]:.4f} time {k[4]/1000:7.1f} s ({k[4]/base_ms:.2f}x)", flush=True)
