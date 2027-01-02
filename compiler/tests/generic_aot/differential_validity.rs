//! Differential validity gates and confirmed-corpus regression assertions.
//!
//! Differential oracles must never pass when their control programs fail to
//! compile or run: a run with zero valid controls (for example when shared
//! prelude code uses a disallowed construct) is a broken harness, not a pass.
//! This module separates control compilation failures, control runtime
//! failures/timeouts and generic failures/divergences into distinct counters,
//! enforces minimum valid-control counts and ratios, and converts verified
//! corpus cases into explicit mainline native assertion tests.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::fs;
use std::time::Duration;

use super::support::{Run, TempDir, reef, run_program_with_timeout};

const CASES_PER_BATCH: usize = 40;
const MIN_VALID_RATIO_PERCENT: usize = 100;

#[derive(Default, Debug)]
struct DifferentialStats {
    total: usize,
    valid_controls: usize,
    control_compile_failures: usize,
    control_runtime_failures: usize,
    control_timeouts: usize,
    generic_compile_failures: usize,
    generic_runtime_failures: usize,
    generic_timeouts: usize,
    semantic_divergences: usize,
}

/// Enforces validity floors independently of divergence checks.
///
/// Returns `Err` when the batch is empty, any control program fails to
/// compile, crashes or times out, fewer than `min_valid` valid comparisons
/// executed, the valid ratio drops below `min_ratio_percent`, or any
/// generic-side failure or semantic divergence occurred.
fn enforce_validity(
    stats: &DifferentialStats,
    min_valid: usize,
    min_ratio_percent: usize,
) -> Result<(), String> {
    if stats.total == 0 {
        return Err("differential batch generated zero cases".to_string());
    }
    if stats.control_compile_failures > 0
        || stats.control_runtime_failures > 0
        || stats.control_timeouts > 0
    {
        return Err(format!(
            "control oracle unhealthy: compile_failures={} runtime_failures={} timeouts={} of total={} (harness bug, not a pass)",
            stats.control_compile_failures,
            stats.control_runtime_failures,
            stats.control_timeouts,
            stats.total
        ));
    }
    if stats.valid_controls == 0 {
        return Err(format!(
            "zero valid control comparisons in {} cases",
            stats.total
        ));
    }
    if stats.valid_controls < min_valid {
        return Err(format!(
            "valid control count {} below required floor {min_valid} (total {})",
            stats.valid_controls, stats.total
        ));
    }
    if stats.valid_controls * 100 < stats.total * min_ratio_percent {
        return Err(format!(
            "valid control ratio {}% below required {min_ratio_percent}% (valid={}, total={})",
            (stats.valid_controls * 100) / stats.total,
            stats.valid_controls,
            stats.total
        ));
    }
    if stats.generic_compile_failures > 0
        || stats.generic_runtime_failures > 0
        || stats.generic_timeouts > 0
        || stats.semantic_divergences > 0
    {
        return Err(format!(
            "differential failures: generic_compile_fail={} generic_runtime_fail={} generic_timeouts={} divergences={}",
            stats.generic_compile_failures,
            stats.generic_runtime_failures,
            stats.generic_timeouts,
            stats.semantic_divergences
        ));
    }
    Ok(())
}

struct Outcome {
    built: bool,
    timed_out: bool,
    status: i32,
    out: String,
    err: String,
}

impl Outcome {
    fn clean_run(&self) -> bool {
        self.built && !self.timed_out && self.status == 0 && self.err.is_empty()
    }
}

fn build_and_run(tag: &str, source: &str) -> Outcome {
    let dir = TempDir::new(tag);
    fs::write(dir.join("case.rf"), source).expect("write case.rf");
    let built = reef(&dir, &["build", "case.rf", "--edition=m2", "-o", "prog"]);
    if built.status != 0 {
        return Outcome {
            built: false,
            timed_out: false,
            status: built.status,
            out: String::new(),
            err: built.err().chars().take(1500).collect(),
        };
    }
    match run_program_with_timeout(&dir.join("prog"), Duration::from_secs(5)) {
        None => Outcome {
            built: true,
            timed_out: true,
            status: -999,
            out: String::new(),
            err: String::new(),
        },
        Some(Run {
            stdout,
            stderr,
            status,
        }) => Outcome {
            built: true,
            timed_out: false,
            status,
            out: String::from_utf8_lossy(&stdout).into_owned(),
            err: String::from_utf8_lossy(&stderr).into_owned(),
        },
    }
}

