//! Cross-feature native AOT differential tests (batch 27):
//! mutual recursion between templates with differently spelled type parameters
//! (`ping<T>` and `pong<U>`) passing `Option<U>` through an `Option::Some`/`Option::None`
//! branch match; a three-template chain whose type parameter is spelled `T` in
//! every signature (`first<T>` -> `second<T>` -> `third<T>`); and a template with
//! a concrete `Result<Int, LowErr>` return type chaining two `?` propagations
//! followed by an `if` branch that constructs and matches `Option<T>`.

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
fn mutual_recursion_diff_tp_names_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "mut_ping_b27",
        concat!(
            "fn ping<T: Copy>(t: T, n: Int) -> T {\n",
            "    if n <= 0 {\n",
            "        t\n",
            "    } else {\n",
            "        pong(t, n - 1)\n",
            "    }\n",
            "}\n",
            "fn pong<U: Copy>(u: U, m: Int) -> U {\n",
            "    match m {\n",
            "        0 => { u },\n",
            "        _ => {\n",
            "            let o = wrap_opt(u, m % 2 == 1);\n",
            "            match o {\n",
            "                Option::Some(v) => { ping(v, m - 1) },\n",
            "                Option::None => { ping(u, m - 2) },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "}\n",
            "fn wrap_opt<T: Copy>(v: T, b: Bool) -> Option<T> {\n",
            "    if b { Option::Some(v) } else { Option::None }\n",
            "}\n",
            "fn main() {\n",
            "    print(ping(10, 5));\n",
            "    print(ping(10, 4));\n",
            "    print(pong(true, 3));\n",
            "}\n",
        ),
        concat!(
            "fn ping_i(t: Int, n: Int) -> Int {\n",
            "    if n <= 0 {\n",
            "        t\n",
            "    } else {\n",
            "        pong_i(t, n - 1)\n",
            "    }\n",
            "}\n",
            "fn pong_i(u: Int, m: Int) -> Int {\n",
            "    match m {\n",
            "        0 => { u },\n",
            "        _ => {\n",
            "            let o = wrap_opt_i(u, m % 2 == 1);\n",
            "            match o {\n",
            "                Option::Some(v) => { ping_i(v, m - 1) },\n",
            "                Option::None => { ping_i(u, m - 2) },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "}\n",
            "fn pong_b(u: Bool, m: Int) -> Bool {\n",
            "    match m {\n",
            "        0 => { u },\n",
            "        _ => {\n",
            "            let o = wrap_opt_b(u, m % 2 == 1);\n",
            "            match o {\n",
            "                Option::Some(v) => { ping_b(v, m - 1) },\n",
            "                Option::None => { ping_b(u, m - 2) },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "}\n",
            "fn wrap_opt_i(v: Int, b: Bool) -> Option<Int> {\n",
            "    if b { Option::Some(v) } else { Option::None }\n",
            "}\n",
            "fn wrap_opt_b(v: Bool, b: Bool) -> Option<Bool> {\n",
            "    if b { Option::Some(v) } else { Option::None }\n",
            "}\n",
            "fn ping_b(t: Bool, n: Int) -> Bool {\n",
            "    if n <= 0 {\n",
            "        t\n",
            "    } else {\n",
            "        pong_b(t, n - 1)\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(ping_i(10, 5));\n",
            "    print(ping_i(10, 4));\n",
            "    print(pong_b(true, 3));\n",
            "}\n",
        ),
        "10\n10\ntrue\n",
    );
}

#[test]
fn same_name_t_chain_templates_match_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "same_t_chain27",
        concat!(
            "fn first<T: Copy>(t: T) -> Option<T> { Option::Some(t) }\n",
            "fn second<T: Copy>(o: Option<T>, fallback: T) -> Option<T> {\n",
            "    match o {\n",
            "        Option::Some(v) => { first(v) },\n",
            "        Option::None => { Option::Some(fallback) },\n",
            "    }\n",
            "}\n",
            "fn third<T: Copy>(t: T, b: Bool) -> T {\n",
            "    let a = first(t);\n",
            "    let c = second(a, t);\n",
            "    match c {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(third(31, true));\n",
            "    print(third(41, false));\n",
            "    print(third(true, true));\n",
            "}\n",
        ),
        concat!(
            "fn first_i(t: Int) -> Option<Int> { Option::Some(t) }\n",
            "fn second_i(o: Option<Int>, fallback: Int) -> Option<Int> {\n",
            "    match o {\n",
            "        Option::Some(v) => { first_i(v) },\n",
            "        Option::None => { Option::Some(fallback) },\n",
            "    }\n",
            "}\n",
            "fn third_i(t: Int, b: Bool) -> Int {\n",
            "    let a = first_i(t);\n",
            "    let c = second_i(a, t);\n",
            "    match c {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn first_b(t: Bool) -> Option<Bool> { Option::Some(t) }\n",
            "fn second_b(o: Option<Bool>, fallback: Bool) -> Option<Bool> {\n",
            "    match o {\n",
            "        Option::Some(v) => { first_b(v) },\n",
            "        Option::None => { Option::Some(fallback) },\n",
            "    }\n",
            "}\n",
            "fn third_b(t: Bool, b: Bool) -> Bool {\n",
            "    let a = first_b(t);\n",
            "    let c = second_b(a, t);\n",
            "    match c {\n",
            "        Option::Some(v) => { v },\n",
            "        Option::None => { t },\n",
            "    }\n",
            "}\n",
            "fn main() {\n",
            "    print(third_i(31, true));\n",
            "    print(third_i(41, false));\n",
            "    print(third_b(true, true));\n",
            "}\n",
        ),
        "31\n41\ntrue\n",
    );
}

