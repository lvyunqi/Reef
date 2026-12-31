//! Deep-context differential probe for template precheck vs ordinary
//! checker on non-T fragments embedded in templates whose surrounding
//! context (parameters, locals, function body uses, return types) mentions
//! the type parameter. Positions and fragments under test never read T,
//! so a template independent of T at that position must behave identically
//! to its non-generic analogue.

use crate::diag::Diagnostic;
use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

fn check_m2(source: &str) -> Result<(), Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2)?;
    let program = parse_with_edition(&tokens, Edition::M2)?;
    super::check::check_with_edition(&program, Edition::M2).map(|_| ())
}

fn repairs(source: &str, d: &Diagnostic) -> Vec<String> {
    d.repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { start, end, text } => {
                let _ = &source[*start..*end];
                format!("replace:{text}")
            }
            crate::diag::RepairAction::Append { text } => format!("append:{text}"),
        })
        .collect()
}

const PRELUDE: &str = r#"record Point { x: Int, y: Int }
variant ParseError { InvalidDigit, OutOfRange }
fn u() {}
fn one() -> Int { 1 }
fn flag_fn() -> Bool { true }
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
fn id_g<U: Copy>(v: U) -> U { v }
"#;

fn run_pair(
    label: &str,
    plain_src: &str,
    gen_src: &str,
    check_help: bool,
    check_text: bool,
) -> Option<String> {
    let dp = check_m2(plain_src).err();
    let dg = check_m2(gen_src).err();
    match (&dp, &dg) {
        (None, None) => None,
        (Some(x), Some(y)) => {
            let mut diff = x.code != y.code
                || x.location.line != y.location.line
                || x.location.column != y.location.column;
            if check_text {
                diff = diff || x.message != y.message || x.reason != y.reason;
            }
            if check_help {
                diff = diff || x.help != y.help || repairs(plain_src, x) != repairs(gen_src, y);
            }
            if diff {
                Some(format!(
                    "[{label}]\n  P: {} L{}:{} | {}\n     help: {}\n  G: {} L{}:{} | {}\n     help: {}",
                    x.code,
                    x.location.line,
                    x.location.column,
                    x.message,
                    x.help,
                    y.code,
                    y.location.line,
                    y.location.column,
                    y.message,
                    y.help,
                ))
            } else {
                None
            }
        }
        _ => Some(format!(
            "[{label}] ONE-SIDED => P={} G={}",
            dp.as_ref()
                .map(|d| format!("{}:{}", d.code, d.message))
                .unwrap_or_else(|| "OK".into()),
            dg.as_ref()
                .map(|d| format!("{}:{}", d.code, d.message))
                .unwrap_or_else(|| "OK".into()),
        )),
    }
}

#[test]
fn deep_probe_let_use_mismatch_with_t_in_scope() {
    let mut bad = Vec::new();
    for (label, stmt, post) in [
        ("assign-t-bool", "let x: Int = true;", "t = x; 0"),
        ("assign-t-int", "let x: Bool = 1;", "t = x; 0"),
        ("call-t", "let x: Int = true;", "take_bool(x); 0"),
        ("cond-t", "let x: Int = true;", "if t { } 0"),
        ("nested-block-t", "let x: Int = true;", "{ t = x; } 0"),
        ("if-branch-t", "let x: Int = true;", "if flag { t = x; } 0"),
        ("while-cond-t", "let x: Bool = 1;", "while x { t = 1; } 0"),
        ("shadow-t-int", "let x: Int = true;", "let t = 1; t = x; 0"),
        ("eq-t", "let x: Int = true;", "let z = x == t; 0"),
    ] {
        let plain = format!(
            "{PRELUDE}\nfn probe(t: Int, flag: Bool) -> Int {{\n{stmt}\n{post}\n}}\nfn main() {{}}\n"
        );
        let gen_src = format!(
            "{PRELUDE}\nfn probe<T: Copy>(t: T, flag: Bool) -> Int {{\n{stmt}\n{post}\n}}\nfn main() {{}}\n"
        );
        if let Some(m) = run_pair(&format!("{label}/int-ret"), &plain, &gen_src, true, true) {
            bad.push(m);
        }
        let plain_b = format!(
            "{PRELUDE}\nfn probe(t: Bool, flag: Bool) -> Bool {{\n{stmt}\n{post}\n}}\nfn main() {{}}\n"
        );
        let gen_b = format!(
            "{PRELUDE}\nfn probe<T: Copy>(t: T, flag: Bool) -> Bool {{\n{stmt}\n{post}\n}}\nfn main() {{}}\n"
        );
        if let (Some(pb), Some(gb)) = (check_m2(&plain_b).err(), check_m2(&gen_b).err())
            && pb.code != "E1137"
            && gb.code != "E1137"
            && let Some(m) = run_pair(&format!("{label}/bool-ret"), &plain_b, &gen_b, true, true)
        {
            bad.push(m);
        }
    }
    if !bad.is_empty() {
        panic!("{} mismatches:\n{}", bad.len(), bad.join("\n"));
    }
}

