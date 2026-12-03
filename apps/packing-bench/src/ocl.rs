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
//! (254 in a metric model: tenths of a millimetre), truncated. A solution is measured by its cost:
//! each bin's price where OCL has one, else its area — PackingSolver's own default. Pieces no
//! stock holds are left out, as OCL leaves them unplaced.
//!
//! A cut list harvested several times (a model and its backup) runs once, and `--split` keeps a
//! project whole: the models sharing a cut list, one through another (`distinct`).

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use serde_json::Value;
use skraft_packing::linear::{Linear, LinearItem, LinearStock};
use skraft_packing::sheet::guillotine::{self, FirstCuts, Guillotine};
use skraft_packing::sheet::rectangle::{Rectangle, RectangleSettings};
use skraft_packing::sheet::{RectItem, SheetStock};
use skraft_packing::{Cost, Instance, Length, Solution};

use crate::{Options, Run};

/// The cut lists of `dir` of one of PackingSolver's problem types, run and measured against OCL.
pub fn run(dir: &Path, problem: &str, options: &Options) -> Result<Vec<Run>, String> {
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
    let mut workshop: Vec<(String, Workshop, Workshop)> = Vec::new();
    let mut lists = Vec::with_capacity(paths.len());
    for path in paths {
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let json: Value = serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?;
        lists.push((name, json));
    }
    let keys: Vec<(String, String)> = lists.iter().map(|(name, json)| (name.clone(), json["input"].to_string())).collect();
    let halves = distinct(&keys);
    let chosen: Vec<(String, Value)> = lists
        .into_iter()
        .zip(halves)
        .filter(|(_, half)| half.is_some_and(|h| options.split.is_none_or(|s| h == s)))
        .map(|(list, _)| list)
        .filter(|(_, json)| json["input"]["problem_type"].as_str() == Some(problem))
        .take(options.first)
        .collect();
    let done = crate::parallel(&chosen, options.jobs, |(name, json)| match problem {
        "rectangleguillotine" => run_sheets(name, json, options),
        "rectangle" => Ok((run_rectangle(name, json, options)?, None)),
        _ => Ok((run_bars(name, json, options)?, None)),
    });
    for ((name, _), result) in chosen.iter().zip(done) {
        let (run, compared) = result?;
        if let Some((ours, ocl)) = compared {
            workshop.push((name.clone(), ours, ocl));
        }
        runs.push(run);
    }
    if !workshop.is_empty() {
        print_workshop(&workshop, &options.workshop);
    }
    Ok(runs)
}

/// For each cut list (its file's name, `<model>-<n>`, and its input), in the names' order: the
/// half of the corpus it is in, or `None` for a copy of one before it. Models sharing a cut list,
/// one through another, are one project, whole in one half: the parity of the smallest of its
/// models' hashes. A harvest moves a project only when a model joins it, not when others come.
fn distinct(lists: &[(String, String)]) -> Vec<Option<usize>> {
    fn model(name: &str) -> &str {
        name.split('-').next().unwrap_or(name)
    }
    fn root<'a>(parents: &BTreeMap<&'a str, &'a str>, mut m: &'a str) -> &'a str {
        while parents[m] != m {
            m = parents[m];
        }
        m
    }
    let mut parents: BTreeMap<&str, &str> = lists.iter().map(|(name, _)| (model(name), model(name))).collect();
    // Each input's first list.
    let mut firsts: BTreeMap<&str, &str> = BTreeMap::new();
    let mut copies = Vec::with_capacity(lists.len());
    for (name, input) in lists {
        let first = *firsts.entry(input).or_insert(name);
        copies.push(first != name);
        let (a, b) = (root(&parents, model(first)), root(&parents, model(name)));
        parents.insert(a.max(b), a.min(b));
    }
    let half = |name: &str| u32::from_str_radix(root(&parents, model(name)), 16).unwrap_or(0) as usize % 2;
    lists.iter().zip(copies).map(|((name, _), copy)| (!copy).then(|| half(name))).collect()
}

/// What a solution means in the workshop: its saw cuts (the trims' apart), their length, and its
/// offcuts — the largest one first, the one a solution with leftovers makes as large as it can.
#[derive(Default, Clone, Copy)]
struct Workshop {
    cuts: u64,
    /// The cuts of stages 1, 2, 3 and past them.
    by_stage: [u64; 4],
    /// In millimetres.
    cut_length: f64,
    offcuts: u64,
    /// In square metres.
    largest_offcut: f64,
}