#[test]
fn concrete_result_double_question_t_matches_manual() {
    require_linux!();
    assert_generic_matches_manual(
        "conc_res_qq27",
        concat!(
            "variant LowErr { Bad, Worse(Int) }\n",
            "fn first_res(n: Int) -> Result<Int, LowErr> {\n",
            "    if n < 0 { Result::Err(LowErr::Worse(n)) } else { Result::Ok(n + 1) }\n",
            "}\n",
            "fn second_res(n: Int) -> Result<Int, LowErr> {\n",
            "    if n == 0 { Result::Err(LowErr::Bad) } else { Result::Ok(n * 2) }\n",
            "}\n",
            "fn chain_two<T: Copy>(t: T, a: Int, b: Int, tag: Bool) -> Result<Int, LowErr> {\n",
            "    let x = first_res(a)?;\n",
            "    let y = second_res(b)?;\n",
            "    if tag {\n",
            "        let o = Option::Some(t);\n",
            "        match o {\n",
            "            Option::Some(v) => { Result::Ok(x + y) },\n",
            "            Option::None => { Result::Ok(x) },\n",
            "        }\n",
            "    } else {\n",
            "        Result::Ok(y)\n",
            "    }\n",
            "}\n",
            "fn report(r: Int, code: Int) {\n",
            "    print(r + code);\n",
            "}\n",
            "fn main() {\n",
            "    match chain_two(5, 2, 3, true) {\n",
            "        Result::Ok(v) => { print(v); },\n",
            "        Result::Err(e) => {\n",
            "            match e {\n",
            "                LowErr::Bad => { print(100); },\n",
            "                LowErr::Worse(x) => { print(x); },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "    match chain_two(6, -4, 3, true) {\n",
            "        Result::Ok(v) => { print(v); },\n",
            "        Result::Err(e) => {\n",
            "            match e {\n",
            "                LowErr::Bad => { print(100); },\n",
            "                LowErr::Worse(x) => { print(x); },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "    match chain_two(7, 2, 0, false) {\n",
            "        Result::Ok(v) => { print(v); },\n",
            "        Result::Err(e) => {\n",
            "            match e {\n",
            "                LowErr::Bad => { print(101); },\n",
            "                LowErr::Worse(x) => { print(x); },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "}\n",
        ),
        concat!(
            "variant LowErr { Bad, Worse(Int) }\n",
            "fn first_res(n: Int) -> Result<Int, LowErr> {\n",
            "    if n < 0 { Result::Err(LowErr::Worse(n)) } else { Result::Ok(n + 1) }\n",
            "}\n",
            "fn second_res(n: Int) -> Result<Int, LowErr> {\n",
            "    if n == 0 { Result::Err(LowErr::Bad) } else { Result::Ok(n * 2) }\n",
            "}\n",
            "fn chain_two_i(t: Int, a: Int, b: Int, tag: Bool) -> Result<Int, LowErr> {\n",
            "    let x = first_res(a)?;\n",
            "    let y = second_res(b)?;\n",
            "    if tag {\n",
            "        let o = Option::Some(t);\n",
            "        match o {\n",
            "            Option::Some(v) => { Result::Ok(x + y) },\n",
            "            Option::None => { Result::Ok(x) },\n",
            "        }\n",
            "    } else {\n",
            "        Result::Ok(y)\n",
            "    }\n",
            "}\n",
            "fn report(r: Int, code: Int) {\n",
            "    print(r + code);\n",
            "}\n",
            "fn main() {\n",
            "    match chain_two_i(5, 2, 3, true) {\n",
            "        Result::Ok(v) => { print(v); },\n",
            "        Result::Err(e) => {\n",
            "            match e {\n",
            "                LowErr::Bad => { print(100); },\n",
            "                LowErr::Worse(x) => { print(x); },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "    match chain_two_i(6, -4, 3, true) {\n",
            "        Result::Ok(v) => { print(v); },\n",
            "        Result::Err(e) => {\n",
            "            match e {\n",
            "                LowErr::Bad => { print(100); },\n",
            "                LowErr::Worse(x) => { print(x); },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "    match chain_two_i(7, 2, 0, false) {\n",
            "        Result::Ok(v) => { print(v); },\n",
            "        Result::Err(e) => {\n",
            "            match e {\n",
            "                LowErr::Bad => { print(101); },\n",
            "                LowErr::Worse(x) => { print(x); },\n",
            "            }\n",
            "        },\n",
            "    }\n",
            "}\n",
        ),
        "9\n-4\n101\n",
    );
}
