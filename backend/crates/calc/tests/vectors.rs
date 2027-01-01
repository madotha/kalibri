//! The vectors of `testdata/calc/`, which the browser's copy runs too (`frontend/src/lib/calc/money.test.ts`);
//! those of the statistics only here (the browser computes none of them).

use kalibri_calc::{
    AmmoSource, CalcError, CostLine, Event, LineAllocation, LineDemand, Reach, Section, Settlement,
    SettlementBox, Shares, ShotLine, Split, StockBox, Sum, allocate, box_price, consumed,
    cost_of_rounds, cost_per_shot, ledger_costs, older_box, price_per_round,
    purchase_price_per_round, reach, settle, split, total,
};
use serde_json::{Value, json};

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

fn index(value: &Value) -> usize {
    usize::try_from(value.as_u64().expect("a place in a list")).expect("a place")
}

/// The event of a settlement vector (the shape of `frontend/src/lib/calc/settlement.ts`).
fn event(v: &Value) -> Event {
    let list = |key: &str| v[key].as_array().expect(key).clone();
    Event {
        participants: index(&v["participants"]),
        self_index: index(&v["self"]),
        include_self: v["includeSelf"].as_bool().expect("includeSelf"),
        boxes: list("boxes")
            .iter()
            .map(|b| SettlementBox {
                price_rappen: b["price"].as_i64(),
                size: int(b, "size"),
            })
            .collect(),
        lines: list("lines")
            .iter()
            .map(|l| ShotLine {
                participant: index(&l["participant"]),
                shots: int(l, "shots"),
                source: match l.get("takes") {
                    Some(takes) => AmmoSource::Stock(
                        takes
                            .as_array()
                            .expect("takes")
                            .iter()
                            .map(|t| (index(&t[0]), t[1].as_i64().expect("rounds")))
                            .collect(),
                    ),
                    None => AmmoSource::Foreign(l["price"].as_i64()),
                },
            })
            .collect(),
        prep_rates: ints(&v["prepRates"]),
        cost_lines: list("costLines")
            .iter()
            .map(|c| CostLine {
                section: match c["section"].as_str() {
                    Some("service") => Section::Service,
                    Some("other") => Section::Other,
                    other => panic!("section {other:?}"),
                },
                quantity_milli: c["quantity"].as_i64().unwrap_or(0),
                unit_price_rappen: c["unitPrice"].as_i64().unwrap_or(0),
                split: match c["split"].as_str() {
                    Some("by_shots") => Split::ByShots,
                    Some("equal") => Split::Equal(
                        c["included"]
                            .as_array()
                            .expect("included")
                            .iter()
                            .map(|t| t.as_bool().expect("a tick"))
                            .collect(),
                    ),
                    Some("direct") => Split::Direct(ints(&c["amounts"])),
                    other => panic!("split {other:?}"),
                },
            })
            .collect(),
    }
}

fn shares_json(l: &Shares) -> serde_json::Map<String, Value> {
    let mut map = serde_json::Map::new();
    map.insert("total".into(), json!(l.total));
    map.insert("shares".into(), json!(l.shares));
    map.insert("checksum".into(), json!(l.checksum));
    if let Some(error) = l.error {
        map.insert("error".into(), json!(error.code()));
    }
    map
}

fn sum_json(s: &Sum) -> Value {
    json!({"total": s.total, "shares": s.shares})
}

/// A settlement in the shape of the vectors.
fn settlement_json(s: &Settlement) -> Value {
    json!({
        "shots": s.shots,
        "boxes": s.boxes.iter().map(|b| {
            let mut map = serde_json::Map::new();
            map.insert("rounds".into(), json!(b.rounds));
            map.insert("withoutPrice".into(), json!(b.without_price));
            map.extend(shares_json(&b.line));
            Value::Object(map)
        }).collect::<Vec<_>>(),
        "foreign": s.foreign.iter().map(|(at, l)| {
            let mut map = serde_json::Map::new();
            map.insert("line".into(), json!(at));
            map.extend(shares_json(l));
            Value::Object(map)
        }).collect::<Vec<_>>(),
        "preparation": s.preparation.as_ref().map(|l| Value::Object(shares_json(l))),
        "costLines": s.cost_lines.iter().map(|l| Value::Object(shares_json(l))).collect::<Vec<_>>(),
        "subtotals": {
            "ammunition": sum_json(&s.subtotals.ammunition),
            "preparation": sum_json(&s.subtotals.preparation),
            "services": sum_json(&s.subtotals.services),
            "other": sum_json(&s.subtotals.other),
        },
        "total": sum_json(&s.total),
        "checksum": s.checksum,
        "complete": s.complete,
    })
}

#[test]
fn settlement_follows_the_vectors() {
    for v in read("settlement") {
        let got = settle(&event(&v)).map(|s| settlement_json(&s));
        check(&v, got, || v["result"].clone());
    }
}

