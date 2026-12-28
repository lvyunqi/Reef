//! Run the quantity contract on M1 without pretending it has strings as values.
//! Only input bytes enter the generated program. Expected lines stay in the test.

use std::collections::HashSet;
use std::fmt::Write;

use super::{assert_ran, run_source};

const CASES: &str = include_str!("cases.tsv");

// Check the hand-written answers independently of the Reef accumulator.
// After removing leading zeros, the length alone decides the upper bound.
fn reference(input: &str) -> String {
    if input.is_empty() || !input.bytes().all(|b| b.is_ascii_digit()) {
        return "Err(InvalidDigit)".into();
    }
    match input.trim_start_matches('0') {
        "" => "Ok(0)".into(),
        digits if digits.len() > 4 => "Err(OutOfRange)".into(),
        digits => format!("Ok({digits})"),
    }
}

fn emit_case(source: &mut String, input: &str) {
    source.push_str("    {\n        let mut state = -2;\n");
    // Keep long runs compact in the source while visiting every byte at run time.
    for run in input.as_bytes().chunk_by(|a, b| a == b) {
        let byte = run[0];
        let count = run.len();
        writeln!(
            source,
            "        state = repeat_byte(state, {byte}, {count});"
        )
        .unwrap();
    }
    source.push_str("        report(state);\n    }\n");
}

#[test]
fn scalar_quantity_contract_v1() {
    let mut lines = CASES.lines();
    assert_eq!(lines.next(), Some("id\trepeat\tfragment\tsuffix\texpected"));
    let mut ids = HashSet::new();
    let mut source = String::from(include_str!("scalar.rf"));
    source.push_str("\nfn main() {\n");
    let mut stdout = String::new();
    for row in lines {
        let fields: Vec<_> = row.split('\t').collect();
        let [id, repeat, fragment, suffix, expected] = fields[..] else {
            panic!("bad quantity row: {row:?}");
        };
        assert!(!id.is_empty() && ids.insert(id), "bad case id: {id:?}");
        let count: usize = repeat.parse().expect("decimal repeat count");
        let input = fragment.repeat(count) + suffix;
        assert_eq!(reference(&input), expected, "bad expectation for {id}");
        emit_case(&mut source, &input);
        writeln!(stdout, "{expected}").unwrap();
    }
    assert_eq!(ids.len(), 27, "quantity corpus v1");
    source.push_str("}\n");
    let run = run_source("quantity-v1", &source);
    assert_ran(&run, 0, &stdout);
}
