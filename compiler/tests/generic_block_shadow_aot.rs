//! Cross-feature native AOT differential tests (batch 33):
//! non-parameter `let` shadowing across nested blocks (including `T`-typed
//! outer locals shadowed by concrete `Int`/`Bool` inner bindings), `match`
//! payload bindings shadowing outer local names, and block-local record
//! shadowing with early `return` from inside a value block.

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
fn block_let_shadow_layers_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "sh_blk33",
        concat!(
            "fn id<T: Copy>(x: T) -> T { x }\n",
            "fn shadow_layers<T: Copy>(seed: T, flag: Bool) -> T {\n",
            "    let x = seed;\n",
            "    let y = x;\n",
            "    let out: T = {\n",
            "        let x = 7;\n",
            "        let x2 = { let x = true; x };\n",
            "        print(\"inner\", x, \":\", x2, \";\");\n",
            "        id(y)\n",
            "    };\n",
            "    if flag {\n",
            "        { let tmp = Option::Some(out); match tmp { Option::Some(v) => { return v; }, Option::None => {} } }\n",
            "    }\n",
            "    out\n",
            "}\n",
            "fn main() {\n",
            "    print(shadow_layers(42, true));\n",
            "    print(shadow_layers(99, false));\n",
            "    if shadow_layers(true, true) { print(\"B1\"); } else { print(\"B0\"); }\n",
            "}\n",
        ),
        concat!(
            "fn id_i(x: Int) -> Int { x }\n",
            "fn shadow_layers_i(seed: Int, flag: Bool) -> Int {\n",
            "    let x = seed;\n",
            "    let y = x;\n",
            "    let out: Int = {\n",
            "        let x = 7;\n",
            "        let x2 = { let x = true; x };\n",
            "        print(\"inner\", x, \":\", x2, \";\");\n",
            "        id_i(y)\n",
            "    };\n",
            "    if flag {\n",
            "        { let tmp = Option::Some(out); match tmp { Option::Some(v) => { return v; }, Option::None => {} } }\n",
            "    }\n",
            "    out\n",
            "}\n",
            "fn id_b(x: Bool) -> Bool { x }\n",
            "fn shadow_layers_b(seed: Bool, flag: Bool) -> Bool {\n",
            "    let x = seed;\n",
            "    let y = x;\n",
            "    let out: Bool = {\n",
            "        let x = 7;\n",
            "        let x2 = { let x = true; x };\n",
            "        print(\"inner\", x, \":\", x2, \";\");\n",
            "        id_b(y)\n",
            "    };\n",
            "    if flag {\n",
            "        { let tmp = Option::Some(out); match tmp { Option::Some(v) => { return v; }, Option::None => {} } }\n",
            "    }\n",
            "    out\n",
            "}\n",
            "fn main() {\n",
            "    print(shadow_layers_i(42, true));\n",
            "    print(shadow_layers_i(99, false));\n",
            "    if shadow_layers_b(true, true) { print(\"B1\"); } else { print(\"B0\"); }\n",
            "}\n",
        ),
        "inner7:true;\n42\ninner7:true;\n99\ninner7:true;\nB1\n",
    );
}

