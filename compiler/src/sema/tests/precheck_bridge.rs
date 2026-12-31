//! Differential and regression tests for generic template precheck bridging.
use super::check::check_with_edition;
use crate::diag::{Diagnostic, Location, codes};
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn checked(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    check_with_edition(&program, Edition::M2).map(|_| ())
}

fn err(source: &str) -> Diagnostic {
    checked(source).expect_err("expected M2 program to be rejected")
}

#[test]
fn uncalled_templates_delegate_non_t_positions_to_plain_checker() {
    let prelude = r#"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant ParseError { InvalidDigit }
fn u() {}
fn take_int(v: Int) -> Int { v }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;
    let pairs = [
        (
            "fn plain() { let x: Int = 1; x = 2; }",
            "fn gen<T: Copy>(t: T) { let x: Int = 1; x = 2; }",
            codes::E1106,
        ),
        (
            "fn plain() { let mut x = 1; x = true; }",
            "fn gen<T: Copy>(t: T) { let mut x = 1; x = true; }",
            codes::E1101,
        ),
        (
            "fn plain() { take_int(true); }",
            "fn gen<T: Copy>(t: T) { take_int(true); }",
            codes::E1101,
        ),
        (
            "fn plain() { Color(1); }",
            "fn gen<T: Copy>(t: T) { Color(1); }",
            codes::E1018,
        ),
        (
            "fn plain() { Point(1); }",
            "fn gen<T: Copy>(t: T) { Point(1); }",
            codes::E1120,
        ),
        (
            "fn plain() -> Option<Int> { Option::None() }",
            "fn gen<T: Copy>(t: T) -> Option<Int> { Option::None() }",
            codes::E1017,
        ),
        (
            "fn plain() -> Option<Int> { Option::None(1) }",
            "fn gen<T: Copy>(t: T) -> Option<Int> { Option::None(1) }",
            codes::E1017,
        ),
        (
            "fn plain() -> Option<Int> { Option::Some }",
            "fn gen<T: Copy>(t: T) -> Option<Int> { Option::Some }",
            codes::E1017,
        ),
        (
            "fn plain() -> Int { Option::Some }",
            "fn gen<T: Copy>(t: T) -> Int { Option::Some }",
            codes::E1021,
        ),
        (
            "fn plain() -> Result<Int, ParseError> { Result::Ok }",
            "fn gen<T: Copy>(t: T) -> Result<Int, ParseError> { Result::Ok }",
            codes::E1017,
        ),
        (
            "fn plain() -> Result<Int, ParseError> { let x = Result::Ok(1); 0 }",
            "fn gen<T: Copy>(t: T) -> Result<Int, ParseError> { let x = Result::Ok(1); 0 }",
            codes::E1135,
        ),
        (
            "fn plain() -> Int { if true { take_int(1) } }",
            "fn gen<T: Copy>(t: T) -> Int { if true { take_int(1) } }",
            codes::E1113,
        ),
        (
            "fn plain(b: Bool) { if b { take_int(1) } }",
            "fn gen<T: Copy>(t: T, b: Bool) { if b { take_int(1) } }",
            codes::E1112,
        ),
        (
            "fn plain() -> Int { parse_res(true)? }",
            "fn gen<T: Copy>(t: T) -> Int { parse_res(true)? }",
            codes::E1133,
        ),
    ];
    for (plain_body, gen_body, want) in pairs {
        let plain_src = format!("{prelude}{plain_body}\nfn main() {{}}\n");
        let gen_src = format!("{prelude}{gen_body}\nfn main() {{}}\n");
        let dp = err(&plain_src);
        let dg = err(&gen_src);
        assert_eq!(dp.code, want, "plain control: {plain_body} -> {dp:?}");
        assert_eq!(
            dg.code, dp.code,
            "uncalled template mismatch for {gen_body}: plain={dp:?} gen={dg:?}"
        );
        assert_eq!(dg.message, dp.message, "message mismatch for {gen_body}");
        assert_eq!(dg.help, dp.help, "help mismatch for {gen_body}");
    }
}

