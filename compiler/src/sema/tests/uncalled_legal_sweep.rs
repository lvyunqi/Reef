//! Definition-time legality sweep for uncalled `T: Copy` templates.
//!
//! Every template below uses `T` only in `Copy`-legal positions (copy, return,
//! `Option` construction/matching, `Option` bindings and calls) and mixes in
//! concrete non-`T` locals, shadowing in nested blocks, sibling `Option<T>`
//! joins and concrete `Result` matching. Each template must pass precheck both
//! when uncalled and when instantiated for `Int`, `Bool` and `Point`.

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to lex ({}): {source}", d.code));
    let program = parse_with_edition(&tokens, Edition::M2)
        .unwrap_or_else(|d| panic!("test source failed to parse ({}): {source}", d.code));
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

const PRELUDE: &str = r#"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant PErr { E0, E1(Int) }
fn tag(n: Int) -> Int { n }
fn flag() -> Bool { true }
fn sink(x: Int) {}
fn pair_sum(p: Point) -> Int { p.x + p.y }
fn opt_id<U: Copy>(o: Option<U>) -> Option<U> { o }
fn same_name<T: Copy>(t: T, o: Option<T>) -> Option<T> { if true { Option::Some(t) } else { o } }
fn def_t<T: Copy>(o: Option<T>, d: T) -> T { match o { Option::Some(v) => { v }, Option::None => { d } } }
fn res_ok(n: Int) -> Result<Int, PErr> { if n > 0 { Result::Ok(n) } else { Result::Err(PErr::E0) } }
"#;

