//! Cross-feature native AOT differential tests (batch 28):
//! non-generic variants carrying `Option<Int>` and `Option<Bool>` payloads
//! (`MaybePair::IntOpt(Option<Int>)`, `BoolOpt`) matched into nested `Option<T>`
//! and `Option::None` branch tails; two-level nested records (`Outer.inner.a`)
//! driving short-circuit boolean conditions that select `T`; and `T`
//! instantiated simultaneously as `Int` and `Option<Int>` (`rebuild` returning
//! `Option<T>` and `use_as_t` unwrapping `Option<T>`).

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
fn variant_option_payload_to_t_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "var_opt_pay28",
        concat!(
            "variant MaybePair { NoneA, IntOpt(Option<Int>), BoolOpt(Option<Bool>) }\n",
            "fn wrap_u<T: Copy>(v: T) -> Option<T> { Option::Some(v) }\n",
            "fn pick_from<T: Copy>(mp: MaybePair, t: T, d: Int) -> Option<T> {\n",
            "    let inner: Option<T> = match mp {\n",
            "        MaybePair::NoneA => { Option::None },\n",
            "        MaybePair::IntOpt(o) => {\n",
            "            match o { Option::Some(n) => { if n > d { wrap_u(t) } else { Option::None } }, Option::None => { Option::None } }\n",
            "        },\n",
            "        MaybePair::BoolOpt(o) => {\n",
            "            match o { Option::Some(b) => { if b { wrap_u(t) } else { Option::None } }, Option::None => { wrap_u(t) } }\n",
            "        },\n",
            "    };\n",
            "    inner\n",
            "}\n",
            "fn main() {\n",
            "    match pick_from(MaybePair::IntOpt(Option::Some(9)), 12, 4) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match pick_from(MaybePair::IntOpt(Option::Some(1)), 12, 4) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match pick_from(MaybePair::BoolOpt(Option::None), true, 4) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(1); },\n",
            "    }\n",
            "    match pick_from(MaybePair::NoneA, 77, 0) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(-7); },\n",
            "    }\n",
            "}\n",
        ),
        concat!(
            "variant MaybePair { NoneA, IntOpt(Option<Int>), BoolOpt(Option<Bool>) }\n",
            "fn wrap_u_i(v: Int) -> Option<Int> { Option::Some(v) }\n",
            "fn wrap_u_b(v: Bool) -> Option<Bool> { Option::Some(v) }\n",
            "fn pick_from_i(mp: MaybePair, t: Int, d: Int) -> Option<Int> {\n",
            "    let inner: Option<Int> = match mp {\n",
            "        MaybePair::NoneA => { Option::None },\n",
            "        MaybePair::IntOpt(o) => {\n",
            "            match o { Option::Some(n) => { if n > d { wrap_u_i(t) } else { Option::None } }, Option::None => { Option::None } }\n",
            "        },\n",
            "        MaybePair::BoolOpt(o) => {\n",
            "            match o { Option::Some(b) => { if b { wrap_u_i(t) } else { Option::None } }, Option::None => { wrap_u_i(t) } }\n",
            "        },\n",
            "    };\n",
            "    inner\n",
            "}\n",
            "fn pick_from_b(mp: MaybePair, t: Bool, d: Int) -> Option<Bool> {\n",
            "    let inner: Option<Bool> = match mp {\n",
            "        MaybePair::NoneA => { Option::None },\n",
            "        MaybePair::IntOpt(o) => {\n",
            "            match o { Option::Some(n) => { if n > d { wrap_u_b(t) } else { Option::None } }, Option::None => { Option::None } }\n",
            "        },\n",
            "        MaybePair::BoolOpt(o) => {\n",
            "            match o { Option::Some(b) => { if b { wrap_u_b(t) } else { Option::None } }, Option::None => { wrap_u_b(t) } }\n",
            "        },\n",
            "    };\n",
            "    inner\n",
            "}\n",
            "fn main() {\n",
            "    match pick_from_i(MaybePair::IntOpt(Option::Some(9)), 12, 4) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match pick_from_i(MaybePair::IntOpt(Option::Some(1)), 12, 4) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(0); },\n",
            "    }\n",
            "    match pick_from_b(MaybePair::BoolOpt(Option::None), true, 4) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(1); },\n",
            "    }\n",
            "    match pick_from_i(MaybePair::NoneA, 77, 0) {\n",
            "        Option::Some(v) => { print(v); },\n",
            "        Option::None => { print(-7); },\n",
            "    }\n",
            "}\n",
        ),
        "12\n0\ntrue\n-7\n",
    );
}

