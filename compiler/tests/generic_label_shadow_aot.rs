//! Cross-feature native AOT differential tests (batch 19):
//! multi-argument string-and-value `print` labels around generic template calls
//! with `Pt` record arguments and inner value blocks; inner-block `let` shadowing
//! of mutable record accumulators (`let cur = ...` inside a `while` block) with
//! early `return` from the inner block returning `T`; and exhaustive `Key`
//! variant matching with `Option<U>` and early `return Option::Some(d)` inside a
//! `Copy`-bounded template.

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
fn labelled_trace_pos_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "label_trace",
        concat!(
            "record Pt { x: Int, y: Int }\n",
            "fn trace_pos<T: Copy>(label: Int, t: T, n: Int) -> T {\n",
            "    print(\"step: \", label);\n",
            "    let mut acc = t;\n",
            "    let mut i = 0;\n",
            "    while i < n {\n",
            "        let next = trace_helper(acc, i);\n",
            "        acc = next;\n",
            "        i = i + 1;\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "fn trace_helper<T: Copy>(t: T, k: Int) -> T {\n",
            "    if k % 2 == 0 { t } else { { t } }\n",
            "}\n",
            "fn main() {\n",
            "    let a = trace_pos(1, 42, 4);\n",
            "    print(\"res: \", a);\n",
            "    let b = trace_pos(2, Pt(x: 2, y: 5), 5);\n",
            "    print(\"pt: \", b.x + b.y * 10);\n",
            "}\n",
        ),
        concat!(
            "record Pt { x: Int, y: Int }\n",
            "\n",
            "fn main() {\n",
            "    let a = trace_pos_i(1, 42, 4);\n",
            "    print(\"res: \", a);\n",
            "    let b = trace_pos_pt(2, Pt(x: 2, y: 5), 5);\n",
            "    print(\"pt: \", b.x + b.y * 10);\n",
            "}\n",
            "\n",
            "fn trace_pos_i(label: Int, t: Int, n: Int) -> Int {\n",
            "    print(\"step: \", label);\n",
            "    let mut acc = t;\n",
            "    let mut i = 0;\n",
            "    while i < n {\n",
            "        let next = trace_helper_i(acc, i);\n",
            "        acc = next;\n",
            "        i = i + 1;\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "\n",
            "fn trace_pos_pt(label: Int, t: Pt, n: Int) -> Pt {\n",
            "    print(\"step: \", label);\n",
            "    let mut acc = t;\n",
            "    let mut i = 0;\n",
            "    while i < n {\n",
            "        let next = trace_helper_pt(acc, i);\n",
            "        acc = next;\n",
            "        i = i + 1;\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "\n",
            "fn trace_helper_i(t: Int, k: Int) -> Int {\n",
            "    if k % 2 == 0 {\n",
            "                t\n",
            "            }else {\n",
            "                {\n",
            "                                t\n",
            "                            }\n",
            "            }\n",
            "}\n",
            "\n",
            "fn trace_helper_pt(t: Pt, k: Int) -> Pt {\n",
            "    if k % 2 == 0 {\n",
            "                t\n",
            "            }else {\n",
            "                {\n",
            "                                t\n",
            "                            }\n",
            "            }\n",
            "}\n",
        ),
        "step: 1\nres: 42\nstep: 2\npt: 52\n",
    );
}

#[test]
fn inner_let_shadow_stats_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "inner_let_stats",
        concat!(
            "record Pt { x: Int, y: Int }\n",
            "record Stats { sum: Int, cnt: Int, ok: Bool }\n",
            "fn add_stat(s: Stats, v: Int) -> Stats {\n",
            "    Stats(sum: s.sum + v, cnt: s.cnt + 1, ok: s.ok && v >= 0)\n",
            "}\n",
            "fn stats_step<T: Copy>(t: T, st: Stats, n: Int) -> T {\n",
            "    let mut cur = st;\n",
            "    let mut i = 0;\n",
            "    while i < n {\n",
            "        cur = add_stat(cur, i * 3 - 2);\n",
            "        {\n",
            "            let cur = add_stat(cur, 100);\n",
            "            if cur.sum > 250 { return t; }\n",
            "        }\n",
            "        i = i + 1;\n",
            "    }\n",
            "    t\n",
            "}\n",
            "fn main() {\n",
            "    print(stats_step(88, Stats(sum: 0, cnt: 0, ok: true), 10));\n",
            "    print(stats_step(true, Stats(sum: 10, cnt: 1, ok: false), 3));\n",
            "}\n",
        ),
        concat!(
            "record Pt { x: Int, y: Int }\n",
            "record Stats { sum: Int, cnt: Int, ok: Bool }\n",
            "\n",
            "fn add_stat(s: Stats, v: Int) -> Stats {\n",
            "    Stats(sum: s.sum + v, cnt: s.cnt + 1, ok: s.ok && v >= 0)\n",
            "}\n",
            "\n",
            "fn main() {\n",
            "    print(stats_step_i(88, Stats(sum: 0, cnt: 0, ok: true), 10));\n",
            "    print(stats_step_b(true, Stats(sum: 10, cnt: 1, ok: false), 3));\n",
            "}\n",
            "\n",
            "fn stats_step_b(t: Bool, st: Stats, n: Int) -> Bool {\n",
            "    let mut cur = st;\n",
            "    let mut i = 0;\n",
            "    while i < n {\n",
            "        cur = add_stat(cur, i * 3 - 2);\n",
            "        {\n",
            "                let cur = add_stat(cur, 100);\n",
            "                if cur.sum > 250 {\n",
            "                                return t;\n",
            "                            }\n",
            "            }\n",
            "        i = i + 1;\n",
            "    }\n",
            "    t\n",
            "}\n",
            "\n",
            "fn stats_step_i(t: Int, st: Stats, n: Int) -> Int {\n",
            "    let mut cur = st;\n",
            "    let mut i = 0;\n",
            "    while i < n {\n",
            "        cur = add_stat(cur, i * 3 - 2);\n",
            "        {\n",
            "                let cur = add_stat(cur, 100);\n",
            "                if cur.sum > 250 {\n",
            "                                return t;\n",
            "                            }\n",
            "            }\n",
            "        i = i + 1;\n",
            "    }\n",
            "    t\n",
            "}\n",
        ),
        "88\ntrue\n",
    );
}

