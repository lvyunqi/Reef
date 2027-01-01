//! Cross-feature native AOT differential tests (batch 24):
//! REQ-024 variable vs function namespace separation when a local variable
//! shares its spelling with a non-generic function (`bias` / `bias(bias)`) or
//! with a generic template (`id_g` local variable and `id_g(...)` template call)
//! inside `Copy`-bounded templates, plus generic `T` values interleaved with
//! non-generic record rotation loops.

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
fn ns_fn_shadow_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "ns_fn_shadow",
        concat!(
            "fn bias(n: Int) -> Int { n + 100 }\n",
            "fn id_g<T: Copy>(x: T) -> T { x }\n",
            "fn ns_mix<T: Copy>(t: T, start: Int) -> T {\n",
            "    let bias = start;\n",
            "    let sum = bias(bias) + bias;\n",
            "    let mut i = 0;\n",
            "    while i < sum % 3 {\n",
            "        let cur = id_g(t);\n",
            "        discard sum;\n",
            "        i = i + 1;\n",
            "    }\n",
            "    t\n",
            "}\n",
            "fn main() {\n",
            "    print(ns_mix(42, 2));\n",
            "    print(ns_mix(true, 1));\n",
            "}\n",
        ),
        concat!(
            "\n",
            "\n",
            "fn bias(n: Int) -> Int {\n",
            "    n + 100\n",
            "}\n",
            "\n",
            "fn main() {\n",
            "    print(ns_mix_i(42, 2));\n",
            "    print(ns_mix_b(true, 1));\n",
            "}\n",
            "\n",
            "fn ns_mix_b(t: Bool, start: Int) -> Bool {\n",
            "    let bias = start;\n",
            "    let sum = bias(bias) + bias;\n",
            "    let mut i = 0;\n",
            "    while i < sum % 3 {\n",
            "        let cur = id_g_b(t);\n",
            "        discard sum;\n",
            "        i = i + 1;\n",
            "    }\n",
            "    t\n",
            "}\n",
            "\n",
            "fn ns_mix_i(t: Int, start: Int) -> Int {\n",
            "    let bias = start;\n",
            "    let sum = bias(bias) + bias;\n",
            "    let mut i = 0;\n",
            "    while i < sum % 3 {\n",
            "        let cur = id_g_i(t);\n",
            "        discard sum;\n",
            "        i = i + 1;\n",
            "    }\n",
            "    t\n",
            "}\n",
            "\n",
            "fn id_g_b(x: Bool) -> Bool {\n",
            "    x\n",
            "}\n",
            "\n",
            "fn id_g_i(x: Int) -> Int {\n",
            "    x\n",
            "}\n",
        ),
        "42\ntrue\n",
    );
}

#[test]
fn ns_template_shadow_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "ns_tmpl_shadow",
        concat!(
            "fn id_g<T: Copy>(x: T) -> T { x }\n",
            "fn opt_g<T: Copy>(o: Option<T>) -> Option<T> { o }\n",
            "fn ns_tmpl<T: Copy>(t: T, start: Int) -> T {\n",
            "    let id_g = start;\n",
            "    let n = id_g(id_g);\n",
            "    let r = opt_g(Option::Some(n));\n",
            "    discard n;\n",
            "    match r {\n",
            "        Option::Some(v) => { t },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(ns_tmpl(7, 4));\n",
            "    print(ns_tmpl(false, 2));\n",
            "}\n",
        ),
        concat!(
            "\n",
            "\n",
            "fn main() {\n",
            "    print(ns_tmpl_i(7, 4));\n",
            "    print(ns_tmpl_b(false, 2));\n",
            "}\n",
            "\n",
            "fn ns_tmpl_b(t: Bool, start: Int) -> Bool {\n",
            "    let id_g = start;\n",
            "    let n = id_g_i(id_g);\n",
            "    let r = opt_g_i(Option::Some(n));\n",
            "    discard n;\n",
            "    match r {\n",
            "            Option::Some(v) => {\n",
            "                    t\n",
            "                },\n",
            "            Option::None => {\n",
            "                    t\n",
            "                },\n",
            "            }\n",
            "}\n",
            "\n",
            "fn ns_tmpl_i(t: Int, start: Int) -> Int {\n",
            "    let id_g = start;\n",
            "    let n = id_g_i(id_g);\n",
            "    let r = opt_g_i(Option::Some(n));\n",
            "    discard n;\n",
            "    match r {\n",
            "            Option::Some(v) => {\n",
            "                    t\n",
            "                },\n",
            "            Option::None => {\n",
            "                    t\n",
            "                },\n",
            "            }\n",
            "}\n",
            "\n",
            "fn id_g_i(x: Int) -> Int {\n",
            "    x\n",
            "}\n",
            "\n",
            "fn opt_g_i(o: Option<Int>) -> Option<Int> {\n",
            "    o\n",
            "}\n",
        ),
        "7\nfalse\n",
    );
}

#[test]
fn rot_pair_generic_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "rot_pair_gen",
        concat!(
            "record Pair { l: Int, r: Int }\n",
            "fn rot(p: Pair, k: Int) -> Pair {\n",
            "    let mut cur = p;\n",
            "    let mut i = 0;\n",
            "    while i < k {\n",
            "        cur = Pair(l: cur.r + 1, r: cur.l);\n",
            "        i = i + 1;\n",
            "    }\n",
            "    cur\n",
            "}\n",
            "fn mix_pair<T: Copy>(p: Pair, t: T) -> T {\n",
            "    let p2 = rot(p, 3);\n",
            "    discard p2.l + p2.r;\n",
            "    t\n",
            "}\n",
            "fn main() {\n",
            "    print(mix_pair(Pair(l: 4, r: 9), 17));\n",
            "    print(mix_pair(Pair(l: 1, r: 2), true));\n",
            "}\n",
        ),
        concat!(
            "record Pair { l: Int, r: Int }\n",
            "\n",
            "fn rot(p: Pair, k: Int) -> Pair {\n",
            "    let mut cur = p;\n",
            "    let mut i = 0;\n",
            "    while i < k {\n",
            "        cur = Pair(l: cur.r + 1, r: cur.l);\n",
            "        i = i + 1;\n",
            "    }\n",
            "    cur\n",
            "}\n",
            "\n",
            "fn main() {\n",
            "    print(mix_pair_i(Pair(l: 4, r: 9), 17));\n",
            "    print(mix_pair_b(Pair(l: 1, r: 2), true));\n",
            "}\n",
            "\n",
            "fn mix_pair_b(p: Pair, t: Bool) -> Bool {\n",
            "    let p2 = rot(p, 3);\n",
            "    discard p2.l + p2.r;\n",
            "    t\n",
            "}\n",
            "\n",
            "fn mix_pair_i(p: Pair, t: Int) -> Int {\n",
            "    let p2 = rot(p, 3);\n",
            "    discard p2.l + p2.r;\n",
            "    t\n",
            "}\n",
        ),
        "17\ntrue\n",
    );
}
