//! Cross-feature native AOT differential tests (batch 23):
//! two-level nested record construction and field projection (`Outer.part.a` /
//! `b`) inside a `T: Copy` loop; non-generic closed-variant factory calls matched
//! with block-local accumulators into sibling `Option<T>` arms; and deeply
//! nested value `if` / value block / boolean short-circuit chains returning `T`.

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
fn outer_inner_record_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "outer_inner_rec",
        concat!(
            "record Inner { a: Int, b: Bool }\n",
            "record Outer { part: Inner, tag: Int }\n",
            "fn deep_proj<T: Copy>(t: T, o: Outer, k: Int) -> T {\n",
            "    let mut acc = t;\n",
            "    let mut i = 0;\n",
            "    while i < k {\n",
            "        let p = Outer(part: Inner(a: o.part.a + i, b: o.part.b || i % 2 == 0), tag: o.tag + 1);\n",
            "        if p.part.b && p.tag > 3 {\n",
            "            acc = t;\n",
            "        }\n",
            "        i = i + 1;\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "fn main() {\n",
            "    print(deep_proj(33, Outer(part: Inner(a: 1, b: false), tag: 2), 5));\n",
            "    print(deep_proj(true, Outer(part: Inner(a: 0, b: true), tag: 1), 3));\n",
            "}\n",
        ),
        concat!(
            "record Inner { a: Int, b: Bool }\n",
            "record Outer { part: Inner, tag: Int }\n",
            "\n",
            "fn main() {\n",
            "    print(deep_proj_i(33, Outer(part: Inner(a: 1, b: false), tag: 2), 5));\n",
            "    print(deep_proj_b(true, Outer(part: Inner(a: 0, b: true), tag: 1), 3));\n",
            "}\n",
            "\n",
            "fn deep_proj_b(t: Bool, o: Outer, k: Int) -> Bool {\n",
            "    let mut acc = t;\n",
            "    let mut i = 0;\n",
            "    while i < k {\n",
            "        let p = Outer(part: Inner(a: o.part.a + i, b: o.part.b || i % 2 == 0), tag: o.tag + 1);\n",
            "        if p.part.b && p.tag > 3 {\n",
            "                    acc = t;\n",
            "                }\n",
            "        i = i + 1;\n",
            "    }\n",
            "    acc\n",
            "}\n",
            "\n",
            "fn deep_proj_i(t: Int, o: Outer, k: Int) -> Int {\n",
            "    let mut acc = t;\n",
            "    let mut i = 0;\n",
            "    while i < k {\n",
            "        let p = Outer(part: Inner(a: o.part.a + i, b: o.part.b || i % 2 == 0), tag: o.tag + 1);\n",
            "        if p.part.b && p.tag > 3 {\n",
            "                    acc = t;\n",
            "                }\n",
            "        i = i + 1;\n",
            "    }\n",
            "    acc\n",
            "}\n",
        ),
        "33\ntrue\n",
    );
}