#[test]
fn variant_lookup_option_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "var_lookup_opt",
        concat!(
            "variant Key { A, B(Int), C }\n",
            "fn lookup_u<U: Copy>(k: Key, d: U, alt: Option<U>) -> Option<U> {\n",
            "    match k {\n",
            "        Key::A => {\n",
            "            discard d;\n",
            "            return Option::Some(d);\n",
            "        },\n",
            "        Key::B(n) => { if n > 3 { Option::Some(d) } else { alt } },\n",
            "        Key::C => { alt },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let a = match lookup_u(Key::A, 7, Option::None) { Option::Some(v) => { v }, Option::None => { 0 } };\n",
            "    print(\"k1: \", a);\n",
            "    let b = match lookup_u(Key::B(2), 9, Option::Some(1)) { Option::Some(v) => { v }, Option::None => { 0 } };\n",
            "    print(\"k2: \", b);\n",
            "    let c = match lookup_u(Key::C, true, Option::None) { Option::Some(v) => { v }, Option::None => { false } };\n",
            "    print(\"k3: \", c);\n",
            "}\n",
        ),
        concat!(
            "variant Key { A, B(Int), C }\n",
            "\n",
            "fn main() {\n",
            "    let a = match lookup_u_i(Key::A, 7, Option::None) {\n",
            "        Option::Some(v) => {\n",
            "                v\n",
            "            },\n",
            "        Option::None => {\n",
            "                0\n",
            "            },\n",
            "        };\n",
            "    print(\"k1: \", a);\n",
            "    let b = match lookup_u_i(Key::B(2), 9, Option::Some(1)) {\n",
            "        Option::Some(v) => {\n",
            "                v\n",
            "            },\n",
            "        Option::None => {\n",
            "                0\n",
            "            },\n",
            "        };\n",
            "    print(\"k2: \", b);\n",
            "    let c = match lookup_u_b(Key::C, true, Option::None) {\n",
            "        Option::Some(v) => {\n",
            "                v\n",
            "            },\n",
            "        Option::None => {\n",
            "                false\n",
            "            },\n",
            "        };\n",
            "    print(\"k3: \", c);\n",
            "}\n",
            "\n",
            "fn lookup_u_b(k: Key, d: Bool, alt: Option<Bool>) -> Option<Bool> {\n",
            "    match k {\n",
            "            Key::A => {\n",
            "                    discard d;\n",
            "                    return Option::Some(d);\n",
            "                },\n",
            "            Key::B(n) => {\n",
            "                    if n > 3 {\n",
            "                                            Option::Some(d)\n",
            "                                        }else {\n",
            "                                            alt\n",
            "                                        }\n",
            "                },\n",
            "            Key::C => {\n",
            "                    alt\n",
            "                },\n",
            "            }\n",
            "}\n",
            "\n",
            "fn lookup_u_i(k: Key, d: Int, alt: Option<Int>) -> Option<Int> {\n",
            "    match k {\n",
            "            Key::A => {\n",
            "                    discard d;\n",
            "                    return Option::Some(d);\n",
            "                },\n",
            "            Key::B(n) => {\n",
            "                    if n > 3 {\n",
            "                                            Option::Some(d)\n",
            "                                        }else {\n",
            "                                            alt\n",
            "                                        }\n",
            "                },\n",
            "            Key::C => {\n",
            "                    alt\n",
            "                },\n",
            "            }\n",
            "}\n",
        ),
        "k1: 7\nk2: 1\nk3: false\n",
    );
}