#[test]
fn symbolic_param_context_does_not_confuse_match_scrutinee_or_question_with_t_expectation() {
    // In an Option<T>-returning template, a match scrutinee is a ConsumeResult position,
    // NOT an Option<T> expected position: bare Option::None scrutinee must fail E1021.
    let bad_match = concat!(
        "fn f<T: Copy>(o: Option<T>) -> Option<T> {\n",
        "    match Option::None { Option::Some(v) => { Option::Some(v) }, Option::None => { o } }\n",
        "}\nfn main() {}\n",
    );
    assert_eq!(err(bad_match).code, codes::E1021);

    // Same for ? operand: `Option::None?` is an untyped constructor operand (E1021),
    // not a `-> Option<T>` expectation.
    let bad_q = concat!(
        "variant E { A }\n",
        "fn f<T: Copy>(x: T) -> Option<T> { let y = Option::None?; Option::Some(x) }\n",
        "fn main() {}\n",
    );
    // `?` in non-Result function fails E1133 (non-Result enclosing function) or E1132; assert it is NOT silently accepted.
    assert!(
        checked(bad_q).is_err(),
        "Option::None? must not be accepted"
    );

    // Valid symbolic positions in Option<T>-returning template still pass:
    // Option::None tail, Option::Some(x), and bare x in -> T? x in -> Option<T> fails E1137.
    let good_none = concat!(
        "fn f<T: Copy>(o: Option<T>, b: Bool) -> Option<T> {\n",
        "    if b { o } else { Option::None }\n",
        "}\nfn main() {}\n",
    );
    checked(good_none).expect("Option::None in Option<T> else branch is valid");

    let bad_shape = concat!(
        "fn f<T: Copy>(o: Option<T>) -> Option<T> { Option::None(1) }\n",
        "fn main() {}\n",
    );
    assert_eq!(err(bad_shape).code, codes::E1017);
}

/// Normalizes `repair_slices` by replacing byte offsets relative to `anchor`,
/// so the template's extra `t: T, ` parameter prefix does not affect offsets.
fn loc_rel(source: &str, loc: Location, anchor: &str) -> (u64, u64) {
    let mut line = 1u64;
    let mut col = 1u64;
    let mut byte_pos = 0usize;
    for ch in source.chars() {
        if line == loc.line && col == loc.column {
            break;
        }
        byte_pos += ch.len_utf8();
        if ch == '\n' {
            line += 1;
            col = 1;
        } else {
            col += 1;
        }
    }
    let base = source.find(anchor).expect("anchor in source");
    if byte_pos <= base {
        return (u64::MAX, u64::MAX);
    }
    let prefix = &source[base..byte_pos];
    let line_off = prefix.bytes().filter(|b| *b == b'\n').count() as u64;
    let col_off = if line_off == 0 {
        prefix.chars().count() as u64
    } else {
        let last_nl = prefix.rfind('\n').unwrap();
        source[base + last_nl + 1..byte_pos].chars().count() as u64
    };
    (line_off, col_off)
}

fn relative_repairs(source: &str, d: &Diagnostic, anchor: &str) -> Vec<(isize, isize, String)> {
    let base = source.find(anchor).expect("anchor in source") as isize;
    d.repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { start, end, text } => {
                (*start as isize - base, *end as isize - base, text.clone())
            }
            crate::diag::RepairAction::Append { text } => (-1, -1, text.clone()),
        })
        .collect()
}