#[test]
fn deep_probe_t_return_help_placeholder_leaks() {
    let mut bad = Vec::new();
    for (stmt, post) in [
        ("let x: Int = true;", "x == t;"),
        ("let x: Bool = 1;", "x == t;"),
        ("let x: Int = 1;", "if t_b { return true; }"),
        ("let x: Int = 1;", "if t_b { return 1; }"),
        ("let x: Bool = 1;", "let y: Bool = x && missing_b;"),
    ] {
        let plain = format!(
            "{PRELUDE}\nfn probe(t: Int, t_b: Bool) -> Int {{\n{stmt}\n{post}\n0\n}}\nfn main() {{}}\n"
        );
        let gen_src = format!(
            "{PRELUDE}\nfn probe<T: Copy>(t: T, t_b: Bool) -> T {{\n{stmt}\n{post}\nt\n}}\nfn main() {{}}\n"
        );
        if let (Some(dp), Some(dg)) = (check_m2(&plain).err(), check_m2(&gen_src).err()) {
            if dg.help.contains("return") && dg.help.contains("Int") && dp.code == "E1101" {
                bad.push(format!("possible T-return placeholder Int leak:\n  stmt={stmt} post={post}\n  P help: {}\n  G help: {}", dp.help, dg.help));
            }
            if dg.code != dp.code && dg.code != "E1137" {
                bad.push(format!(
                    "code mismatch: {stmt} / {post}: P={} ({}) G={} ({})",
                    dp.code, dp.message, dg.code, dg.message
                ));
            }
        } else {
            bad.push(format!(
                "one-sided: {stmt} / {post}: P={:?} G={:?}",
                check_m2(&plain).err().map(|d| d.code),
                check_m2(&gen_src).err().map(|d| d.code)
            ));
        }
    }
    if !bad.is_empty() {
        panic!("{}", bad.join("\n"));
    }
}

