//! Real cut lists from OpenCutList (docs/model/packing.md#bench): each a JSON file of
//! `target/packing-data/ocl`, harvested from SketchUp models by OCL's own packing worker
//! (`scripts/packing-ocl/`). It holds the input OCL gave PackingSolver, untouched, and what
//! PackingSolver made of it: the bins of each type it used, and its time.
//!
//! ```json
//! { "input": { "problem_type": "rectangleguillotine", "parameters": { "length_truncate_factor": 254 },
//!              "instance": { "objective": "…", "parameters": { … }, "bin_types": [ … ], "item_types": [ … ] } },
//!   "ocl": { "bins_per_type": [ 3, 0 ], "seconds": 1.2 } }
//! ```
//!
//! Lengths are SketchUp's inches, made integers as PackingSolver makes them: times the factor
//! (254 in a metric model: tenths of a millimetre), truncated. A plan is measured by its cost:
//! each bin's price where OCL has one, else its area — PackingSolver's own default. Pieces no
//! stock holds are left out, as OCL leaves them unplaced.

use std::path::Path;
use std::time::Instant;

use serde_json::Value;
use skraft_packing::linear::{self, LinearInstance, LinearItem, LinearStock};
use skraft_packing::sheet::{self, FirstCuts, SheetInstance, SheetItem, SheetStock};
use skraft_packing::{Cost, Length};

use crate::{Options, Run};

/// The cut lists of `dir` for sheets (`sheets`) or for bars, run and measured against OCL.
pub fn run(dir: &Path, sheets: bool, options: &Options) -> Result<Vec<Run>, String> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "json"))
        .collect();
    paths.sort();
    let mut runs = Vec::new();
    for path in paths.into_iter() {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let json: Value = serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?;
        let problem = json["input"]["problem_type"].as_str().unwrap_or_default();
        let run = match (problem, sheets) {
            ("rectangleguillotine", true) => run_sheets(&name, &json, options)?,
            ("onedimensional", false) => run_bars(&name, &json, options)?,
            _ => continue,
        };
        runs.push(run);
        if runs.len() >= options.first {
            break;
        }
    }
    Ok(runs)
}

/// A length of OCL's, in inches, as PackingSolver makes it an integer.
struct Units(f64);

impl Units {
    fn of(json: &Value) -> Units {
        Units(json["input"]["parameters"]["length_truncate_factor"].as_f64().unwrap_or(254.0))
    }

    /// Truncated past a hair, so that 19.2913376… inches times 254 (4899.999…) is 4900.
    fn length(&self, value: &Value) -> Length {
        (value.as_f64().unwrap_or(0.0) * self.0 + 1e-6).floor() as Length
    }
}

/// A price of OCL's, in cents; `None` when it has none (-1: the bin's area, PackingSolver's
/// default).
fn price(value: &Value) -> Option<Cost> {
    value.as_f64().filter(|&c| c > 0.0).map(|c| (c * 100.0).round() as Cost)
}

/// `-1`: as many as needed.
fn copies(value: &Value) -> Option<u32> {
    value.as_i64().filter(|&n| n >= 0).map(|n| n as u32)
}

/// What OCL's plan costs: the bins it used of each type, at our stocks' costs.
fn ocl_cost(json: &Value, costs: &[Cost]) -> Result<u64, String> {
    let used = json["ocl"]["bins_per_type"].as_array().ok_or("no bins_per_type")?;
    Ok(used.iter().zip(costs).map(|(n, &c)| n.as_u64().unwrap_or(0) * c as u64).sum())
}

