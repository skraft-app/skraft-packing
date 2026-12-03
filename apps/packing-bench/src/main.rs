//! Runs the cutting and packing solvers on the literature's instances and tells, set by set, how
//! far their solutions are from the best known ones (docs/model/packing.md#bench):
//!
//! ```sh
//! scripts/packing-data.sh                          # once: the instances, in target/packing-data
//! cargo run -p skraft-packing-bench                # every set
//! cargo run -p skraft-packing-bench -- sheet-ur    # some sets
//! ```
//!
//! Options: `--data <dir>` (default `target/packing-data`), `--out <file.csv>` (default
//! `target/packing-bench/results.csv`, one row per instance), `--first <n>` (the first `n`
//! instances of each set); the bars' searches: `--passes`, `--pattern-nodes`, `--budget`,
//! `--local-budget`, or any of `LinearSettings`' fields by `--linear name=value`; the guillotine's
//! search: `--guillotine-budget`, `--guillotine-stall`, `--guillotine-stall-at-bound`,
//! `--guillotine-svc-passes`, `--guillotine-svc-budget`, `--guillotine-last-budget`, or any of
//! `GuillotineSettings`' fields by `--guillotine name=value`; `--split train|test` runs every other
//! instance of each set, the even or the odd ones — of the real cut lists, half the projects
//! (`scripts/packing-tune.py` tunes the settings on the former, tests them on the latter);
//! `--jobs <n>` solves `n` instances at once (default: one per core; `--jobs 1` for times that
//! mean something).
//!
//! Each solution is checked; one not valid fails the run. The reference of an instance is its best
//! known value where the literature gives one, else the solver's lower bound — the gap then an
//! upper estimate of the true one. A developer tool (its output in English).

mod ocl;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use skraft_packing::Instance;
use skraft_packing::linear::{Linear, LinearItem, LinearSettings, LinearStock};
use skraft_packing::sheet::guillotine::{FirstCuts, Guillotine, GuillotineSettings};
use skraft_packing::sheet::rectangle::{Rectangle, RectangleSettings};
use skraft_packing::sheet::{RectItem, SheetStock};

/// A set of instances: a folder of PackingSolver's data, or a list of them with their best
/// known values.
struct Set {
    name: &'static str,
    kind: Kind,
    source: Source,
}

#[derive(Clone, Copy)]
enum Kind {
    Linear,
    /// Real cut lists from OpenCutList of one of PackingSolver's problem types (`ocl.rs`).
    Ocl {
        problem: &'static str,
    },
    /// Guillotine sheets, the parts turned or not, in so many stages (`None`: no limit) the
    /// first one way; `costed`: from every bin type the instance lists, at its cost, the solution's
    /// cost measured rather than its sheets.
    Sheet {
        rotate: bool,
        stages: Option<u32>,
        first: FirstCuts,
        costed: bool,
    },
    /// Parts laid freely on sheets, turned or not (decision 0003).
    Rectangle {
        rotate: bool,
    },
}