#[test]
fn deep_probe_non_t_contexts_exact_help_parity() {
    let mut bad = Vec::new();
    for (label, stmt) in [
        ("assign_param", "t_int = true;"),
        (
            "assign_param_fresh_clash",
            "let t_int_mut = 1; t_int = true;",
        ),
        (
            "assign_param_fresh_clash2",
            "let t_int_mut = 1; let t_int_mut2 = 2; t_int = true;",
        ),
        ("assign_let", "let a = 1; a = true;"),
        ("let_annot_bool_from_int", "let a: Bool = 1;"),
        ("let_annot_int_from_bool", "let a: Int = true;"),
        ("let_unit_u", "let a: Int = u();"),
        ("let_unannot_unit_u", "let a = u();"),
        ("call_undef_in_int_fn", "let a = take_int(missing_var);"),
        (
            "call_undef_in_bool_fn",
            "let a: Int = take_bool(missing_var);",
        ),
        ("cond_int", "if 1 { }"),
        ("cond_undef", "if missing_cond { }"),
        ("while_undef", "while missing_while { }"),
        ("nested_let_shadow_param", "let t_int = 1;"),
        ("nested_block_shadow_param", "{ let t_int = 1; }"),
        ("call_local_as_fn", "let a = 1; a(2);"),
        (
            "pt_call_local_as_fn",
            "let a: Point = Point(x: 1, y: 2); a(2);",
        ),
        ("inner_ret_mismatch", "return true;"),
        (
            "field_unknown",
            "let p = Point(x: 1, y: 2); let z = p.missing;",
        ),
        ("field_non_rec", "let z = (1 + 2).x;"),
        ("construct_missing_field", "let p = Point(x: 1);"),
        (
            "construct_unknown_field",
            "let p = Point(x: 1, y: 2, z: 3);",
        ),
        ("construct_dup_field", "let p = Point(x: 1, x: 2);"),
        ("construct_order", "let p = Point(y: 2, x: 1);"),
        ("eq_mismatch", "let b = 1 == true;"),
        ("binop_mismatch", "let b = true + 1;"),
        ("unary_mismatch", "let b = -true;"),
        ("parse_res_in_let", "let r = parse_res(true);"),
        ("parse_res_q_int_fn", "let v = parse_res(true)?;"),
        ("propagate_non_result", "let v = 1?;"),
        ("print_result", "print(parse_res(true));"),
        ("print_opt_none", "let o = Option::None(1);"),
        ("if_let_mismatch_tail", "if flag { let a: Int = true; }"),
        (
            "match_let_mismatch",
            "match Option::Some(1) { Option::Some(v) => { let a: Int = true; }, Option::None => {} }",
        ),
        ("loop_control_outside", "break;"),
        ("continue_outside", "continue;"),
        ("discard_let_stmt", "discard 1;"),
        ("unit_in_bool_let", "let a: Bool = u();"),
        ("print_in_annotated_let", "let a: Int = print(1);"),
        ("print_in_unannotated_let", "let a = print(1);"),
        ("unknown_type_let", "let a: MissingTy = 1;"),
        (
            "result_let_mismatch",
            "let a: Result<Int, ParseError> = Result::Ok(1);",
        ),
        ("bare_option_let", "let a: Option<Int> = Option::None;"),
        ("option_some_no_arg", "let a = Option::Some();"),
        ("option_none_arg", "let a = Option::None(1);"),
    ] {
        let plain_src = format!(
            "{PRELUDE}\nfn probe(t_int: Int, flag: Bool) -> Int {{\n{stmt}\n0\n}}\nfn main() {{}}\n"
        );
        let gen_src = format!(
            "{PRELUDE}\nfn probe<T: Copy>(t: T, t_int: Int, flag: Bool) -> Int {{\n{stmt}\n0\n}}\nfn main() {{}}\n"
        );
        if let Some(m) = run_pair(label, &plain_src, &gen_src, true, true) {
            bad.push(m);
        }
        let gen_t = format!(
            "{PRELUDE}\nfn probe<T: Copy>(t: T, t_int: Int, flag: Bool) -> T {{\n{stmt}\nt\n}}\nfn main() {{}}\n"
        );
        let plain_t = format!(
            "{PRELUDE}\nfn probe(t_int: Int, flag: Bool) -> Int {{\n{stmt}\n0\n}}\nfn main() {{}}\n"
        );
        if let Some(m) = run_pair(
            &format!("{label}/genT-vs-int"),
            &plain_t,
            &gen_t,
            false,
            false,
        ) {
            bad.push(m);
        }
    }
    if !bad.is_empty() {
        panic!(
            "{} non-T context mismatches:\n{}",
            bad.len(),
            bad.join("\n")
        );
    }
}
