//! Cross-feature native AOT differential tests (batch 30):
//! short-circuit `&&`/`||` evaluation order of side-effectful `Bool`-returning
//! template calls; nested `while`/`loop` with `continue`/`break` and `Option<T>`
//! matches; and bounded recursion carrying `Option<T>` parameters across `Int`
//! and `Bool` substitutions.

#[path = "support/mod.rs"]
mod support;

use std::fs;
use std::time::Duration;

use support::*;

fn supported() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

macro_rules! require_linux {
    () => {
        if !supported() {
            eprintln!("skipping: the backend targets Linux x86-64 only");
            return;
        }
    };
}

fn build_and_run(tag: &str, source: &str) -> Run {
    let dir = TempDir::new(tag);
    let file_name = format!("{tag}.rf");
    let input = dir.join(&file_name);
    fs::write(&input, source).expect("write source");
    let built = reef(
        &dir,
        &[
            "build",
            input.to_str().expect("utf8 path"),
            "--edition=m2",
            "-o",
            tag,
        ],
    );
    assert_eq!(built.status, 0, "{tag} build failed:\n{}", built.err());
    run_program_with_timeout(&dir.join(tag), Duration::from_secs(5))
        .unwrap_or_else(|| panic!("{tag} did not terminate within 5s"))
}

fn assert_generic_matches_manual(tag: &str, generic: &str, manual: &str, expected: &str) {
    let g = build_and_run(&format!("{tag}_g"), generic);
    let m = build_and_run(&format!("{tag}_m"), manual);
    assert_eq!(g.status, 0, "{tag} generic exited nonzero: {}", g.err());
    assert_eq!(m.status, 0, "{tag} manual exited nonzero: {}", m.err());
    assert_eq!(
        (g.status, g.out(), g.err()),
        (m.status, m.out(), m.err()),
        "{tag}: generic and handwritten specializations diverged"
    );
    assert_eq!(g.out(), expected, "{tag}: unexpected stdout");
    assert_eq!(g.err(), "", "{tag}: unexpected stderr");
}

#[test]
fn flag_short_circuit_trace_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "sc_mark30",
        concat!(
            "fn flag_of<T: Copy>(t: T, v: Bool) -> Bool { let k = t; print(\"call\", v, \";\"); v }\n",
            "fn run_chain<T: Copy>(t: T, a: Bool, b: Bool, c: Bool) -> Int {\n",
            "    let r = flag_of(t, a) || flag_of(t, b) && flag_of(t, c);\n",
            "    let s = flag_of(t, b) && flag_of(t, a) || flag_of(t, c);\n",
            "    (if r { 10 } else { 0 }) + (if s { 1 } else { 0 })\n",
            "}\n",
            "fn main() {\n",
            "    print(\"A=\", run_chain(1, false, true, false));\n",
            "    print(\"B=\", run_chain(true, true, false, true));\n",
            "    print(\"C=\", run_chain(5, false, false, true));\n",
            "}\n",
        ),
        concat!(
            "fn flag_of_i(t: Int, v: Bool) -> Bool { let k = t; print(\"call\", v, \";\"); v }\n",
            "fn flag_of_b(t: Bool, v: Bool) -> Bool { let k = t; print(\"call\", v, \";\"); v }\n",
            "fn run_chain_i(t: Int, a: Bool, b: Bool, c: Bool) -> Int {\n",
            "    let r = flag_of_i(t, a) || flag_of_i(t, b) && flag_of_i(t, c);\n",
            "    let s = flag_of_i(t, b) && flag_of_i(t, a) || flag_of_i(t, c);\n",
            "    (if r { 10 } else { 0 }) + (if s { 1 } else { 0 })\n",
            "}\n",
            "fn run_chain_b(t: Bool, a: Bool, b: Bool, c: Bool) -> Int {\n",
            "    let r = flag_of_b(t, a) || flag_of_b(t, b) && flag_of_b(t, c);\n",
            "    let s = flag_of_b(t, b) && flag_of_b(t, a) || flag_of_b(t, c);\n",
            "    (if r { 10 } else { 0 }) + (if s { 1 } else { 0 })\n",
            "}\n",
            "fn main() {\n",
            "    print(\"A=\", run_chain_i(1, false, true, false));\n",
            "    print(\"B=\", run_chain_b(true, true, false, true));\n",
            "    print(\"C=\", run_chain_i(5, false, false, true));\n",
            "}\n",
        ),
        "callfalse;\ncalltrue;\ncallfalse;\ncalltrue;\ncallfalse;\ncallfalse;\nA=0\ncalltrue;\ncallfalse;\ncalltrue;\nB=11\ncallfalse;\ncallfalse;\ncallfalse;\ncalltrue;\nC=1\n",
    );
}

