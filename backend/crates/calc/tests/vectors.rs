//! The vectors of `testdata/calc/`, which the browser's copy runs too (`frontend/src/lib/calc/money.test.ts`).

use kalibri_calc::{CalcError, box_price, cost_of_rounds, price_per_round, split, total};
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
