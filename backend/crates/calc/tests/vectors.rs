//! The vectors of `testdata/calc/`, which the browser's copy runs too (`frontend/src/lib/calc/money.test.ts`).

use kalibri_calc::{
    CalcError, LineAllocation, LineDemand, StockBox, allocate, box_price, consumed, cost_of_rounds,
    ledger_costs, older_box, price_per_round, split, total,
};
use serde_json::Value;

fn read(name: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../../testdata/calc/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).expect("a vector file");
    let vectors: Vec<Value> = serde_json::from_str(&text).expect("a list of vectors");
    assert!(!vectors.is_empty(), "no vectors in {name}");
    vectors
}

fn int(vector: &Value, key: &str) -> i64 {
    vector[key]
        .as_i64()
        .unwrap_or_else(|| panic!("{key} is no whole number in {vector}"))
}

fn ints(value: &Value) -> Vec<i64> {
    let list = value.as_array().expect("a list");
    list.iter()
        .map(|v| v.as_i64().expect("a whole number"))
        .collect()
}

/// The result of a call against `expected`, or against the error code of the vector.
fn check<T: PartialEq + std::fmt::Debug>(
    vector: &Value,
    got: Result<T, CalcError>,
    expected: impl FnOnce() -> T,
) {
    match vector["error"].as_str() {
        Some(code) => assert_eq!(got.map_err(CalcError::code).err(), Some(code), "{vector}"),
        None => assert_eq!(got, Ok(expected()), "{vector}"),
    }
}

#[test]
fn cost_of_rounds_follows_the_vectors() {
    for v in read("cost") {
        let got = cost_of_rounds(
            int(&v, "price"),
            int(&v, "size"),
            int(&v, "before"),
            int(&v, "rounds"),
        );
        check(&v, got, || int(&v, "cost"));
    }
}

#[test]
fn box_price_follows_the_vectors() {
    for v in read("box-price") {
        let got = box_price(int(&v, "perRound"), int(&v, "size"));
        check(&v, got, || int(&v, "price"));
    }
}

#[test]
fn price_per_round_follows_the_vectors() {
    for v in read("price-per-round") {
        let got = price_per_round(int(&v, "price"), int(&v, "size"));
        check(&v, got, || int(&v, "perRound"));
    }
}

#[test]
fn split_follows_the_vectors() {
    for v in read("split") {
        let got = split(int(&v, "total"), &ints(&v["weights"]));
        check(&v, got, || ints(&v["shares"]));
    }
}

#[test]
fn total_follows_the_vectors() {
    for v in read("total") {
        let got = total(&ints(&v["amounts"]));
        check(&v, got, || int(&v, "total"));
    }
}

#[test]
fn the_parts_of_a_box_add_up_to_its_price() {
    for size in 1..=25 {
        for price in [0, 1, 7, 99, 100, 1999] {
            for step in 1..=size {
                let sum: i64 = (0..size)
                    .step_by(usize::try_from(step).unwrap())
                    .map(|before| {
                        cost_of_rounds(price, size, before, step.min(size - before)).unwrap()
                    })
                    .sum();
                assert_eq!(sum, price, "price {price}, size {size}, step {step}");
            }
        }
    }
}

#[test]
fn a_price_per_round_survives_the_box_price_from_10_rounds_on() {
    for size in 10..=60 {
        for per_round in 0..=1000 {
            let price = box_price(per_round, size).unwrap();
            assert_eq!(price_per_round(price, size), Ok(per_round), "size {size}");
        }
    }
}

fn text(value: &Value) -> String {
    value.as_str().expect("a text").to_owned()
}

fn boxes(vector: &Value) -> Vec<StockBox<String, String>> {
    vector["boxes"]
        .as_array()
        .expect("boxes")
        .iter()
        .map(|b| StockBox {
            id: text(&b["id"]),
            product: text(&b["product"]),
            purchased: text(&b["purchased"]),
            box_no: int(b, "boxNo"),
            size: int(b, "size"),
            available: int(b, "available"),
        })
        .collect()
}

fn pairs(value: &Value) -> Vec<(String, i64)> {
    value
        .as_array()
        .expect("a list of pairs")
        .iter()
        .map(|pair| (text(&pair[0]), pair[1].as_i64().expect("a whole number")))
        .collect()
}

/// A line of a vector: `rounds`, or `shots` with `defective` (0 if left out), `consumed` and
/// `reusable` as the form sends them.
fn demand(line: &Value) -> Result<LineDemand<String>, CalcError> {
    let rounds = if line.get("shots").is_some() {
        consumed(
            int(line, "shots"),
            line["defective"].as_i64().unwrap_or(0),
            line["consumed"].as_i64(),
            line["reusable"].as_bool().expect("reusable"),
        )?
    } else {
        int(line, "rounds")
    };
    Ok(LineDemand {
        product: text(&line["product"]),
        rounds,
        chosen: line.get("chosen").map(pairs),
        previous: line
            .get("previous")
            .map_or_default(|p| p.as_array().expect("previous").iter().map(text).collect()),
    })
}

#[test]
fn allocation_follows_the_vectors() {
    for v in read("allocation") {
        let lines: Result<Vec<_>, _> = v["lines"].as_array().unwrap().iter().map(demand).collect();
        let got = lines.and_then(|lines| allocate(&boxes(&v), &lines));
        check(&v, got, || {
            v["result"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| LineAllocation {
                    takes: pairs(&r["takes"]),
                    unallocated: int(r, "unallocated"),
                })
                .collect()
        });
    }
}

#[test]
fn consumed_follows_the_vectors() {
    for v in read("consumed") {
        let got = consumed(
            int(&v, "shots"),
            int(&v, "defective"),
            v["typed"].as_i64(),
            v["reusable"].as_bool().unwrap(),
        );
        check(&v, got, || int(&v, "consumed"));
    }
}

#[test]
fn ledger_costs_follow_the_vectors() {
    for v in read("ledger-cost") {
        let got = ledger_costs(int(&v, "price"), int(&v, "size"), &ints(&v["rounds"]));
        check(&v, got, || ints(&v["costs"]));
    }
}

#[test]
fn older_box_follows_the_vectors() {
    for v in read("older-box") {
        let chosen: Vec<String> = v["chosen"].as_array().unwrap().iter().map(text).collect();
        let got = older_box(&boxes(&v), &chosen, &text(&v["box"]));
        assert_eq!(got, v["older"].as_str().map(str::to_owned), "{v}");
    }
}

#[test]
fn a_box_taken_by_sessions_costs_its_price_whatever_the_parts() {
    for size in 1..=20 {
        for price in [0, 1, 7, 99, 100, 1999] {
            for step in 1..=size {
                let mut rounds = Vec::new();
                let mut left = size;
                while left > 0 {
                    let n = step.min(left);
                    rounds.push(-n);
                    left -= n;
                }
                let costs = ledger_costs(price, size, &rounds).unwrap();
                assert_eq!(
                    costs.iter().sum::<i64>(),
                    price,
                    "price {price}, size {size}"
                );
            }
        }
    }
}
