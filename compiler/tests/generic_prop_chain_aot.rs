//! Cross-feature native AOT differential tests (batch 35):
//! `T: Copy` templates matching concrete `Result` values produced by `?`
//! chains and mapping them into `Option<T>` (covering `Parse` and `Overflow`
//! error domains plus a sibling `wrap_t` template returning `Option<T>`), and
//! a three-template chain with differently named type parameters (`T`/`U`/`V`)
//! passing a variant value through `Option<V>` and `let` copies.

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
fn template_consumes_concrete_result_prop_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "prop35",
        concat!(
            "variant ParseErr { Bad, Neg }\n",
            "variant AppErr { Parse, Overflow }\n",
            "fn parse_pos(n: Int) -> Result<Int, ParseErr> {\n",
            "    if n < 0 { Result::Err(ParseErr::Neg) }\n",
            "    else {\n",
            "        if n == 0 { Result::Err(ParseErr::Bad) }\n",
            "        else { Result::Ok(n) }\n",
            "    }\n",
            "}\n",
            "fn step_a(n: Int) -> Result<Int, AppErr> {\n",
            "    match parse_pos(n) {\n",
            "        Result::Ok(v) => {\n",
            "            if v > 50 { Result::Err(AppErr::Overflow) } else { Result::Ok(v * 2) }\n",
            "        },\n",
            "        Result::Err(e) => {\n",
            "            match e { ParseErr::Bad => { Result::Err(AppErr::Parse) }, ParseErr::Neg => { Result::Err(AppErr::Parse) } }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn sum_two(a: Int, b: Int) -> Result<Int, AppErr> {\n",
            "    let x = step_a(a)?;\n",
            "    let y = step_a(b)?;\n",
            "    if x + y > 120 { Result::Err(AppErr::Overflow) } else { Result::Ok(x + y) }\n",
            "}\n",
            "fn choose_out<T: Copy>(t: T, a: Int, b: Int, scale: Bool) -> Option<T> {\n",
            "    let keep = t;\n",
            "    match sum_two(a, b) {\n",
            "        Result::Ok(s) => {\n",
            "            if scale { match wrap_t(t, true) { Option::Some(v) => { Option::Some(v) }, Option::None => { Option::None } } } else { Option::None }\n",
            "        },\n",
            "        Result::Err(e) => {\n",
            "            match e { AppErr::Parse => { Option::None }, AppErr::Overflow => { Option::Some(t) } }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn wrap_t<T: Copy>(t: T, ok: Bool) -> Option<T> {\n",
            "    if ok { Option::Some(t) } else { Option::None }\n",
            "}\n",
            "fn main() {\n",
            "    match choose_out(42, 3, 4, true) { Option::Some(v) => { print(\"r1 \", v); }, Option::None => { print(\"n1\"); } }\n",
            "    match choose_out(42, 0, 4, true) { Option::Some(v) => { print(\"r2 \", v); }, Option::None => { print(\"n2\"); } }\n",
            "    match choose_out(7, 40, 40, false) { Option::Some(v) => { print(\"r3 \", v); }, Option::None => { print(\"n3\"); } }\n",
            "    match choose_out(9, 40, 40, true) { Option::Some(v) => { print(\"r4 \", v); }, Option::None => { print(\"n4\"); } }\n",
            "}\n",
        ),
        concat!(
            "variant ParseErr { Bad, Neg }\n",
            "variant AppErr { Parse, Overflow }\n",
            "fn parse_pos(n: Int) -> Result<Int, ParseErr> {\n",
            "    if n < 0 { Result::Err(ParseErr::Neg) }\n",
            "    else {\n",
            "        if n == 0 { Result::Err(ParseErr::Bad) }\n",
            "        else { Result::Ok(n) }\n",
            "    }\n",
            "}\n",
            "fn step_a(n: Int) -> Result<Int, AppErr> {\n",
            "    match parse_pos(n) {\n",
            "        Result::Ok(v) => {\n",
            "            if v > 50 { Result::Err(AppErr::Overflow) } else { Result::Ok(v * 2) }\n",
            "        },\n",
            "        Result::Err(e) => {\n",
            "            match e { ParseErr::Bad => { Result::Err(AppErr::Parse) }, ParseErr::Neg => { Result::Err(AppErr::Parse) } }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn sum_two(a: Int, b: Int) -> Result<Int, AppErr> {\n",
            "    let x = step_a(a)?;\n",
            "    let y = step_a(b)?;\n",
            "    if x + y > 120 { Result::Err(AppErr::Overflow) } else { Result::Ok(x + y) }\n",
            "}\n",
            "fn wrap_t_i(t: Int, ok: Bool) -> Option<Int> {\n",
            "    if ok { Option::Some(t) } else { Option::None }\n",
            "}\n",
            "fn choose_out_i(t: Int, a: Int, b: Int, scale: Bool) -> Option<Int> {\n",
            "    let keep = t;\n",
            "    match sum_two(a, b) {\n",
            "        Result::Ok(s) => {\n",
            "            if scale { match wrap_t_i(t, true) { Option::Some(v) => { Option::Some(v) }, Option::None => { Option::None } } } else { Option::None }\n",
            "        },\n",
            "        Result::Err(e) => {\n",
            "            match e { AppErr::Parse => { Option::None }, AppErr::Overflow => { Option::Some(t) } }\n",
            "        }\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    match choose_out_i(42, 3, 4, true) { Option::Some(v) => { print(\"r1 \", v); }, Option::None => { print(\"n1\"); } }\n",
            "    match choose_out_i(42, 0, 4, true) { Option::Some(v) => { print(\"r2 \", v); }, Option::None => { print(\"n2\"); } }\n",
            "    match choose_out_i(7, 40, 40, false) { Option::Some(v) => { print(\"r3 \", v); }, Option::None => { print(\"n3\"); } }\n",
            "    match choose_out_i(9, 40, 40, true) { Option::Some(v) => { print(\"r4 \", v); }, Option::None => { print(\"n4\"); } }\n",
            "}\n",
        ),
        "r1 42\nn2\nr3 7\nr4 9\n",
    );
}

