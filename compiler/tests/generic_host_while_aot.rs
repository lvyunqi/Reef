//! Cross-feature native AOT differential tests (batch 34):
//! cross-host instance reuse of the same template from multiple non-generic
//! functions, short-circuit `while` conditions built from side-effectful
//! `Bool`-returning template calls, and `Option<Int>` used as `T` to build
//! concrete records wrapped in `Option<TagInfo>`.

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
fn cross_host_instance_reuse_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "xhst34",
        concat!(
            "fn id_c<T: Copy>(x: T) -> T { x }\n",
            "fn opt_c<T: Copy>(x: T, on: Bool) -> Option<T> {\n",
            "    if on { Option::Some(x) } else { Option::None }\n",
            "}\n",
            "fn host_a(seed: Int) -> Int {\n",
            "    let o = opt_c(seed + 1, seed > 0);\n",
            "    match o { Option::Some(v) => { id_c(v) }, Option::None => { id_c(0) } }\n",
            "}\n",
            "fn host_b(seed: Int) -> Int {\n",
            "    host_a(seed) + match opt_c(seed * 2, seed % 2 == 0) { Option::Some(v) => { id_c(v) }, Option::None => { 1 } }\n",
            "}\n",
            "fn host_c(b: Bool) -> Int {\n",
            "    if id_c(b) { match opt_c(10, b) { Option::Some(v) => { id_c(v) }, Option::None => { -10 } } } else { host_a(3) }\n",
            "}\n",
            "fn host_d(b: Bool) -> Bool {\n",
            "    let o = opt_c(b, !b);\n",
            "    match o { Option::Some(v) => { id_c(v) }, Option::None => { id_c(b) } }\n",
            "}\n",
            "fn main() {\n",
            "    print(host_a(5));\n",
            "    print(host_a(0));\n",
            "    print(host_b(4));\n",
            "    print(host_b(3));\n",
            "    print(host_c(true));\n",
            "    print(host_c(false));\n",
            "    if host_d(true) { print(1); } else { print(0); }\n",
            "    if host_d(false) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        concat!(
            "fn id_c_i(x: Int) -> Int { x }\n",
            "fn id_c_b(x: Bool) -> Bool { x }\n",
            "fn opt_c_i(x: Int, on: Bool) -> Option<Int> {\n",
            "    if on { Option::Some(x) } else { Option::None }\n",
            "}\n",
            "fn opt_c_b(x: Bool, on: Bool) -> Option<Bool> {\n",
            "    if on { Option::Some(x) } else { Option::None }\n",
            "}\n",
            "fn host_a(seed: Int) -> Int {\n",
            "    let o = opt_c_i(seed + 1, seed > 0);\n",
            "    match o { Option::Some(v) => { id_c_i(v) }, Option::None => { id_c_i(0) } }\n",
            "}\n",
            "fn host_b(seed: Int) -> Int {\n",
            "    host_a(seed) + match opt_c_i(seed * 2, seed % 2 == 0) { Option::Some(v) => { id_c_i(v) }, Option::None => { 1 } }\n",
            "}\n",
            "fn host_c(b: Bool) -> Int {\n",
            "    if id_c_b(b) { match opt_c_i(10, b) { Option::Some(v) => { id_c_i(v) }, Option::None => { -10 } } } else { host_a(3) }\n",
            "}\n",
            "fn host_d(b: Bool) -> Bool {\n",
            "    let o = opt_c_b(b, !b);\n",
            "    match o { Option::Some(v) => { id_c_b(v) }, Option::None => { id_c_b(b) } }\n",
            "}\n",
            "fn main() {\n",
            "    print(host_a(5));\n",
            "    print(host_a(0));\n",
            "    print(host_b(4));\n",
            "    print(host_b(3));\n",
            "    print(host_c(true));\n",
            "    print(host_c(false));\n",
            "    if host_d(true) { print(1); } else { print(0); }\n",
            "    if host_d(false) { print(1); } else { print(0); }\n",
            "}\n",
        ),
        "6\n0\n13\n5\n10\n4\n1\n0\n",
    );
}