#[test]
fn case_and_plain_positions_match_location_message_help_and_repairs() {
    let prelude = r#"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant ParseError { InvalidDigit }
fn u() {}
fn one() -> Int { 1 }
fn take_int(v: Int) -> Int { v }
fn take_bool(b: Bool) -> Bool { b }
fn take_pt(p: Point) -> Int { p.x }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;
    let exprs = [
        "Option::None",
        "Option::None()",
        "Option::None(1)",
        "Option::Some",
        "Option::Some()",
        "Option::Some(1)",
        "Option::Some(u())",
        "Option::Bad",
        "Option::Bad(1)",
        "Result::Ok",
        "Result::Ok()",
        "Result::Ok(1)",
        "Result::Ok(u())",
        "Result::Err(ParseError::InvalidDigit)",
        "Result::Bad(1)",
        "Color::Red",
        "Color::Red()",
        "Color::Red(1)",
        "Color::Green",
        "Color::Green()",
        "Color::Green(1)",
        "Color::Green(true)",
        "Point(1)",
        "Point()",
        "Point(x: 1, y: 2)",
        "Point(x: true, y: 2)",
        "Point(y: 2, x: 1)",
        "Point(x: 1)",
        "Point(z: 1, y: 2)",
        "Point(x: 1, x: 2)",
        "take_int(true)",
        "take_int(u())",
        "take_int(1, 2)",
        "missing_callee(1)",
        "Point.x",
        "one().x",
    ];
    let positions = [
        ("let_unannot", "Int", "let v = {E}; 1"),
        ("let_annot_int", "Int", "let v: Int = {E}; 1"),
        ("let_annot_opt", "Int", "let v: Option<Int> = {E}; 1"),
        ("let_annot_pt", "Int", "let v: Point = {E}; 1"),
        ("expr_stmt_bare", "Int", "{E}; 1"),
        ("paren_stmt", "Int", "({E}); 1"),
        ("discard", "Int", "discard {E}; 1"),
        ("return_int", "Int", "return {E}; 1"),
        ("return_unit", "", "return {E};"),
        ("tail_int", "Int", "{E}"),
        ("tail_unit", "", "{E}"),
        ("cond_if", "Int", "if {E} { print(1); } 1"),
        ("cond_while", "Int", "while {E} { break; } 1"),
        ("bin_lhs", "Int", "let v = ({E}) + 1; 1"),
        ("bin_eq_lhs", "Int", "let v = ({E}) == 1; 1"),
        ("unary_neg", "Int", "let v = -({E}); 1"),
        ("call_arg_int", "Int", "take_int({E})"),
        ("call_arg_pt", "Int", "take_pt({E})"),
        ("field_init", "Int", "Point(x: {E}, y: 0)"),
        ("opt_some_inner", "Int", "Option::Some({E})"),
        (
            "opt_some_expected",
            "Int",
            "{ let v: Option<Int> = Option::Some({E}); v }",
        ),
        (
            "res_ok_expected",
            "Result<Int, ParseError>",
            "Result::Ok({E})",
        ),
        ("res_tail", "Result<Int, ParseError>", "{E}"),
        (
            "res_ret",
            "Result<Int, ParseError>",
            "return {E}; Result::Ok(1)",
        ),
        ("print_arg", "Int", r#"print("a", {E}); 1"#),
        ("scrutinee", "Int", "match {E} { 0 => { 1 }, _ => { 0 } }"),
        (
            "q_operand",
            "Result<Int, ParseError>",
            "let q = ({E})?; Result::Ok(q)",
        ),
    ];
    let anchor_p = "//ANCHOR\n";
    let mut mismatches: Vec<String> = Vec::new();
    let mut total = 0usize;
    for (pos_name, ret_ty, body_tpl) in positions {
        for e in exprs {
            let body = body_tpl.replace("{E}", e);
            let ret_p = if ret_ty.is_empty() {
                String::new()
            } else {
                format!(" -> {ret_ty}")
            };
            let plain_src = format!(
                "{prelude}fn plain(n: Int){ret_p} {{\n{anchor_p}{body}\n}}\nfn main() {{}}\n"
            );
            let gen_src = format!(
                "{prelude}fn gen<T: Copy>(t: T, n: Int){ret_p} {{\n{anchor_p}{body}\n}}\nfn main() {{}}\n"
            );
            total += 1;
            let dp = checked(&plain_src).err();
            let dg = checked(&gen_src).err();
            match (dp, dg) {
                (None, None) => {}
                (Some(x), Some(y)) => {
                    let lp = loc_rel(&plain_src, x.location, anchor_p);
                    let lg = loc_rel(&gen_src, y.location, anchor_p);
                    let loc_diff = lp != lg;
                    if (loc_diff
                        || x.code != y.code
                        || x.message != y.message
                        || x.reason != y.reason
                        || x.help != y.help)
                        && mismatches.len() < 400
                    {
                        mismatches.push(format!(
                            "DIFF {pos_name} | {e}:\n  P: {} L{}:{} {:?} help={:?}\n  G: {} L{}:{} {:?} help={:?}",
                            x.code, x.location.line, x.location.column, x.message, x.help,
                            y.code, y.location.line, y.location.column, y.message, y.help,
                        ));
                    }
                    let ra = relative_repairs(&plain_src, &x, anchor_p);
                    let rb = relative_repairs(&gen_src, &y, anchor_p);
                    if ra != rb && mismatches.len() < 400 {
                        mismatches.push(format!("REPAIR {pos_name} | {e}: P={ra:?} G={rb:?}"));
                    }
                }
                (p, g) => {
                    if mismatches.len() < 400 {
                        mismatches.push(format!(
                            "CODE {pos_name} | {e}: plain={:?} ({:?}) gen={:?} ({:?})",
                            p.as_ref().map(|d| d.code),
                            p.as_ref().map(|d| &d.message),
                            g.as_ref().map(|d| d.code),
                            g.as_ref().map(|d| &d.message),
                        ));
                    }
                }
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "LOC MATRIX mismatches (sample up to 400) of {total}:\n{}",
        mismatches.join("\n")
    );
}

#[test]
fn symbolic_positions_reject_concrete_non_t_errors_matching_int_instantiation() {
    let prelude = r#"record Point { x: Int, y: Int }
variant ParseError { InvalidDigit }
fn u() {}
fn take_int(v: Int) -> Int { v }
"#;
    // Expressions that do not reference `t` and whose outer type is not an
    // `Option` whose element type could absorb `T` (`Option::None` and
    // `Option::Some` are tested separately below).
    let exprs = [
        "u()",
        "(u())",
        "print(1)",
        "(print(1))",
        "1 + true",
        "take_int(true)",
        "u() + 1",
        "-true",
        "1?",
        "Option::Some(u())",
        "Option::Some(print(1))",
        "Point(x: u(), y: 0)",
        "Point(u(), y: 0)",
        "{ print(1) }",
        "{ u() }",
        "{ let a = 1; }",
    ];
    // Positions whose expected type mentions symbolic `T`:
    // body templates, and whether `T` at that position instantiates to `Int`
    // or `Option<Int>`.
    let positions = [
        ("tail_T", "T", "{E}", "1"),
        ("ret_T", "T", "return {E}; t", "1"),
        ("let_T_unannot", "Int", "let v: T = {E}; t", "1"),
        ("let_optT_annot", "Int", "let v: Option<T> = {E}; t", "1"),
        ("tail_OptT", "Option<T>", "{E}", "1"),
        ("ret_OptT", "Option<T>", "return {E}; Option::Some(t)", "1"),
        ("assign_T", "Int", "let mut v: T = t; v = {E}; t", "1"),
    ];
    let mut mismatches: Vec<String> = Vec::new();
    let mut total = 0usize;
    for (pos_name, ret_ty, body_tpl, arg) in positions {
        for e in exprs {
            let body = body_tpl.replace("{E}", e);
            // Instantiated control: T substituted with Int (for positions where
            // Option<T> expects Option<Int>, pass Option<Int> init via call arg t: Int
            // still keeps let v: Option<T> = let v: Option<Int>!).
            let inst_ret = ret_ty.replace("T", "Int");
            let inst_body = body
                .replace(": Option<T>", ": Option<Int>")
                .replace(": T", ": Int");
            let plain_src = format!(
                "{prelude}fn inst(t: Int) -> {inst_ret} {{ {inst_body} }}\nfn main() {{}}\n"
            );
            let gen_src = format!(
                "{prelude}fn gen<T: Copy>(t: T) -> {ret_ty} {{ {body} }}\nfn main() {{ print(gen({arg})); }}\n"
            );
            let gen_uncalled = format!(
                "{prelude}fn gen<T: Copy>(t: T) -> {ret_ty} {{ {body} }}\nfn main() {{}}\n"
            );
            total += 1;
            let dp = checked(&plain_src).err();
            let _ = &gen_src;
            let dg_pre = checked(&gen_uncalled).err();
            let plain_code = dp.as_ref().map(|d| d.code);
            let pre_code = dg_pre.as_ref().map(|d| d.code);
            if pre_code != plain_code && mismatches.len() < 400 {
                mismatches.push(format!(
                    "PRE {pos_name} | {e}: inst(plain)={plain_code:?} {:?} vs pre={pre_code:?} {:?}",
                    dp.as_ref().map(|d| &d.message),
                    dg_pre.as_ref().map(|d| &d.message),
                ));
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "SYMBOLIC MATRIX mismatches of {total}:\n{}",
        mismatches.join("\n")
    );
}

#[test]
fn accepted_uncalled_templates_check_under_every_copy_substitution() {
    let prelude = r#"record Point { x: Int, y: Int }
variant Color { Red, Green(Int) }
variant Tag { Alpha(Int), Beta(Bool) }
fn id<T: Copy>(x: T) -> T { x }
fn pick<U: Copy>(a: U, b: U, first: Bool) -> U { if first { a } else { b } }
fn wrap<U: Copy>(x: U) -> Option<U> { Option::Some(x) }
fn take_t<T: Copy>(v: T) -> T { v }
fn opt_first<U: Copy>(o: Option<U>, fallback: U) -> U {
    match o { Option::Some(v) => { v }, Option::None => { fallback } }
}
fn eat_int(v: Int) -> Int { v }
"#;
    // Candidate template bodies parameterized by parameters:
    //   t: T, o: Option<T>, b: Bool
    // Every case lists its declared return type and body.
    // Each body is checked UNCATALOGUED (fn main() {}) first. Whenever the
    // template precheck accepts it, instantiating with Int, Bool, Point, Color
    // and Option<Int> (passing arguments of matching types) must all pass.
    let cases = [
        ("T", "t"),
        ("T", "id(t)"),
        ("T", "take_t(t)"),
        ("T", "if b { t } else { id(t) }"),
        (
            "T",
            "match o { Option::Some(v) => { v }, Option::None => { t } }",
        ),
        ("T", "opt_first(o, t)"),
        ("T", "opt_first(Option::Some(t), t)"),
        ("T", "{ let x: T = t; let y = id(x); y }"),
        ("Option<T>", "o"),
        ("Option<T>", "Option::Some(t)"),
        ("Option<T>", "wrap(t)"),
        ("Option<T>", "id(o)"),
        ("Option<T>", "Option::None"),
        ("Option<T>", "if b { o } else { Option::None }"),
        (
            "Option<T>",
            "if b { Option::None } else { Option::Some(t) }",
        ),
        ("Option<Option<T>>", "Option::Some(o)"),
        ("Option<Option<T>>", "wrap(o)"),
        ("T", "opt_first(o, opt_first(Option::Some(t), t))"),
        ("T", "pick(t, t, b)"),
    ];
    let mut cases_clean: Vec<(&str, &str)> = Vec::new();
    for (rt, body) in cases {
        if body == "let_x" || body.starts_with("let_") {
            continue;
        }
        cases_clean.push((rt, body));
    }
    cases_clean.push(("T", "{ let y = t; y }"));
    cases_clean.push(("Int", "{ let y: Int = 1; y }"));

    // Substitutions: (T type, t literal expression, Option<T> literal, Bool literal)
    let subs = [
        ("Int", "7", "Option::Some(8)"),
        ("Bool", "true", "Option::Some(false)"),
        (
            "Point",
            "Point(x: 1, y: 2)",
            "Option::Some(Point(x: 3, y: 4))",
        ),
        ("Color", "Color::Red", "Option::Some(Color::Green(1))"),
        (
            "Option<Int>",
            "Option::Some(5)",
            "Option::Some(Option::Some(6))",
        ),
    ];

    // Every candidate below is a LEGAL `Copy`-bounded template by
    // construction: definition-site checking must accept all of them (never
    // silently `continue` on rejection, which would hide over-rejection bugs),
    // and each accepted template must instantiate under every `Copy` type.
    let mut soundness_bugs: Vec<String> = Vec::new();
    let mut rejected_templates: Vec<String> = Vec::new();
    let mut accepted = 0usize;
    for (ret_ty, body) in &cases_clean {
        let gen_src = format!(
            "{prelude}\nfn gen<T: Copy>(t: T, o: Option<T>, b: Bool) -> {ret_ty} {{ {body} }}\nfn main() {{}}\n"
        );
        if let Err(d) = checked(&gen_src) {
            rejected_templates.push(format!(
                "LEGAL TEMPLATE REJECTED rt={ret_ty} body={body:?}: {} at L{}:{}: {} | help={}",
                d.code, d.location.line, d.location.column, d.message, d.help
            ));
            continue;
        }
        accepted += 1;
        for (ty_name, t_lit, o_lit) in subs {
            // Instantiate by calling gen and matching result if Option-like, or consuming in a match / discarding safely.
            // To avoid caller-side Result/discard rules: pass result to `eat_opt`? Simpler: use `match` on a value call?
            // Result is either T, Option<T> or Option<Option<T>> — all Copy! Use `let r = gen(...);` then consume
            // via match on Option cases or just call a polymorphic sink `fn sink<T: Copy>(x: T) {}`? sink is generic too.
            // Simplest sound sink that never fails on Copy: pass to `id(r)` and discard with `discard id(r);`!
            // `discard` consumes non-Result Copy values (and unit? id of non-unit is non-unit; Option is non-unit).
            let main_body = format!("let r = gen({t_lit}, {o_lit}, true); discard r;");
            let inst_src = format!(
                "{prelude}\nfn gen<T: Copy>(t: T, o: Option<T>, b: Bool) -> {ret_ty} {{ {body} }}\nfn main() {{ {main_body} }}\n"
            );
            if let Err(d) = checked(&inst_src) {
                soundness_bugs.push(format!(
                    "SOUNDNESS rt={ret_ty} body={body:?} T={ty_name}: precheck ACCEPTED but instance failed {}: {} | help={}",
                    d.code, d.message, d.help
                ));
            }
        }
    }
    assert_eq!(
        accepted,
        cases_clean.len(),
        "{} legal templates were wrongly rejected at definition:\n{}",
        rejected_templates.len(),
        rejected_templates.join("\n")
    );
    assert!(
        soundness_bugs.is_empty(),
        "Found {} precheck soundness bugs (out of {} accepted templates x 5 T types = {} instantiations):\n{}",
        soundness_bugs.len(),
        accepted,
        accepted * 5,
        soundness_bugs.join("\n")
    );
}

#[test]
fn nested_option_and_cross_template_t_arguments_do_not_escape_precheck() {
    let prelude = r#"record Point { x: Int, y: Int }
variant ParseError { InvalidDigit }
fn id<A: Copy>(x: A) -> A { x }
fn wrap<B: Copy>(x: B) -> Option<B> { Option::Some(x) }
fn unopt<C: Copy>(o: Option<C>, d: C) -> C {
    match o { Option::Some(v) => { v }, Option::None => { d } }
}
fn first_of<A: Copy>(a: A, b: Int) -> A { a }
"#;
    // Each (sig_suffix, body) forms `fn gen<T: Copy>(t: T, o: Option<T>, b: Bool)<sig_suffix> { <body> }`.
    // When precheck accepts an uncalled `gen`, EVERY Copy substitution must check.
    let bodies = [
        (" -> T", "unopt(wrap(t), t)"),
        (" -> T", "unopt(o, t)"),
        (" -> T", "unopt(Option::None, t)"),
        (" -> T", "unopt(id(o), t)"),
        (" -> T", "unopt(Option::Some(t), { t })"),
        (" -> T", "unopt(if b { o } else { wrap(t) }, t)"),
        (" -> Option<T>", "wrap(t)"),
        (" -> Option<T>", "id(Option::Some(t))"),
        (" -> Option<Option<T>>", "wrap(o)"),
        (" -> T", "first_of(t, { t; 1 })"),
        (" -> T", "first_of(t, if b { 1 } else { 2 })"),
        (" -> T", "first_of(t, eat_int_inner())"),
        (" -> T", "first_of(o, 1)"),
        (" -> T", "id(if b { t } else { return t; })"),
        (" -> T", "let z: T = { let y: T = t; y }; id(z)"),
        (
            " -> Option<T>",
            "match o { Option::Some(v) => { Option::Some(v) }, Option::None => { wrap(t) } }",
        ),
        (
            " -> T",
            "match wrap(t) { Option::Some(v) => { v }, Option::None => { t } }",
        ),
        (
            " -> T",
            "unopt(match b { true => { o }, false => { wrap(t) } }, t)",
        ),
        (" -> Option<T>", "Option::Some(id(t))"),
        (" -> Option<T>", "Option::Some(Option::None)"),
    ];
    let subs = [
        ("Int", "7", "Option::Some(8)"),
        ("Bool", "true", "Option::Some(false)"),
        (
            "Point",
            "Point(x: 1, y: 2)",
            "Option::Some(Point(x: 3, y: 4))",
        ),
        (
            "Option<Int>",
            "Option::Some(5)",
            "Option::Some(Option::Some(6))",
        ),
        (
            "Option<Option<Int>>",
            "Option::Some(Option::Some(5))",
            "Option::Some(Option::Some(Option::Some(6)))",
        ),
    ];
    // Split explicitly by legality: this list contains ONLY legal
    // templates (every `first_of` / `unopt` / `id` call is type-consistent
    // for all `T: Copy`), so zero rejections are allowed at definition site.
    // Illegal-definition expectations live in dedicated `err` assertions.
    let mut soundness_bugs: Vec<String> = Vec::new();
    let mut rejected_legal: Vec<String> = Vec::new();
    let mut rejected_count = 0usize;
    let mut accepted_count = 0usize;
    for (ret_ty, body) in bodies {
        let body_fixed = body.replace("eat_int_inner()", "first_of(1, 2)");
        let gen_src = format!(
            "{prelude}\nfn gen<T: Copy>(t: T, o: Option<T>, b: Bool){ret_ty} {{ {body_fixed} }}\nfn main() {{}}\n"
        );
        if let Err(d) = checked(&gen_src) {
            rejected_count += 1;
            rejected_legal.push(format!(
                "LEGAL TEMPLATE REJECTED rt={ret_ty} body={body_fixed:?}: {}: {} | help={}",
                d.code, d.message, d.help
            ));
            continue;
        }
        accepted_count += 1;
        for (ty_name, t_lit, o_lit) in subs {
            let inst_src = format!(
                "{prelude}\nfn gen<T: Copy>(t: T, o: Option<T>, b: Bool){ret_ty} {{ {body_fixed} }}\nfn main() {{ let r = gen({t_lit}, {o_lit}, true); discard r; }}\n"
            );
            if let Err(d) = checked(&inst_src) {
                soundness_bugs.push(format!(
                    "SOUNDNESS2 rt={ret_ty} body={body_fixed:?} T={ty_name}: precheck ACCEPTED but instance failed {}: {} | help={}",
                    d.code, d.message, d.help
                ));
            }
        }
    }
    assert_eq!(
        rejected_count,
        0,
        "legal templates wrongly rejected at definition ({accepted_count} accepted):\n{}",
        rejected_legal.join("\n")
    );
    assert!(
        soundness_bugs.is_empty(),
        "Found {} nested-T soundness bugs (rejected {rejected_count}, accepted {accepted_count}):\n{}",
        soundness_bugs.len(),
        soundness_bugs.join("\n")
    );
}

#[test]
fn type_parameter_names_cannot_clash_with_type_names_or_underscore() {
    // Reserved built-in type/bound names and `_`.
    for tp in ["Copy", "Option", "Result", "_"] {
        let src = format!("fn f<{tp}: Copy>(x: Int) -> Int {{ x }}\nfn main() {{}}\n");
        let d = err(&src);
        assert_eq!(d.code, codes::E0201, "tp={tp}: {d:?}");
        assert_eq!(d.location, Location::new(1, 6), "tp={tp}: {d:?}");
    }
    // `Int` and `Bool` are keyword tokens and are already rejected by `identifier`.
    for tp in ["Int", "Bool"] {
        let src = format!("fn f<{tp}: Copy>(x: Int) -> Int {{ x }}\nfn main() {{}}\n");
        let d = err(&src);
        assert_eq!(d.code, codes::E0201, "tp={tp}: {d:?}");
        assert_eq!(d.location, Location::new(1, 6), "tp={tp}: {d:?}");
    }
    // Record or variant declared before OR after the generic function.
    for src in [
        "record Point { x: Int }\nfn f<Point: Copy>(x: Point) -> Point { x }\nfn main() {}\n",
        "fn f<Point: Copy>(x: Point) -> Point { x }\nrecord Point { x: Int }\nfn main() {}\n",
        "variant Tag { A }\nfn f<Tag: Copy>(x: Int) -> Int { x }\nfn main() {}\n",
        "fn f<Tag: Copy>(x: Int) -> Int { x }\nvariant Tag { A }\nfn main() {}\n",
        "record T { x: Int }\nfn f<T: Copy>(x: T) -> T { x }\nfn main() {}\n",
    ] {
        let d = err(src);
        assert_eq!(d.code, codes::E0201, "{src}: {d:?}");
        assert_eq!(
            d.location.line,
            if src.starts_with("fn f") { 1 } else { 2 },
            "{src}: {d:?}"
        );
        assert_eq!(d.location.column, 6, "{src}: {d:?}");
    }
    // Ordinary names such as `T` or `Item` remain accepted; local value bindings
    // named `T` live in the value namespace and do not collide with `T` in types.
    assert!(checked("record Point { x: Int }\nfn f<Item: Copy>(x: Item) -> Item { x }\nfn main() { print(f(1)); }\n").is_ok());
    assert!(
        checked("fn f<T: Copy>(t: T) -> T { t }\nfn main() { let T = 1; print(f(T)); }\n").is_ok()
    );
}

#[test]
fn non_t_subexpressions_inside_symbolic_contexts_match_plain_diagnostics() {
    let prelude = r#"record Point { x: Int, y: Int }
variant E { Bad }
fn u() {}
fn plain(v: Int) -> Int { v }
"#;
    let anchor_p = "//ANCHOR\n";
    let bad_exprs = [
        "main(x: 1)",
        "main()",
        "Point(y: 1, x: 2)",
        "Point(x: 1, x: 2)",
        "Point(z: 1)",
        "Point(1)",
        "u()",
        "print(1)",
        "1 + true",
        "true + 1",
        "1 == true",
        "-true",
        "!1",
        "1?",
        "u()?",
        "take_missing(1)",
        "missing_var",
        "Point::Red",
        "E(1)",
        "E::Missing",
    ];
    // Non-Case subexpressions with a concrete inner error: their error code,
    // source position and message must match a plain function regardless of
    // the surrounding context being symbolic `T` (only the outer position's
    // expected-type noun in `help` legitimately differs when the expectation
    // is `T` rather than `Int`). `Case` shape rules (`Option::None()`) keep
    // their symbolic-position contract, tested separately below.
    let contexts = [
        (
            "opt_some_ret",
            "Option<T>",
            "Option<Int>",
            "Option::Some({E})",
        ),
        ("block_with_t", "T", "Int", "{ let a = t; {E} }"),
        (
            "if_branch_non_t_with_t_other",
            "T",
            "Int",
            "if b { {E} } else { t }",
        ),
        (
            "match_arm_non_t_with_t_other",
            "T",
            "Int",
            "match o { Option::Some(x) => { x }, Option::None => { {E} } }",
        ),
        ("let_concrete_then_t", "T", "Int", "{ let k = {E}; t }"),
        (
            "call_plain_arg_in_let",
            "T",
            "Int",
            "{ let k = plain({E}); t }",
        ),
        ("field_on_non_t", "T", "Int", "{ let k = ({E}).x; t }"),
        ("print_arg_with_t_stmt", "T", "Int", "{ print({E}); t }"),
        (
            "assign_non_t_from_bad",
            "T",
            "Int",
            "{ let mut k = 1; k = {E}; t }",
        ),
    ];
    let mut mismatches = Vec::new();
    let mut total = 0usize;
    for (cname, rt, plain_rt, tpl) in contexts {
        for be in bad_exprs {
            let body = tpl.replace("{E}", be);
            let plain_body = body.replace("Option<T>", "Option<Int>");
            let plain_src = format!(
                "{prelude}fn plain_fn(t: Int, o: Option<Int>, b: Bool) -> {plain_rt} {{\n{anchor_p}{plain_body}\n}}\nfn main() {{}}\n"
            );
            let gen_src = format!(
                "{prelude}fn gen<T: Copy>(t: T, o: Option<T>, b: Bool) -> {rt} {{\n{anchor_p}{body}\n}}\nfn main() {{}}\n"
            );
            total += 1;
            match (checked(&plain_src).err(), checked(&gen_src).err()) {
                (Some(p), Some(g)) => {
                    let lp = loc_rel(&plain_src, p.location, anchor_p);
                    let lg = loc_rel(&gen_src, g.location, anchor_p);
                    if p.code != g.code || p.message != g.message || lp != lg {
                        mismatches.push(format!(
                            "{cname} | {be}: plain {} L{:?} {:?} vs gen {} L{:?} {:?}",
                            p.code, lp, p.message, g.code, lg, g.message
                        ));
                    }
                }
                (p, g) => {
                    mismatches.push(format!(
                        "{cname} | {be}: plain={:?} gen={:?}",
                        p.map(|d| (d.code, d.message)),
                        g.map(|d| (d.code, d.message)),
                    ));
                }
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "non-T subexpression mismatches ({}/{total}):\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );

    // Symbolic `T` position keeps its `Option` container shape rule (`E1017`)
    // and never accepts a bare unresolved `Option::None` that relies on a
    // non-`Option` `T` without instantiation checking it.
    for rt in ["T", "Option<T>"] {
        let gen_src =
            format!("fn gen<T: Copy>(t: T) -> {rt} {{ Option::None() }}\nfn main() {{}}\n");
        assert_eq!(err(&gen_src).code, codes::E1017, "rt={rt}");
    }
}

#[test]
fn generic_instance_keys_never_collapse_unresolved_types_to_int() {
    // Two different nominal `Copy` record types must not share an instance,
    // and a `Result` argument must fail `E1137` at the argument, not `E1130`
    // from an internal `resolve_type_pos` call.
    let src = r#"
record A { x: Int }
record B { x: Int }
fn id<T: Copy>(v: T) -> T { v }
fn main() {
    let a = id(A(x: 1));
    let b = id(B(x: 2));
    print(a.x + b.x);
}
"#;
    checked(src).expect("distinct record instances type-check");

    let bad = "variant E { Bad }\nfn ok_f() -> Result<Int, E> { Result::Ok(1) }\nfn unit_f() {}\nfn id<T: Copy>(x: T) -> T { x }\nfn main() {\n    print(id(ok_f()));\n    print(id(unit_f()));\n}\n";
    // `print(id(ok_f()))` is the first failing statement: `ok_f()` is a Result argument.
    let d = err(bad);
    assert_eq!(d.code, codes::E1137, "{d:?}");
    assert_eq!(d.location.line, 6, "{d:?}");
    assert_eq!(d.location.column, 11, "{d:?}");
}
