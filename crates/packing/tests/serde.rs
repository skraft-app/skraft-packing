//! The instances and solutions go through `serde` unchanged (feature `serde`).
#![cfg(feature = "serde")]

use skraft_packing::linear::{Linear, LinearItem, LinearStock};
use skraft_packing::sheet::guillotine::Guillotine;
use skraft_packing::sheet::rectangle::Rectangle;
use skraft_packing::sheet::{RectItem, SheetStock};
use skraft_packing::{Instance, Problem, Solution, solve};

fn round_trip<P>(instance: Instance<P>)
where
    P: Problem + serde::Serialize + serde::de::DeserializeOwned,
    P::Stock: serde::Serialize + serde::de::DeserializeOwned,
    P::Item: serde::Serialize + serde::de::DeserializeOwned,
    P::Keep: serde::Serialize + serde::de::DeserializeOwned,
    P::Layout: serde::Serialize + serde::de::DeserializeOwned,
{
    let solution = solve(&instance).unwrap();
    let back: Instance<P> = serde_json::from_str(&serde_json::to_string(&instance).unwrap()).unwrap();
    assert_eq!(back, instance);
    let back: Solution<P> = serde_json::from_str(&serde_json::to_string(&solution).unwrap()).unwrap();
    assert_eq!(back, solution);
}

fn sheets<P: Problem<Stock = SheetStock, Item = RectItem, Keep = (i64, i64)>>(rules: P) -> Instance<P> {
    Instance {
        stock: vec![SheetStock::format(2500, 1250)],
        spacing: 4,
        margin: 10,
        keep: Some((0, 0)),
        items: vec![
            RectItem { length: 800, width: 400, copies: 3, rotate: true },
            RectItem { length: 600, width: 300, copies: 2, rotate: false },
        ],
        rules,
    }
}

#[test]
fn guillotine_round_trips() {
    round_trip(sheets(Guillotine { stages: Some(3), ..Guillotine::default() }));
}

#[test]
fn rectangle_round_trips() {
    round_trip(sheets(Rectangle));
}

#[test]
fn linear_round_trips() {
    round_trip(Instance {
        stock: vec![LinearStock::format(2400)],
        spacing: 4,
        margin: 0,
        keep: Some(100),
        items: vec![LinearItem { length: 700, copies: 4 }, LinearItem { length: 350, copies: 2 }],
        rules: Linear,
    });
}