/// Ours against OCL's, in all, then cut list by cut list in `path` (`<out>-workshop.csv`).
fn print_workshop(rows: &[(String, Workshop, Workshop)], path: &Path) {
    let total = |f: &dyn Fn(&Workshop) -> f64, ours: bool| rows.iter().map(|(_, o, c)| f(if ours { o } else { c })).sum::<f64>();
    let line = |what: &str, f: &dyn Fn(&Workshop) -> f64| {
        let (o, c) = (total(f, true), total(f, false));
        println!("  {what:<26} ours {o:>12.1}  ocl {c:>12.1}  ({:+.1} %)", 100.0 * (o - c) / c.max(1e-9));
    };
    line("saw cuts", &|w| w.cuts as f64);
    for (stage, name) in ["  of stage 1", "  of stage 2", "  of stage 3", "  past them"].iter().enumerate() {
        line(name, &|w| w.by_stage[stage] as f64);
    }
    line("cut length (m)", &|w| w.cut_length / 1000.0);
    line("offcuts", &|w| w.offcuts as f64);
    line("largest offcuts (m², sum)", &|w| w.largest_offcut);
    let larger = rows.iter().filter(|(_, o, c)| o.largest_offcut > c.largest_offcut * 1.001).count();
    let smaller = rows.iter().filter(|(_, o, c)| o.largest_offcut < c.largest_offcut * 0.999).count();
    println!("  largest offcut: ours larger on {larger}, smaller on {smaller} of {}", rows.len());
    let mut csv = String::from(
        "instance,stages,ocl_stages,cuts,ocl_cuts,cut_length_mm,ocl_cut_length_mm,offcuts,ocl_offcuts,largest_m2,ocl_largest_m2\n",
    );
    for (name, o, c) in rows {
        csv.push_str(&format!(
            "{name},{},{},{},{},{:.1},{:.1},{},{},{:.4},{:.4}\n",
            o.by_stage.map(|n| n.to_string()).join("/"),
            c.by_stage.map(|n| n.to_string()).join("/"),
            o.cuts,
            c.cuts,
            o.cut_length,
            c.cut_length,
            o.offcuts,
            c.offcuts,
            o.largest_offcut,
            c.largest_offcut
        ));
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, csv);
}

/// Our solution's workshop figures, lengths in the instance's units (`per_mm` of them a
/// millimetre).
fn ours(instance: &Instance<Guillotine>, solution: &Solution<Guillotine>, per_mm: f64) -> Workshop {
    let cuts: Vec<guillotine::SawCut> = solution.bins.iter().flat_map(|s| s.layout.cuts()).collect();
    let offcuts = guillotine::offcuts(instance, solution);
    let mut by_stage = [0u64; 4];
    for cut in &cuts {
        by_stage[(cut.stage as usize).clamp(1, 4) - 1] += 1;
    }
    Workshop {
        cuts: cuts.len() as u64,
        by_stage,
        cut_length: cuts.iter().map(|c| c.length as f64).sum::<f64>() / per_mm,
        offcuts: offcuts.len() as u64,
        largest_offcut: offcuts.iter().map(|o| o.length as f64 * o.width as f64).fold(0.0, f64::max) / (per_mm * per_mm * 1e6),
    }
}