enum Source {
    /// Every instance of a folder (relative to the data's root).
    Folder(&'static str),
    /// The instances a CSV lists (`Path,Best known solution value`), relative to its folder.
    Listed(&'static str),
}

const SETS: &[Set] = &[
    Set { name: "linear-falkenauer-u", kind: Kind::Linear, source: Source::Folder("onedimensional/falkenauer1996_u") },
    Set { name: "linear-falkenauer-t", kind: Kind::Linear, source: Source::Folder("onedimensional/falkenauer1996_t") },
    Set { name: "linear-scholl-1", kind: Kind::Linear, source: Source::Folder("onedimensional/scholl1997_1") },
    Set { name: "linear-scholl-2", kind: Kind::Linear, source: Source::Folder("onedimensional/scholl1997_2") },
    Set { name: "linear-scholl-3", kind: Kind::Linear, source: Source::Folder("onedimensional/scholl1997_3") },
    Set { name: "linear-schwerin-1", kind: Kind::Linear, source: Source::Folder("onedimensional/schwerin1997_1") },
    Set { name: "linear-schwerin-2", kind: Kind::Linear, source: Source::Folder("onedimensional/schwerin1997_2") },
    Set { name: "linear-wascher", kind: Kind::Linear, source: Source::Folder("onedimensional/wascher1996") },
    Set { name: "linear-gschwind", kind: Kind::Linear, source: Source::Listed("onedimensional/data_gschwind2016.csv") },
    Set {
        name: "sheet-uo",
        kind: Kind::Sheet { rotate: false, stages: None, first: FirstCuts::Any, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_uo.csv"),
    },
    Set {
        name: "sheet-ur",
        kind: Kind::Sheet { rotate: true, stages: None, first: FirstCuts::Any, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_ur.csv"),
    },
    // The same instances laid freely, no guillotine: PackingSolver's best known values of
    // `rectangle`, turned or not.
    Set { name: "rectangle-o", kind: Kind::Rectangle { rotate: false }, source: Source::Listed("rectangle/data_bin_packing_oriented.csv") },
    Set { name: "rectangle-r", kind: Kind::Rectangle { rotate: true }, source: Source::Listed("rectangle/data_bin_packing_rotation.csv") },
    // Three stages, a recut allowed, the first stage's cuts across the width (PackingSolver's
    // 3NHO and 3NHR).
    Set {
        name: "sheet-3nho",
        kind: Kind::Sheet { rotate: false, stages: Some(3), first: FirstCuts::AcrossWidth, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3nho.csv"),
    },
    // Several formats at a cost, two stages, a recut allowed, the first stage's cuts across the
    // width (Cintra et al.'s gcut instances; PackingSolver's 2NHO and 2NHR variable-sized sets).
    Set {
        name: "sheet-cintra-2nho",
        kind: Kind::Sheet { rotate: false, stages: Some(2), first: FirstCuts::AcrossWidth, costed: true },
        source: Source::Listed("rectangle/data_variable_sized_bin_packing_2nho_cintra2008.csv"),
    },
    Set {
        name: "sheet-cintra-2nhr",
        kind: Kind::Sheet { rotate: true, stages: Some(2), first: FirstCuts::AcrossWidth, costed: true },
        source: Source::Listed("rectangle/data_variable_sized_bin_packing_2nhr_cintra2008.csv"),
    },
    Set {
        name: "sheet-3nhr",
        kind: Kind::Sheet { rotate: true, stages: Some(3), first: FirstCuts::AcrossWidth, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3nhr.csv"),
    },
    // Many copies per kind, three stages, the first stage's cuts either way (A) or across the
    // length (V); the best known values are for homogeneous stacks (PackingSolver's 3HAO and
    // 3HVO), so a solution may beat them.
    Set {
        name: "sheet-3h-cintra",
        kind: Kind::Sheet { rotate: false, stages: Some(3), first: FirstCuts::Any, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3hao_cintra2008.csv"),
    },
    Set {
        name: "sheet-3h-imahori",
        kind: Kind::Sheet { rotate: false, stages: Some(3), first: FirstCuts::Any, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3hao_imahori2005.csv"),
    },
    Set {
        name: "sheet-3h-alvarez",
        kind: Kind::Sheet { rotate: false, stages: Some(3), first: FirstCuts::AcrossLength, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3hvo_alvarez2002.csv"),
    },
    Set {
        name: "sheet-3h-others",
        kind: Kind::Sheet { rotate: false, stages: Some(3), first: FirstCuts::AcrossLength, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3hvo_others.csv"),
    },
    // The same in unlimited stages: the best known values, for three homogeneous stages, are
    // then only an upper reference.
    Set {
        name: "sheet-u-cintra",
        kind: Kind::Sheet { rotate: false, stages: None, first: FirstCuts::Any, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3hao_cintra2008.csv"),
    },
    Set {
        name: "sheet-u-imahori",
        kind: Kind::Sheet { rotate: false, stages: None, first: FirstCuts::Any, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3hao_imahori2005.csv"),
    },
    Set {
        name: "sheet-u-alvarez",
        kind: Kind::Sheet { rotate: false, stages: None, first: FirstCuts::Any, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3hvo_alvarez2002.csv"),
    },
    Set {
        name: "sheet-u-others",
        kind: Kind::Sheet { rotate: false, stages: None, first: FirstCuts::Any, costed: false },
        source: Source::Listed("rectangle/data_bin_packing_3hvo_others.csv"),
    },
    // Real cut lists, harvested from SketchUp models with OpenCutList (none: nothing to run).
    Set { name: "ocl-sheets", kind: Kind::Ocl { problem: "rectangleguillotine" }, source: Source::Folder("ocl") },
    Set { name: "ocl-bars", kind: Kind::Ocl { problem: "onedimensional" }, source: Source::Folder("ocl") },
    // The sheet cut lists harvested again as « Rectangle » (`scripts/packing-ocl.sh --rectangle`).
    Set { name: "ocl-rectangle", kind: Kind::Ocl { problem: "rectangle" }, source: Source::Folder("ocl-rectangle") },
];

/// What the options change: how many instances per set, the solvers' settings.
struct Options {
    first: usize,
    /// Every other instance of each set: the even ones (0, to tune settings on) or the odd
    /// ones (1, to test them on), of the real cut lists half the projects (`ocl::distinct`);
    /// `None`: all.
    split: Option<usize>,
    linear: LinearSettings,
    guillotine: GuillotineSettings,
    /// Where the real cut lists' workshop figures go, next to `--out`.
    workshop: PathBuf,
    /// How many instances are solved at once.
    jobs: usize,
}

/// A setting's name and value, from `name=value`.
fn assignment(text: &str) -> Result<(&str, &str), String> {
    text.split_once('=').ok_or_else(|| format!("{text}: not name=value"))
}

/// A setting's number.
fn num<T: std::str::FromStr>(value: &str) -> Result<T, String> {
    value.parse().map_err(|_| format!("{value}: not a number"))
}

/// Sets a bar setting by its field's name, as `--linear name=value` gives it.
fn set_linear(settings: &mut LinearSettings, text: &str) -> Result<(), String> {
    let (name, value) = assignment(text)?;
    let s = settings;
    match name {
        "passes" => s.passes = num(value)?,
        "pattern_nodes" => s.pattern_nodes = num(value)?,
        "budget" => s.budget = num(value)?,
        "local_budget" => s.local_budget = num(value)?,
        "seed" => s.seed = num(value)?,
        "power_sweep" => s.power_sweep = num(value)?,
        "power_top" => s.power_top = num(value)?,
        "power_jitter" => s.power_jitter = num(value)?,
        "most_emptied" => s.most_emptied = num(value)?,
        "sideways" => s.sideways = num(value)?,
        "triplet_budget" => s.triplet_budget = num(value)?,
        "triplet_nodes" => s.triplet_nodes = num(value)?,
        _ => return Err(format!("{name}: no such bar setting")),
    }
    Ok(())
}

/// Sets a guillotine setting by its field's name, as `--guillotine name=value` gives it.
fn set_guillotine(settings: &mut GuillotineSettings, text: &str) -> Result<(), String> {
    let (name, value) = assignment(text)?;
    let s = settings;
    match name {
        "budget" => s.budget = num(value)?,
        "stall" => s.stall = num(value)?,
        "stall_at_bound" => s.stall_at_bound = num(value)?,
        "svc_passes" => s.svc_passes = num(value)?,
        "svc_budget" => s.svc_budget = num(value)?,
        "last_budget" => s.last_budget = num(value)?,
        "strips_budget" => s.strips_budget = num(value)?,
        "gather_budget" => s.gather_budget = num(value)?,
        "seed" => s.seed = num(value)?,
        "blink" => s.blink = num(value)?,
        "ruin_share" => s.ruin_share = num(value)?,
        "ruin_most" => s.ruin_most = num(value)?,
        "shake" => s.shake = num(value)?,
        "power_sweep" => s.power_sweep = num(value)?,
        "power_top" => s.power_top = num(value)?,
        "power_jitter" => s.power_jitter = num(value)?,
        "last_most" => s.last_most = num(value)?,
        "last_draws" => s.last_draws = num(value)?,
        "last_draw_budget" => s.last_draw_budget = num(value)?,
        "polish_tolerance" => s.polish_tolerance = num(value)?,
        _ => return Err(format!("{name}: no such guillotine setting")),
    }
    Ok(())
}

/// An option's number; a missing or unreadable one panics, as befits a developer tool.
fn number<T: std::str::FromStr>(arg: Option<String>) -> T {
    arg.and_then(|a| a.parse().ok()).expect("a number after the option")
}

/// One instance's result.
struct Run {
    instance: String,
    /// The best known value, if the literature gives one.
    best_known: Option<u64>,
    bound: u64,
    ours: u64,
    millis: f64,
    /// Whether `ours`, `bound` and the reference are costs rather than counts of bins.
    costed: bool,
}

impl Run {
    fn reference(&self) -> u64 {
        self.best_known.unwrap_or(self.bound)
    }
}

fn main() -> ExitCode {
    let mut data = PathBuf::from("target/packing-data");
    let mut out = PathBuf::from("target/packing-bench/results.csv");
    let mut wanted: Vec<String> = Vec::new();
    let mut options = Options {
        first: usize::MAX,
        split: None,
        linear: LinearSettings::default(),
        guillotine: GuillotineSettings::default(),
        workshop: PathBuf::new(),
        jobs: std::thread::available_parallelism().map_or(1, |n| n.get()),
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => data = args.next().map(PathBuf::from).unwrap_or(data),
            "--out" => out = args.next().map(PathBuf::from).unwrap_or(out),
            "--first" => options.first = number(args.next()),
            "--jobs" => options.jobs = number::<usize>(args.next()).max(1),
            "--split" => {
                options.split = match args.next().as_deref() {
                    Some("train") => Some(0),
                    Some("test") => Some(1),
                    other => {
                        eprintln!("--split train or test, not {other:?}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--linear" => {
                if let Err(error) = set_linear(&mut options.linear, &args.next().unwrap_or_default()) {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            }
            "--guillotine" => {
                if let Err(error) = set_guillotine(&mut options.guillotine, &args.next().unwrap_or_default()) {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            }
            "--passes" => options.linear.passes = number(args.next()),
            "--pattern-nodes" => options.linear.pattern_nodes = number(args.next()),
            "--budget" => options.linear.budget = number(args.next()),
            "--local-budget" => options.linear.local_budget = number(args.next()),
            "--guillotine-budget" => options.guillotine.budget = number(args.next()),
            "--guillotine-stall" => options.guillotine.stall = number(args.next()),
            "--guillotine-stall-at-bound" => options.guillotine.stall_at_bound = number(args.next()),
            "--guillotine-svc-passes" => options.guillotine.svc_passes = number(args.next()),
            "--guillotine-svc-budget" => options.guillotine.svc_budget = number(args.next()),
            "--guillotine-last-budget" => options.guillotine.last_budget = number(args.next()),
            "-h" | "--help" => {
                eprintln!(
                    "usage: skraft-packing-bench [--data <dir>] [--out <file.csv>] [--first <n>] [--split train|test] [--jobs <n>] [--linear name=value]… [--guillotine name=value]… \
                     [--passes <n>] [--pattern-nodes <n>] [--budget <nodes>] [--local-budget <n>] [--guillotine-budget <n>] [--guillotine-stall <n>] [--guillotine-stall-at-bound <n>] [--guillotine-svc-passes <n>] [--guillotine-svc-budget <n>] [--guillotine-last-budget <n>] [set…]"
                );
                eprintln!("sets: {}", SETS.iter().map(|s| s.name).collect::<Vec<_>>().join(", "));
                return ExitCode::SUCCESS;
            }
            _ => wanted.push(arg),
        }
    }
    options.workshop = out.with_file_name(format!("{}-workshop.csv", out.file_stem().and_then(|s| s.to_str()).unwrap_or("results")));
    if let Some(unknown) = wanted.iter().find(|w| !SETS.iter().any(|s| s.name == w.as_str())) {
        eprintln!("unknown set {unknown}; sets: {}", SETS.iter().map(|s| s.name).collect::<Vec<_>>().join(", "));
        return ExitCode::FAILURE;
    }
    if !data.is_dir() {
        eprintln!("no data at {}: run scripts/packing-data.sh first", data.display());
        return ExitCode::FAILURE;
    }

    let mut rows = String::from("set,instance,best_known,bound,ours,millis\n");
    println!(
        "{:<22} {:>5} {:>5} {:>5} {:>5} {:>5} {:>7} {:>9} {:>6} {:>8} {:>8}",
        "set", "n", "ref", "=ref", "+1", "+2…", "extra", "extra %", "lb=ref", "mean ms", "max ms"
    );
    for set in SETS.iter().filter(|s| wanted.is_empty() || wanted.iter().any(|w| w == s.name)) {
        let runs = match run_set(&data, set, &options) {
            Ok(runs) => runs,
            Err(error) => {
                eprintln!("{}: {error}", set.name);
                return ExitCode::FAILURE;
            }
        };
        if runs.is_empty() {
            continue;
        }
        print_summary(set.name, &runs);
        for r in &runs {
            let best = r.best_known.map(|b| b.to_string()).unwrap_or_default();
            let _ = writeln!(rows, "{},{},{best},{},{},{:.3}", set.name, r.instance, r.bound, r.ours, r.millis);
        }
    }
    if let Some(dir) = out.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(error) = std::fs::write(&out, rows) {
        eprintln!("{}: {error}", out.display());
        return ExitCode::FAILURE;
    }
    println!("per instance: {}", out.display());
    if options.jobs > 1 {
        println!("{} instances solved at once: the times are under load (--jobs 1 to measure them)", options.jobs);
    }
    ExitCode::SUCCESS
}

fn print_summary(name: &str, runs: &[Run]) {
    let n = runs.len();
    let reference = if runs.iter().all(|r| r.best_known.is_some()) {
        "best"
    } else if runs.iter().all(|r| r.best_known.is_none()) {
        "bound"
    } else {
        "mixed"
    };
    let gap = |r: &Run| r.ours.saturating_sub(r.reference());
    let equal = runs.iter().filter(|r| gap(r) == 0).count();
    // Bins one or more above: meaningless for costs.
    let costed = runs.iter().any(|r| r.costed);
    let count = |test: &dyn Fn(u64) -> bool| if costed { "-".to_owned() } else { runs.iter().filter(|r| test(gap(r))).count().to_string() };
    let (one, more) = (count(&|g| g == 1), count(&|g| g >= 2));
    let extra: u64 = runs.iter().map(gap).sum();
    let total: u64 = runs.iter().map(Run::reference).sum();
    // How many references the bound reaches: those solutions are proven optimal.
    let proven = runs.iter().filter(|r| r.bound >= r.reference()).count();
    let mean = runs.iter().map(|r| r.millis).sum::<f64>() / n.max(1) as f64;
    let max = runs.iter().map(|r| r.millis).fold(0.0, f64::max);
    println!(
        "{name:<22} {n:>5} {reference:>5} {equal:>5} {one:>5} {more:>5} {extra:>7} {:>8.2}% {proven:>6} {mean:>8.2} {max:>8.2}",
        100.0 * extra as f64 / total.max(1) as f64
    );
}

fn run_set(data: &Path, set: &Set, options: &Options) -> Result<Vec<Run>, String> {
    if let (Kind::Ocl { problem }, Source::Folder(folder)) = (set.kind, &set.source) {
        return ocl::run(&data.join(folder), problem, options);
    }
    let instances: Vec<(String, PathBuf, Option<u64>)> = match set.source {
        Source::Folder(folder) => {
            let dir = data.join(folder);
            let mut names: Vec<String> = std::fs::read_dir(&dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?
                .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                .filter_map(|name| name.strip_suffix("_items.csv").map(str::to_owned))
                .collect();
            names.sort();
            names.into_iter().map(|name| (name.clone(), dir.join(name), None)).collect()
        }
        Source::Listed(list) => {
            let path = data.join(list);
            let dir = path.parent().unwrap_or(data);
            read_csv(&path)?
                .into_iter()
                .map(|row| {
                    let instance = row.get("Path").cloned().unwrap_or_default();
                    // A cost may be given with decimals: the reference is the next integer.
                    let best = row.get("Best known solution value").and_then(|v| v.parse::<f64>().ok()).map(|v| v.ceil() as u64);
                    (instance.clone(), dir.join(&instance), best)
                })
                // A row naming no instance is not one: a total, a class's mean (the end of
                // `data_bin_packing_oriented.csv`).
                .filter(|(_, base, _)| !base.as_os_str().is_empty() && with_suffix(base, "_items.csv").is_file())
                .collect()
        }
    };
    let split = |i: &usize| options.split.is_none_or(|s| i % 2 == s);
    let chosen: Vec<_> = instances.into_iter().enumerate().filter(|(i, _)| split(i)).map(|(_, x)| x).take(options.first).collect();
    let runs = parallel(&chosen, options.jobs, |(instance, base, best_known)| {
        run_instance(set.kind, instance.clone(), base, *best_known, options)
    });
    runs.into_iter().collect()
}

/// Runs `f` on each of `inputs`, `jobs` at a time, the results in the inputs' order. A solve
/// depends on nothing but its instance and settings: run at once, the solutions are the same,
/// only their times are not (docs/model/packing.md#bench).
pub fn parallel<T: Sync, R: Send>(inputs: &[T], jobs: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if jobs <= 1 || inputs.len() <= 1 {
        return inputs.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<R>> = inputs.iter().map(|_| None).collect();
    std::thread::scope(|scope| {
        let worker = || {
            let mut done = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(input) = inputs.get(i) else { break done };
                done.push((i, f(input)));
            }
        };
        let workers: Vec<_> = (0..jobs.min(inputs.len()))
            // The main thread's stack: the searches recurse.
            .map(|_| std::thread::Builder::new().stack_size(8 << 20).spawn_scoped(scope, worker).expect("a thread"))
            .collect();
        for handle in workers {
            for (i, result) in handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)) {
                results[i] = Some(result);
            }
        }
    });
    results.into_iter().map(|r| r.expect("every input run")).collect()
}

/// One instance of the literature's, solved, checked and measured.
fn run_instance(kind: Kind, instance: String, base: &Path, best_known: Option<u64>, options: &Options) -> Result<Run, String> {
    let items = read_csv(&with_suffix(&base, "_items.csv"))?;
    let bins = read_csv(&with_suffix(&base, "_bins.csv"))?;
    let bin = bins.first().ok_or_else(|| format!("{instance}: no bin"))?;
    let run = match kind {
        Kind::Linear => {
            let inst = Instance {
                stock: vec![LinearStock::format(field(bin, "X", &instance)?)],
                spacing: 0,
                margin: 0,
                keep: None,
                items: items
                    .iter()
                    .map(|row| Ok(LinearItem { length: field(row, "X", &instance)?, copies: copies(row) }))
                    .collect::<Result<_, String>>()?,
                rules: Linear,
            };
            let start = Instant::now();
            let solution = skraft_packing::solve_with(&inst, &options.linear).map_err(|e| format!("{instance}: {e:?}"))?;
            let millis = start.elapsed().as_secs_f64() * 1e3;
            skraft_packing::check(&inst, &solution).map_err(|e| format!("{instance}: solution not valid, {e:?}"))?;
            Run { instance, best_known, bound: skraft_packing::lower_bound(&inst), ours: solution.bins.len() as u64, millis, costed: false }
        }
        Kind::Ocl { .. } => unreachable!("run by ocl::run"),
        Kind::Rectangle { rotate } => {
            let inst = Instance {
                stock: vec![SheetStock::format(field(bin, "WIDTH", &instance)?, field(bin, "HEIGHT", &instance)?)],
                spacing: 0,
                margin: 0,
                keep: None,
                items: items
                    .iter()
                    .map(|row| {
                        Ok(RectItem {
                            length: field(row, "WIDTH", &instance)?,
                            width: field(row, "HEIGHT", &instance)?,
                            copies: copies(row),
                            rotate,
                        })
                    })
                    .collect::<Result<_, String>>()?,
                rules: Rectangle,
            };
            let start = Instant::now();
            let solution = skraft_packing::solve_with(&inst, &RectangleSettings { guillotine: options.guillotine })
                .map_err(|e| format!("{instance}: {e:?}"))?;
            let millis = start.elapsed().as_secs_f64() * 1e3;
            skraft_packing::check(&inst, &solution).map_err(|e| format!("{instance}: solution not valid, {e:?}"))?;
            Run { instance, best_known, bound: skraft_packing::lower_bound(&inst), ours: solution.bins.len() as u64, millis, costed: false }
        }
        Kind::Sheet { rotate, stages, first, costed } => {
            let stock = if costed {
                bins.iter()
                    .map(|row| {
                        Ok(SheetStock {
                            cost: Some(field(row, "COST", &instance)?),
                            ..SheetStock::format(field(row, "WIDTH", &instance)?, field(row, "HEIGHT", &instance)?)
                        })
                    })
                    .collect::<Result<_, String>>()?
            } else {
                vec![SheetStock::format(field(bin, "WIDTH", &instance)?, field(bin, "HEIGHT", &instance)?)]
            };
            let inst = Instance {
                stock,
                spacing: 0,
                margin: 0,
                // The best known values count a first stage without a cut.
                rules: Guillotine { stages, first_cuts: first, skip_first_stage: true, ..Guillotine::default() },
                keep: None,
                items: items
                    .iter()
                    .map(|row| {
                        Ok(RectItem {
                            length: field(row, "WIDTH", &instance)?,
                            width: field(row, "HEIGHT", &instance)?,
                            copies: copies(row),
                            rotate,
                        })
                    })
                    .collect::<Result<_, String>>()?,
            };
            let start = Instant::now();
            let solution = skraft_packing::solve_with(&inst, &options.guillotine).map_err(|e| format!("{instance}: {e:?}"))?;
            let millis = start.elapsed().as_secs_f64() * 1e3;
            skraft_packing::check(&inst, &solution).map_err(|e| format!("{instance}: solution not valid, {e:?}"))?;
            if costed {
                Run {
                    instance,
                    best_known,
                    bound: skraft_packing::cost_bound(&inst) as u64,
                    ours: inst.cost(&solution) as u64,
                    millis,
                    costed,
                }
            } else {
                Run { instance, best_known, bound: skraft_packing::lower_bound(&inst), ours: solution.bins.len() as u64, millis, costed }
            }
        }
    };
    if run.ours < run.bound || run.best_known.is_some_and(|best| run.bound > best) {
        return Err(format!("{}: a solution or a best known value below the bound", run.instance));
    }
    Ok(run)
}

fn with_suffix(base: &Path, suffix: &str) -> PathBuf {
    let mut path = base.as_os_str().to_owned();
    path.push(suffix);
    PathBuf::from(path)
}

fn field(row: &HashMap<String, String>, name: &str, instance: &str) -> Result<i64, String> {
    row.get(name).and_then(|v| v.parse().ok()).ok_or_else(|| format!("{instance}: no {name}"))
}

fn copies(row: &HashMap<String, String>) -> u32 {
    row.get("COPIES").and_then(|v| v.parse().ok()).unwrap_or(1)
}

/// A CSV of PackingSolver's: a header, then plain comma-separated values (no quotes).
fn read_csv(path: &Path) -> Result<Vec<HashMap<String, String>>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let header: Vec<String> = lines.next().unwrap_or_default().split(',').map(|h| h.trim().to_owned()).collect();
    Ok(lines.map(|line| header.iter().cloned().zip(line.split(',').map(|v| v.trim().to_owned())).collect()).collect())
}
