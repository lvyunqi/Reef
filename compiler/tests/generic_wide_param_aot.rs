//! Cross-feature native AOT differential tests (batch 20):
//! ten-parameter `Copy`-bounded templates mixing `T`, `Option<T>`, `Bool` and
//! `Point` parameters with branch and value-block tails; nested `while` loops
//! carrying `Option<T>` bindings with `break` exits and sibling `match` joins;
//! and early returns from nested blocks returning `Option<T>`.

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
fn wide_param_mix_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "wide_param_mix",
        concat!(
            "record Point { x: Int, y: Int }\n",
            "fn wide_mix<T: Copy>(a: Int, t: T, b: Bool, o: Option<T>, p: Point, c: Int, d: Int, u: T, v: Option<T>, flag: Bool) -> T {\n",
            "    let s = a + c + d + p.x - p.y;\n",
            "    if b && flag { return t; }\n",
            "    let first = match o { Option::Some(x) => { x }, Option::None => { u } };\n",
            "    let second = match v { Option::Some(x) => { x }, Option::None => { first } };\n",
            "    if s % 2 == 0 { first } else { { second } }\n",
            "}\n",
            "fn main() {\n",
            "    print(wide_mix(1, 10, true, Option::Some(20), Point(x: 3, y: 4), 5, 6, 30, Option::Some(40), true));\n",
            "    print(wide_mix(2, 10, false, Option::Some(20), Point(x: 3, y: 4), 5, 6, 30, Option::Some(40), false));\n",
            "    print(wide_mix(2, true, false, Option::None, Point(x: 3, y: 4), 5, 6, false, Option::None, false));\n",
            "}\n",
        ),
        concat!(
            "record Point { x: Int, y: Int }\n",
            "\n",
            "fn main() {\n",
            "    print(wide_mix_i(1, 10, true, Option::Some(20), Point(x: 3, y: 4), 5, 6, 30, Option::Some(40), true));\n",
            "    print(wide_mix_i(2, 10, false, Option::Some(20), Point(x: 3, y: 4), 5, 6, 30, Option::Some(40), false));\n",
            "    print(wide_mix_b(2, true, false, Option::None, Point(x: 3, y: 4), 5, 6, false, Option::None, false));\n",
            "}\n",
            "\n",
            "fn wide_mix_b(a: Int, t: Bool, b: Bool, o: Option<Bool>, p: Point, c: Int, d: Int, u: Bool, v: Option<Bool>, flag: Bool) -> Bool {\n",
            "    let s = a + c + d + p.x - p.y;\n",
            "    if b && flag {\n",
            "                return t;\n",
            "            }\n",
            "    let first = match o {\n",
            "        Option::Some(x) => {\n",
            "                x\n",
            "            },\n",
            "        Option::None => {\n",
            "                u\n",
            "            },\n",
            "        };\n",
            "    let second = match v {\n",
            "        Option::Some(x) => {\n",
            "                x\n",
            "            },\n",
            "        Option::None => {\n",
            "                first\n",
            "            },\n",
            "        };\n",
            "    if s % 2 == 0 {\n",
            "                first\n",
            "            }else {\n",
            "                {\n",
            "                                second\n",
            "                            }\n",
            "            }\n",
            "}\n",
            "\n",
            "fn wide_mix_i(a: Int, t: Int, b: Bool, o: Option<Int>, p: Point, c: Int, d: Int, u: Int, v: Option<Int>, flag: Bool) -> Int {\n",
            "    let s = a + c + d + p.x - p.y;\n",
            "    if b && flag {\n",
            "                return t;\n",
            "            }\n",
            "    let first = match o {\n",
            "        Option::Some(x) => {\n",
            "                x\n",
            "            },\n",
            "        Option::None => {\n",
            "                u\n",
            "            },\n",
            "        };\n",
            "    let second = match v {\n",
            "        Option::Some(x) => {\n",
            "                x\n",
            "            },\n",
            "        Option::None => {\n",
            "                first\n",
            "            },\n",
            "        };\n",
            "    if s % 2 == 0 {\n",
            "                first\n",
            "            }else {\n",
            "                {\n",
            "                                second\n",
            "                            }\n",
            "            }\n",
            "}\n",
        ),
        "10\n20\nfalse\n",
    );
}

