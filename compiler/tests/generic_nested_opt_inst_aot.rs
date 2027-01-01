//! Cross-feature native AOT differential tests (batch 16):
//! instantiating `T` itself as `Option<Int>` so `Option<T>` becomes
//! `Option<Option<Int>>` inside generic templates with sibling `Option<T>` /
//! `Option::None` joins, recursive `T`-returning templates wrapping `inner`
//! into `Option<T>` with `let` type annotations, and chained sibling `Option<T>`
//! matches with concrete and `None` arguments.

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
fn t_is_option_int_wrap_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "opt_t_wrap",
        concat!(
            "fn wrap_or_default<T: Copy>(t: T, fallback: Option<T>, b: Bool) -> T {\n",
            "    let chosen = if b { Option::Some(t) } else { fallback };\n",
            "    let merged = match chosen {\n",
            "        Option::Some(v) => { Option::Some(v) },\n",
            "        Option::None => { Option::None },\n",
            "    };\n",
            "    match merged {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let a = wrap_or_default(Option::Some(7), Option::Some(Option::Some(9)), true);\n",
            "    match a {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0 - 11); },\n",
            "    }\n",
            "    let b = wrap_or_default(Option::Some(7), Option::None, false);\n",
            "    match b {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0 - 22); },\n",
            "    }\n",
            "    let c = wrap_or_default(Option::Some(12), Option::Some(Option::None), false);\n",
            "    match c {\n",
            "        Option::Some(v) => { print(v + 100); },\n",
            "        Option::None => { print(0 - 33); },\n",
            "    }\n",
            "    let same = a == c;\n",
            "    print(same);\n",
            "}\n",
        ),
        concat!(
            "\n",
            "\n",
            "fn main() {\n",
            "    let a = wrap_or_default_oi(Option::Some(7), Option::Some(Option::Some(9)), true);\n",
            "    match a {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0 - 11);\n",
            "                },\n",
            "            }\n",
            "    let b = wrap_or_default_oi(Option::Some(7), Option::None, false);\n",
            "    match b {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0 - 22);\n",
            "                },\n",
            "            }\n",
            "    let c = wrap_or_default_oi(Option::Some(12), Option::Some(Option::None), false);\n",
            "    match c {\n",
            "            Option::Some(v) => {\n",
            "                    print(v + 100);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0 - 33);\n",
            "                },\n",
            "            }\n",
            "    let same = a == c;\n",
            "    print(same);\n",
            "}\n",
            "\n",
            "fn wrap_or_default_oi(t: Option<Int>, fallback: Option<Option<Int>>, b: Bool) -> Option<Int> {\n",
            "    let chosen = if b {\n",
            "            Option::Some(t)\n",
            "        }else {\n",
            "            fallback\n",
            "        };\n",
            "    let merged = match chosen {\n",
            "        Option::Some(v) => {\n",
            "                Option::Some(v)\n",
            "            },\n",
            "        Option::None => {\n",
            "                Option::None\n",
            "            },\n",
            "        };\n",
            "    match merged {\n",
            "            Option::Some(v) => {\n",
            "                    v\n",
            "                },\n",
            "            Option::None => {\n",
            "                    t\n",
            "                },\n",
            "            }\n",
            "}\n",
        ),
        "7\n7\n-33\nfalse\n",
    );
}