#[test]
fn while_short_circuit_template_calls_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "wsc34",
        concat!(
            "fn cond_g<T: Copy>(t: T, v: Bool, tag: Int) -> Bool { let k = t; print(\"c\", tag, \";\"); v }\n",
            "fn loop_cond<T: Copy>(t: T, limit: Int) -> Int {\n",
            "    let mut acc = 0;\n",
            "    let mut i = 0;\n",
            "    while cond_g(t, i < limit, 1) && (cond_g(t, i % 3 != 1, 2) || cond_g(t, i == 2, 3)) {\n",
            "        acc = acc + (i + 1);\n",
            "        i = i + 1;\n",
            "        if acc > 40 { break; }\n",
            "    }\n",
            "    acc * 100 + i\n",
            "}\n",
            "fn main() {\n",
            "    print(loop_cond(7, 6));\n",
            "    print(loop_cond(true, 12));\n",
            "}\n",
        ),
        concat!(
            "fn cond_g_i(t: Int, v: Bool, tag: Int) -> Bool { let k = t; print(\"c\", tag, \";\"); v }\n",
            "fn cond_g_b(t: Bool, v: Bool, tag: Int) -> Bool { let k = t; print(\"c\", tag, \";\"); v }\n",
            "fn loop_cond_i(t: Int, limit: Int) -> Int {\n",
            "    let mut acc = 0;\n",
            "    let mut i = 0;\n",
            "    while cond_g_i(t, i < limit, 1) && (cond_g_i(t, i % 3 != 1, 2) || cond_g_i(t, i == 2, 3)) {\n",
            "        acc = acc + (i + 1);\n",
            "        i = i + 1;\n",
            "        if acc > 40 { break; }\n",
            "    }\n",
            "    acc * 100 + i\n",
            "}\n",
            "fn loop_cond_b(t: Bool, limit: Int) -> Int {\n",
            "    let mut acc = 0;\n",
            "    let mut i = 0;\n",
            "    while cond_g_b(t, i < limit, 1) && (cond_g_b(t, i % 3 != 1, 2) || cond_g_b(t, i == 2, 3)) {\n",
            "        acc = acc + (i + 1);\n",
            "        i = i + 1;\n",
            "        if acc > 40 { break; }\n",
            "    }\n",
            "    acc * 100 + i\n",
            "}\n",
            "fn main() {\n",
            "    print(loop_cond_i(7, 6));\n",
            "    print(loop_cond_b(true, 12));\n",
            "}\n",
        ),
        "c1;\nc2;\nc1;\nc2;\nc3;\n101\nc1;\nc2;\nc1;\nc2;\nc3;\n101\n",
    );
}

#[test]
fn option_of_int_as_t_record_return_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "optt34",
        concat!(
            "record TagInfo { code: Int, ok: Bool }\n",
            "fn classify<T: Copy>(v: T, alt: Int) -> Int { let k = v; alt }\n",
            "fn label_info<T: Copy>(v: T, base: Int) -> TagInfo {\n",
            "    let c = classify(v, base) + classify(v, 1);\n",
            "    TagInfo(code: c, ok: c > 5)\n",
            "}\n",
            "fn wrap_info<T: Copy>(o: Option<T>, n: Int) -> Option<TagInfo> {\n",
            "    match o {\n",
            "        Option::Some(v) => { Option::Some(label_info(v, n)) },\n",
            "        Option::None => { Option::None }\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let a = wrap_info(Option::Some(3), 2);\n",
            "    match a {\n",
            "        Option::Some(info) => { print(info.code, \":\", info.ok); },\n",
            "        Option::None => { print(\"none\"); }\n",
            "    }\n",
            "    let b: Option<Int> = Option::None;\n",
            "    let c = wrap_info(Option::Some(b), 4);\n",
            "    match c {\n",
            "        Option::Some(info) => { print(info.code, \":\", info.ok); },\n",
            "        Option::None => { print(\"none2\"); }\n",
            "    }\n",
            "}\n",
        ),
        concat!(
            "record TagInfo { code: Int, ok: Bool }\n",
            "fn classify_i(v: Int, alt: Int) -> Int { let k = v; alt }\n",
            "fn label_info_i(v: Int, base: Int) -> TagInfo {\n",
            "    let c = classify_i(v, base) + classify_i(v, 1);\n",
            "    TagInfo(code: c, ok: c > 5)\n",
            "}\n",
            "fn classify_o(v: Option<Int>, alt: Int) -> Int { let k = v; alt }\n",
            "fn label_info_o(v: Option<Int>, base: Int) -> TagInfo {\n",
            "    let c = classify_o(v, base) + classify_o(v, 1);\n",
            "    TagInfo(code: c, ok: c > 5)\n",
            "}\n",
            "fn wrap_info_o(o: Option<Option<Int>>, n: Int) -> Option<TagInfo> {\n",
            "    match o {\n",
            "        Option::Some(v) => { Option::Some(label_info_o(v, n)) },\n",
            "        Option::None => { Option::None }\n",
            "    }\n",
            "}\n",
            "fn wrap_info_i(o: Option<Int>, n: Int) -> Option<TagInfo> {\n",
            "    match o {\n",
            "        Option::Some(v) => { Option::Some(label_info_i(v, n)) },\n",
            "        Option::None => { Option::None }\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let a = wrap_info_i(Option::Some(3), 2);\n",
            "    match a {\n",
            "        Option::Some(info) => { print(info.code, \":\", info.ok); },\n",
            "        Option::None => { print(\"none\"); }\n",
            "    }\n",
            "    let b: Option<Int> = Option::None;\n",
            "    let c = wrap_info_o(Option::Some(b), 4);\n",
            "    match c {\n",
            "        Option::Some(info) => { print(info.code, \":\", info.ok); },\n",
            "        Option::None => { print(\"none2\"); }\n",
            "    }\n",
            "}\n",
        ),
        "3:false\n5:false\n",
    );
}