#[test]
fn the_reference_settlement_matches_the_concept() {
    // data-model.md 7.3, worked out by hand: Self, B, C, D.
    let v = &read("settlement")[0];
    let s = settle(&event(v)).unwrap();
    assert_eq!(s.shots, [68, 56, 37, 0]);
    assert_eq!(s.subtotals.ammunition.total, 9403);
    assert_eq!(s.subtotals.ammunition.shares, [4164, 3539, 1700, 0]);
    assert_eq!(s.cost_lines[0].shares, [6000, 6000, 6000, 0]);
    assert_eq!(s.preparation.unwrap().shares, [3168, 2609, 1723, 0]);
    assert_eq!(s.total.total, 34903);
    assert_eq!(s.total.shares, [13332, 12148, 9423, 0]);
    assert_eq!(s.checksum, 0);
}

#[test]
fn every_line_of_a_settlement_adds_up() {
    // Boxes of awkward prices and sizes, shots and ticks in many mixes: every line that could be
    // split has a checksum of 0, and so has the whole.
    for price in [0, 1, 7, 99, 1999, 3333] {
        for size in [1, 3, 7, 50] {
            for mix in 0..64_i64 {
                let shots: Vec<i64> = (0..4).map(|p| (mix >> p) % 3 * (p + 1)).collect();
                let lines = shots
                    .iter()
                    .enumerate()
                    .filter(|&(_, &n)| n > 0)
                    .map(|(p, &n)| ShotLine {
                        participant: p,
                        shots: n,
                        source: AmmoSource::Stock(vec![(0, n.min(size / 4).max(1))]),
                    })
                    .collect::<Vec<_>>();
                let event = Event {
                    participants: 4,
                    self_index: usize::try_from(mix % 4).unwrap(),
                    include_self: mix % 2 == 0,
                    boxes: vec![SettlementBox {
                        price_rappen: Some(price),
                        size,
                    }],
                    lines,
                    prep_rates: vec![price, 1500],
                    cost_lines: vec![
                        CostLine {
                            section: Section::Service,
                            quantity_milli: 1333,
                            unit_price_rappen: price,
                            split: Split::ByShots,
                        },
                        CostLine {
                            section: Section::Other,
                            quantity_milli: 1000,
                            unit_price_rappen: price + 1,
                            split: Split::Equal((0..4).map(|p| (mix >> p) & 1 == 1).collect()),
                        },
                    ],
                };
                // More rounds than a small box holds: refused, nothing to add up.
                let Ok(s) = settle(&event) else {
                    continue;
                };
                let lines = s
                    .boxes
                    .iter()
                    .map(|b| &b.line)
                    .chain(s.preparation.iter())
                    .chain(&s.cost_lines);
                for l in lines {
                    if l.error.is_none() {
                        assert_eq!(l.shares.iter().sum::<i64>(), l.total, "{event:?}");
                        assert_eq!(l.checksum, 0);
                    } else {
                        assert_eq!(l.checksum, -l.total);
                    }
                }
                if s.complete {
                    assert_eq!(s.checksum, 0, "{event:?}");
                    assert_eq!(s.total.shares.iter().sum::<i64>(), s.total.total);
                }
            }
        }
    }
}

fn optional(vector: &Value, key: &str) -> Option<i64> {
    let value = &vector[key];
    (!value.is_null()).then(|| int(vector, key))
}

#[test]
fn cost_per_shot_follows_the_vectors() {
    for v in read("cost-per-shot") {
        let got = cost_per_shot(int(&v, "cost"), int(&v, "shots"));
        check(&v, got, || optional(&v, "perShot"));
    }
}

#[test]
fn purchase_price_per_round_follows_the_vectors() {
    for v in read("purchase-price") {
        let boxes: Vec<(i64, i64)> = v["boxes"]
            .as_array()
            .expect("a list of boxes")
            .iter()
            .map(|b| {
                let pair = ints(b);
                (pair[0], pair[1])
            })
            .collect();
        let got = purchase_price_per_round(&boxes);
        check(&v, got, || int(&v, "perRound"));
    }
}

#[test]
fn a_purchase_of_one_price_has_the_price_per_round_of_its_box() {
    for (price, size) in [(1725, 50), (100, 3), (1, 4), (1999, 1)] {
        let one = price_per_round(price, size);
        assert_eq!(purchase_price_per_round(&[(price, size)]), one);
        assert_eq!(purchase_price_per_round(&[(price, size); 7]), one);
    }
}

#[test]
fn reach_follows_the_vectors() {
    for v in read("reach") {
        let got = reach(int(&v, "stock"), int(&v, "consumed"), int(&v, "months"));
        check(&v, got, || Reach {
            per_month: int(&v, "perMonth"),
            months: optional(&v, "reach"),
        });
    }
}