fn run_pair_and_record(
    stats: &mut DifferentialStats,
    tag: &str,
    generic_src: &str,
    manual_src: &str,
    failures: &mut Vec<String>,
) {
    stats.total += 1;
    let m = build_and_run(&format!("{tag}_m"), manual_src);
    if !m.built {
        stats.control_compile_failures += 1;
        if failures.len() < 4 {
            failures.push(format!(
                "{tag}: control compile failed: {}\nMANUAL_SRC:\n{}",
                m.err, manual_src
            ));
        }
        return;
    }
    if m.timed_out {
        stats.control_timeouts += 1;
        failures.push(format!("{tag}: control timed out"));
        return;
    }
    if m.status != 0 || !m.err.is_empty() {
        stats.control_runtime_failures += 1;
        failures.push(format!(
            "{tag}: control runtime failure status={} err={}",
            m.status, m.err
        ));
        return;
    }
    let g = build_and_run(&format!("{tag}_g"), generic_src);
    if !g.built {
        stats.generic_compile_failures += 1;
        if failures.len() < 4 {
            failures.push(format!(
                "{tag}: generic compile failed on valid control: {}",
                g.err
            ));
        }
        return;
    }
    if g.timed_out {
        stats.generic_timeouts += 1;
        failures.push(format!("{tag}: generic timed out"));
        return;
    }
    if g.status != 0 || !g.err.is_empty() || g.out != m.out {
        stats.generic_runtime_failures += 1;
        stats.semantic_divergences += 1;
        if failures.len() < 4 {
            failures.push(format!(
                "{tag}: divergence status={} err={:?} out_eq={}",
                g.status,
                g.err.chars().take(300).collect::<String>(),
                g.out == m.out
            ));
        }
        return;
    }
    stats.valid_controls += 1;
}

#[test]
fn validity_gate_rejects_zero_invalid_or_low_ratio_controls() {
    // Reviewer reproduction: 280 generated cases, 280 control compile failures
    // (e.g. disallowed Result parameter E1130), 0 valid comparisons.
    let broken = DifferentialStats {
        total: 280,
        control_compile_failures: 280,
        ..DifferentialStats::default()
    };
    assert!(enforce_validity(&broken, 1, 1).is_err());
    assert!(enforce_validity(&broken, 0, 0).is_err());

    // Even with explicit ratio=0 and min_valid=0, zero valid controls fails.
    let empty_ok = DifferentialStats {
        total: 50,
        ..DifferentialStats::default()
    };
    assert!(enforce_validity(&empty_ok, 0, 0).is_err());
    assert!(enforce_validity(&DifferentialStats::default(), 0, 0).is_err());

    // Control runtime failure or timeout is counted separately and rejected.
    for (runtime_fail, timeouts) in [(3usize, 0usize), (0, 2)] {
        let bad_run = DifferentialStats {
            total: 100,
            valid_controls: 97 - runtime_fail - timeouts,
            control_runtime_failures: runtime_fail,
            control_timeouts: timeouts,
            ..DifferentialStats::default()
        };
        assert!(enforce_validity(&bad_run, 1, 1).is_err());
    }

    // Ratio below threshold fails even when valid_controls > 0.
    let low_ratio = DifferentialStats {
        total: 200,
        valid_controls: 100,
        generic_compile_failures: 100,
        ..DifferentialStats::default()
    };
    assert!(enforce_validity(&low_ratio, 1, 95).is_err());

    // Fully valid batch passes, and clean 1193/1200 style math works.
    let healthy = DifferentialStats {
        total: 40,
        valid_controls: 40,
        ..DifferentialStats::default()
    };
    assert!(enforce_validity(&healthy, 40, 100).is_ok());
}

fn assert_confirmed_pair(tag: &str, generic: &str, manual: &str) {
    let g = build_and_run(&format!("{tag}_g"), generic);
    let m = build_and_run(&format!("{tag}_m"), manual);
    assert!(
        g.clean_run(),
        "{tag}: generic failed: {} {}",
        g.status,
        g.err
    );
    assert!(
        m.clean_run(),
        "{tag}: manual failed: {} {}",
        m.status,
        m.err
    );
    assert!(
        !g.out.is_empty(),
        "{tag}: stdout must be non-empty for a valid control"
    );
    assert_eq!(
        (g.status, g.out.as_str(), g.err.as_str()),
        (m.status, m.out.as_str(), m.err.as_str()),
        "{tag}: generic and confirmed manual diverged"
    );
}