#[test]
fn nested_record_bool_chain_t_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "nest_rec_t28",
        concat!(
            "record Inner { a: Int, b: Int }\n",
            "record Outer { inner: Inner, ok: Bool }\n",
            "fn project_chain<T: Copy>(o: Outer, p: Outer, t: T) -> T {\n",
            "    let cond = o.ok && (o.inner.a < p.inner.a || o.inner.b == 0);\n",
            "    let res = if cond { t } else { t };\n",
            "    res\n",
            "}\n",
            "fn main() {\n",
            "    let a = Outer(inner: Inner(a: 1, b: 0), ok: true);\n",
            "    let b = Outer(inner: Inner(a: 5, b: 2), ok: false);\n",
            "    print(project_chain(a, b, 500));\n",
            "    print(project_chain(b, a, false));\n",
            "}\n",
        ),
        concat!(
            "record Inner { a: Int, b: Int }\n",
            "record Outer { inner: Inner, ok: Bool }\n",
            "fn project_chain_i(o: Outer, p: Outer, t: Int) -> Int {\n",
            "    let cond = o.ok && (o.inner.a < p.inner.a || o.inner.b == 0);\n",
            "    let res = if cond { t } else { t };\n",
            "    res\n",
            "}\n",
            "fn project_chain_b(o: Outer, p: Outer, t: Bool) -> Bool {\n",
            "    let cond = o.ok && (o.inner.a < p.inner.a || o.inner.b == 0);\n",
            "    let res = if cond { t } else { t };\n",
            "    res\n",
            "}\n",
            "fn main() {\n",
            "    let a = Outer(inner: Inner(a: 1, b: 0), ok: true);\n",
            "    let b = Outer(inner: Inner(a: 5, b: 2), ok: false);\n",
            "    print(project_chain_i(a, b, 500));\n",
            "    print(project_chain_b(b, a, false));\n",
            "}\n",
        ),
        "500\nfalse\n",
    );
}

#[test]
fn option_int_as_t_rebuild_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "opt_int_t28",
        concat!(
            "fn rebuild<T: Copy>(o: Option<T>, flag: Bool) -> Option<T> {\n",
            "    let tmp = o;\n",
            "    if flag {\n",
            "        match tmp {\n",
            "            Option::Some(v) => { Option::Some(v) },\n",
            "            Option::None => { Option::None },\n",
            "        }\n",
            "    } else {\n",
            "        tmp\n",
            "    }\n",
            "}\n",
            "fn use_as_t<T: Copy>(v: T, o: Option<T>) -> T {\n",
            "    match o {\n",
            "        Option::Some(x) => { x },\n",
            "        Option::None => { v },\n",
            "    }\n",
            "}\n",
            "fn val_of(o: Option<Int>) -> Int {\n",
            "    match o {\n",
            "        Option::Some(n) => { n },\n",
            "        Option::None => { -1 },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let r1 = rebuild(Option::Some(4), true);\n",
            "    let r2 = rebuild(Option::Some(Option::Some(0)), false);\n",
            "    let v1 = use_as_t(100, r1);\n",
            "    let v2 = use_as_t(Option::Some(200), r2);\n",
            "    print(v1);\n",
            "    print(val_of(v2));\n",
            "}\n",
        ),
        concat!(
            "fn rebuild_i(o: Option<Int>, flag: Bool) -> Option<Int> {\n",
            "    let tmp = o;\n",
            "    if flag {\n",
            "        match tmp {\n",
            "            Option::Some(v) => { Option::Some(v) },\n",
            "            Option::None => { Option::None },\n",
            "        }\n",
            "    } else {\n",
            "        tmp\n",
            "    }\n",
            "}\n",
            "fn rebuild_oi(o: Option<Option<Int>>, flag: Bool) -> Option<Option<Int>> {\n",
            "    let tmp = o;\n",
            "    if flag {\n",
            "        match tmp {\n",
            "            Option::Some(v) => { Option::Some(v) },\n",
            "            Option::None => { Option::None },\n",
            "        }\n",
            "    } else {\n",
            "        tmp\n",
            "    }\n",
            "}\n",
            "fn use_as_t_int(v: Int, o: Option<Int>) -> Int {\n",
            "    match o {\n",
            "        Option::Some(x) => { x },\n",
            "        Option::None => { v },\n",
            "    }\n",
            "}\n",
            "fn use_as_t_i(v: Option<Int>, o: Option<Option<Int>>) -> Option<Int> {\n",
            "    match o {\n",
            "        Option::Some(x) => { x },\n",
            "        Option::None => { v },\n",
            "    }\n",
            "}\n",
            "fn val_of(o: Option<Int>) -> Int {\n",
            "    match o {\n",
            "        Option::Some(n) => { n },\n",
            "        Option::None => { -1 },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    let r1 = rebuild_i(Option::Some(4), true);\n",
            "    let r2 = rebuild_oi(Option::Some(Option::Some(0)), false);\n",
            "    let v1 = use_as_t_int(100, r1);\n",
            "    let v2 = use_as_t_i(Option::Some(200), r2);\n",
            "    print(v1);\n",
            "    print(val_of(v2));\n",
            "}\n",
        ),
        "4\n0\n",
    );
}