#[test]
fn loop_continue_break_option_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "loop_opt30",
        concat!(
            "fn wrap_opt<T: Copy>(v: T, ok: Bool) -> Option<T> {\n",
            "    if ok { Option::Some(v) } else { Option::None }\n",
            "}\n",
            "fn bump_opt<T: Copy>(o: Option<T>, d: T) -> Option<T> {\n",
            "    match o {\n",
            "        Option::Some(x) => { let r = wrap_opt(x, true); r },\n",
            "        Option::None => { let r = wrap_opt(d, false); r },\n",
            "    }\n",
            "}\n",
            "fn drive<T: Copy>(seed: T, flag: Bool) -> Option<T> {\n",
            "    let mut cur: T = seed;\n",
            "    let mut i = 0;\n",
            "    while i < 6 {\n",
            "        i = i + 1;\n",
            "        if i == 2 {\n",
            "            continue;\n",
            "        }\n",
            "        let mut inner = 0;\n",
            "        loop {\n",
            "            inner = inner + 1;\n",
            "            if inner == 2 {\n",
            "                break;\n",
            "            }\n",
            "        }\n",
            "        let next: Option<T> = if i < 4 {\n",
            "            bump_opt(Option::Some(cur), cur)\n",
            "        } else {\n",
            "            bump_opt(Option::None, cur)\n",
            "        };\n",
            "        match next {\n",
            "            Option::Some(v) => { cur = v; },\n",
            "            Option::None => { print(\"none at \", i, \";\"); return Option::None; },\n",
            "        }\n",
            "    }\n",
            "    if flag { wrap_opt(cur, true) } else { wrap_opt(cur, false) }\n",
            "}\n",
            "fn report(o: Option<Int>) -> Int {\n",
            "    match o { Option::Some(v) => { v }, Option::None => { -1 } }\n",
            "}\n",
            "fn report_b(o: Option<Bool>) -> Int {\n",
            "    match o { Option::Some(v) => { if v { 1 } else { 0 } }, Option::None => { -1 } }\n",
            "}\n",
            "fn main() {\n",
            "    print(\"i1=\", report(drive(5, true)));\n",
            "    print(\"i2=\", report(drive(5, false)));\n",
            "    print(\"b1=\", report_b(drive(true, true)));\n",
            "    print(\"b2=\", report_b(drive(false, false)));\n",
            "}\n",
        ),
        concat!(
            "fn wrap_opt_i(v: Int, ok: Bool) -> Option<Int> {\n",
            "    if ok { Option::Some(v) } else { Option::None }\n",
            "}\n",
            "fn bump_opt_i(o: Option<Int>, d: Int) -> Option<Int> {\n",
            "    match o {\n",
            "        Option::Some(x) => { let r = wrap_opt_i(x, true); r },\n",
            "        Option::None => { let r = wrap_opt_i(d, false); r },\n",
            "    }\n",
            "}\n",
            "fn wrap_opt_b(v: Bool, ok: Bool) -> Option<Bool> {\n",
            "    if ok { Option::Some(v) } else { Option::None }\n",
            "}\n",
            "fn bump_opt_b(o: Option<Bool>, d: Bool) -> Option<Bool> {\n",
            "    match o {\n",
            "        Option::Some(x) => { let r = wrap_opt_b(x, true); r },\n",
            "        Option::None => { let r = wrap_opt_b(d, false); r },\n",
            "    }\n",
            "}\n",
            "fn drive_i(seed: Int, flag: Bool) -> Option<Int> {\n",
            "    let mut cur: Int = seed;\n",
            "    let mut i = 0;\n",
            "    while i < 6 {\n",
            "        i = i + 1;\n",
            "        if i == 2 {\n",
            "            continue;\n",
            "        }\n",
            "        let mut inner = 0;\n",
            "        loop {\n",
            "            inner = inner + 1;\n",
            "            if inner == 2 {\n",
            "                break;\n",
            "            }\n",
            "        }\n",
            "        let next: Option<Int> = if i < 4 {\n",
            "            bump_opt_i(Option::Some(cur), cur)\n",
            "        } else {\n",
            "            bump_opt_i(Option::None, cur)\n",
            "        };\n",
            "        match next {\n",
            "            Option::Some(v) => { cur = v; },\n",
            "            Option::None => { print(\"none at \", i, \";\"); return Option::None; },\n",
            "        }\n",
            "    }\n",
            "    if flag { wrap_opt_i(cur, true) } else { wrap_opt_i(cur, false) }\n",
            "}\n",
            "fn drive_b(seed: Bool, flag: Bool) -> Option<Bool> {\n",
            "    let mut cur: Bool = seed;\n",
            "    let mut i = 0;\n",
            "    while i < 6 {\n",
            "        i = i + 1;\n",
            "        if i == 2 {\n",
            "            continue;\n",
            "        }\n",
            "        let mut inner = 0;\n",
            "        loop {\n",
            "            inner = inner + 1;\n",
            "            if inner == 2 {\n",
            "                break;\n",
            "            }\n",
            "        }\n",
            "        let next: Option<Bool> = if i < 4 {\n",
            "            bump_opt_b(Option::Some(cur), cur)\n",
            "        } else {\n",
            "            bump_opt_b(Option::None, cur)\n",
            "        };\n",
            "        match next {\n",
            "            Option::Some(v) => { cur = v; },\n",
            "            Option::None => { print(\"none at \", i, \";\"); return Option::None; },\n",
            "        }\n",
            "    }\n",
            "    if flag { wrap_opt_b(cur, true) } else { wrap_opt_b(cur, false) }\n",
            "}\n",
            "fn report(o: Option<Int>) -> Int {\n",
            "    match o { Option::Some(v) => { v }, Option::None => { -1 } }\n",
            "}\n",
            "fn report_b(o: Option<Bool>) -> Int {\n",
            "    match o { Option::Some(v) => { if v { 1 } else { 0 } }, Option::None => { -1 } }\n",
            "}\n",
            "fn main() {\n",
            "    print(\"i1=\", report(drive_i(5, true)));\n",
            "    print(\"i2=\", report(drive_i(5, false)));\n",
            "    print(\"b1=\", report_b(drive_b(true, true)));\n",
            "    print(\"b2=\", report_b(drive_b(false, false)));\n",
            "}\n",
        ),
        "none at 4;\ni1=-1\nnone at 4;\ni2=-1\nnone at 4;\nb1=-1\nnone at 4;\nb2=-1\n",
    );
}