#[test]
fn route_make_code_opt_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "route_code_opt",
        concat!(
            "variant Code { Alpha, Beta(Int), Gamma(Bool) }\n",
            "fn make_code(n: Int) -> Code {\n",
            "    if n == 0 { Code::Alpha } else { if n > 0 { Code::Beta(n) } else { Code::Gamma(false) } }\n",
            "}\n",
            "fn route<T: Copy>(t: T, n: Int, alt: Option<T>) -> Option<T> {\n",
            "    let chosen = match make_code(n) {\n",
            "        Code::Alpha => {\n",
            "            let mut sum = 0;\n",
            "            let mut i = 0;\n",
            "            while i < 4 { sum = sum + i; i = i + 1; }\n",
            "            if sum > 3 { Option::Some(t) } else { alt }\n",
            "        },\n",
            "        Code::Beta(k) => {\n",
            "            if k % 2 == 0 { alt } else { Option::None }\n",
            "        },\n",
            "        Code::Gamma(flag) => {\n",
            "            if flag { Option::Some(t) } else { alt }\n",
            "        },\n",
            "    };\n",
            "    match chosen {\n",
            "        Option::Some(v) => { Option::Some(v) },\n",
            "        Option::None => { Option::None },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    match route(9, 0, Option::None) { Option::Some(v) => { print(v); }, Option::None => { print(0 - 1); } }\n",
            "    match route(9, 3, Option::Some(4)) { Option::Some(v) => { print(v); }, Option::None => { print(0 - 2); } }\n",
            "    match route(true, 2, Option::Some(true)) { Option::Some(v) => { print(v); }, Option::None => { print(false); } }\n",
            "}\n",
        ),
        concat!(
            "variant Code { Alpha, Beta(Int), Gamma(Bool) }\n",
            "\n",
            "fn make_code(n: Int) -> Code {\n",
            "    if n == 0 {\n",
            "                Code::Alpha\n",
            "            }else {\n",
            "                if n > 0 {\n",
            "                                    Code::Beta(n)\n",
            "                                }else {\n",
            "                                    Code::Gamma(false)\n",
            "                                }\n",
            "            }\n",
            "}\n",
            "\n",
            "fn main() {\n",
            "    match route_i(9, 0, Option::None) {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0 - 1);\n",
            "                },\n",
            "            }\n",
            "    match route_i(9, 3, Option::Some(4)) {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0 - 2);\n",
            "                },\n",
            "            }\n",
            "    match route_b(true, 2, Option::Some(true)) {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(false);\n",
            "                },\n",
            "            }\n",
            "}\n",
            "\n",
            "fn route_b(t: Bool, n: Int, alt: Option<Bool>) -> Option<Bool> {\n",
            "    let chosen = match make_code(n) {\n",
            "        Code::Alpha => {\n",
            "                let mut sum = 0;\n",
            "                let mut i = 0;\n",
            "                while i < 4 {\n",
            "                                sum = sum + i;\n",
            "                                i = i + 1;\n",
            "                            }\n",
            "                if sum > 3 {\n",
            "                                        Option::Some(t)\n",
            "                                    }else {\n",
            "                                        alt\n",
            "                                    }\n",
            "            },\n",
            "        Code::Beta(k) => {\n",
            "                if k % 2 == 0 {\n",
            "                                        alt\n",
            "                                    }else {\n",
            "                                        Option::None\n",
            "                                    }\n",
            "            },\n",
            "        Code::Gamma(flag) => {\n",
            "                if flag {\n",
            "                                        Option::Some(t)\n",
            "                                    }else {\n",
            "                                        alt\n",
            "                                    }\n",
            "            },\n",
            "        };\n",
            "    match chosen {\n",
            "            Option::Some(v) => {\n",
            "                    Option::Some(v)\n",
            "                },\n",
            "            Option::None => {\n",
            "                    Option::None\n",
            "                },\n",
            "            }\n",
            "}\n",
            "\n",
            "fn route_i(t: Int, n: Int, alt: Option<Int>) -> Option<Int> {\n",
            "    let chosen = match make_code(n) {\n",
            "        Code::Alpha => {\n",
            "                let mut sum = 0;\n",
            "                let mut i = 0;\n",
            "                while i < 4 {\n",
            "                                sum = sum + i;\n",
            "                                i = i + 1;\n",
            "                            }\n",
            "                if sum > 3 {\n",
            "                                        Option::Some(t)\n",
            "                                    }else {\n",
            "                                        alt\n",
            "                                    }\n",
            "            },\n",
            "        Code::Beta(k) => {\n",
            "                if k % 2 == 0 {\n",
            "                                        alt\n",
            "                                    }else {\n",
            "                                        Option::None\n",
            "                                    }\n",
            "            },\n",
            "        Code::Gamma(flag) => {\n",
            "                if flag {\n",
            "                                        Option::Some(t)\n",
            "                                    }else {\n",
            "                                        alt\n",
            "                                    }\n",
            "            },\n",
            "        };\n",
            "    match chosen {\n",
            "            Option::Some(v) => {\n",
            "                    Option::Some(v)\n",
            "                },\n",
            "            Option::None => {\n",
            "                    Option::None\n",
            "                },\n",
            "            }\n",
            "}\n",
        ),
        "9\n-2\ntrue\n",
    );
}

#[test]
fn nest_ifs_symbolic_t_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "nest_ifs_t",
        concat!(
            "fn nest_ifs<T: Copy>(t: T, a: Bool, b: Bool, c: Bool) -> T {\n",
            "    if a {\n",
            "        if b { { t } } else { if c { t } else { { t } } }\n",
            "    } else {\n",
            "        if !b && c { t } else { if b || !c { t } else { t } }\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(nest_ifs(1, true, false, true));\n",
            "    print(nest_ifs(true, false, true, false));\n",
            "    print(nest_ifs(false, false, false, true));\n",
            "}\n",
        ),
        concat!(
            "\n",
            "\n",
            "fn main() {\n",
            "    print(nest_ifs_i(1, true, false, true));\n",
            "    print(nest_ifs_b(true, false, true, false));\n",
            "    print(nest_ifs_b(false, false, false, true));\n",
            "}\n",
            "\n",
            "fn nest_ifs_b(t: Bool, a: Bool, b: Bool, c: Bool) -> Bool {\n",
            "    if a {\n",
            "                if b {\n",
            "                                    {\n",
            "                                                            t\n",
            "                                                        }\n",
            "                                }else {\n",
            "                                    if c {\n",
            "                                                                t\n",
            "                                                            }else {\n",
            "                                                                {\n",
            "                                                                                                t\n",
            "                                                                                            }\n",
            "                                                            }\n",
            "                                }\n",
            "            }else {\n",
            "                if !b && c {\n",
            "                                    t\n",
            "                                }else {\n",
            "                                    if b || !c {\n",
            "                                                                t\n",
            "                                                            }else {\n",
            "                                                                t\n",
            "                                                            }\n",
            "                                }\n",
            "            }\n",
            "}\n",
            "\n",
            "fn nest_ifs_i(t: Int, a: Bool, b: Bool, c: Bool) -> Int {\n",
            "    if a {\n",
            "                if b {\n",
            "                                    {\n",
            "                                                            t\n",
            "                                                        }\n",
            "                                }else {\n",
            "                                    if c {\n",
            "                                                                t\n",
            "                                                            }else {\n",
            "                                                                {\n",
            "                                                                                                t\n",
            "                                                                                            }\n",
            "                                                            }\n",
            "                                }\n",
            "            }else {\n",
            "                if !b && c {\n",
            "                                    t\n",
            "                                }else {\n",
            "                                    if b || !c {\n",
            "                                                                t\n",
            "                                                            }else {\n",
            "                                                                t\n",
            "                                                            }\n",
            "                                }\n",
            "            }\n",
            "}\n",
        ),
        "1\ntrue\nfalse\n",
    );
}