#[test]
fn confirmed_corpus_1_seed_30533_matches_manual() {
    assert_confirmed_pair(
        "corpus_30533",
        include_str!("fixtures/diff_validity/corpus_30533.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30533.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_2_seed_30442_matches_manual() {
    assert_confirmed_pair(
        "corpus_30442",
        include_str!("fixtures/diff_validity/corpus_30442.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30442.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_3_seed_30398_matches_manual() {
    assert_confirmed_pair(
        "corpus_30398",
        include_str!("fixtures/diff_validity/corpus_30398.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30398.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_4_seed_31120_matches_manual() {
    assert_confirmed_pair(
        "corpus_31120",
        include_str!("fixtures/diff_validity/corpus_31120.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_31120.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_5_seed_30793_matches_manual() {
    assert_confirmed_pair(
        "corpus_30793",
        include_str!("fixtures/diff_validity/corpus_30793.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30793.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_6_seed_30521_matches_manual() {
    assert_confirmed_pair(
        "corpus_30521",
        include_str!("fixtures/diff_validity/corpus_30521.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30521.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_7_seed_30617_matches_manual() {
    assert_confirmed_pair(
        "corpus_30617",
        include_str!("fixtures/diff_validity/corpus_30617.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30617.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_8_seed_30811_matches_manual() {
    assert_confirmed_pair(
        "corpus_30811",
        include_str!("fixtures/diff_validity/corpus_30811.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30811.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_9_seed_31073_matches_manual() {
    assert_confirmed_pair(
        "corpus_31073",
        include_str!("fixtures/diff_validity/corpus_31073.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_31073.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_10_seed_30987_matches_manual() {
    assert_confirmed_pair(
        "corpus_30987",
        include_str!("fixtures/diff_validity/corpus_30987.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30987.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_11_seed_30647_matches_manual() {
    assert_confirmed_pair(
        "corpus_30647",
        include_str!("fixtures/diff_validity/corpus_30647.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30647.manual.rf"),
    );
}

#[test]
fn confirmed_corpus_12_seed_30325_matches_manual() {
    assert_confirmed_pair(
        "corpus_30325",
        include_str!("fixtures/diff_validity/corpus_30325.generic.rf"),
        include_str!("fixtures/diff_validity/corpus_30325.manual.rf"),
    );
}

// --- Deterministic cross-feature generator ---

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }
    fn pick(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PRELUDE: &str = concat!(
    "record Point { x: Int, y: Int }\n",
    "variant Color { Red, Green(Int), Blue(Bool) }\n",
    "fn trace_i(tag: Int, v: Int) -> Int { print(\"ti\", tag, v); v }\n",
    "fn trace_b(tag: Int, v: Bool) -> Bool { print(\"tb\", tag, v); v }\n",
    "fn opt_i(v: Int, yes: Bool) -> Option<Int> { if yes { Option::Some(v) } else { Option::None } }\n",
    "fn mk_col(n: Int) -> Color { if n % 3 == 0 { Color::Red } else { if n % 3 == 1 { Color::Green(n) } else { Color::Blue(n > 0) } } }\n",
    "fn show_int(v: Int) { print(\"I\", v); }\n",
    "fn show_bool(v: Bool) { print(\"B\", v); }\n",
    "fn show_col(v: Color) { match v { Color::Red => { print(\"CR\"); }, Color::Green(x) => { print(\"CG\", x); }, Color::Blue(b) => { print(\"CB\", b); } } }\n",
    "fn show_pt(v: Point) { print(\"PT\", v.x, v.y); }\n",
    "fn show_oi(v: Option<Int>) { match v { Option::Some(x) => { print(\"OI\", x); }, Option::None => { print(\"ON\"); } } }\n",
);

#[derive(Clone, Copy)]
struct Rep {
    sfx: &'static str,
    ty: &'static str,
    arg: &'static str,
    oarg: &'static str,
    show: &'static str,
}

const REPS: [Rep; 5] = [
    Rep {
        sfx: "_i",
        ty: "Int",
        arg: "7",
        oarg: "Option::Some(3)",
        show: "show_int",
    },
    Rep {
        sfx: "_b",
        ty: "Bool",
        arg: "true",
        oarg: "Option::Some(false)",
        show: "show_bool",
    },
    Rep {
        sfx: "_c",
        ty: "Color",
        arg: "Color::Green(4)",
        oarg: "Option::Some(Color::Red)",
        show: "show_col",
    },
    Rep {
        sfx: "_pt",
        ty: "Point",
        arg: "Point(x: 2, y: 5)",
        oarg: "Option::Some(Point(x: 1, y: 3))",
        show: "show_pt",
    },
    Rep {
        sfx: "_oi",
        ty: "Option<Int>",
        arg: "Option::Some(5)",
        oarg: "Option::Some(Option::None)",
        show: "show_oi",
    },
];

fn bool_expr(lcg: &mut Lcg) -> String {
    match lcg.pick(6) {
        0 => "b".to_string(),
        1 => "!b".to_string(),
        2 => "(n > 0)".to_string(),
        3 => "(n == 2)".to_string(),
        4 => "trace_b(21, (b && (n > -1)))".to_string(),
        _ => "(trace_i(12, n) % 2 == 0)".to_string(),
    }
}

fn int_expr(lcg: &mut Lcg) -> String {
    match lcg.pick(4) {
        0 => "n".to_string(),
        1 => "(n + 1)".to_string(),
        2 => "trace_i(13, (n + 2))".to_string(),
        _ => "(n % 3)".to_string(),
    }
}

/// Builds the shared `work` body parameterized by helper suffix and type name
/// so the generic program and each handwritten specialization execute the
/// identical statement sequence.
fn build_work_body(lcg: &mut Lcg, sfx: &str, ty: &str) -> String {
    let mut body = format!("    let mut acc: {ty} = x;\n    let mut base: Option<{ty}> = o;\n");
    let count = 3 + lcg.pick(4);
    for i in 0..count {
        let c = bool_expr(lcg);
        let piece = match lcg.pick(7) {
            0 => format!("    acc = pick{sfx}(acc, x, {c});\n"),
            1 => format!("    acc = oget{sfx}(base, acc);\n"),
            2 => format!(
                "    if {c} {{ acc = x; }} else {{ acc = oget{sfx}(owrap{sfx}(acc, b), x); }}\n"
            ),
            3 => format!("    discard {};\n", int_expr(lcg)),
            4 => format!("    base = owrap{sfx}(acc, {c});\n"),
            5 => format!(
                "    match base {{ Option::Some(v{i}) => {{ acc = v{i}; }}, Option::None => {{ acc = x; }} }}\n"
            ),
            _ => format!(
                "    {{ let k{i}: Int = {}; print(\"sh\", k{i}); }}\n",
                int_expr(lcg)
            ),
        };
        body.push_str(&piece);
    }
    let tc = bool_expr(lcg);
    let tail = match lcg.pick(3) {
        0 => format!("    owrap{sfx}(acc, {tc})\n"),
        1 => format!("    if {tc} {{ owrap{sfx}(acc, true) }} else {{ base }}\n"),
        _ => format!(
            "    match base {{ Option::Some(vt) => {{ owrap{sfx}(vt, {tc}) }}, Option::None => {{ owrap{sfx}(x, false) }} }}\n"
        ),
    };
    body.push_str(&tail);
    body
}

fn emit_helpers(sfx: &str, ty: &str) -> String {
    format!("fn pick{sfx}(x: {ty}, y: {ty}, b: Bool) -> {ty} {{ if b {{ x }} else {{ y }} }}\n")
        + &format!(
            "fn oget{sfx}(o: Option<{ty}>, d: {ty}) -> {ty} {{ match o {{ Option::Some(v) => {{ v }}, Option::None => {{ d }} }} }}\n"
        )
        + &format!(
            "fn owrap{sfx}(x: {ty}, b: Bool) -> Option<{ty}> {{ if b {{ Option::Some(x) }} else {{ Option::None }} }}\n"
        )
}

fn build_case_sources(seed: u64) -> (String, String) {
    let mut lcg = Lcg(seed);
    let gen_body = build_work_body(&mut lcg, "", "TP");
    // Replay from the same seed for each specialization so body statements match.
    let mut main_gen = String::from("fn main() {\n");
    let mut main_man = String::from("fn main() {\n");
    for slot in 0..4 {
        let r = REPS[(slot + lcg.pick(REPS.len())) % REPS.len()];
        let alt_o = if slot % 2 == 0 {
            r.oarg
        } else {
            "Option::None"
        };
        let bv = if slot % 2 == 0 { "true" } else { "false" };
        let nv = (seed as usize % 5) + slot;
        main_gen.push_str(&format!(
            "    match work({}, {}, {bv}, {nv}) {{ Option::Some(v) => {{ {}(v); }}, Option::None => {{ print(\"NONE\"); }} }}\n",
            r.arg, alt_o, r.show
        ));
        main_man.push_str(&format!(
            "    match work{}({}, {}, {bv}, {nv}) {{ Option::Some(v) => {{ {}(v); }}, Option::None => {{ print(\"NONE\"); }} }}\n",
            r.sfx, r.arg, alt_o, r.show
        ));
    }
    main_gen.push_str("}\n");
    main_man.push_str("}\n");

    let mut gen_src = String::from(PRELUDE);
    gen_src.push_str("fn pick<T: Copy>(x: T, y: T, b: Bool) -> T { if b { x } else { y } }\n");
    gen_src.push_str("fn oget<T: Copy>(o: Option<T>, d: T) -> T { match o { Option::Some(v) => { v }, Option::None => { d } } }\n");
    gen_src.push_str("fn owrap<T: Copy>(x: T, b: Bool) -> Option<T> { if b { Option::Some(x) } else { Option::None } }\n");
    gen_src.push_str("fn work<TP: Copy>(x: TP, o: Option<TP>, b: Bool, n: Int) -> Option<TP> {\n");
    gen_src.push_str(&gen_body);
    gen_src.push_str("}\n");
    gen_src.push_str(&main_gen);

    let mut man_src = String::from(PRELUDE);
    let active: Vec<Rep> = REPS
        .iter()
        .copied()
        .filter(|r| main_man.contains(&format!("work{}(", r.sfx)))
        .collect();
    for r in &active {
        man_src.push_str(&emit_helpers(r.sfx, r.ty));
        let mut replay = Lcg(seed);
        let m_body = build_work_body(&mut replay, r.sfx, r.ty);
        man_src.push_str(&format!(
            "fn work{}(x: {ty}, o: Option<{ty}>, b: Bool, n: Int) -> Option<{ty}> {{\n",
            r.sfx,
            ty = r.ty
        ));
        man_src.push_str(&m_body);
        man_src.push_str("}\n");
    }
    man_src.push_str(&main_man);
    (gen_src, man_src)
}

fn run_generated_batch(batch: usize) {
    let mut stats = DifferentialStats::default();
    let mut failures = Vec::new();
    let base = 41000 + (batch * CASES_PER_BATCH) as u64;
    for i in 0..CASES_PER_BATCH {
        let seed = base + i as u64;
        let (g, m) = build_case_sources(seed);
        assert!(
            !g.contains("b_flag") && !m.contains("b_flag"),
            "unreplaced placeholder"
        );
        run_pair_and_record(
            &mut stats,
            &format!("dv_b{batch}_{i}"),
            &g,
            &m,
            &mut failures,
        );
    }
    eprintln!("DIFF_VALIDITY_SUMMARY batch={batch} stats={stats:?}");
    if let Err(msg) = enforce_validity(&stats, CASES_PER_BATCH, MIN_VALID_RATIO_PERCENT) {
        panic!(
            "{msg}\n{}
{stats:?}",
            failures.join("\n")
        );
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn differential_batch_0_validity_gate() {
    run_generated_batch(0);
}

#[test]
fn differential_batch_1_validity_gate() {
    run_generated_batch(1);
}

#[test]
fn differential_batch_2_validity_gate() {
    run_generated_batch(2);
}

#[test]
fn differential_batch_3_validity_gate() {
    run_generated_batch(3);
}

#[test]
fn differential_batch_4_validity_gate() {
    run_generated_batch(4);
}

#[test]
fn differential_batch_5_validity_gate() {
    run_generated_batch(5);
}