fn templates() -> Vec<String> {
    let raw = [
        r##"fn probe<T: Copy>(t: T, n: Int) -> T {
    let mut acc: Option<T> = Option::None;
    let mut i = 0;
    while i < n {
        acc = if i == n - 1 { Option::Some(t) } else { acc };
        i = i + 1;
    }
    match acc { Option::Some(v) => { v }, Option::None => { t } }
}"##,
        r##"fn probe<T: Copy>(t: T) -> Option<Option<T>> {
    let mut y: Option<Option<T>> = Option::None;
    y = Option::Some(Option::None);
    if tag(1) == 2 { Option::Some(Option::Some(t)) } else { y }
}"##,
        r##"fn probe<T: Copy>(t: T, n: Int) -> T {
    let v = t;
    {
        let v = 42;
        sink(v);
    }
    v
}"##,
        r##"fn probe<T: Copy>(t: T, o: Option<T>, b: Bool) -> T {
    let v = t;
    let r = match o {
        Option::Some(w) => { let v = w; v },
        Option::None => { let v = t; v },
    };
    if b { v } else { r }
}"##,
        r##"fn probe<T: Copy>(t: T, n: Int) -> Option<T> {
    let picked = match n {
        0 => { opt_id(Option::Some(t)) },
        1 => { opt_id(Option::Some(t)) },
        _ => { Option::None },
    };
    opt_id(picked)
}"##,
        r##"fn probe<T: Copy>(t: T, n: Int) -> Option<T> {
    let r = match n {
        0 => { same_name(t, Option::None) },
        _ => { Option::None },
    };
    same_name(t, r)
}"##,
        r##"fn probe<T: Copy>(t: T) -> T {
    def_t(Option::None, t)
}"##,
        r##"fn probe<T: Copy>(t: T, b: Bool) -> Option<T> {
    opt_id(if b { Option::Some(t) } else { Option::None })
}"##,
        r##"fn probe<T: Copy>(t: T, p: Point) -> T {
    discard tag(1);
    discard pair_sum(p);
    discard opt_id(Option::Some(3));
    { t }
}"##,
        r##"fn probe<T: Copy>(t: T, n: Int) -> Result<Int, PErr> {
    let k = match res_ok(n) { Result::Ok(v) => { v }, Result::Err(e) => { match e { PErr::E0 => { 0 - 1 }, PErr::E1(v) => { 0 - v } } } };
    if k < 0 { return Result::Err(PErr::E1(k)); }
    { Result::Ok(k + 1) }
}"##,
        r##"fn probe<T: Copy>(t: T, b: Bool, n: Int) -> T {
    let mut z = 0; while z < n { if b { break; } z = z + 1; }
    if b { t } else { { t } }
}"##,
        r##"fn probe<T: Copy>(t: T, n: Int) -> T {
    let outer_k = n;
    {
        let outer_k = outer_k + 1;
        sink(outer_k);
    }
    t
}"##,
        r##"fn probe<T: Copy>(t: T, c: Color) -> T {
    let code = match c { Color::Red => { 1 }, Color::Green(k) => { k } };
    if code > 2 { { t } } else { t }
}"##,
        r##"fn probe<T: Copy>(t: T, n: Int, o: Option<T>) -> T {
    match n {
        0 => { match o { Option::Some(v) => { v }, Option::None => { t } } },
        1 => { { t } },
        _ => { match Option::Some(t) { Option::Some(v) => { v }, Option::None => { t } } },
    }
}"##,
        r##"fn probe<T: Copy>(t: T, a: Int, b: Bool) -> T {
    let x = a + 2 * 3 - 1;
    let y = x % 5 == 0 && (b || x > 10);
    if y { t } else { t }
}"##,
        r##"fn probe<T: Copy>(t: T, n: Int) -> Result<Int, PErr> {
    let unused = t;
    let a = res_ok(n)?;
    let b = res_ok(a + 1)?;
    Result::Ok(b)
}"##,
        r##"fn probe<T: Copy>(t: T, o1: Option<T>, o2: Option<T>, b: Bool) -> T {
    let mut chosen: Option<T> = o1;
    if b { chosen = o2; }
    if !b { chosen = Option::Some(t); }
    match chosen { Option::Some(v) => { v }, Option::None => { t } }
}"##,
    ];
    raw.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn uncalled_templates_in_sweep_pass_definition_time_precheck() {
    let mut failures = Vec::new();
    for (idx, tmpl) in templates().iter().enumerate() {
        let src = format!("{PRELUDE}{tmpl}\nfn main() {{}}\n");
        if let Err(d) = check_m2(&src) {
            failures.push(format!(
                "case {idx} rejected when uncalled: {} L{}:{} {} | help={}\n{tmpl}\n",
                d.code, d.location.line, d.location.column, d.message, d.help
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "uncalled sweep failures:\n{}",
        failures.join("\n")
    );
}

#[test]
fn swept_templates_instantiate_for_int_bool_and_point() {
    let mut failures = Vec::new();
    for (idx, tmpl) in templates().iter().enumerate() {
        let header = tmpl.lines().next().unwrap_or("");
        let ret_is_opt = header.contains("-> Option<");
        let ret_is_t = header.ends_with("-> T {");
        let params_part = header
            .split_once('(')
            .and_then(|(_, r)| r.split_once(')'))
            .map(|(p, _)| p)
            .unwrap_or("");
        for (ty, t_expr, o_expr) in [
            ("Int", "11", "Option::Some(12)"),
            ("Bool", "true", "Option::Some(false)"),
            (
                "Point",
                "Point(x: 3, y: 4)",
                "Option::Some(Point(x: 1, y: 2))",
            ),
        ] {
            let mut args: Vec<&str> = Vec::new();
            for param in params_part
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                if param.starts_with("t:") {
                    args.push(t_expr);
                } else if param.starts_with("o") && param.contains(": Option") {
                    args.push(o_expr);
                } else if param.starts_with("n:") {
                    args.push("4");
                } else if param.starts_with("a:") {
                    args.push("3");
                } else if param.starts_with("b:") {
                    args.push("true");
                } else if param.starts_with("p:") {
                    args.push("Point(x: 1, y: 2)");
                } else if param.starts_with("c:") {
                    args.push("Color::Red");
                }
            }
            let call = format!("probe({})", args.join(", "));
            let stmt = if ret_is_opt || ret_is_t {
                format!("discard {call};")
            } else {
                format!(
                    "let consumed = match {call} {{ Result::Ok(v) => {{ v }}, Result::Err(e) => {{ match e {{ PErr::E0 => {{ 0 - 1 }}, PErr::E1(k) => {{ 0 - k }} }} }} }};\n    print(consumed);"
                )
            };
            let src = format!("{PRELUDE}{tmpl}\nfn main() {{\n    {stmt}\n}}\n");
            if let Err(d) = check_m2(&src) {
                failures.push(format!(
                    "case {idx} rejected for {ty}: {} L{}:{} {} | help={}\n{tmpl}\n",
                    d.code, d.location.line, d.location.column, d.message, d.help
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "instantiation sweep failures:\n{}",
        failures.join("\n")
    );
}