#[test]
fn t_is_option_recursion_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "opt_t_rec",
        concat!(
            "fn recurse_opt<T: Copy>(t: T, depth: Int) -> T {\n",
            "    if depth <= 0 { return t; }\n",
            "    let inner = recurse_opt(t, depth - 1);\n",
            "    match depth % 3 {\n",
            "        0 => { inner },\n",
            "        _ => {\n",
            "            let wrap: Option<T> = Option::Some(inner);\n",
            "            match wrap {\n",
            "                Option::Some(v) => { v },\n",
            "                Option::None => { t },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let x = recurse_opt(Option::Some(42), 5);\n",
            "    match x {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    let z: Option<Option<Int>> = Option::Some(Option::Some(3));\n",
            "    let y: Option<Option<Option<Int>>> = Option::Some(z);\n",
            "    match y {\n",
            "        Option::Some(a) => {\n",
            "            match a {\n",
            "                Option::Some(b) => {\n",
            "                    match b {\n",
            "                        Option::Some(v) => { print(v); },\n",
            "                        Option::None => { print(0 - 9); },\n",
            "                    }\n",
            "                },\n",
            "                Option::None => { print(0 - 1); },\n",
            "            }\n",
            "        },\n",
            "        Option::None => { print(0 - 2); },\n",
            "    }\n",
            "}\n",
        ),
        concat!(
            "\n",
            "\n",
            "fn main() {\n",
            "    let x = recurse_opt_oi(Option::Some(42), 5);\n",
            "    match x {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0);\n",
            "                },\n",
            "            }\n",
            "    let z: Option<Option<Int>> = Option::Some(Option::Some(3));\n",
            "    let y: Option<Option<Option<Int>>> = Option::Some(z);\n",
            "    match y {\n",
            "            Option::Some(a) => {\n",
            "                    match a {\n",
            "                                        Option::Some(b) => {\n",
            "                                                match b {\n",
            "                                                                                Option::Some(v) => {\n",
            "                                                                                        print(v);\n",
            "                                                                                    },\n",
            "                                                                                Option::None => {\n",
            "                                                                                        print(0 - 9);\n",
            "                                                                                    },\n",
            "                                                                                }\n",
            "                                            },\n",
            "                                        Option::None => {\n",
            "                                                print(0 - 1);\n",
            "                                            },\n",
            "                                        }\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0 - 2);\n",
            "                },\n",
            "            }\n",
            "}\n",
            "\n",
            "fn recurse_opt_oi(t: Option<Int>, depth: Int) -> Option<Int> {\n",
            "    if depth <= 0 {\n",
            "                return t;\n",
            "            }\n",
            "    let inner = recurse_opt_oi(t, depth - 1);\n",
            "    match depth % 3 {\n",
            "            0 => {\n",
            "                    inner\n",
            "                },\n",
            "            _ => {\n",
            "                    let wrap: Option<Option<Int>> = Option::Some(inner);\n",
            "                    match wrap {\n",
            "                                        Option::Some(v) => {\n",
            "                                                v\n",
            "                                            },\n",
            "                                        Option::None => {\n",
            "                                                t\n",
            "                                            },\n",
            "                                        }\n",
            "                },\n",
            "            }\n",
            "}\n",
        ),
        "42\n3\n",
    );
}

#[test]
fn t_is_option_sibling_none_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "opt_t_sib",
        concat!(
            "fn sibling_chain<T: Copy>(t: T, alt: Option<T>, n: Int) -> T {\n",
            "    let picked = match n {\n",
            "        0 => { alt },\n",
            "        1 => { Option::Some(t) },\n",
            "        _ => { Option::None },\n",
            "    };\n",
            "    let picked2 = match n - 1 {\n",
            "        0 => { picked },\n",
            "        _ => { Option::None },\n",
            "    };\n",
            "    match picked2 {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let r1 = sibling_chain(Option::Some(5), Option::Some(Option::Some(8)), 0);\n",
            "    let r2 = sibling_chain(Option::Some(5), Option::None, 2);\n",
            "    let r3 = sibling_chain(Option::Some(6), Option::None, 3);\n",
            "    match r1 { Option::Some(v) => { print(v); }, Option::None => { print(0); } }\n",
            "    match r2 { Option::Some(v) => { print(v); }, Option::None => { print(0 - 4); } }\n",
            "    match r3 { Option::Some(v) => { print(v + 50); }, Option::None => { print(0 - 5); } }\n",
            "}\n",
        ),
        concat!(
            "\n",
            "\n",
            "fn main() {\n",
            "    let r1 = sibling_chain_oi(Option::Some(5), Option::Some(Option::Some(8)), 0);\n",
            "    let r2 = sibling_chain_oi(Option::Some(5), Option::None, 2);\n",
            "    let r3 = sibling_chain_oi(Option::Some(6), Option::None, 3);\n",
            "    match r1 {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0);\n",
            "                },\n",
            "            }\n",
            "    match r2 {\n",
            "            Option::Some(v) => {\n",
            "                    print(v);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0 - 4);\n",
            "                },\n",
            "            }\n",
            "    match r3 {\n",
            "            Option::Some(v) => {\n",
            "                    print(v + 50);\n",
            "                },\n",
            "            Option::None => {\n",
            "                    print(0 - 5);\n",
            "                },\n",
            "            }\n",
            "}\n",
            "\n",
            "fn sibling_chain_oi(t: Option<Int>, alt: Option<Option<Int>>, n: Int) -> Option<Int> {\n",
            "    let picked = match n {\n",
            "        0 => {\n",
            "                alt\n",
            "            },\n",
            "        1 => {\n",
            "                Option::Some(t)\n",
            "            },\n",
            "        _ => {\n",
            "                Option::None\n",
            "            },\n",
            "        };\n",
            "    let picked2 = match n - 1 {\n",
            "        0 => {\n",
            "                picked\n",
            "            },\n",
            "        _ => {\n",
            "                Option::None\n",
            "            },\n",
            "        };\n",
            "    match picked2 {\n",
            "            Option::Some(v) => {\n",
            "                    v\n",
            "                },\n",
            "            Option::None => {\n",
            "                    t\n",
            "                },\n",
            "            }\n",
            "}\n",
        ),
        "5\n5\n56\n",
    );
}
