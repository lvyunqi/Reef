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

fn reef_str_literal(input: &str) -> String {
    let mut out = String::from("\"");
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

// RFC 0008 REQ-201/REQ-202 through a first-class `Str` parameter (Step 09a):
// runs the design's `quantity.rf.txt` body verbatim (only `pub` stripped for
// the single-file module-free form) on every row of cases.tsv.
#[cfg(target_os = "linux")]
#[test]
fn str_view_quantity_contract_v1() {
    use super::{TempDir, reef, run_program, write_source};

    let design = include_str!("../../../docs/design/m2/quantity.rf.txt");
    let mut lib = String::new();
    for line in design.lines() {
        lib.push_str(line.strip_prefix("pub ").unwrap_or(line));
        lib.push('\n');
    }
    lib.push_str(concat!(
        "fn report(text: Str) {\n",
        "    match parse_quantity(text) {\n",
        "        Result::Ok(q) => { print(\"Ok(\", value(q), \")\"); },\n",
        "        Result::Err(error) => {\n",
        "            match error {\n",
        "                ParseError::InvalidDigit => { print(\"Err(InvalidDigit)\"); },\n",
        "                ParseError::OutOfRange => { print(\"Err(OutOfRange)\"); },\n",
        "            }\n",
        "        },\n",
        "    }\n",
        "}\n",
        "fn main() {\n",
    ));
    let mut expected = String::new();
    for row in CASES.lines().skip(1) {
        let fields: Vec<_> = row.split('\t').collect();
        let [_id, repeat, fragment, suffix, want] = fields[..] else {
            panic!("bad quantity row: {row:?}");
        };
        let count: usize = repeat.parse().expect("repeat count");
        let input = fragment.repeat(count) + suffix;
        assert_eq!(reference(&input), want);
        lib.push_str(&format!("    report({});\n", reef_str_literal(&input)));
        expected.push_str(want);
        expected.push('\n');
    }
    lib.push_str("}\n");

    let dir = TempDir::new("quantity-str-view-v1");
    let input = write_source(&dir, "quantity_str.rf", &lib);
    let built = reef(
        &dir,
        &["build", &input, "--edition=m2", "-o", "quantity_str"],
    );
    assert_eq!(
        built.status,
        0,
        "Str quantity build failed: {}",
        built.err()
    );
    let run = run_program(&dir.join("quantity_str"));
    assert_ran(&run, 0, &expected);
}
