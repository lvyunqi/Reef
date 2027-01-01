//! Native AOT differential test for sibling `Option<T>` branches supplying
//! `Option` container context to `Option::None` tails in unannotated `let` initializers.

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
fn sibling_option_t_none_tails_match_manual_natively() {
    require_linux!();
    assert_generic_matches_manual(
        "sibling_opt_none",
        concat!(
            "record Cfg { base: Int, step: Int, limit: Int }\n",
            "variant Tag { Pos, Neg, Zero }\n",
            "fn tag_of(n: Int) -> Tag {\n",
            "    if n > 0 { Tag::Pos } else if n < 0 { Tag::Neg } else { Tag::Zero }\n",
            "}\n",
            "fn combine9<T: Copy>(t: T, a: Int, b: Int, c: Int, d: Bool, e: Int, f: Option<T>, g: Int, h: Bool) -> T {\n",
            "    let s = (a + b) - (c + e + g);\n",
            "    let bonus = if d && h { s } else { a - c };\n",
            "    let chosen = match tag_of(bonus) {\n",
            "        Tag::Pos => { f },\n",
            "        Tag::Neg => { Option::Some(t) },\n",
            "        Tag::Zero => { Option::None },\n",
            "    };\n",
            "    match chosen {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(combine9(10, 5, 2, 1, true, 1, Option::Some(30), 2, true));\n",
            "    print(combine9(10, 5, 2, 8, false, 1, Option::Some(30), 2, true));\n",
            "    print(combine9(true, 5, 2, 8, true, 1, Option::Some(false), 2, true));\n",
            "}\n",
        ),
        concat!(
            "record Cfg { base: Int, step: Int, limit: Int }\n",
            "variant Tag { Pos, Neg, Zero }\n",
            "\n",
            "fn tag_of(n: Int) -> Tag {\n",
            "    if n > 0 {\n",
            "                Tag::Pos\n",
            "            }else {\n",
            "                if n < 0 {\n",
            "                                    Tag::Neg\n",
            "                                }else {\n",
            "                                    Tag::Zero\n",
            "                                }\n",
            "            }\n",
            "}\n",
            "\n",
            "fn main() {\n",
            "    print(combine9_i(10, 5, 2, 1, true, 1, Option::Some(30), 2, true));\n",
            "    print(combine9_i(10, 5, 2, 8, false, 1, Option::Some(30), 2, true));\n",
            "    print(combine9_b(true, 5, 2, 8, true, 1, Option::Some(false), 2, true));\n",
            "}\n",
            "\n",
            "fn combine9_b(t: Bool, a: Int, b: Int, c: Int, d: Bool, e: Int, f: Option<Bool>, g: Int, h: Bool) -> Bool {\n",
            "    let s = (a + b) - (c + e + g);\n",
            "    let bonus = if d && h {\n",
            "            s\n",
            "        }else {\n",
            "            a - c\n",
            "        };\n",
            "    let chosen = match tag_of(bonus) {\n",
            "        Tag::Pos => {\n",
            "                f\n",
            "            },\n",
            "        Tag::Neg => {\n",
            "                Option::Some(t)\n",
            "            },\n",
            "        Tag::Zero => {\n",
            "                Option::None\n",
            "            },\n",
            "        };\n",
            "    match chosen {\n",
            "            Option::Some(v) => {\n",
            "                    v\n",
            "                },\n",
            "            Option::None => {\n",
            "                    t\n",
            "                },\n",
            "            }\n",
            "}\n",
            "\n",
            "fn combine9_i(t: Int, a: Int, b: Int, c: Int, d: Bool, e: Int, f: Option<Int>, g: Int, h: Bool) -> Int {\n",
            "    let s = (a + b) - (c + e + g);\n",
            "    let bonus = if d && h {\n",
            "            s\n",
            "        }else {\n",
            "            a - c\n",
            "        };\n",
            "    let chosen = match tag_of(bonus) {\n",
            "        Tag::Pos => {\n",
            "                f\n",
            "            },\n",
            "        Tag::Neg => {\n",
            "                Option::Some(t)\n",
            "            },\n",
            "        Tag::Zero => {\n",
            "                Option::None\n",
            "            },\n",
            "        };\n",
            "    match chosen {\n",
            "            Option::Some(v) => {\n",
            "                    v\n",
            "                },\n",
            "            Option::None => {\n",
            "                    t\n",
            "                },\n",
            "            }\n",
            "}\n",
        ),
        "30\n10\ntrue\n",
    );
}