fn run_sheets(name: &str, json: &Value, options: &Options) -> Result<Run, String> {
    let units = Units::of(json);
    let instance = &json["input"]["instance"];
    let parameters = &instance["parameters"];
    let bins = instance["bin_types"].as_array().ok_or_else(|| format!("{name}: no bin types"))?;
    // One trim around the sheet: OCL gives the same on every side.
    let trim = bins.first().map_or(0, |b| units.length(&b["left_trim"]));
    let stock: Vec<SheetStock> = bins
        .iter()
        .map(|b| SheetStock {
            copies: copies(&b["copies"]),
            cost: price(&b["cost"]),
            ..SheetStock::format(units.length(&b["width"]), units.length(&b["height"]))
        })
        .collect();
    let first_cuts = match parameters["first_stage_orientation"].as_str().unwrap_or("any") {
        "horizontal" => FirstCuts::AcrossWidth,
        "vertical" => FirstCuts::AcrossLength,
        _ => FirstCuts::Any,
    };
    let keep = match (parameters.get("keep_width"), parameters.get("keep_height")) {
        (Some(l), Some(w)) => Some((units.length(l), units.length(w))),
        _ => None,
    };
    let items = instance["item_types"]
        .as_array()
        .ok_or_else(|| format!("{name}: no item types"))?
        .iter()
        .map(|i| SheetItem {
            length: units.length(&i["width"]),
            width: units.length(&i["height"]),
            copies: i["copies"].as_u64().unwrap_or(1) as u32,
            rotate: !i["oriented"].as_bool().unwrap_or(false),
        })
        .collect();
    let (items, out) = placeable(
        items,
        |item: &SheetItem| {
            stock.iter().any(|s| {
                let (l, w) = (s.length - 2 * trim, s.width - 2 * trim);
                (item.length <= l && item.width <= w) || (item.rotate && item.width <= l && item.length <= w)
            })
        },
        |item| item.copies,
    );
    unplaced(name, json, out)?;
    let inst = SheetInstance {
        stock,
        kerf: units.length(&parameters["cut_thickness"]),
        trim,
        stages: parameters["number_of_stages"].as_u64().map(|n| n as u32),
        first_cuts,
        keep,
        items,
    };
    let costs: Vec<Cost> = inst.stock.iter().map(|s| s.cost()).collect();
    let start = Instant::now();
    let plan = sheet::solve_with(&inst, &options.sheet).map_err(|e| format!("{name}: {e:?}"))?;
    let millis = start.elapsed().as_secs_f64() * 1e3;
    sheet::check(&inst, &plan).map_err(|e| format!("{name}: plan not valid, {e:?}"))?;
    Ok(Run {
        instance: name.to_owned(),
        best_known: Some(ocl_cost(json, &costs).map_err(|e| format!("{name}: {e}"))?),
        bound: sheet::cost_bound(&inst) as u64,
        ours: inst.cost(&plan) as u64,
        millis,
        costed: true,
    })
}

fn run_bars(name: &str, json: &Value, options: &Options) -> Result<Run, String> {
    let units = Units::of(json);
    let instance = &json["input"]["instance"];
    let parameters = &instance["parameters"];
    let bins = instance["bin_types"].as_array().ok_or_else(|| format!("{name}: no bin types"))?;
    let stock: Vec<LinearStock> = bins
        .iter()
        .map(|b| LinearStock { copies: copies(&b["copies"]), cost: price(&b["cost"]), ..LinearStock::format(units.length(&b["width"])) })
        .collect();
    let items = instance["item_types"]
        .as_array()
        .ok_or_else(|| format!("{name}: no item types"))?
        .iter()
        .map(|i| LinearItem { length: units.length(&i["width"]), copies: i["copies"].as_u64().unwrap_or(1) as u32 })
        .collect();
    let trim = units.length(&parameters["fake_trimming"]);
    let (items, out) = placeable(items, |item: &LinearItem| stock.iter().any(|s| item.length <= s.length - 2 * trim), |item| item.copies);
    unplaced(name, json, out)?;
    let inst = LinearInstance { stock, kerf: units.length(&parameters["fake_spacing"]), trim, keep: None, items };
    let costs: Vec<Cost> = inst.stock.iter().map(|s| s.cost()).collect();
    let start = Instant::now();
    let plan = linear::solve_with(&inst, &options.linear).map_err(|e| format!("{name}: {e:?}"))?;
    let millis = start.elapsed().as_secs_f64() * 1e3;
    linear::check(&inst, &plan).map_err(|e| format!("{name}: plan not valid, {e:?}"))?;
    Ok(Run {
        instance: name.to_owned(),
        best_known: Some(ocl_cost(json, &costs).map_err(|e| format!("{name}: {e}"))?),
        bound: linear::cost_bound(&inst) as u64,
        ours: inst.cost(&plan) as u64,
        millis,
        costed: true,
    })
}

/// The items some stock holds, and how many pieces none does.
fn placeable<T>(items: Vec<T>, fits: impl Fn(&T) -> bool, copies: impl Fn(&T) -> u32) -> (Vec<T>, u64) {
    let (kept, out): (Vec<T>, Vec<T>) = items.into_iter().partition(|item| fits(item));
    let out = out.iter().map(|item| u64::from(copies(item))).sum();
    (kept, out)
}

/// Fails unless OCL left pieces unplaced exactly when some no stock holds. Not how many: OCL
/// counts the model's parts, and an item of its input may be several (a grain group).
fn unplaced(name: &str, json: &Value, out: u64) -> Result<(), String> {
    let ocl = json["ocl"]["unplaced_items"].as_u64().unwrap_or(0);
    if (ocl > 0) == (out > 0) { Ok(()) } else { Err(format!("{name}: {out} pieces no stock holds, OCL left {ocl} unplaced")) }
}