/// OCL's solution's workshop figures, from the layouts harvested (inches), each as many times as
/// bins repeat it; `None` for a cut list harvested without them.
fn theirs(json: &Value) -> Option<Workshop> {
    const MM: f64 = 25.4;
    let bins = json["ocl"]["bins"].as_array()?;
    let mut w = Workshop::default();
    for bin in bins {
        let count = bin["count"].as_u64().unwrap_or(1);
        for cut in bin["cuts"].as_array()?.iter().filter(|c| c["depth"].as_i64().unwrap_or(1) > 0) {
            w.cuts += count;
            w.by_stage[(cut["depth"].as_u64().unwrap_or(1) as usize).clamp(1, 4) - 1] += count;
            w.cut_length += count as f64 * cut["length"].as_f64().unwrap_or(0.0) * MM;
        }
        for leftover in bin["leftovers"].as_array()? {
            w.offcuts += count;
            let area = leftover["length"].as_f64().unwrap_or(0.0) * leftover["width"].as_f64().unwrap_or(0.0) * MM * MM / 1e6;
            w.largest_offcut = w.largest_offcut.max(area);
        }
    }
    Some(w)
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

/// What OCL's solution costs: the bins it used of each type, at our stocks' costs.
fn ocl_cost(json: &Value, costs: &[Cost]) -> Result<u64, String> {
    let used = json["ocl"]["bins_per_type"].as_array().ok_or("no bins_per_type")?;
    Ok(used.iter().zip(costs).map(|(n, &c)| n.as_u64().unwrap_or(0) * c as u64).sum())
}

fn run_sheets(name: &str, json: &Value, options: &Options) -> Result<(Run, Option<(Workshop, Workshop)>), String> {
    let units = Units::of(json);
    let instance = &json["input"]["instance"];
    let parameters = &instance["parameters"];
    let bins = instance["bin_types"].as_array().ok_or_else(|| format!("{name}: no bin types"))?;
    // One margin around the sheet: OCL gives the same on every side.
    let margin = bins.first().map_or(0, |b| units.length(&b["left_trim"]));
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
    // OCL's sizes to keep, else every offcut: the largest made as large as can be, as
    // PackingSolver's leftovers objective does.
    let keep = match (parameters.get("keep_width"), parameters.get("keep_height")) {
        (Some(l), Some(w)) => Some((units.length(l), units.length(w))),
        _ => Some((0, 0)),
    };
    let items = instance["item_types"]
        .as_array()
        .ok_or_else(|| format!("{name}: no item types"))?
        .iter()
        .map(|i| RectItem {
            length: units.length(&i["width"]),
            width: units.length(&i["height"]),
            copies: i["copies"].as_u64().unwrap_or(1) as u32,
            rotate: !i["oriented"].as_bool().unwrap_or(false),
        })
        .collect();
    let (items, out) = placeable(
        items,
        |item: &RectItem| {
            stock.iter().any(|s| {
                let (l, w) = (s.length - 2 * margin, s.width - 2 * margin);
                (item.length <= l && item.width <= w) || (item.rotate && item.width <= l && item.length <= w)
            })
        },
        |item| item.copies,
    );
    unplaced(name, json, out)?;
    let inst = Instance {
        stock,
        spacing: units.length(&parameters["cut_thickness"]),
        margin,
        // As PackingSolver, whose solutions are the reference: its first stage may have no cut.
        rules: Guillotine {
            stages: parameters["number_of_stages"].as_u64().map(|n| n as u32),
            first_cuts,
            skip_first_stage: true,
            ..Guillotine::default()
        },
        keep,
        items,
    };
    let costs: Vec<Cost> = inst.stock.iter().map(|s| s.cost()).collect();
    let start = Instant::now();
    let solution = skraft_packing::solve_with(&inst, &options.guillotine).map_err(|e| format!("{name}: {e:?}"))?;
    let millis = start.elapsed().as_secs_f64() * 1e3;
    skraft_packing::check(&inst, &solution).map_err(|e| format!("{name}: solution not valid, {e:?}"))?;
    let compared = theirs(json).map(|t| (ours(&inst, &solution, units.0 / 25.4), t));
    let run = Run {
        instance: name.to_owned(),
        best_known: Some(ocl_cost(json, &costs).map_err(|e| format!("{name}: {e}"))?),
        bound: skraft_packing::cost_bound(&inst) as u64,
        ours: inst.cost(&solution) as u64,
        millis,
        costed: true,
    };
    Ok((run, compared))
}

/// A sheet cut list laid freely: PackingSolver's `rectangle`, the margin and the spacing as
/// OpenCutList gives them (`fake_trimming`, `fake_spacing`, docs/model/packing.md#free-placement).
fn run_rectangle(name: &str, json: &Value, options: &Options) -> Result<Run, String> {
    let units = Units::of(json);
    let instance = &json["input"]["instance"];
    let parameters = &instance["parameters"];
    let bins = instance["bin_types"].as_array().ok_or_else(|| format!("{name}: no bin types"))?;
    let stock: Vec<SheetStock> = bins
        .iter()
        .map(|b| SheetStock {
            copies: copies(&b["copies"]),
            cost: price(&b["cost"]),
            ..SheetStock::format(units.length(&b["width"]), units.length(&b["height"]))
        })
        .collect();
    let margin = units.length(&parameters["fake_trimming"]);
    let items = instance["item_types"]
        .as_array()
        .ok_or_else(|| format!("{name}: no item types"))?
        .iter()
        .map(|i| RectItem {
            length: units.length(&i["width"]),
            width: units.length(&i["height"]),
            copies: i["copies"].as_u64().unwrap_or(1) as u32,
            rotate: !i["oriented"].as_bool().unwrap_or(false),
        })
        .collect();
    let (items, out) = placeable(
        items,
        |item: &RectItem| {
            stock.iter().any(|s| {
                let (l, w) = (s.length - 2 * margin, s.width - 2 * margin);
                (item.length <= l && item.width <= w) || (item.rotate && item.width <= l && item.length <= w)
            })
        },
        |item| item.copies,
    );
    unplaced(name, json, out)?;
    let inst = Instance { stock, spacing: units.length(&parameters["fake_spacing"]), margin, keep: Some((0, 0)), items, rules: Rectangle };
    let costs: Vec<Cost> = inst.stock.iter().map(|s| s.cost()).collect();
    let start = Instant::now();
    let solution =
        skraft_packing::solve_with(&inst, &RectangleSettings { guillotine: options.guillotine }).map_err(|e| format!("{name}: {e:?}"))?;
    let millis = start.elapsed().as_secs_f64() * 1e3;
    skraft_packing::check(&inst, &solution).map_err(|e| format!("{name}: solution not valid, {e:?}"))?;
    Ok(Run {
        instance: name.to_owned(),
        best_known: Some(ocl_cost(json, &costs).map_err(|e| format!("{name}: {e}"))?),
        bound: skraft_packing::cost_bound(&inst) as u64,
        ours: inst.cost(&solution) as u64,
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
    let margin = units.length(&parameters["fake_trimming"]);
    let (items, out) = placeable(items, |item: &LinearItem| stock.iter().any(|s| item.length <= s.length - 2 * margin), |item| item.copies);
    unplaced(name, json, out)?;
    let inst = Instance { stock, spacing: units.length(&parameters["fake_spacing"]), margin, keep: None, items, rules: Linear };
    let costs: Vec<Cost> = inst.stock.iter().map(|s| s.cost()).collect();
    let start = Instant::now();
    let solution = skraft_packing::solve_with(&inst, &options.linear).map_err(|e| format!("{name}: {e:?}"))?;
    let millis = start.elapsed().as_secs_f64() * 1e3;
    skraft_packing::check(&inst, &solution).map_err(|e| format!("{name}: solution not valid, {e:?}"))?;
    Ok(Run {
        instance: name.to_owned(),
        best_known: Some(ocl_cost(json, &costs).map_err(|e| format!("{name}: {e}"))?),
        bound: skraft_packing::cost_bound(&inst) as u64,
        ours: inst.cost(&solution) as u64,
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

#[cfg(test)]
mod tests {
    use super::distinct;

    fn lists(lists: &[(&str, &str)]) -> Vec<(String, String)> {
        lists.iter().map(|&(name, input)| (name.to_owned(), input.to_owned())).collect()
    }

    #[test]
    fn copies_run_once_and_projects_stay_whole() {
        // 01 and 03 share « a », 03 and 06 « c »: one project, in 01's half. 08 is another.
        let corpus = [("01-1", "a"), ("03-1", "a"), ("03-2", "c"), ("06-1", "c"), ("06-2", "d"), ("08-1", "e")];
        assert_eq!(distinct(&lists(&corpus)), [Some(1), None, Some(1), None, Some(1), Some(0)]);
    }

    #[test]
    fn another_project_moves_none() {
        assert_eq!(distinct(&lists(&[("03-1", "a"), ("08-1", "b")])), [Some(1), Some(0)]);
        assert_eq!(distinct(&lists(&[("02-1", "z"), ("03-1", "a"), ("08-1", "b")])), [Some(0), Some(1), Some(0)]);
    }
}