#[test]
fn pattern_binding_shadow_scope_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "pat_sh33",
        concat!(
            "variant Box { Empty, Full(Int) }\n",
            "fn unbox<T: Copy>(b: Box, o: Option<T>, fallback: T) -> T {\n",
            "    let item = fallback;\n",
            "    match b {\n",
            "        Box::Full(item) => {\n",
            "            match o {\n",
            "                Option::Some(item) => { let tmp: T = fallback; return tmp; },\n",
            "                Option::None => { let keep = item; discard keep; }\n",
            "            }\n",
            "        },\n",
            "        Box::Empty => {}\n",
            "    }\n",
            "    match o {\n",
            "        Option::Some(v) => { let item = v; item },\n",
            "        Option::None => { item }\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(unbox(Box::Full(5), Option::Some(11), 99));\n",
            "    print(unbox(Box::Full(5), Option::None, 99));\n",
            "    print(unbox(Box::Empty, Option::Some(7), 99));\n",
            "    print(unbox(Box::Empty, Option::None, 99));\n",
            "}\n",
        ),
        concat!(
            "variant Box { Empty, Full(Int) }\n",
            "fn unbox_i(b: Box, o: Option<Int>, fallback: Int) -> Int {\n",
            "    let item = fallback;\n",
            "    match b {\n",
            "        Box::Full(item) => {\n",
            "            match o {\n",
            "                Option::Some(item) => { let tmp: Int = fallback; return tmp; },\n",
            "                Option::None => { let keep = item; discard keep; }\n",
            "            }\n",
            "        },\n",
            "        Box::Empty => {}\n",
            "    }\n",
            "    match o {\n",
            "        Option::Some(v) => { let item = v; item },\n",
            "        Option::None => { item }\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(unbox_i(Box::Full(5), Option::Some(11), 99));\n",
            "    print(unbox_i(Box::Full(5), Option::None, 99));\n",
            "    print(unbox_i(Box::Empty, Option::Some(7), 99));\n",
            "    print(unbox_i(Box::Empty, Option::None, 99));\n",
            "}\n",
        ),
        "99\n99\n7\n99\n",
    );
}

#[test]
fn block_record_shadow_early_return_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "blk_rec33",
        concat!(
            "record Wrap { inner: Int, tag: Int }\n",
            "fn sum_wrap(w: Wrap) -> Int { w.inner * 10 + w.tag }\n",
            "fn scale<T: Copy>(t: T, w_in: Wrap, n: Int) -> Int {\n",
            "    let w = w_in;\n",
            "    let a = sum_wrap(w);\n",
            "    {\n",
            "        let w = Wrap(inner: 3, tag: 4);\n",
            "        let b = sum_wrap(w) + a;\n",
            "        if b > n { return b; }\n",
            "    }\n",
            "    sum_wrap(w) + scale_inner(t, n)\n",
            "}\n",
            "fn scale_inner<T: Copy>(t: T, n: Int) -> Int {\n",
            "    let w = Wrap(inner: n, tag: 1);\n",
            "    sum_wrap(w)\n",
            "}\n",
            "fn main() {\n",
            "    print(scale(1, Wrap(inner: 5, tag: 2), 10));\n",
            "    print(scale(true, Wrap(inner: 1, tag: 1), 100));\n",
            "}\n",
        ),
        concat!(
            "record Wrap { inner: Int, tag: Int }\n",
            "fn sum_wrap(w: Wrap) -> Int { w.inner * 10 + w.tag }\n",
            "fn scale_inner_i(t: Int, n: Int) -> Int {\n",
            "    let w = Wrap(inner: n, tag: 1);\n",
            "    sum_wrap(w)\n",
            "}\n",
            "fn scale_inner_b(t: Bool, n: Int) -> Int {\n",
            "    let w = Wrap(inner: n, tag: 1);\n",
            "    sum_wrap(w)\n",
            "}\n",
            "fn scale_i(t: Int, w_in: Wrap, n: Int) -> Int {\n",
            "    let w = w_in;\n",
            "    let a = sum_wrap(w);\n",
            "    {\n",
            "        let w = Wrap(inner: 3, tag: 4);\n",
            "        let b = sum_wrap(w) + a;\n",
            "        if b > n { return b; }\n",
            "    }\n",
            "    sum_wrap(w) + scale_inner_i(t, n)\n",
            "}\n",
            "fn scale_b(t: Bool, w_in: Wrap, n: Int) -> Int {\n",
            "    let w = w_in;\n",
            "    let a = sum_wrap(w);\n",
            "    {\n",
            "        let w = Wrap(inner: 3, tag: 4);\n",
            "        let b = sum_wrap(w) + a;\n",
            "        if b > n { return b; }\n",
            "    }\n",
            "    sum_wrap(w) + scale_inner_b(t, n)\n",
            "}\n",
            "fn main() {\n",
            "    print(scale_i(1, Wrap(inner: 5, tag: 2), 10));\n",
            "    print(scale_b(true, Wrap(inner: 1, tag: 1), 100));\n",
            "}\n",
        ),
        "86\n1012\n",
    );
}