#[test]
fn nested_loop_carry_option_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "loop_carry_opt",
        concat!(
            "fn outer_state<T: Copy>(t: T, n: Int) -> T {\n",
            "    let mut acc = t;\n",
            "    let mut i = 0;\n",
            "    while i < n {\n",
            "        let mut carry: Option<T> = Option::None;\n",
            "        let mut j = 0;\n",
            "        while j < 4 {\n",
            "            let pick = match carry { Option::Some(v) => { v }, Option::None => { acc } };\n",
            "            carry = if (i + j) % 3 == 0 { Option::Some(t) } else { Option::Some(pick) };\n",
            "            if j == 2 && i % 2 == 1 { break; }\n",
            "            j = j + 1;\n",
            "        }\n",
            "        acc = match carry { Option::Some(v) => { v }, Option::None => { t } };\n",
            "        i = i + 1;\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "fn main() {\n",
            "    print(outer_state(77, 5));\n",
            "    print(outer_state(false, 6));\n",
            "}\n",
        ),
        concat!(
            "\n",
            "\n",
            "fn main() {\n",
            "    print(outer_state_i(77, 5));\n",
            "    print(outer_state_b(false, 6));\n",
            "}\n",
            "\n",
            "fn outer_state_b(t: Bool, n: Int) -> Bool {\n",
            "    let mut acc = t;\n",
            "    let mut i = 0;\n",
            "    while i < n {\n",
            "        let mut carry: Option<Bool> = Option::None;\n",
            "        let mut j = 0;\n",
            "        while j < 4 {\n",
            "            let pick = match carry {\n",
            "                Option::Some(v) => {\n",
            "                        v\n",
            "                    },\n",
            "                Option::None => {\n",
            "                        acc\n",
            "                    },\n",
            "                };\n",
            "            carry = if (i + j) % 3 == 0 {\n",
            "                    Option::Some(t)\n",
            "                }else {\n",
            "                    Option::Some(pick)\n",
            "                };\n",
            "            if j == 2 && i % 2 == 1 {\n",
            "                        break;\n",
            "                    }\n",
            "            j = j + 1;\n",
            "        }\n",
            "        acc = match carry {\n",
            "            Option::Some(v) => {\n",
            "                    v\n",
            "                },\n",
            "            Option::None => {\n",
            "                    t\n",
            "                },\n",
            "            };\n",
            "        i = i + 1;\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "\n",
            "fn outer_state_i(t: Int, n: Int) -> Int {\n",
            "    let mut acc = t;\n",
            "    let mut i = 0;\n",
            "    while i < n {\n",
            "        let mut carry: Option<Int> = Option::None;\n",
            "        let mut j = 0;\n",
            "        while j < 4 {\n",
            "            let pick = match carry {\n",
            "                Option::Some(v) => {\n",
            "                        v\n",
            "                    },\n",
            "                Option::None => {\n",
            "                        acc\n",
            "                    },\n",
            "                };\n",
            "            carry = if (i + j) % 3 == 0 {\n",
            "                    Option::Some(t)\n",
            "                }else {\n",
            "                    Option::Some(pick)\n",
            "                };\n",
            "            if j == 2 && i % 2 == 1 {\n",
            "                        break;\n",
            "                    }\n",
            "            j = j + 1;\n",
            "        }\n",
            "        acc = match carry {\n",
            "            Option::Some(v) => {\n",
            "                    v\n",
            "                },\n",
            "            Option::None => {\n",
            "                    t\n",
            "                },\n",
            "            };\n",
            "        i = i + 1;\n",
            "    }\n",
            "    acc\n",
            "}\n",
        ),
        "77\nfalse\n",
    );
}

#[test]
fn rebalance_pair_option_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "rebal_pair_opt",
        concat!(
            "record Pair { l: Int, r: Int }\n",
            "fn rebalance<T: Copy>(p: Pair, o: Option<T>, fb: T) -> Option<T> {\n",
            "    if p.l > p.r {\n",
            "        { return Option::Some(fb); }\n",
            "    }\n",
            "    let mid = (p.l + p.r) / 2;\n",
            "    if mid == 0 { Option::None } else { o }\n",
            "}\n",
            "fn main() {\n",
            "    let a = rebalance(Pair(l: 9, r: 2), Option::Some(3), 8);\n",
            "    match a { Option::Some(v) => { print(v); }, Option::None => { print(0 - 1); } }\n",
            "    let b = rebalance(Pair(l: 3, r: 7), Option::Some(true), false);\n",
            "    match b { Option::Some(v) => { print(v); }, Option::None => { print(false); } }\n",
            "}\n",
        ),
        concat!(
            "record Pair { l: Int, r: Int }\n",
            "\n",
            "fn main() {\n",
            "    let a = rebalance_i(Pair(l: 9, r: 2), Option::Some(3), 8);\n",
            "    match a {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0 - 1);\n",
            "                },\n",
            "            }\n",
            "    let b = rebalance_b(Pair(l: 3, r: 7), Option::Some(true), false);\n",
            "    match b {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(false);\n",
            "                },\n",
            "            }\n",
            "}\n",
            "\n",
            "fn rebalance_b(p: Pair, o: Option<Bool>, fb: Bool) -> Option<Bool> {\n",
            "    if p.l > p.r {\n",
            "                {\n",
            "                                return Option::Some(fb);\n",
            "                            }\n",
            "            }\n",
            "    let mid = (p.l + p.r) / 2;\n",
            "    if mid == 0 {\n",
            "                Option::None\n",
            "            }else {\n",
            "                o\n",
            "            }\n",
            "}\n",
            "\n",
            "fn rebalance_i(p: Pair, o: Option<Int>, fb: Int) -> Option<Int> {\n",
            "    if p.l > p.r {\n",
            "                {\n",
            "                                return Option::Some(fb);\n",
            "                            }\n",
            "            }\n",
            "    let mid = (p.l + p.r) / 2;\n",
            "    if mid == 0 {\n",
            "                Option::None\n",
            "            }else {\n",
            "                o\n",
            "            }\n",
            "}\n",
        ),
        "8\ntrue\n",
    );
}