#[test]
fn bounded_recursion_and_option_calls_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "rec_opt30",
        concat!(
            "fn grow_pick<T: Copy>(x: T, o: Option<T>, depth: Int) -> T {\n",
            "    if depth == 0 {\n",
            "        match o {\n",
            "            Option::Some(v) => { v },\n",
            "            Option::None => { x },\n",
            "        }\n",
            "    } else {\n",
            "        let next_o: Option<T> = Option::Some(x);\n",
            "        grow_pick(x, next_o, depth - 1)\n",
            "    }\n",
            "}\n",
            "fn nest_call<T: Copy>(x: T, n: Int) -> T {\n",
            "    let base = grow_pick(x, Option::None, 0);\n",
            "    if n == 0 { base } else { grow_pick(base, Option::Some(x), n) }\n",
            "}\n",
            "fn main() {\n",
            "    print(\"a=\", nest_call(4, 0));\n",
            "    print(\"b=\", nest_call(9, 3));\n",
            "    print(\"c=\", nest_call(true, 2));\n",
            "    print(\"d=\", nest_call(false, 0));\n",
            "}\n",
        ),
        concat!(
            "fn grow_pick_i(x: Int, o: Option<Int>, depth: Int) -> Int {\n",
            "    if depth == 0 {\n",
            "        match o {\n",
            "            Option::Some(v) => { v },\n",
            "            Option::None => { x },\n",
            "        }\n",
            "    } else {\n",
            "        let next_o: Option<Int> = Option::Some(x);\n",
            "        grow_pick_i(x, next_o, depth - 1)\n",
            "    }\n",
            "}\n",
            "fn nest_call_i(x: Int, n: Int) -> Int {\n",
            "    let base = grow_pick_i(x, Option::None, 0);\n",
            "    if n == 0 { base } else { grow_pick_i(base, Option::Some(x), n) }\n",
            "}\n",
            "fn grow_pick_b(x: Bool, o: Option<Bool>, depth: Int) -> Bool {\n",
            "    if depth == 0 {\n",
            "        match o {\n",
            "            Option::Some(v) => { v },\n",
            "            Option::None => { x },\n",
            "        }\n",
            "    } else {\n",
            "        let next_o: Option<Bool> = Option::Some(x);\n",
            "        grow_pick_b(x, next_o, depth - 1)\n",
            "    }\n",
            "}\n",
            "fn nest_call_b(x: Bool, n: Int) -> Bool {\n",
            "    let base = grow_pick_b(x, Option::None, 0);\n",
            "    if n == 0 { base } else { grow_pick_b(base, Option::Some(x), n) }\n",
            "}\n",
            "fn main() {\n",
            "    print(\"a=\", nest_call_i(4, 0));\n",
            "    print(\"b=\", nest_call_i(9, 3));\n",
            "    print(\"c=\", nest_call_b(true, 2));\n",
            "    print(\"d=\", nest_call_b(false, 0));\n",
            "}\n",
        ),
        "a=4\nb=9\nc=true\nd=false\n",
    );
}