#[test]
fn variant_holder_chain_diff_tp_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "vartp35",
        concat!(
            "variant Holder { Nil, SomeInt(Int), Flag(Bool) }\n",
            "fn pass1<T: Copy>(t: T, k: Int) -> T {\n",
            "    if k > 0 { pass2(t, k - 1) } else { t }\n",
            "}\n",
            "fn pass2<U: Copy>(u: U, n: Int) -> U {\n",
            "    let tmp: U = u;\n",
            "    pass3(tmp, n)\n",
            "}\n",
            "fn pass3<V: Copy>(v: V, m: Int) -> V {\n",
            "    let o: Option<V> = Option::Some(v);\n",
            "    match o { Option::Some(x) => { x }, Option::None => { v } }\n",
            "}\n",
            "fn main() {\n",
            "    let a = pass1(Holder::Nil, 3);\n",
            "    let b = pass1(Holder::SomeInt(88), 1);\n",
            "    let c = pass1(Holder::Flag(true), 0);\n",
            "    match a { Holder::Nil => { print(\"a nil\"); }, Holder::SomeInt(v) => { print(\"a \", v); }, Holder::Flag(f) => { print(\"a f\", f); } }\n",
            "    match b { Holder::Nil => { print(\"b nil\"); }, Holder::SomeInt(v) => { print(\"b \", v); }, Holder::Flag(f) => { print(\"b f\", f); } }\n",
            "    match c { Holder::Nil => { print(\"c nil\"); }, Holder::SomeInt(v) => { print(\"c \", v); }, Holder::Flag(f) => { print(\"c f\", f); } }\n",
            "}\n",
        ),
        concat!(
            "variant Holder { Nil, SomeInt(Int), Flag(Bool) }\n",
            "fn pass1_h(t: Holder, k: Int) -> Holder {\n",
            "    if k > 0 { pass2_h(t, k - 1) } else { t }\n",
            "}\n",
            "fn pass2_h(u: Holder, n: Int) -> Holder {\n",
            "    let tmp: Holder = u;\n",
            "    pass3_h(tmp, n)\n",
            "}\n",
            "fn pass3_h(v: Holder, m: Int) -> Holder {\n",
            "    let o: Option<Holder> = Option::Some(v);\n",
            "    match o { Option::Some(x) => { x }, Option::None => { v } }\n",
            "}\n",
            "fn main() {\n",
            "    let a = pass1_h(Holder::Nil, 3);\n",
            "    let b = pass1_h(Holder::SomeInt(88), 1);\n",
            "    let c = pass1_h(Holder::Flag(true), 0);\n",
            "    match a { Holder::Nil => { print(\"a nil\"); }, Holder::SomeInt(v) => { print(\"a \", v); }, Holder::Flag(f) => { print(\"a f\", f); } }\n",
            "    match b { Holder::Nil => { print(\"b nil\"); }, Holder::SomeInt(v) => { print(\"b \", v); }, Holder::Flag(f) => { print(\"b f\", f); } }\n",
            "    match c { Holder::Nil => { print(\"c nil\"); }, Holder::SomeInt(v) => { print(\"c \", v); }, Holder::Flag(f) => { print(\"c f\", f); } }\n",
            "}\n",
        ),
        "a nil\nb 88\nc ftrue\n",
    );
}
