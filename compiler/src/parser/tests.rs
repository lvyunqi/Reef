use super::*;
use crate::lexer::{lex, lex_with_edition};

fn parse_ok(source: &str) -> Program {
    let tokens = lex(source).expect("source should lex");
    parse(&tokens).expect("source should parse")
}

fn parse_err(source: &str) -> Diagnostic {
    let tokens = lex(source).expect("source should lex");
    parse(&tokens).expect_err("source should fail to parse")
}

/// Parses `source` under the M2 edition, without running the checker.
fn parse_m2(source: &str) -> Result<Program, Diagnostic> {
    let tokens = lex_with_edition(source, Edition::M2).expect("source should lex");
    parse_with_edition(&tokens, Edition::M2)
}

/// Parses and checks `source` under the M2 edition, returning the first
/// error when it is rejected.
fn m2_error(source: &str) -> Option<Diagnostic> {
    let tokens = match lex_with_edition(source, Edition::M2) {
        Ok(tokens) => tokens,
        Err(diagnostic) => return Some(diagnostic),
    };
    match parse_with_edition(&tokens, Edition::M2) {
        Ok(program) => crate::sema::check(&program).err(),
        Err(diagnostic) => Some(diagnostic),
    }
}

/// Whether a completed source parses and passes the checker, so a test
/// can show that a suggested end-of-file edit is legal end to end.
fn checks(source: &str) -> bool {
    match lex(source) {
        Ok(tokens) => match parse(&tokens) {
            Ok(program) => crate::sema::check(&program).is_ok(),
            Err(_) => false,
        },
        Err(_) => false,
    }
}

/// Renders an expression as a fully parenthesised string so tests can
/// assert on precedence and associativity without matching tree shapes.
fn show(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Int(v) => v.to_string(),
        ExprKind::Bool(v) => v.to_string(),
        ExprKind::Str(bytes) => format!("{:?}", String::from_utf8_lossy(bytes)),
        ExprKind::Var { name, .. } => name.clone(),
        ExprKind::Call { name, args, .. } => {
            let shown: Vec<String> = args.iter().map(show).collect();
            format!("{name}({})", shown.join(","))
        }
        ExprKind::Print { args, .. } => {
            let shown: Vec<String> = args.iter().map(show).collect();
            format!("print({})", shown.join(","))
        }
        ExprKind::Unary { op, operand, .. } => {
            let symbol = match op {
                UnOp::Neg => "-",
                UnOp::Not => "!",
            };
            format!("({symbol}{})", show(operand))
        }
        ExprKind::Binary { op, lhs, rhs, .. } => {
            format!("({} {} {})", show(lhs), op.symbol(), show(rhs))
        }
        ExprKind::Paren(inner) => show(inner),
        ExprKind::If {
            branches,
            else_block,
        } => {
            let mut parts: Vec<String> = branches
                .iter()
                .map(|(cond, body)| format!("if {} -> {}", show(cond), show_tail(body)))
                .collect();
            match else_block {
                Some(body) => parts.push(format!("else -> {}", show_tail(body))),
                None => parts.push("no else".to_string()),
            }
            format!("({})", parts.join(", "))
        }
        ExprKind::Block(body) => format!("{{ {} }}", show_tail(body)),
        ExprKind::Construct { name, fields, .. } => {
            let shown: Vec<String> = fields
                .iter()
                .map(|field| format!("{}: {}", field.name, show(&field.value)))
                .collect();
            format!("{name}({})", shown.join(","))
        }
        ExprKind::Field { base, name, .. } => format!("{}.{}", show(base), name),
        ExprKind::Case {
            qualifier,
            case,
            value,
            ..
        } => {
            let q = qualifier.as_deref().unwrap_or("");
            let sep = if q.is_empty() { "" } else { "::" };
            match value {
                Some(inner) => format!("{q}{sep}{case}({})", show(inner)),
                None => format!("{q}{sep}{case}"),
            }
        }
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            let shown: Vec<String> = arms
                .iter()
                .map(|arm| format!("{} => {{}}", show_tail(&arm.body)))
                .collect();
            format!("match {} {{ {} }}", show(scrutinee), shown.join(", "))
        }
        ExprKind::Propagate { operand, .. } => format!("({}?)", show(operand)),
    }
}

/// Renders the tail of an `if` branch block for `show`; the branch's value
/// comes from its tail, so the statements are not shown.
fn show_tail(block: &Block) -> String {
    match &block.tail {
        Some(tail) => show(tail),
        None => "none".to_string(),
    }
}

fn tail(source: &str) -> String {
    let program = parse_ok(source);
    let body = &program.functions[0].body;
    show(body.tail.as_ref().expect("function should have a tail"))
}

// The generic expected-token completion at end of file records the closing
// delimiters it asks for as a structured append action; applying that action
// to the rejected source yields a program the checker accepts. A completion
// that needs more than closing delimiters (a tail expression) stays prose.
#[test]
fn expected_token_eof_records_append_repair() {
    let source = "fn main() { let v: Int = 1";
    let d = parse_err(source);
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "; }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn main() { let v: Int = 1; }");
    assert!(checks(&repaired), "{repaired}");
    assert!(checks("fn main() { let v: Int = 2; }"));
    // A completion whose owed closers include the function body marker stays
    // prose-only, because appending closing characters alone would not make
    // the declaration legal.
    assert!(parse_err("fn f(x: Int").repairs().is_empty());

    // The generic completion records an append only when the declaration
    // checks would pass after it: a program with no `main`, two of them, or
    // one with parameters or a return type fails E1005/E1003/E1006 before any
    // body is looked at, so closing the statement cannot complete it.
    for source in [
        "fn other() { let v: Int = 1",
        "fn main() {} fn main() {} fn other() { let v: Int = 1",
        "fn main(x: Int) {} fn other() { let v: Int = 1",
        "fn main() -> Int { 0 } fn other() { let v: Int = 1",
    ] {
        assert!(
            parse_err(source).repairs().is_empty(),
            "{source} should not record an append: {:?}",
            parse_err(source).repairs()
        );
    }
    // A legal `main` declared before the cut-off function still counts.
    let source = "fn main() {} fn other() { let v: Int = 1";
    let d = parse_err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "; }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert!(checks(&repaired), "{repaired}");
}

// A call cut off right after its opening `(` on a callee that declares no
// parameters records the `)` and the closers its open blocks still owe, and
// applying the append to the rejected source yields a program the checker
// accepts.
#[test]
fn zero_parameter_call_eof_records_append_repair() {
    let source = "fn zero() {} fn main() { zero(";
    let d = parse_err(source);
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "); }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn zero() {} fn main() { zero(); }");
    assert!(checks(&repaired), "{repaired}");

    // The same completion in another function records the same append: the
    // repair does not depend on the enclosing function's name.
    let source = "fn zero() {} fn main() { } fn other() { zero(";
    let d = parse_err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "); }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(
        repaired,
        "fn zero() {} fn main() { } fn other() { zero(); }"
    );
    assert!(checks(&repaired), "{repaired}");

    // A callee that still owes a parameter stays prose-only: appending one
    // closing parenthesis would not make the call legal.
    assert!(
        parse_err("fn take(x: Int) {} fn main() { take(")
            .repairs()
            .is_empty()
    );
    // So does a zero-parameter call whose enclosing function still owes a
    // tail value, because the append alone would leave it without one.
    assert!(
        parse_err("fn zero() {} fn f() -> Int { zero(")
            .repairs()
            .is_empty()
    );
}

// A zero-parameter call cut off at end of file records the append only when
// closing the call completes the whole edit. A call whose unit result is
// consumed by a position (a `let` initializer, an operator operand, another
// call's argument, a condition) or that is not the statement-like expression
// itself still fails the checker after the closers are appended, so those
// shapes stay prose-only.
#[test]
fn zero_parameter_call_append_needs_a_statement_position() {
    for source in [
        // A unit result cannot initialize the annotated binding.
        "fn zero() {} fn main() { let x: Int = zero(",
        // An unannotated binding also needs a non-unit value.
        "fn zero() {} fn main() { let x = zero(",
        // An operator operand must be a value.
        "fn zero() {} fn main() { let x: Int = 1 + zero(",
        "fn zero() {} fn main() { let b: Bool = !zero(",
        // An enclosing call frame demands a value in its slot.
        "fn take(x: Int) {} fn zero() {} fn main() { take(zero(",
        // A condition needs a `Bool`.
        "fn zero() {} fn main() { if zero(",
        // A binary chain turns the statement into a tail expression.
        "fn n() -> Int { 1 } fn main() { n() + n(",
        // The program still has no `main`, so completing the call alone
        // leaves nothing the checker accepts.
        "fn zero() {} fn other() { zero(",
        // A `main` that carries parameters, a return type or a second
        // declaration fails the declaration checks (E1006/E1003) whatever
        // any body does, so the append cannot make the program legal.
        "fn zero() {} fn main(x: Int) {} fn other() { zero(",
        "fn zero() {} fn main() -> Int { 0 } fn other() { zero(",
        "fn zero() {} fn main() {} fn main() {} fn other() { zero(",
    ] {
        assert!(
            parse_err(source).repairs().is_empty(),
            "{source} should not record an append: {:?}",
            parse_err(source).repairs()
        );
    }
}

// A `let` initializer whose literal type differs from the annotation at
// end of file records the two edits its sentence names as structured
// actions: the initializer is replaced with the sample literal over the
// initializer's byte span, and the owed `;` and closers are appended.
// Applying both in order completes the program; a completion the shared
// tail and declaration rules refuse to append records no action, because
// replacing the initializer alone would still leave the program rejected.
#[test]
fn let_initializer_mismatch_eof_records_replace_and_append() {
    let source = "fn main() { let x: Bool = 1";
    let d = parse_err(source);
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.repairs(),
        &[
            crate::diag::RepairAction::Replace {
                start: 26,
                end: 27,
                text: "false".to_string(),
            },
            crate::diag::RepairAction::Append {
                text: "; }".to_string(),
            },
        ]
    );
    let replaced = d.repairs()[0].apply(source);
    assert_eq!(replaced, "fn main() { let x: Bool = false");
    let repaired = d.repairs()[1].apply(&replaced);
    assert_eq!(repaired, "fn main() { let x: Bool = false; }");
    assert!(checks(&repaired), "{repaired}");

    let source = "fn main() { let x: Int = true";
    let d = parse_err(source);
    assert_eq!(
        d.repairs(),
        &[
            crate::diag::RepairAction::Replace {
                start: 25,
                end: 29,
                text: "0".to_string(),
            },
            crate::diag::RepairAction::Append {
                text: "; }".to_string(),
            },
        ]
    );
    let repaired = d.repairs()[1].apply(&d.repairs()[0].apply(source));
    assert_eq!(repaired, "fn main() { let x: Int = 0; }");
    assert!(checks(&repaired), "{repaired}");

    // CRLF source: the offsets stay byte offsets into the original text.
    let source = "fn main() {\r\n    let x: Bool = 1";
    let d = parse_err(source);
    assert_eq!(
        d.repairs(),
        &[
            crate::diag::RepairAction::Replace {
                start: 31,
                end: 32,
                text: "false".to_string(),
            },
            crate::diag::RepairAction::Append {
                text: "; }".to_string(),
            },
        ]
    );
    let repaired = d.repairs()[1].apply(&d.repairs()[0].apply(source));
    assert!(checks(&repaired), "{repaired}");

    // A value-returning body still owes its tail value, and an illegal
    // `main` fails the declaration checks: neither append completes the
    // program, so the replacement is withheld as well.
    for source in [
        "fn main() {} fn f() -> Int { let x: Bool = 1",
        "fn main(x: Int) {} fn other() { let x: Bool = 1",
        "fn main() -> Int { 0 } fn other() { let x: Bool = 1",
        "fn main() {} fn main() {} fn other() { let x: Bool = 1",
    ] {
        assert!(
            parse_err(source).repairs().is_empty(),
            "{source} should not record an action: {:?}",
            parse_err(source).repairs()
        );
    }
}

// A `print(` cut off right after its opening `(` in a statement position
// records the same append as a zero-parameter call: `print()` is already a
// legal statement (REQ-060), so the missing `)` and the owed closers are the
// whole edit. A value position, a condition and a value-returning body keep
// their own edits and stay prose-only.
#[test]
fn print_empty_list_eof_records_append_repair() {
    let source = "fn main() { print(";
    let d = parse_err(source);
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "); }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn main() { print(); }");
    assert!(checks(&repaired), "{repaired}");

    // A nested block owes one more brace.
    let source = "fn main() { { print(";
    let d = parse_err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "); } }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert!(checks(&repaired), "{repaired}");

    for source in [
        // A value position moves the `print` before the binding.
        "fn main() { let x: Int = print(",
        "fn main() { let x = print(",
        "fn main() { print(1 + print(",
        // A condition names the move and the comparison.
        "fn main() { if print(",
        // A value-returning body still owes its tail value.
        "fn f() -> Int { print(",
        // An enclosing call demands a value in its slot.
        "fn take(x: Int) {} fn main() { take(print(",
        // An illegal or duplicated `main` fails the declaration checks
        // before any body, so the append cannot complete the program.
        "fn main(x: Int) {} fn other() { print(",
        "fn main() -> Int { 0 } fn other() { print(",
        "fn main() {} fn main() {} fn other() { print(",
    ] {
        assert!(
            parse_err(source).repairs().is_empty(),
            "{source} should not record an append: {:?}",
            parse_err(source).repairs()
        );
    }
}

// A `print` keyword cut off before its `(` in a statement position records
// the `()` plus the owed closers as one append: `print()` is already a
// legal statement (REQ-060), so appending completes the program. A value
// position, a condition, an operand, an enclosing call, a parenthesised
// `print` and a value-returning body keep their own edits and stay
// prose-only.
#[test]
fn print_keyword_eof_records_append_repair() {
    let source = "fn main() { print";
    let d = parse_err(source);
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "(); }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn main() { print(); }");
    assert!(checks(&repaired), "{repaired}");

    // A nested block owes one more brace.
    let source = "fn main() { { print";
    let d = parse_err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "(); } }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert!(checks(&repaired), "{repaired}");

    for source in [
        // A value position moves the `print` before the binding.
        "fn main() { let x: Int = print",
        "fn main() { let x = print",
        // An operator operand must be a value.
        "fn main() { let x: Int = 1 + print",
        // A condition names the move and the comparison.
        "fn main() { if print",
        // A value-returning body still owes its tail value.
        "fn f() -> Int { print",
        // An enclosing call demands a value in its slot.
        "fn take(x: Int) {} fn main() { take(print",
        // A parenthesised `print` is not a statement on its own.
        "fn main() { (print",
        // The program still has no `main`, so completing the call alone
        // leaves nothing the linker could enter at.
        "fn other() { print",
        // An illegal or duplicated `main` fails the declaration checks
        // before any body, so the append cannot complete the program.
        "fn main(x: Int) {} fn other() { print",
        "fn main() -> Int { 0 } fn other() { print",
        "fn main() {} fn main() {} fn other() { print",
    ] {
        assert!(
            parse_err(source).repairs().is_empty(),
            "{source} should not record an append: {:?}",
            parse_err(source).repairs()
        );
    }
}

// A `main` header cut off at end of file records the append that completes
// the declaration, and applying it yields a program the checker accepts. A
// `fn` cut off before any name and a non-`main` name record no action,
// because completing either would still leave the program without `main`.
#[test]
fn main_header_eof_records_append_repair() {
    let source = "fn main";
    let d = parse_err(source);
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "() { }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn main() { }");
    assert!(checks(&repaired), "{repaired}");

    let source = "fn main(";
    let d = parse_err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: ") { }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn main() { }");
    assert!(checks(&repaired), "{repaired}");

    assert!(parse_err("fn").repairs().is_empty());
    assert!(parse_err("fn helper").repairs().is_empty());
    // A second `main` header would complete into a duplicate declaration
    // (E1003), so the append is only offered when none was pre-scanned.
    for source in [
        "fn main() {} fn main",
        "fn main() {} fn main(",
        "fn main(x: Int) {} fn main",
        "fn main(x: Int) {} fn main(",
    ] {
        assert!(
            parse_err(source).repairs().is_empty(),
            "{source} should not record an append: {:?}",
            parse_err(source).repairs()
        );
    }
}

// The checker runs its declaration checks before any body. A program whose
// declarations already fail them cannot be made legal by closing the
// statement at end of file, so the append stays prose-only: a repeated
// function name or `print` declaration (E1003), a repeated parameter name
// (E1004) and a parameter list past the limit (E0205). A clean declaration
// set still records the append.
#[test]
fn append_requires_clean_declarations() {
    for source in [
        "fn f() {} fn f() {} fn main() { let v: Int = 1",
        "fn print() {} fn main() { let v: Int = 1",
        "fn f(a: Int, a: Int) {} fn main() { let v: Int = 1",
        "fn zero() {} fn zero() {} fn main() { zero(",
        "fn f() {} fn f() {} fn main() { print(",
        "fn print() {} fn main() { print",
        // The two header appends are withheld for the same reason.
        "fn f() {} fn f() {} fn main",
        "fn f() {} fn f() {} fn main(",
        "fn print() {} fn main",
        "fn print() {} fn main(",
    ] {
        assert!(
            parse_err(source).repairs().is_empty(),
            "{source} should not record an append: {:?}",
            parse_err(source).repairs()
        );
    }

    // A clean set of declarations still records the append.
    let source = "fn f() {} fn main() { let v: Int = 1";
    let d = parse_err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "; }".to_string()
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert!(checks(&repaired), "{repaired}");

    // One parameter past the limit is E0205 before any body; the append
    // for a statement in `main` is withheld.
    let limit = MAX_FUNCTION_PARAMETERS as usize;
    let params = (0..=limit)
        .map(|i| format!("p{i}: Int"))
        .collect::<Vec<_>>()
        .join(", ");
    let source = format!("fn f({params}) {{}} fn main() {{ let v: Int = 1");
    assert!(
        parse_err(&source).repairs().is_empty(),
        "an over-limit parameter list should not record an append"
    );
}

// Applying a recorded append to a file that ends inside a line comment puts
// the text on a line of its own, as the action's contract in `diag.rs` says:
// writing it on the commented line would make it part of the comment instead
// of completing the program.
#[test]
fn append_repair_applies_after_a_trailing_comment() {
    let source = "fn zero() {} fn main() { zero( // note";
    let d = parse_err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "); }".to_string()
        }]
    );
    let crate::diag::RepairAction::Append { text } = &d.repairs()[0] else {
        panic!("a zero-parameter call records an append");
    };
    // On the same line the append is swallowed by the comment.
    assert!(!checks(&format!("{source}{text}")));
    // On its own line it completes the program.
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn zero() {} fn main() { zero( // note\n); }");
    assert!(checks(&repaired), "{repaired}");
}

// A long prefix-operator chain is parsed without consuming parser stack per
// operator, and a chain past the nesting bound is rejected before the tree
// becomes too deep to drop.
#[test]
fn long_unary_chain_is_bounded() {
    // A chain inside the bound still parses, and every operator keeps its
    // own location: the source reads `fn main() { let x = ...`.
    let depth = 100u32;
    let source = format!(
        "fn main() {{ let x = {}true; }}",
        "!".repeat(depth as usize)
    );
    let program = parse_ok(&source);
    let body = &program.functions[0].body;
    let mut expr = match &body.statements[0] {
        Stmt::Let { init, .. } => Some(init),
        other => panic!("unexpected statement: {other:?}"),
    };
    let mut columns = Vec::new();
    while let Some(current) = expr {
        match &current.kind {
            ExprKind::Unary { op, operand, .. } => {
                assert_eq!(*op, UnOp::Not);
                columns.push(current.location.column);
                expr = Some(operand);
            }
            ExprKind::Bool(value) => {
                assert!(*value);
                expr = None;
            }
            other => panic!("unexpected expression: {other:?}"),
        }
    }
    assert_eq!(columns.len(), depth as usize);
    assert_eq!(columns.first().copied(), Some(21));
    assert_eq!(columns.last().copied(), Some(21 + depth as u64 - 1));

    // A chain past the bound is rejected with E0204 rather than built.
    let over = MAX_NESTING_DEPTH as usize + 100;
    let source = format!("fn main() {{ let x = {}true; }}", "!".repeat(over));
    let d = parse_err(&source);
    assert_eq!(d.code, codes::E0204);
}

// Mixed prefix operators keep their source order: the last one is the
// innermost, and each expression is located at its own operator.
#[test]
fn mixed_unary_chain_keeps_order_and_locations() {
    let program = parse_ok("fn main() { let x = !-!true; }");
    let body = &program.functions[0].body;
    let init = match &body.statements[0] {
        Stmt::Let { init, .. } => init,
        other => panic!("unexpected statement: {other:?}"),
    };
    assert_eq!(init.location, Location::new(1, 21));
    let ExprKind::Unary {
        op: UnOp::Not,
        operand,
        ..
    } = &init.kind
    else {
        panic!("outermost operator should be `!`");
    };
    assert_eq!(operand.location, Location::new(1, 22));
    let ExprKind::Unary {
        op: UnOp::Neg,
        operand,
        ..
    } = &operand.kind
    else {
        panic!("second operator should be `-`");
    };
    assert_eq!(operand.location, Location::new(1, 23));
    let ExprKind::Unary {
        op: UnOp::Not,
        operand,
        ..
    } = &operand.kind
    else {
        panic!("innermost operator should be `!`");
    };
    assert!(matches!(operand.kind, ExprKind::Bool(true)));
}

#[test]
fn nested_function_is_rejected() {
    let d = parse_err("fn main() {\n    fn inner() {}\n}\n");
    assert_eq!(d.code, codes::E0203);
    assert_eq!(d.location, Location::new(2, 5));
    // Deep inside a nested block, too.
    let d = parse_err("fn main() {\n    if true {\n        fn inner() {}\n    }\n}\n");
    assert_eq!(d.code, codes::E0203);
    assert_eq!(d.location, Location::new(3, 9));
}

#[test]
fn semicolon_rules() {
    // `return`, `break`, and `continue` may omit `;` directly before `}`.
    assert!(parse(&lex("fn f() -> Int { return 1 }").unwrap()).is_ok());
    assert!(parse(&lex("fn f() -> Int { return 1; }").unwrap()).is_ok());
    assert!(parse(&lex("fn f() { loop { break } }").unwrap()).is_ok());
    assert!(parse(&lex("fn f() { loop { continue } }").unwrap()).is_ok());
    assert!(parse(&lex("fn f() { return }").unwrap()).is_ok());
    // `let` must keep its semicolon even before `}`.
    let d = parse_err("fn main() { let x = 1 }");
    assert_eq!(d.code, codes::E0201);
    // E0201 is reported at the unexpected token, which here is the `}`.
    assert_eq!(d.location, Location::new(1, 23));
    // `return` without `;` followed by another statement is an error.
    let d = parse_err("fn f() -> Int { return 1 let x = 2; }");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::new(1, 26));
    // Missing `;` after `break` in the middle of a block.
    let d = parse_err("fn f() { loop { break x = 1; } }");
    assert_eq!(d.code, codes::E0201);
    // Reported at the `x`, the token where the `;` was expected.
    assert_eq!(d.location, Location::new(1, 23));
}

#[test]
fn assignment_is_a_statement() {
    let program = parse_ok("fn main() { let mut x = 1; x = 2; }");
    let statements = &program.functions[0].body.statements;
    assert!(matches!(statements[0], Stmt::Let { mutable: true, .. }));
    assert!(matches!(&statements[1], Stmt::Assign { name, .. } if name == "x"));
    // Assignment is not an expression: `=` inside an expression is a
    // syntax error at the `=`.
    let d = parse_err("fn main() { let x = (y = 2); }");
    assert_eq!(d.code, codes::E0201);
    // Reported at the offending `=`, the token the grammar does not allow.
    assert_eq!(d.location, Location::new(1, 24));
    let d = parse_err("fn main() { let x = 1 = 2; }");
    assert_eq!(d.code, codes::E0201);
    // Also at the `=`, not at the `1` before it.
    assert_eq!(d.location, Location::new(1, 23));
    // `==` is not an assignment.
    assert!(parse(&lex("fn main() { let x = 1 == 2; }").unwrap()).is_ok());
}

#[test]
fn expression_statements() {
    assert!(parse(&lex("fn main() { f(); print(1); }").unwrap()).is_ok());
    let d = parse_err("fn main() { 1 + 2; }");
    assert_eq!(d.code, codes::E0202);
    // E0202 is reported at the first token of the expression.
    assert_eq!(d.location, Location::new(1, 13));
    let d = parse_err("fn main() { x; }");
    assert_eq!(d.code, codes::E0202);
    let d = parse_err("fn main() { (f()); }");
    assert_eq!(d.code, codes::E0202);
    assert_eq!(d.location, Location::new(1, 13));
    // A call without a semicolon is a tail expression, not a statement.
    let program = parse_ok("fn main() { f() }");
    assert!(program.functions[0].body.statements.is_empty());
    assert!(program.functions[0].body.tail.is_some());
}

#[test]
fn precedence_and_associativity() {
    assert_eq!(tail("fn f() -> Int { 1 + 2 * 3 }"), "(1 + (2 * 3))");
    assert_eq!(tail("fn f() -> Int { 1 * 2 + 3 }"), "((1 * 2) + 3)");
    assert_eq!(tail("fn f() -> Int { 1 - 2 - 3 }"), "((1 - 2) - 3)");
    assert_eq!(tail("fn f() -> Int { 8 / 4 / 2 }"), "((8 / 4) / 2)");
    assert_eq!(tail("fn f() -> Int { 1 + 2 % 3 }"), "(1 + (2 % 3))");
    assert_eq!(
        tail("fn f() -> Bool { 1 + 2 < 3 * 4 && true || false }"),
        // `show` parenthesises every binary expression, including the top.
        "((((1 + 2) < (3 * 4)) && true) || false)"
    );
    assert_eq!(
        tail("fn f() -> Bool { true || false && false }"),
        "(true || (false && false))"
    );
    assert_eq!(
        tail("fn f() -> Bool { 1 == 2 == false }"),
        "((1 == 2) == false)"
    );
    assert_eq!(tail("fn f() -> Int { -1 + 2 }"), "((-1) + 2)");
    assert_eq!(tail("fn f() -> Int { - - 1 }"), "(-(-1))");
    assert_eq!(
        tail("fn f() -> Bool { !true == false }"),
        "((!true) == false)"
    );
    assert_eq!(tail("fn f() -> Int { (1 + 2) * 3 }"), "((1 + 2) * 3)");
    assert_eq!(tail("fn f() -> Int { -1 * -2 }"), "((-1) * (-2))");
}

#[test]
fn call_syntax() {
    let program = parse_ok("fn f(a: Int, b: Bool) -> Int { a }\nfn main() { f(1, true); f(); }");
    let main = &program.functions[1];
    assert_eq!(main.name, "main");
    let Stmt::Expr { expr } = &main.body.statements[0] else {
        panic!("expected a call statement");
    };
    let ExprKind::Call { name, args, .. } = &expr.kind else {
        panic!("expected a call");
    };
    assert_eq!(name, "f");
    assert_eq!(args.len(), 2);
    assert_eq!(show(&args[0]), "1");
    assert_eq!(show(&args[1]), "true");
    // Trailing comma and missing comma are rejected.
    let d = parse_err("fn main() { f(1,); }");
    assert_eq!(d.code, codes::E0201);
    let d = parse_err("fn main() { f(1 2); }");
    assert_eq!(d.code, codes::E0201);
    // Reported at the stray `2`, where `,` or `)` was expected.
    assert_eq!(d.location, Location::new(1, 17));
    // `print` needs parentheses too.
    let d = parse_err("fn main() { print; }");
    assert_eq!(d.code, codes::E0201);
    // A missing closing parenthesis is reported at the offending token.
    let d = parse_err("fn main() { f(1; }");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::new(1, 16));
    // Calls may nest.
    assert_eq!(tail("fn f() -> Int { g(h(1), 2) }"), "g(h(1),2)");
}

#[test]
fn literals() {
    assert_eq!(tail("fn f() -> Int { 42 }"), "42");
    assert_eq!(tail("fn f() -> Bool { true }"), "true");
    assert_eq!(tail("fn f() -> Bool { false }"), "false");
    let program = parse_ok("fn main() { print(\"hi\", 1, true); }");
    let Stmt::Expr { expr } = &program.functions[0].body.statements[0] else {
        panic!("expected a print statement");
    };
    let ExprKind::Print { args, .. } = &expr.kind else {
        panic!("expected print");
    };
    assert_eq!(args.len(), 3);
    assert_eq!(show(&args[0]), "\"hi\"");
    // A string is not a value: it parses, and the type checker rejects it.
    assert!(parse(&lex("fn main() { let s = \"hi\"; }").unwrap()).is_ok());
    // `if` is a statement, never an expression.
    let d = parse_err("fn main() { let x = if true { 1 } else { 2 }; }");
    assert_eq!(d.code, codes::E0201);
    // Reported at the `if`, where an expression was expected.
    assert_eq!(d.location, Location::new(1, 21));
}

#[test]
fn tail_expressions() {
    let program = parse_ok("fn f() -> Int { let x = 1; x + 1 }");
    let body = &program.functions[0].body;
    assert_eq!(body.statements.len(), 1);
    assert_eq!(show(body.tail.as_ref().unwrap()), "(x + 1)");
    // A block may be empty, and a block may end in a statement only.
    let program = parse_ok("fn f() { }");
    assert!(program.functions[0].body.tail.is_none());
    let program = parse_ok("fn f() { let x = 1; }");
    assert!(program.functions[0].body.tail.is_none());
    // `print` may be the tail; a call may be the tail.
    let program = parse_ok("fn f() { print(1) }");
    assert!(matches!(
        program.functions[0].body.tail.as_ref().unwrap().kind,
        ExprKind::Print { .. }
    ));
    // An expression followed by a statement is a syntax error.
    let d = parse_err("fn f() -> Int { x + 1 let y = 2; y }");
    assert_eq!(d.code, codes::E0201);
    // A bare block used as a statement is kept as a nested block.
    let program = parse_ok("fn main() { { let x = 1; } }");
    assert!(matches!(
        &program.functions[0].body.statements[0],
        Stmt::Block(_)
    ));
}

#[test]
fn function_and_parameter_syntax() {
    let program = parse_ok(
        "fn a() {}\nfn b(x: Int, y: Bool) -> Bool { y }\nfn c() -> Int { 1 }\nfn main() { a(); b(1, true); }",
    );
    assert_eq!(program.functions.len(), 4);
    assert_eq!(program.functions[1].params.len(), 2);
    assert_eq!(program.functions[1].return_type, Some(Type::Bool));
    assert_eq!(program.functions[2].return_type, Some(Type::Int));
    assert_eq!(program.functions[0].return_type, None);
    let d = parse_err("fn f(a Int) {}");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::new(1, 8));
    let d = parse_err("fn f() -> { }");
    assert_eq!(d.code, codes::E0201);
    let d = parse_err("fn f() -> Int");
    assert_eq!(d.code, codes::E0201);
    let d = parse_err("let x = 1;");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::new(1, 1));
    // `else if` chains keep their order and the final `else`.
    let program = parse_ok("fn main() { if a { } else if b { } else if c { } else { } }");
    let Stmt::If {
        branches,
        else_block,
    } = &program.functions[0].body.statements[0]
    else {
        panic!("expected an if statement");
    };
    assert_eq!(branches.len(), 3);
    assert!(else_block.is_some());
    let program = parse_ok("fn main() { if a { } else if b { } }");
    let Stmt::If {
        branches,
        else_block,
    } = &program.functions[0].body.statements[0]
    else {
        panic!("expected an if statement");
    };
    assert_eq!(branches.len(), 2);
    assert!(else_block.is_none());
}

// REQ-072: E0202 help names an edit that parses and checks. A string
// literal statement is told to move into print(...); a parenthesised
// call (of print or a function) to drop its parentheses; every other
// expression to bind it with let, print it, or remove the statement.
// Each suggested program parses, and the nesting of parentheses does not
// change which shape is recognized.
#[test]
fn expression_statement_help_suggests_a_call_form() {
    let d = parse_err("fn main() { \"a\"; }");
    assert_eq!(d.code, codes::E0202);
    assert!(d.help.contains("print(...)"), "{}", d.help);
    assert!(parse(&lex("fn main() { print(\"a\"); }").unwrap()).is_ok());

    // A parenthesised string is still a string statement: the parens are
    // transparent to the shape.
    let d = parse_err("fn main() { (\"a\"); }");
    assert_eq!(d.code, codes::E0202);
    assert!(d.help.contains("print(...)"), "{}", d.help);
    assert!(parse(&lex("fn main() { print(\"a\"); }").unwrap()).is_ok());

    let d = parse_err("fn main() { (print(1)); }");
    assert_eq!(d.code, codes::E0202);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(parse(&lex("fn main() { print(1); }").unwrap()).is_ok());

    // Doubly parenthesised print and a parenthesised user call also parse
    // once the parentheses are removed.
    let d = parse_err("fn main() { ((print(1))); }");
    assert_eq!(d.code, codes::E0202);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(parse(&lex("fn main() { print(1); }").unwrap()).is_ok());

    let d = parse_err("fn main() { (f()); }");
    assert_eq!(d.code, codes::E0202);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(parse(&lex("fn main() { f(); }").unwrap()).is_ok());

    // Other expressions do not get the tail suggestion (a value tail of
    // main would be E1101): the help names let or print, both of which
    // parse as statements.
    let d = parse_err("fn main() { 1 + 2; }");
    assert_eq!(d.code, codes::E0202);
    assert!(d.help.contains("let"), "{}", d.help);
    assert!(d.help.contains("print(...)"), "{}", d.help);
    assert!(!d.help.contains("tail expression"), "{}", d.help);
    assert!(parse(&lex("fn main() { let x = 1 + 2; }").unwrap()).is_ok());
    assert!(parse(&lex("fn main() { print(1 + 2); }").unwrap()).is_ok());
    // The reason no longer claims other expressions have no effect.
    assert!(!d.reason.contains("no effect"), "{}", d.reason);
}

// E0201 help is actionable at the reported token. At
// the end of the file there is nothing to remove, so the help asks only
// for the missing text; a missing `)` keeps the call statement.
#[test]
fn unexpected_token_help_is_actionable() {
    let d = parse_err(
        "fn main() {
print(1);
",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(d.message.contains("end of file"), "{}", d.message);
    assert!(!d.help.contains("remove"), "{}", d.help);
    assert!(d.help.contains("end of the file"), "{}", d.help);
    let fixed = "fn main() {
print(1);
}
";
    assert!(parse(&lex(fixed).unwrap()).is_ok());

    let d = parse_err(
        "fn main() {
print(1;
}
",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("add `)` to close the argument list"),
        "{}",
        d.help
    );
    let fixed = "fn main() {
print(1);
}
";
    assert!(parse(&lex(fixed).unwrap()).is_ok());

    // A real unexpected token keeps the write-or-remove help.
    let d = parse_err("fn main() { let x = ; }");
    assert_eq!(d.code, codes::E0201);
    assert!(d.help.contains("or remove"), "{}", d.help);
    assert!(parse(&lex("fn main() { let x = 1; }").unwrap()).is_ok());
}

// ,: at end of file the help for a missing piece
// names the still-open blocks, function parameter lists, or parentheses
// as well, so a fix for the reported token does not leave the file
// rejected for a missing closer.
#[test]
fn end_of_file_help_names_remaining_closers() {
    // A `let` whose initializer is complete but whose `;` and `}` are both
    // missing.
    let d = parse_err("fn main() { let x = 1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `;` after the `let` initializer at the end of the file"),
        "{}",
        d.help
    );
    assert!(d.help.contains("`}`"), "{}", d.help);
    assert!(parse(&lex("fn main() { let x = 1; }").unwrap()).is_ok());
    // A call whose argument list and block are both unclosed.
    let d = parse_err("fn main() { print(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("add `)` to close the argument list at the end of the file"),
        "{}",
        d.help
    );
    assert!(d.help.contains("`}`"), "{}", d.help);
    assert!(parse(&lex("fn main() { print(1); }").unwrap()).is_ok());
    // A function parameter list cut off at end of file still owes its
    // closing parenthesis, so the help for the missing `:` names it too.
    let d = parse_err("fn f(x");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `:` after the parameter name at the end of the file"),
        "{}",
        d.help
    );
    assert!(d.help.contains("`)`"), "{}", d.help);
    let fixed = "fn f(x: Int) { }
fn main() { }";
    assert!(
        parse(&lex(fixed).unwrap()).is_ok(),
        "the fixed source parses"
    );
    // A missing `)` after a complete parameter list names the parameter
    // list's own closer without repeating it as a remaining closer.
    let d = parse_err("fn f(x: Int");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `)` after the parameter list at the end of the file"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("remaining open"), "{}", d.help);
    assert!(
        parse(
            &lex("fn f(x: Int) { }
fn main() { }")
            .unwrap()
        )
        .is_ok()
    );
    // A missing `}` alone has nothing else to close.
    let d = parse_err(
        "fn main() {
print(1);
",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `}` to close the block at the end of the file."),
        "{}",
        d.help
    );
    assert!(!d.help.contains("remaining open"), "{}", d.help);
    // every open closer is counted, and only the innermost
    // one the message names is dropped. `print((1` owes two `)`, the
    // statement's `;` and a `}`, and the help lists the other `)`,
    // the `;` and the `}`.
    let d = parse_err("fn main() { print((1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("at the end of the file") && d.help.contains("with `)`, `;` and `}`"),
        "{}",
        d.help
    );
    assert!(
        parse(&lex("fn main() { print((1)); }").unwrap()).is_ok(),
        "adding the closers to the source parses"
    );
    // Three nested groups: one named by the error, two more owed
    // before the statement's `;` and the block's `}`.
    let d = parse_err("fn main() { print(((1");
    assert_eq!(d.code, codes::E0201);
    assert!(d.help.contains("with `)`, `)`, `;` and `}`"), "{}", d.help);
    assert!(parse(&lex("fn main() { print(((1))); }").unwrap()).is_ok());
    // Two open blocks owe two `}` even though the earlier block's body is
    // only a missing semicolon: only the innermost `}` is named by the
    // missing-semicolon report, so the other `}` stays owed.
    let d = parse_err("fn main() { { let x = 1");
    assert_eq!(d.code, codes::E0201);
    assert!(d.help.contains("with `}` and `}`"), "{}", d.help);
    assert!(parse(&lex("fn main() { { let x = 1; } }").unwrap()).is_ok());
    // Two blocks with no inner statement: one `}` is named, the other is
    // owed.
    let d = parse_err("fn main() { {");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `}` to close the block at the end of the file")
            && d.help.contains("with `}`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() { { } }").unwrap()).is_ok());
    // an end-of-file error offers a completion that
    // carries every closer the completion itself opens, keeps the
    // alternative branches, and names the right edit for a `let` without
    // an initializer, a bad return type, and a bare `return` at EOF.
    let d = parse_err("fn main() { print(1)");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("with `}`"),
        "a `;` after the call still owes the block: {}",
        d.help
    );
    assert!(parse(&lex("fn main() { print(1); }").unwrap()).is_ok());
    let d = parse_err("fn main() { { print(1)");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("with `}` and `}`"),
        "two open blocks both stay owed: {}",
        d.help
    );
    let d = parse_err("fn main() { let n = (1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("with `;` and `}`"),
        "the let's `;` comes before the block's `}}`: {}",
        d.help
    );
    assert!(parse(&lex("fn main() { let n = (1); }").unwrap()).is_ok());
    let d = parse_err("fn main() { if true");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("write `{` to start a block") && d.help.contains("with `}` and `}`"),
        "the new block's `}}` and the function's `}}` are both owed: {}",
        d.help
    );
    assert!(parse(&lex("fn main() { if true { } }").unwrap()).is_ok());
    let d = parse_err("fn main(");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("then `{}` for the body") && d.help.contains("`main` takes no parameters"),
        "main's empty parameter list is named: {}",
        d.help
    );
    assert!(parse(&lex("fn main() { }").unwrap()).is_ok());
    let d = parse_err("fn main() { return");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `;` after `return` for a bare return")
            && d.help.contains("with `}`"),
        "a bare return is offered: {}",
        d.help
    );
    assert!(parse(&lex("fn main() { return; }").unwrap()).is_ok());
    let d = parse_err("fn main() { let x: Int; }");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("and an initializer"),
        "the let must keep an initializer: {}",
        d.help
    );
    assert!(parse(&lex("fn main() { let x: Int = 0; }").unwrap()).is_ok());
    let d = parse_err("fn main() -> () { }");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("remove the whole `->` return type"),
        "the return type edit is named: {}",
        d.help
    );
    assert!(parse(&lex("fn main() { }").unwrap()).is_ok());
    // an assignment whose value expression ends the
    // file owes the statement's `;` after the value's own closers and
    // before the enclosing `}`.
    let d = parse_err("fn main() { let mut x = 0; x = (1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("with `;` and `}"),
        "the assignment's `;` comes before the block's `}}`: {}",
        d.help
    );
    assert!(
        parse(&lex("fn main() { let mut x = 0; x = (1); }").unwrap()).is_ok(),
        "adding the closers to the source parses"
    );
    let d = parse_err("fn main() { let mut x = 0; x = ((1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("with `)`, `;` and `}"),
        "two groups then `;` then `}}`: {}",
        d.help
    );
    assert!(parse(&lex("fn main() { let mut x = 0; x = ((1)); }").unwrap()).is_ok());
    // the assignment's value takes the visible target's
    // type, so a mismatched group names that replacement instead of closing
    // into a type error.
    let d = parse_err("fn main() { let mut x = 0; x = (true");
    assert!(
        d.help.contains(
            "replace the value inside the parentheses with an expression of type `Int` (such as `0`)"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let mut x = 0; x = (0); }"));
    let d = parse_err("fn main() { let mut b = false; b = (1");
    assert!(
        d.help.contains(
            "replace the value inside the parentheses with an expression of type `Bool` (such as `true`)"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let mut b = false; b = (true); }"));
    // A complete value reaches the explicit semicolon check: the `;` is
    // named once, not repeated as still owed.
    let d = parse_err("fn main() { let mut x = 0; x = 1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `;` after the assignment at the end of the file")
            && d.help.contains("with `}`")
            && !d.help.contains("with `;`"),
        "a complete value names the `;` once and only the block stays owed: {}",
        d.help
    );
    assert!(parse(&lex("fn main() { let mut x = 0; x = 1; }").unwrap()).is_ok());
}

// a `let` cut off at end of file owes more than
// `=`: the initializer, its `;` and every still-open `}`. Naming only
// `=` leads the reader to another E0201 for the missing brace.
#[test]
fn end_of_file_let_help_names_every_owed_closer() {
    let d = parse_err("fn main() { let x");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "write `=` and an initializer, then `;` for this `let` at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(d.help.contains("with `}`"), "{}", d.help);
    assert_eq!(
        d.help.matches("at the end of the file").count(),
        1,
        "the phrase is not duplicated: {}",
        d.help
    );
    let fixed = "fn main() { let x = 0; }";
    assert!(
        parse(&lex(fixed).unwrap()).is_ok(),
        "the named completion parses"
    );

    // Two open blocks: both closing braces are named, innermost first.
    let d = parse_err("fn main() { { let x: Int");
    assert_eq!(d.code, codes::E0201);
    assert!(d.help.contains("with `}` and `}`"), "{}", d.help);
    let fixed = "fn main() { { let x: Int = 0; } }";
    assert!(
        parse(&lex(fixed).unwrap()).is_ok(),
        "the two-block completion parses"
    );

    // A real token after the name keeps the ordinary remove-or-write help.
    let d = parse_err("fn main() { let x: Int; }");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("write `=` and an initializer here") && d.help.contains("or remove"),
        "{}",
        d.help
    );
}

// a `main` parameter list cut off at end of file is
// rejected by the grammar and, once completed, by the entry-point rule.
// The help must name the removal, not only the closers, so following it
// leaves a program the checker accepts.
#[test]
fn main_parameter_list_at_eof_names_the_removal() {
    // Each prefix reports the end-of-file position and keeps the
    // removal advice.
    for (source, column, message) in [
        ("fn main(x", 10, "expected `:` after the parameter name"),
        ("fn main(x:", 11, "expected a type, `Int` or `Bool`"),
        (
            "fn main(x: Int",
            15,
            "expected `)` after the parameter list",
        ),
        ("fn main(x: Int,", 16, "expected a parameter name"),
    ] {
        let d = parse_err(source);
        assert_eq!(d.code, codes::E0201);
        assert_eq!(d.location, Location::new(1, column), "{source}");
        assert!(
            d.message.starts_with(message),
            "{source}: {} ({})",
            d.message,
            message
        );
        assert!(
            d.help
                .contains("remove the parameter list at the end of the file")
                && d.help.contains("`main` takes no parameters"),
            "{source}: {}",
            d.help
        );
        assert!(
            !d.help.contains("write `:`") && !d.help.contains("write `)`"),
            "{source}: the help does not ask for parameters to be completed: {}",
            d.help
        );
    }
    // The named edit is accepted by the parser and by the checker.
    let tokens = lex("fn main() { }").expect("the fixed source lexes");
    let program = parse(&tokens).expect("the fixed source parses");
    assert!(
        crate::sema::check(&program).is_ok(),
        "the named edit checks"
    );

    // The empty parameter list keeps its own help: adding `)` is the
    // whole edit there, and it checks too.
    let d = parse_err("fn main(");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `)` to close the parameter list at the end of the file")
            && !d.help.contains("remove the parameter list"),
        "{}",
        d.help
    );
    let tokens = lex("fn main() { }").expect("the fixed source lexes");
    let program = parse(&tokens).expect("the fixed source parses");
    assert!(crate::sema::check(&program).is_ok());
}

// A public caller can pass a slice that does not end with an end-of-file
// token, or that has one in the middle. Each malformed stream is rejected
// with a diagnostic at the start of the file instead of panicking while
// reading the current token or silently ending the program early.
#[test]
fn empty_token_stream_is_rejected_without_panicking() {
    let help = "whose only end-of-file token is its last token";
    let d = parse(&[]).expect_err("an empty token stream is not a program");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::start());
    assert!(d.help.contains(help), "{}", d.help);
    // Missing the terminal EOF: `fn main() { }` without its last token.
    let mut tokens = lex("fn main() { }").expect("the source lexes");
    tokens.pop();
    let d = parse(&tokens).expect_err("a stream without EOF is not a program");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::start());
    assert!(d.help.contains(help), "{}", d.help);
    // An EOF before the last token would end the program early, even
    // though the final token is still an EOF.
    let mut tokens = lex("fn main() { }").expect("the source lexes");
    let location = tokens[0].location;
    let span = tokens[0].span;
    tokens.insert(
        1,
        Token {
            kind: TokenKind::Eof,
            location,
            span,
        },
    );
    let d = parse(&tokens).expect_err("an early EOF is not a program");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::start());
    assert!(d.help.contains(help), "{}", d.help);
    // The control: a real empty program still parses.
    let tokens = lex("").expect("the empty source lexes");
    assert!(parse(&tokens).is_ok());
}

// an end-of-file prefix that cannot be completed into a
// legal program by appending text names the removal, and a tail or
// return at end of file names the completion that passes the checker.
#[test]
fn end_of_file_main_signature_and_tail_help_are_legal() {
    // A closed `main` parameter list cannot be completed by appending a
    // body: the removal of the list is named.
    let d = parse_err("fn main(x: Int)");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("remove the parameter list") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() { }").unwrap()).is_ok());
    // A `main` return type is removed too.
    let d = parse_err("fn main() -> Int");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("remove the `->` return type") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() { }").unwrap()).is_ok());
    // A value tail in `main` cannot be completed with `}` alone.
    let d = parse_err("fn main() { 1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("`main` has no return type")
            && !d.help.contains("write `;` after the statement"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() { print(1); }").unwrap()).is_ok());
    // A bare `return;` in a function that declares a return type leaves
    // E1107, so the help names a value instead.
    let d = parse_err("fn f() -> Int { return");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write a value followed by `;` after `return`")
            && !d.help.contains("for a bare return"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn f() -> Int { return 0; }\nfn main() { }").unwrap()).is_ok());
    // The controls: a bare `return` in a unit function and a value tail
    // in a value-returning function keep their own advice.
    let d = parse_err("fn main() { return");
    assert!(
        d.help
            .contains("write `;` after `return` for a bare return"),
        "{}",
        d.help
    );
    let d = parse_err("fn f() -> Int { 1");
    assert!(
        d.help.contains("use the value as the function's tail"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn f() -> Int { 1 }").unwrap()).is_ok());
    // a mismatched literal names the replacement, a
    // grouped print or unit call is classified through parentheses, and
    // a call tail says closing is conditional on the declared type.
    let d = parse_err("fn main() {} fn f() -> Int { true");
    assert!(
        d.help
            .contains("replace the value with an expression of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { 0 }"));
    let d = parse_err("fn main() {} fn g() {} fn f() -> Int { g()");
    assert!(
        d.help
            .contains("use the call's value as the function's tail only if it has type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn g() {} fn f() -> Int { g(); 0 }"));
    assert!(checks(
        "fn main() {} fn g() -> Int { 1 } fn f() -> Int { g() }"
    ));
    // a grouped unit expression is a valid unit tail,
    // so terminating it as a statement means removing the parentheses
    // first. Each named completion parses and checks.
    let d = parse_err("fn main() { (print(1))");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("remove the parentheses around the `print(...)`")
            && d.help.contains("write `;` after the `print(...)`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1); }"));
    assert!(checks("fn main() { (print(1)) }"));
    let d = parse_err("fn g() {} fn main() { (g())");
    assert!(
        d.help.contains("remove the parentheses around the call")
            && d.help.contains("write `;` after the call"),
        "{}",
        d.help
    );
    assert!(checks("fn g() {} fn main() { g(); }"));
    assert!(checks("fn g() {} fn main() { (g()) }"));
    let d = parse_err("fn g() -> Int { 1 } fn main() { (g())");
    assert!(
        d.help.contains("remove the parentheses around the call"),
        "{}",
        d.help
    );
    assert!(checks("fn g() -> Int { 1 } fn main() { g(); }"));
    let d = parse_err("fn main() {} fn f() -> Int { (print(1))");
    assert!(
        d.help
            .contains("remove the parentheses around the `print(...)`")
            && d.help.contains("add a tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { print(1); 0 }"));
    let d = parse_err("fn main() {} fn g() {} fn f() -> Int { (g())");
    assert!(
        d.help.contains("remove the parentheses around the call")
            && d.help.contains("only if it has type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn g() {} fn f() -> Int { g(); 0 }"));
    assert!(checks(
        "fn main() {} fn g() -> Int { 1 } fn f() -> Int { (g()) }"
    ));
    let d = parse_err("fn main() {} fn f() -> Int { (1");
    assert!(
        d.help
            .contains("write `)` to close the parenthesised expression")
            && d.help.contains("with `}`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { (1) }"));
    let d = parse_err("fn main() {} fn f() -> Int { 1 + (2");
    assert!(
        d.help.contains("with `}`") && !d.help.contains("tail value"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { 1 + (2) }"));
    // a statement cut off at end of file in a
    // value-returning function still names the tail value before the
    // function body's own closing brace, and the completion checks.
    let d = parse_err("fn main() {} fn f() -> Int { let x = 1");
    assert!(
        d.help.contains("write `;` after the `let` initializer at the end of the file")
            && d.help
                .contains("write a tail value of type `Int` (such as `0`) and close the function body with `}`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { let x = 1; 0 }"));
    let d = parse_err("fn main() {} fn f() -> Int { let x = (1");
    assert!(
        d.help.contains("with `;`")
            && d.help
                .contains("write a tail value of type `Int` (such as `0`) and close the function body with `}`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { let x = (1); 0 }"));
    let d = parse_err("fn main() {} fn f() -> Int { { let x = 1");
    assert!(
        d.help.contains("with `}`")
            && d.help
                .contains("write a tail value of type `Int` (such as `0`) and close the function body with `}`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { { let x = 1; } 0 }"));
    let d = parse_err("fn main() {} fn f() -> Int { let x = ");
    assert!(
        d.help.contains("with `;`") && d.help.contains("write a tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { let x = 0; 0 }"));
    let d = parse_err("fn main() {} fn f() -> Int { print(1");
    assert!(
        d.help.contains("with `;`")
            && d.help
                .contains("write a tail value of type `Int` (such as `0`) and close the function body with `}`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { print(1); 0 }"));
    let d = parse_err("fn main() {} fn g() -> Int { 1 } fn f() -> Int { g(1");
    assert!(
        d.help.contains("with `;`") && d.help.contains("write a tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn main() {} fn g(a: Int) -> Int { a } fn f() -> Int { g(1); 0 }"
    ));
    // A nested block that still owes a block after a condition names
    // `{ }`, the inner closers and the tail value.
    let d = parse_err("fn main() {} fn f() -> Int { if true");
    assert!(
        d.help.contains("write `{ }` for the block")
            && d.help
                .contains("write a tail value of type `Int` (such as `0`) and close the function body with `}`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { if true { } 0 }"));
    let d = parse_err("fn main() {} fn f() -> Int { { if true");
    assert!(
        d.help.contains("write `{ }` for the block")
            && d.help.contains("close the inner block with `}`")
            && d.help.contains("write a tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { { if true { } } 0 }"));
    let d = parse_err("fn main() {} fn f() -> Int { if (true");
    assert!(
        d.help
            .contains("write `{ }` for the block after the condition")
            && d.help.contains("write a tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { if (true) { } 0 }"));
    let d = parse_err("fn main() { if (true");
    assert!(
        d.help
            .contains("write `{ }` for the block after the condition")
            && d.help
                .contains("close the remaining open blocks or parentheses with `}`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if (true) { } }"));
    // A `return` expression supplies the function's value itself, so its
    // completion closes the body without adding a tail value.
    let d = parse_err("fn main() {} fn f() -> Int { return");
    assert!(
        d.help
            .contains("write a value followed by `;` after `return`")
            && !d.help.contains("tail value"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { return 0; }"));
    let d = parse_err("fn main() {} fn g() -> Int { 1 } fn f() -> Int { return g(1");
    assert!(
        d.help.contains("with `}`") && !d.help.contains("tail value"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn main() {} fn g(a: Int) -> Int { a } fn f() -> Int { return g(1) }"
    ));
    let d = parse_err("fn main() {} fn f() -> Int { return 1");
    assert!(
        d.help.contains("write `;` at the end of the file") && !d.help.contains("tail value"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { return 1; }"));
    // A parameter list and body still owed at end of file.
    let d = parse_err("fn f(x");
    assert!(d.help.contains("write `{ }` for the body"), "{}", d.help);
    assert!(checks("fn f(x: Int) { }\nfn main() { }"));
    let d = parse_err("fn f(x: Int");
    assert!(d.help.contains("write `{ }` for the body"), "{}", d.help);
    // The illegal `main` signature is named on every end-of-file path,
    // not only in the open body and completed tail cases.
    for source in [
        "fn main(x: Int) { x = 1",
        "fn main(x: Int) { return",
        "fn main(x: Int) { let x",
        "fn main(x: Int) { print(1",
        "fn main(x: Int) { if (true",
    ] {
        let d = parse_err(source);
        assert!(
            d.help.contains("remove the parameter list")
                && d.help.contains("write `fn main() { }`"),
            "{source}: {}",
            d.help
        );
        assert!(checks("fn main() { }"), "{source}");
    }
    let d = parse_err("fn main() -> Int { let x = 1");
    assert!(
        d.help.contains("remove the `->` return type") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    // The controls: the grouped-value forms in main and a unit function.
    let d = parse_err("fn main() { (1)");
    assert!(
        d.help.contains("remove the parentheses")
            && d.help.contains("write `print(...);` for the value"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1); }"));
    let d = parse_err("fn main() {} fn f() { (1)");
    assert!(
        d.help.contains("remove the parentheses")
            && d.help.contains("this function returns no value"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() { }"));
    // three nested blocks, a missing body block and an
    // illegal main signature in a nested block.
    let d = parse_err("fn main() { { { 1");
    assert!(
        d.help
            .contains("close the inner blocks and the function body with `}`, `}` and `}`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() { { { let _x = 1; } } }").unwrap()).is_ok());
    let d = parse_err("fn main() {} fn f() -> Int { { { 1");
    assert!(
        d.help.contains("close 2 inner blocks with `}` and `}`")
            && d.help.contains("tail value of type `Int`")
            && d.help.contains("close the function body with `}`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() {} fn f() -> Int { { { let _x = 1; } } 0 }").unwrap()).is_ok());
    let d = parse_err("fn main() {} fn f() -> Int { {");
    assert!(
        d.help.contains("close the inner block with `}`")
            && d.help.contains("tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() {} fn f() -> Int { { } 0 }").unwrap()).is_ok());
    let d = parse_err("fn main() {} fn f() -> Int");
    assert!(
        d.help.contains("write `{ 0 }`") && d.help.contains("tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() {} fn f() -> Int { 0 }").unwrap()).is_ok());
    let d = parse_err("fn main(x: Int) { {");
    assert!(
        d.help.contains("remove the parameter list") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    let d = parse_err("fn main(x: Int) { let y = 1");
    assert!(
        d.help.contains("remove the parameter list") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    // a value tail in a `main` body names printing the
    // value and does not repeat the block's own `}`.
    let d = parse_err("fn main() { 1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("write `print(...);` for the value")
            && d.help.contains("close the block with `}`")
            && !d.help.contains("remaining open"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() { print(1); }").unwrap()).is_ok());
    // a `print` or call tail in `main` only needs its
    // semicolon, and a value in a value-returning function names its
    // declared type.
    let d = parse_err("fn main() { print(1)");
    assert!(
        d.help.contains("write `;` after the `print(...)`")
            && d.help.contains("close the block with `}`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() { print(1); }").unwrap()).is_ok());
    let d = parse_err("fn g() {} fn main() { g()");
    assert!(
        d.help.contains("write `;` after the call") && d.help.contains("close the block with `}`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn g() {} fn main() { g(); }\n").unwrap()).is_ok());
    let d = parse_err("fn main() {} fn f() -> Int { true");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("replace the value with an expression of type `Int`")
            && d.help.contains("close the block with `}`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() {} fn f() -> Int { 0 }").unwrap()).is_ok());
    // A nested block tail in a value-returning function: the tail value
    // goes between the two closers; a nested block in `main` closes with
    // two braces and discards its value.
    let d = parse_err("fn main() {} fn f() -> Int { { 1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("close the inner block with `}`")
            && d.help.contains("tail value of type `Int`")
            && d.help.contains("close the function body with `}`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() {} fn f() -> Int { { let _x = 1; } 0 }").unwrap()).is_ok());
    let d = parse_err("fn main() { { 1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("close the inner block and the function body with `}` and `}`")
            && !d.help.contains("remaining open"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() { { let _x = 1; } }").unwrap()).is_ok());
    // A `main` that declared a parameter and opened its body still names
    // the removal at end of file, as does one with a return type or a
    // parameter followed by a value.
    let d = parse_err("fn main(x: Int) {");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("remove the parameter list") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    let d = parse_err("fn main() -> Int {");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("remove the `->` return type") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    let d = parse_err("fn main(x: Int) { 1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("remove the illegal parts of the `main` signature")
            && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    // A value-returning function body with no tail names the tail value
    // and the closer.
    let d = parse_err("fn main() {} fn f() -> Int {");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("write a tail value of type `Int`")
            && d.help.contains("close the block with `}`"),
        "{}",
        d.help
    );
    assert!(parse(&lex("fn main() {} fn f() -> Int { 0 }").unwrap()).is_ok());
    // `fn main() ->` at end of file names the removal, not a type.
    let d = parse_err("fn main() ->");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("remove the `->` return type") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
}

// end-of-file help tracks the expression
// form, the enclosing position/branch, and the tokens the completion opens.
#[test]
fn end_of_file_expression_position_and_condition_help_are_legal() {
    // a statement candidate turned into a binary tail is not a
    // statement; a grouped value in main/unit/value functions names the
    // print or typed replacement; a nested block value is discarded.
    let d = parse_err("fn one() -> Int { 1 }\nfn main() {} fn f() -> Int { one() + (2");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `)` to close the parenthesised expression and close the block with `}` to use the value as the function's tail")
            && !d.help.contains("tail value of type `Int` (such as `0`) and close"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn one() -> Int { 1 }\nfn main() {} fn f() -> Int { one() + (2) }"
    ));
    let d = parse_err("fn main() {} fn f() -> Int { { (1");
    assert!(
        d.help.contains(
            "write `)` to close the parenthesised expression, then close the inner block with `}`"
        ) && d.help.contains("tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { { (1) } 0 }"));
    let d = parse_err("fn main() { (1");
    assert!(
        d.help
            .contains("replace the unfinished parenthesised expression with `print(...);`")
            && d.help.contains("`main` has no return type"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1); }"));
    let d = parse_err("fn main() {} fn f() -> Int { (true");
    assert!(
        d.help
            .contains("replace the value inside the parentheses with an expression of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { (0) }"));
    let d = parse_err("fn main() { { \"s\"");
    assert!(
        d.help
            .contains("print the text with `print(\"...\");` inside the nested block"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { { print(\"s\"); } }"));

    // a return in a branch still owes the function tail; `main`,
    // unit and mismatched returns are called out; conditions and
    // annotated initializers name their type; a no-argument callee names
    // removing the argument.
    let d = parse_err("fn main() {} fn f(c: Bool) -> Int { if c { return 1");
    assert!(
        d.help.contains("tail value of type `Int` (such as `0`)")
            && d.help.contains("close the inner open block with `}`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn main() {} fn f(c: Bool) -> Int { if c { return 1; } 0 }"
    ));
    let d = parse_err("fn main() { return 1");
    assert!(
        d.help.contains("remove the value and write `return;`") && !d.help.contains("write `;`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { return; }"));
    let d = parse_err("fn main() {} fn f() -> Int { return true");
    assert!(
        d.help
            .contains("replace the returned value with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { return 0; }"));
    let d = parse_err("fn main() { if 1");
    assert!(
        d.help
            .contains("replace the condition with a `Bool` comparison such as `0 < 1`")
            && d.help
                .contains("write `{ }` for the block after the condition"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if 0 < 1 { } }"));
    let d = parse_err("fn main() { let x: Bool = 1");
    assert!(
        d.help
            .contains("replace the initializer with a value of type `Bool` (such as `false`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let x: Bool = false; }"));
    let d = parse_err("fn main() {} fn g() -> Int { 1 } fn f() -> Int { g(1");
    assert!(d.help.contains("remove the extra argument"), "{}", d.help);
    assert!(checks(
        "fn main() {} fn g() -> Int { 1 } fn f() -> Int { g(); 0 }"
    ));

    // early EOF completions open the missing constructs.
    let d = parse_err("fn main");
    assert!(
        d.help.contains("write `() { }` after the function name"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { }"));
    let d = parse_err("fn main() {} fn f(x");
    assert!(
        d.help.contains(
            "write `:` after the parameter name at the end of the file with a type such as `Int`"
        ) && d.help.contains("write `{ }` for the body"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f(x: Int) { }"));
    let d = parse_err("fn main() {} fn f() ->");
    assert!(
        d.help.contains("`Int { 0 }` or `Bool { true }`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { 0 }"));
    let d = parse_err("fn main() { print");
    assert!(d.help.contains("write `()` after `print`"), "{}", d.help);
    assert!(checks("fn main() { print(); }"));
    let d = parse_err("fn main() { let");
    assert!(
        d.help
            .contains("write a variable name, `=`, an initializer and `;`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let x = 0; }"));
    let d = parse_err("fn main() { let x:");
    assert!(
        d.help.contains("write a type, `=`, an initializer and `;`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let x: Int = 0; }"));
}

// an unfinished group counts every open
// parenthesis and reads the enclosing operator; a conditional return
// counts its inner braces once; conditions and declarations in value
// functions name the tail; argument, parameter and call completions
// stay legal. Each named completion is checked against a program that
// keeps the declarations it depends on.
#[test]
fn end_of_file_group_and_argument_help_are_legal() {
    let d = parse_err("fn main() {} fn f() -> Int { ((1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write `))` to close the 2 parenthesised expressions"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { ((1)) }"));
    let d = parse_err("fn main() {} fn f() -> Int { { ((1");
    assert!(
        d.help.contains("write `))`")
            && d.help.contains("close the inner block with `}`")
            && d.help.contains("tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { { ((1)) } 0 }"));
    let d = parse_err("fn main() {} fn f() -> Bool { 1 < (2");
    assert!(
        d.help
            .contains("write `)` to close the parenthesised expression")
            && !d.help.contains("replace the value inside the parentheses"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Bool { 1 < (2) }"));
    let d = parse_err("fn main() {} fn f() -> Bool { 1 + (2");
    assert!(
        d.help
            .contains("replace the expression with a value of type `Bool`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Bool { true }"));
    let d = parse_err("fn main() {} fn f() -> Int { (print(1)");
    assert!(
        d.help
            .contains("replace the unfinished parenthesised expression with `print(...);`, then write a tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { print(1); 0 }"));
    let d = parse_err("fn main() {} fn f() -> Int { { \"s\"");
    assert!(
        d.help
            .contains("print the text with `print(\"...\");` inside the nested block"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { { print(\"s\"); } 0 }"));
    let d = parse_err("fn main() { { (\"s\"");
    assert!(
        d.help
            .contains("replace the unfinished parenthesised expression with `print(\"...\");`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { { print(\"s\"); } }"));
    let d = parse_err("fn main() {} fn f() -> Int { return (true)");
    assert!(
        d.help
            .contains("replace the returned value with a value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { return 0; }"));
    let d = parse_err("fn main() { while (1");
    assert!(
        d.help
            .contains("replace the condition with a `Bool` comparison such as `0 < 1`")
            && d.help.contains("write `{ }` for the block"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { while 0 < 1 { } }"));
    let d = parse_err("fn main() { if true {} else if 1");
    assert!(
        d.help
            .contains("replace the condition with a `Bool` comparison such as `0 < 1`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if true {} else if 0 < 1 { } }"));
    let d = parse_err("fn main() { if ((1))");
    assert!(
        d.help
            .contains("replace the condition with a `Bool` comparison such as `0 < 1`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if 0 < 1 { } }"));
    let d = parse_err("fn main() {} fn f() -> Int { if 1");
    assert!(
        d.help.contains("write `{ }` for the block")
            && d.help.contains("tail value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { if 0 < 1 { } 0 }"));
    for source in [
        "fn main() {} fn f() -> Int { let",
        "fn main() {} fn f() -> Int { let x:",
        "fn main() {} fn f() -> Int { let x: Bool = 1",
        "fn main() {} fn f() -> Int { print",
    ] {
        let d = parse_err(source);
        assert!(
            d.help.contains("tail value of type `Int` (such as `0`)"),
            "{source}: {}",
            d.help
        );
    }
    assert!(checks("fn main() {} fn f() -> Int { let x = 0; 0 }"));
    assert!(checks("fn main() {} fn f() -> Int { print(); 0 }"));
    let d = parse_err("fn main() { let x: Bool = (1)");
    assert!(
        d.help
            .contains("replace the initializer with a value of type `Bool` (such as `false`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let x: Bool = false; }"));
    let d = parse_err("fn main() { if print");
    assert!(
        d.help
            .contains("move the `print` statement before the condition")
            && d.help
                .contains("replace the condition with a `Bool` comparison"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(); if 0 < 1 { } }"));
    let d = parse_err("fn main() { if print(1");
    assert!(
        d.help
            .contains("move the `print` statement before the condition"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1); if 0 < 1 { } }"));
    let d = parse_err("fn main() { if print(1,");
    assert!(
        d.help.contains("write an argument after `,`")
            && d.help
                .contains("move the `print` statement before the condition"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1, 0); if 0 < 1 { } }"));
    let d = parse_err("fn main(x: Int) { let");
    assert!(
        d.help.contains("remove the parameter list") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { }"));
    let d = parse_err("fn main() -> Int { (1");
    assert!(
        d.help.contains("remove the `->` return type") && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { }"));
    let d = parse_err("fn main(x: Int) ->");
    assert!(
        d.help
            .contains("remove the parameter list and the `->` return type")
            && d.help.contains("write `fn main() { }`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { }"));
    let d = parse_err("fn main() { print(1,");
    assert!(
        d.help.contains("write an argument after `,` (such as `0`)")
            && !d.help.contains("the function"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1, 0); }"));
    let d = parse_err("fn main() { print(1");
    assert!(
        d.help.contains("add `)` to close the argument list") && !d.help.contains("the function"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1); }"));
    let d = parse_err("fn n(x: Int) {} fn main() { n(print(1");
    assert!(
        d.help.contains("move the `print(...)` statement")
            && d.help.contains("pass a value such as `0`"),
        "{}",
        d.help
    );
    assert!(checks("fn n(x: Int) {} fn main() { print(1); n(0); }"));
    let d = parse_err("fn pair(x: Int, y: Int) {} fn main() { pair(1");
    assert!(
        d.help.contains("add `, 0` for the remaining parameter"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn pair(x: Int, y: Int) {} fn main() { pair(1, 0); }"
    ));
    let d = parse_err("fn f(x: Int,");
    assert!(
        d.help
            .contains("write a parameter name with a type such as `y: Int`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn f(x: Int, y: Int) { }
fn main() { }"
    ));
    let d = parse_err("fn");
    assert!(
        d.help
            .contains("write a function name such as `f`, then `() { }`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn f() { }
fn main() { }"
    ));
    let d = parse_err("fn print");
    assert!(
        d.help
            .contains("rename the function away from the reserved builtin `print`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn f() { }
fn main() { }"
    ));
    assert!(checks("fn main() {} fn f() -> Int { 0 }"));
    assert!(checks("fn main() {} fn f() -> Bool { true }"));
}
// a trailing comma completes the argument
// list to the declared arity and keeps every delimiter the condition
// still owes, a satisfied arity removes the comma instead, and a
// declaration sample never repeats a parameter name, a declared
// function name or the reserved builtin name.
#[test]
fn trailing_comma_and_declaration_samples_stay_legal() {
    let d = parse_err("fn main() { print(1,");
    assert!(
        d.help.contains("write an argument after `,` (such as `0`)") && d.help.contains("`)`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1, 0); }"));
    let d = parse_err("fn n(x: Int) -> Int { x }\nfn main() { n(1,");
    assert!(
        d.help.contains("remove the `,` after the last argument"),
        "{}",
        d.help
    );
    assert!(checks("fn n(x: Int) -> Int { x }\nfn main() { n(1); }"));
    let d = parse_err("fn triple(i: Int, j: Bool, k: Int) {}\nfn main() { triple(1,");
    assert!(
        d.help
            .contains("write an argument after `,` (such as `false, 0`)")
            && d.help.contains("`)`, `;` and `}`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn triple(i: Int, j: Bool, k: Int) {}\nfn main() { triple(1, false, 0); }"
    ));
    let d = parse_err("fn pred(x: Int, y: Bool) -> Bool { y }\nfn main() { if pred(1,");
    assert!(
        d.help.contains("such as `false`")
            && d.help
                .contains("then write `{ }` for the block after the condition")
            && d.help
                .contains("close the remaining open blocks or parentheses with `)`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn pred(x: Int, y: Bool) -> Bool { y }\nfn main() { if pred(1, false) { } }"
    ));
    let d = parse_err("fn main() { if print(1,");
    assert!(
        d.help
            .contains("move the `print` statement before the condition")
            && d.help.contains("`0 < 1`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1, 0); if 0 < 1 { } }"));
    let d = parse_err("fn main() {} fn f(y: Int,");
    assert!(
        d.help.contains("such as `z: Int`") && !d.help.contains("`y: Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn f(y: Int, z: Int) { }\nfn main() { }"));
    let d = parse_err("fn main() {} fn print(");
    assert!(
        d.help
            .contains("rename the function away from the reserved builtin `print`")
            && d.help.contains("`)`"),
        "{}",
        d.help
    );
    assert!(checks("fn ok() { }\nfn main() { }"));
    let d = parse_err("fn main() {} fn f() {} fn");
    assert!(
        d.help.contains("such as `g`") && !d.help.contains("such as `f`"),
        "{}",
        d.help
    );
    assert!(checks("fn f() {} fn g() { }\nfn main() { }"));
}

// a group cut off at end of file checks its inner value
// against the enclosing operator's operand or the call argument slot, not
// only the function's return type.
#[test]
fn group_completion_checks_the_enclosing_operand_and_slot() {
    let d = parse_err("fn main() {} fn f() -> Int { 1 + (true");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("replace the value inside the parentheses with an expression of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { 1 + (0) }"));
    let d = parse_err("fn main() {} fn f() -> Bool { !(1");
    assert!(
        d.help.contains("replace the value inside the parentheses with an expression of type `Bool` (such as `true`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Bool { !(true) }"));
    // A matching operand still closes without rewriting the literal.
    let d = parse_err("fn main() {} fn f() -> Int { 1 + (2");
    assert!(
        !d.help.contains("replace the value inside the parentheses"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { 1 + (2) }"));

    // A parameter's declared type is known inside a group.
    let d = parse_err("fn main() {} fn f(x: Bool) -> Int { (x");
    assert!(
        d.help.contains("replace the value inside the parentheses with an expression of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f(x: Bool) -> Int { (0) }"));

    // A call argument slot decides the type of the value in a group; the
    // call's own result is a Bool tail, so the inner value is an Int.
    let d = parse_err(
        "fn b(x: Int) -> Bool { true }
fn f() -> Bool { (b((1",
    );
    assert!(
        !d.help.contains("replace the value inside the parentheses"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true }
fn f() -> Bool { (b((1))) }
fn main() {}"
    ));
    let d = parse_err(
        "fn b(x: Int) -> Bool { true }
fn f() -> Bool { b((true",
    );
    assert!(
        d.help.contains(
            "replace the value inside the parentheses with an expression of type `Int` (such as `0`)"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true }
fn f() -> Bool { b((0)) }
fn main() {}"
    ));

    // A nested block's group keeps the operand check and the tail value.
    let d = parse_err("fn main() {} fn f() -> Int { { 1 + (true");
    assert!(
        d.help
            .contains("replace the value inside the parentheses with an expression of type `Int`")
            && d.help.contains("tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { { 1 + (0) } 0 }"));
}

// an unfinished return, condition or binding group names
// the destination step it still needs, not only the next delimiter.
#[test]
fn unfinished_return_condition_and_binding_name_their_destination() {
    // A string or mismatched return operand names the declared value.
    let d = parse_err("fn main() {} fn f() -> Int { return \"s\"");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("replace the returned value with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    let d = parse_err("fn main() {} fn f(x: Bool) -> Int { return x");
    assert!(
        d.help
            .contains("replace the returned value with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );

    // A return value inside an unfinished group names the replacement.
    let d = parse_err("fn main() {} fn f() -> Int { return (true");
    assert!(
        d.help.contains(
            "replace the value inside the parentheses with an expression of type `Int` (such as `0`)"
        ),
        "{}",
        d.help
    );
    let d = parse_err("fn main() { return (1");
    assert!(
        d.help.contains("remove the value and write `return;`"),
        "{}",
        d.help
    );

    // A unit call or `print` condition names the move and the comparison.
    let d = parse_err("fn main() { if print(1)");
    assert!(
        d.help
            .contains("move the `print` statement before the condition")
            && d.help
                .contains("replace the condition with a `Bool` comparison such as `0 < 1`"),
        "{}",
        d.help
    );
    let d = parse_err("fn g() {} fn main() { if g()");
    assert!(
        d.help
            .contains("move the call before the condition as a statement")
            && d.help
                .contains("replace the condition with a `Bool` comparison such as `0 < 1`"),
        "{}",
        d.help
    );

    // A binding's annotated group or print initializer names the value.
    let d = parse_err("fn main() { let x: Bool = (1");
    assert!(
        d.help.contains(
            "replace the value inside the parentheses with an expression of type `Bool` (such as `true`)"
        ),
        "{}",
        d.help
    );
    let d = parse_err("fn main() { let x = print(1)");
    assert!(
        d.help.contains("move the `print` before the `let`")
            && d.help
                .contains("initialize the variable with a value of type `Int`"),
        "{}",
        d.help
    );
    let d = parse_err("fn main() { let x: Bool = print(1");
    assert!(
        d.help
            .contains("initialize the variable with a value of type `Bool` (such as `false`)"),
        "{}",
        d.help
    );

    // The constraint remembers which construct placed it: a `print` in a
    // return value or an assignment names that construct, not a `let`.
    let d = parse_err("fn main() {} fn f() -> Int { return print(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("move the `print` before the `return`")
            && d.help
                .contains("return a value of type `Int` (such as `0`)")
            && !d.help.contains("before the `let`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() {} fn f() -> Int { print(1); return 0; }"));
    let d = parse_err("fn main() { let mut x = 0; x = print(1");
    assert!(
        d.help.contains("move the `print` before the assignment")
            && d.help
                .contains("assign a value of type `Int` (such as `0`)")
            && !d.help.contains("before the `let`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let mut x = 0; print(1); x = 0; }"));
    let d = parse_err("fn main() { let x: Int = 1 + print(1");
    assert!(
        d.help
            .contains("write an expression of type `Int` (such as `0`) instead")
            && !d.help.contains("before the `let`"),
        "{}",
        d.help
    );
    // An unannotated `let` still requires a non-unit value, so a `print`
    // initializer cut off at end of file names moving it to a statement and
    // initializing the binding, and the trailing-comma form does too.
    let d = parse_err("fn main() { let x = print(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("move the `print` before the `let`")
            && d.help
                .contains("initialize the variable with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1); let x = 0; }"));
    let d = parse_err("fn main() { let x = print(1,");
    assert!(
        d.help.contains("write an argument after `,` (such as `0`)")
            && d.help.contains("move the `print` before the `let`")
            && d.help
                .contains("initialize the variable with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1, 0); let x = 0; }"));
    let d = parse_err("fn main() { let x: Int = print(1,");
    assert!(
        d.help.contains("write an argument after `,` (such as `0`)")
            && d.help.contains("move the `print` before the `let`")
            && d.help
                .contains("initialize the variable with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    let d = parse_err("fn main() {} fn f() -> Int { return print(1,");
    assert!(
        d.help.contains("write an argument after `,` (such as `0`)")
            && d.help.contains("move the `print` before the `return`")
            && d.help
                .contains("return a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn main() {} fn f() -> Int { print(1, 0); return 0; }"
    ));
    let d = parse_err("fn main() { let mut x = 0; x = print(1,");
    assert!(
        d.help.contains("move the `print` before the assignment")
            && d.help
                .contains("assign a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
}

// nested argument completion keeps the enclosing call's
// parameter type, its remaining parameters and its condition step.
#[test]
fn nested_argument_completion_keeps_the_enclosing_slot() {
    let d = parse_err(
        "fn take(x: Bool) {}
fn main() { take(print(1",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("pass a value of type `Bool` such as `false` instead")
            && d.help.contains("add `)` to close the argument list"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn take(x: Bool) {}
fn main() { print(1); take(false); }"
    ));

    let d = parse_err(
        "fn pair(x: Int, y: Int) {}
fn main() { pair(print(1",
    );
    assert!(
        d.help.contains("add `, 0` for the remaining parameter"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn pair(x: Int, y: Int) {}
fn main() { print(1); pair(0, 0); }"
    ));

    // The inner call's result fits the outer slot, and the outer call still
    // names its remaining parameter.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Int) {}
fn main() { pair(n(1",
    );
    assert!(
        d.help.contains("add `)` to close the argument list")
            && d.help.contains("add `, 0` for the remaining parameter"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Int) {}
fn main() { pair(n(1), 0); }"
    ));

    // A trailing comma inside a nested print still names the enclosing slot.
    let d = parse_err(
        "fn u(x: Bool, y: Int) {}
fn main() { u(print(1,",
    );
    assert!(
        d.help
            .contains("move the `print(...)` statement before the enclosing call")
            && d.help
                .contains("pass a value of type `Bool` such as `false` instead")
            && d.help.contains("add `, 0` for the remaining parameter"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Bool, y: Int) {}
fn main() { print(1, 0); u(false, 0); }"
    ));

    // A nested call used as an `Int` condition compares its result.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if n(1",
    );
    assert!(
        d.help
            .contains("compare the call's result with an `Int` value (such as `== 0`)")
            && d.help
                .contains("write `{ }` for the block after the condition"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if n(1) == 0 { } }"
    ));
}

// a nested argument completion names each closing `)` once,
// and applying the whole edit parses and checks.
#[test]
fn nested_argument_completion_names_each_closer_once() {
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Int) {}
fn main() { pair(n(1",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("add `)` to close the argument list, add `, 0` for the remaining parameter and `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."),
        "{}",
        d.help
    );
    assert!(!d.help.contains("`)`, `;` and `}`"), "{}", d.help);
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Int) {}
fn main() { pair(n(1), 0); }"
    ));

    // A two-level call names the inner callee's missing parameter and the
    // enclosing call's closer, then closes the body once.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Int) {}
fn main() { pair(1, n(",
    );
    assert!(
        d.help.contains(
            "add `0` for the parameter and `)` to close the argument list, add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Int) {}
fn main() { pair(1, n(0)); }"
    ));
}

// an equality operand takes its sibling's
// syntactic type (leaving an unknown sibling open), and an inner operator's
// operand requirement is nearer than the outer call's parameter slot.
#[test]
fn equality_operand_type_and_inner_operand_constraint_are_used() {
    let d = parse_err("fn main() { let ok = 1 == (2");
    assert_eq!(d.code, codes::E0201);
    assert!(
        !d.help.contains("replace the value inside the parentheses"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let ok = 1 == (2); }"));

    let d = parse_err(
        "fn accept(b: Bool) {}
fn main() { accept(1 < (2",
    );
    assert!(
        !d.help.contains("replace the value inside the parentheses"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn accept(b: Bool) {}
fn main() { accept(1 < (2)); }"
    ));

    let d = parse_err("fn main() { let a = 1 == (true");
    assert!(
        d.help
            .contains("replace the value inside the parentheses with an expression of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let a = 1 == (0); }"));

    // the inner operand fits the equality
    // (`Int`), but the equality result is `Bool`, which the outer `Int`
    // argument slot cannot take, so the whole expression is replaced.
    let d = parse_err(
        "fn accept(i: Int) {}
fn main() { accept(true == (true",
    );
    assert!(
        !d.help.contains("replace the value inside the parentheses")
            && d.help
                .contains("replace the expression with a value of type `Int` (such as `0`), add `)` to close the argument list at the end of the file")
            && d.help.contains("with `;` and `}`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn accept(i: Int) {}
fn main() { accept(0); }"
    ));
}

// a comparison whose result conflicts with the
// outer call slot, let annotation or condition names replacing the whole
// expression, while a matching slot still closes unchanged.
#[test]
fn enclosing_result_conflict_names_the_whole_expression_replacement() {
    let d = parse_err(
        "fn accept(i: Int) {}
fn main() { accept(1 < (2",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("replace the expression with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn accept(i: Int) {}
fn main() { accept(0); }"
    ));

    // A `Bool` slot accepts the comparison result, so the literal is not
    // rewritten either way.
    let d = parse_err(
        "fn accept(b: Bool) {}
fn main() { accept(1 < (2",
    );
    assert!(
        !d.help.contains("replace the expression with a value"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn accept(b: Bool) {}
fn main() { accept(1 < (2)); }"
    ));

    let d = parse_err("fn main() { let x: Int = 1 < (2");
    assert!(
        d.help
            .contains("replace the expression with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let x: Int = 0; }"));
    let d = parse_err("fn main() { let x: Bool = 1 < (2");
    assert!(
        !d.help.contains("replace the expression with a value"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { let x: Bool = 1 < 2; }"));

    // In a condition the comparison produces `Bool`, so a mismatched
    // operand is replaced inside the group instead of rewriting the whole
    // condition.
    let d = parse_err("fn main() { if 1 < (true");
    assert!(
        d.help
            .contains("replace the value inside the parentheses with an expression of type `Int` (such as `0`)")
            && !d.help.contains("replace the condition"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if 1 < 0 { } }"));
    let d = parse_err("fn main() { if 1 < (2");
    assert!(!d.help.contains("replace"), "{}", d.help);
    assert!(checks("fn main() { if 1 < 2 { } }"));

    // An arithmetic condition still produces `Int`, so the whole condition
    // is replaced.
    let d = parse_err("fn main() { if 1 + (2");
    assert!(
        d.help
            .contains("replace the condition with a `Bool` comparison such as `0 < 1`"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if 0 < 1 { } }"));

    // A condition that is already `Bool` can still contain a nested
    // operator whose result does not fit its operand position: the equality
    // in `if 1 < (2 == (3` produces `Bool` where `<` needs `Int`, so the
    // whole comparison is replaced, and the group still owed around it is
    // counted once.
    let d = parse_err("fn main() { if 1 < (2 == (3");
    assert!(
        d.help
            .contains("replace the expression with a value of type `Int` (such as `0`)")
            && d.help.contains("with `)`, then write `{ }`")
            && !d.help.contains("replace the condition"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if 1 < (0) { } }"));
    let d = parse_err("fn main() { if 1 < (2 == (true");
    assert!(
        d.help
            .contains("replace the expression with a value of type `Int` (such as `0`)")
            && !d.help.contains("replace the value inside the parentheses"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if 1 < (0) { } }"));
    let d = parse_err("fn main() { while 1 < (2 == (3");
    assert!(
        d.help
            .contains("replace the expression with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    // A condition whose only mismatch is a literal operand still replaces
    // that operand inside the group.
    let d = parse_err("fn main() { if 1 < (true");
    assert!(
        d.help
            .contains("replace the value inside the parentheses with an expression of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if 1 < (0) { } }"));
    // A negated arithmetic operand fits its `Bool` position once the inner
    // operator is replaced as a whole.
    let d = parse_err("fn main() { if !(1 + (2");
    assert!(
        d.help
            .contains("replace the expression with a value of type `Bool` (such as `true`)"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { if !(true) { } }"));
}

// a `let` binding shadows an outer name or parameter for
// the rest of its block, and an inner block restores the outer scope.
#[test]
fn let_binding_shadows_outer_name_in_group_completion() {
    let d = parse_err(
        "fn main() {}
fn f(x: Int) -> Int { let x = true; return (x",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "replace the value inside the parentheses with an expression of type `Int` (such as `0`)"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn main() {}
fn f(x: Int) -> Int { let x = true; return (0); }"
    ));
    let d = parse_err(
        "fn main() {}
fn f(x: Int) -> Int { return (x",
    );
    assert!(
        !d.help.contains("replace the value inside the parentheses"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn main() {}
fn f(x: Int) -> Int { return (x); }"
    ));
    // An inner block's binding does not outlive the block.
    let d = parse_err("fn main() { { let x = true; } let y: Int = (x");
    assert!(
        !d.help.contains("replace the value inside the parentheses"),
        "{}",
        d.help
    );
    // A shadowing initializer reads the earlier binding, then the new one
    // takes its declared or inferred type.
    let d = parse_err("fn main() { let x = 1; let x = x + 1; let y: Bool = (x");
    assert!(
        d.help
            .contains("replace the value inside the parentheses with an expression of type `Bool`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn main() { let x = 1; let x = x + 1; let y: Bool = (true); }"
    ));
}

// removing a `return` value at end of file also drops the
// parentheses the value opened, so no `)` is still asked for.
#[test]
fn removed_return_value_drops_its_parenthesis_closers() {
    let d = parse_err("fn main() { return (1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("remove the value and write `return;`")
            && !d.help.contains("parenthesised expression"),
        "{}",
        d.help
    );
    assert!(checks("fn main() { return; }"));
    let d = parse_err("fn f() { return ((1");
    assert!(!d.help.contains("parenthesised expression"), "{}", d.help);
    assert!(checks(
        "fn f() { return; }
fn main() { }"
    ));
    // The block closers outside the removed value are still named.
    let d = parse_err("fn main() { if true { return (1");
    assert!(d.help.contains("with `}` and `}`"), "{}", d.help);
    assert!(checks("fn main() { if true { return; } }"));
}

// generated function and parameter sample names skip
// every name the program already uses instead of repeating one.
#[test]
fn generated_sample_names_are_unique() {
    let d = parse_err(
        "fn main() {}
fn f(y: Int, z: Int, w: Int,",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write a parameter name with a type such as `y2: Int`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn main() {}
fn f(y: Int, z: Int, w: Int, y2: Int) { }"
    ));
    let d = parse_err(
        "fn main() {}
fn f(y: Int, z: Int, w: Int, y2: Int,",
    );
    assert!(d.help.contains("such as `y3: Int`"), "{}", d.help);
    assert!(checks(
        "fn main() {}
fn f(y: Int, z: Int, w: Int, y2: Int, y3: Int) { }"
    ));

    let d = parse_err(
        "fn f() {}
fn g() {}
fn h() {}
fn i() {}
fn",
    );
    assert!(
        d.help.contains("write a function name such as `f2`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn f() {}
fn g() {}
fn h() {}
fn i() {}
fn f2() { }
fn main() { }"
    ));
    let d = parse_err(
        "fn f() {}
fn g() {}
fn h() {}
fn i() {}
fn f2() {}
fn",
    );
    assert!(
        d.help.contains("write a function name such as `f3`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn f() {}
fn g() {}
fn h() {}
fn i() {}
fn f2() { }
fn f3() { }
fn main() { }"
    ));
}

// an inner call feeding an outer parameter slot does not
// compare its `Int` result to make the condition a `Bool`; only a call that
// carries the condition's own value, or an operator between them, decides.
#[test]
fn nested_condition_call_does_not_compare_an_inner_result() {
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pred(x: Int) -> Bool { true }
fn main() { if pred(n(1",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        !d.help.contains("compare the call's result")
            && !d.help.contains("compare the condition")
            && d.help
                .contains("write `{ }` for the block after the condition"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pred(x: Int) -> Bool { true }
fn main() { if pred(n(1)) { } }"
    ));

    // In an operand position the comparison needs its own parentheses so
    // the operator keeps the call as its operand (`!(n(1) == 0)`).
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if true && n(1",
    );
    assert!(
        d.help
            .contains("put the comparison in parentheses (such as `(n(...) == 0)`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if true && (n(1) == 0) { } }"
    ));
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if !n(1",
    );
    assert!(
        d.help.contains("put the comparison in parentheses"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if !(n(1) == 0) { } }"
    ));

    // A comparison operator already produces the condition's `Bool`, so the
    // inner `Int` call is only closed.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if 1 < n(1",
    );
    assert!(
        !d.help.contains("compare the call's result") && !d.help.contains("compare the condition"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if 1 < n(1) { } }"
    ));

    // An arithmetic operator still yields an `Int` condition, so the condition
    // itself is compared.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if 1 + n(1",
    );
    assert!(
        d.help
            .contains("compare the condition with an `Int` value (such as `== 0`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if 1 + n(1) == 0 { } }"
    ));

    // A top-level call whose declared result is `Int` still names comparing
    // the call's result.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if n(1",
    );
    assert!(
        d.help
            .contains("compare the call's result with an `Int` value (such as `== 0`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if n(1) == 0 { } }"
    ));

    // An inner `print` inside a condition call is moved and the slot is
    // filled; the condition itself is already `Bool` from the outer call.
    let d = parse_err(
        "fn pred(x: Int) -> Bool { true }
fn main() { if pred(print(1",
    );
    assert!(
        d.help
            .contains("move the `print(...)` statement before the condition")
            && !d
                .help
                .contains("replace the condition with a `Bool` comparison"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn pred(x: Int) -> Bool { true }
fn main() { print(1); if pred(0) { } }"
    ));
}

// a trailing comma in a nested call closes the current call
// before naming the enclosing call's remaining parameter.
#[test]
fn nested_trailing_comma_closes_inner_call_before_outer_parameter() {
    let d = parse_err(
        "fn n(x: Int, y: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair(n(1,",
    );
    assert_eq!(d.code, codes::E0201);
    let inner_close = d
        .help
        .find("add `)` to close the argument list, add `, false` for the remaining parameter")
        .expect("the inner call closes before the outer parameter is named");
    let outer_close = d
        .help
        .find("and `)` to close the argument list at the end of the file")
        .expect("the outer call closes last");
    assert!(inner_close < outer_close, "{}", d.help);
    assert!(checks(
        "fn n(x: Int, y: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair(n(1, 0), false); }"
    ));

    // A trailing comma inside an outer `Bool` condition does not ask to
    // compare the inner `Int` result either.
    let d = parse_err(
        "fn n(x: Int, y: Int) -> Int { x }
fn pred(x: Int, y: Int) -> Bool { true }
fn main() { if pred(n(1,",
    );
    assert!(
        !d.help.contains("compare the call's result") && d.help.contains("add `, 0`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int, y: Int) -> Int { x }
fn pred(x: Int, y: Int) -> Bool { true }
fn main() { if pred(n(1, 0), 0) { } }"
    ));
}

// a parameter list that already reached the limit names the
// removal instead of completing a parameter the checker would reject with
// E0205.
#[test]
fn parameter_limit_at_end_of_file_names_the_removal() {
    let params = |n: usize| -> String {
        (0..n)
            .map(|i| format!("p{i}: Int"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let limit = MAX_FUNCTION_PARAMETERS as usize;

    let d = parse_err(&format!("fn f({},", params(limit)));
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains("remove the `,` after the last parameter")
            && d.help.contains("at most 1024 parameters")
            && !d.help.contains("write a parameter name"),
        "{}",
        d.help
    );
    assert!(checks(&format!(
        "fn f({}) {{ }}\nfn main() {{ }}",
        params(limit)
    )));

    // Below the limit the parameter completion is unchanged.
    let d = parse_err(&format!("fn f({},", params(limit - 1)));
    assert!(
        d.help
            .contains("write a parameter name with a type such as `y: Int`"),
        "{}",
        d.help
    );
    assert!(checks(&format!(
        "fn f({}) {{ }}\nfn main() {{ }}",
        params(limit)
    )));

    // A started extra parameter is removed together with its comma.
    let d = parse_err(&format!("fn f({}, p", params(limit)));
    assert_eq!(
        d.message,
        "expected `:` after the parameter name, found end of file"
    );
    assert!(
        d.help
            .contains("remove the `,` and the extra parameter past the limit of 1024"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("write `:`"), "{}", d.help);
    assert!(checks(&format!(
        "fn f({}) {{ }}\nfn main() {{ }}",
        params(limit)
    )));

    let d = parse_err(&format!("fn f({}, p:", params(limit)));
    assert_eq!(
        d.message,
        "expected a type, `Int` or `Bool`, found end of file"
    );
    assert!(
        d.help
            .contains("remove the `,` and the extra parameter past the limit of 1024"),
        "{}",
        d.help
    );

    let d = parse_err(&format!("fn f({}, p: Int", params(limit)));
    assert_eq!(
        d.message,
        "expected `)` after the parameter list, found end of file"
    );
    assert!(
        d.help
            .contains("remove the extra parameters past the limit of 1024"),
        "{}",
        d.help
    );
    assert!(
        !d.help.contains("write `)` after the parameter list"),
        "{}",
        d.help
    );
    assert!(checks(&format!(
        "fn f({}) {{ }}\nfn main() {{ }}",
        params(limit)
    )));

    // A list that is already over the limit names removing the excess, and
    // the reserved `print` name is still told to rename.
    let d = parse_err(&format!("fn f({},", params(limit + 1)));
    assert!(
        d.help
            .contains("remove the extra parameters past the limit of 1024"),
        "{}",
        d.help
    );
    let d = parse_err(&format!("fn print({},", params(limit)));
    assert!(
        d.help
            .contains("rename the function away from the reserved builtin `print`")
            && d.help.contains("remove the `,` after the last parameter"),
        "{}",
        d.help
    );
}

// a three-level call keeps each frame's
// argument index, so the completion names every enclosing call's remaining
// parameters in source order and closes each `)` once.
#[test]
fn three_level_call_completion_uses_each_frame() {
    let d = parse_err(
        "fn n(x: Int, y: Int) -> Int { x }
fn m(x: Int, y: Int) -> Int { x }
fn main() { m(n(1,",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("write an argument after `,` (such as `0`), add `)` to close the argument list, add `, 0` for the remaining parameter and `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int, y: Int) -> Int { x }
fn m(x: Int, y: Int) -> Int { x }
fn main() { m(n(1, 0), 0); }"
    ));

    // The same three-level shape cut off after the inner argument names both
    // remaining parameters without a trailing comma.
    let d = parse_err(
        "fn n(x: Int, y: Int) -> Int { x }
fn m(x: Int, y: Int) -> Int { x }
fn main() { m(n(1",
    );
    assert!(
        d.help
            .contains("add `, 0` for the remaining parameter and `)` to close the argument list, add `, 0` for the remaining parameter and `)` to close the argument list at the end of the file"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int, y: Int) -> Int { x }
fn m(x: Int, y: Int) -> Int { x }
fn main() { m(n(1, 0), 0); }"
    ));
}

// a group inside a call argument completes in source order: the inner call
// closes, then the group, then the enclosing call's remaining parameter and
// closer.
#[test]
fn group_inside_a_call_closes_before_the_enclosing_parameter() {
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair((n(1",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "add `)` to close the argument list, add `)` to close the parenthesised expression, add `, false` for the remaining parameter and `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair((n(1)), false); }"
    ));

    // A trailing comma inside the group still names the group closer before
    // the enclosing parameter.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair((n(1,",
    );
    assert!(
        d.help.contains(
            "remove the `,` after the last argument, add `)` to close the argument list, add `)` to close the parenthesised expression, add `, false` for the remaining parameter"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair((n(1)), false); }"
    ));

    // Two groups around the inner call count both closers once.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair(((n(1",
    );
    assert!(
        d.help.contains(
            "add `)` to close the argument list, add `))` to close the 2 parenthesised expressions, add `, false` for the remaining parameter"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair(((n(1))), false); }"
    ));

    // A group cut off inside a call argument still names the enclosing
    // call's remaining parameter.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair((1",
    );
    assert!(
        d.help.contains(
            "write `)` to close the parenthesised expression, add `, false` for the remaining parameter and `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pair(x: Int, y: Bool) {}
fn main() { pair((1), false); }"
    ));
}

// every call on a nested condition chain checks its own result against the
// position around it, so the outermost call still compares its Int result
// for the Bool the operator needs.
#[test]
fn nested_condition_call_checks_each_enclosing_call_result() {
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if !n(n(1",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "add `)` to close the argument list, add `)` to close the argument list, then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if !(n(n(1)) == 0) { } }"
    ));

    // The same chain in a `while` condition and with a trailing comma.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { while !n(n(1",
    );
    assert!(
        d.help.contains("put the comparison in parentheses"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { while !(n(n(1)) == 0) { } }"
    ));
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if !n(n(1,",
    );
    assert!(
        d.help.contains("remove the `,` after the last argument")
            && d.help.contains("put the comparison in parentheses"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if !(n(n(1)) == 0) { } }"
    ));

    // A group between the calls keeps its closer before the enclosing call's.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if !n((n(1",
    );
    assert!(
        d.help.contains(
            "add `)` to close the argument list, add `)` to close the parenthesised expression, add `)` to close the argument list, then compare the call's result with an `Int` value and put the comparison in parentheses"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if !(n((n(1))) == 0) { } }"
    ));

    // A three-level chain still compares the outermost call once.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn main() { if !n(n(n(1",
    );
    assert!(
        d.help.contains(
            "add `)` to close the argument list, add `)` to close the argument list, add `)` to close the argument list, then compare the call's result with an `Int` value and put the comparison in parentheses"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn main() { if !(n(n(n(1))) == 0) { } }"
    ));

    // An inner Bool call feeding an Int slot is replaced there, and the
    // outer Int call is still compared for the Bool the operator needs.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pred(x: Int) -> Bool { true }
fn main() { if !n(pred(1",
    );
    assert!(
        d.help.contains(
            "then replace the call with an `Int` value (such as `0`), add `)` to close the argument list, then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`)"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pred(x: Int) -> Bool { true }
fn main() { if !(n(0) == 0) { } }"
    ));

    // An outer Bool call already gives the condition its Bool, so a nested
    // Int call is only closed.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pred(x: Int) -> Bool { true }
fn main() { if pred(n(1",
    );
    assert!(
        !d.help.contains("compare the call's result") && !d.help.contains("compare the condition"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pred(x: Int) -> Bool { true }
fn main() { if pred(n(1)) { } }"
    ));
}

// a call that moves out of the condition replaces the whole condition, so
// the calls further out close with it: their closers and steps are neither
// named nor owed.
#[test]
fn a_moved_call_drops_the_enclosing_call_completion() {
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn u(x: Int) {}
fn main() { if !n(u(1",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "add `)` to close the argument list, write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`"
        ) && !d.help.contains("compare the call's result")
            && !d.help.contains("add `)` to close the argument list at the end of the file"),
        "{}",
        d.help
    );
    assert!(
        d.help
            .contains("close the remaining open blocks or parentheses with `}`."),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn u(x: Int) {}
fn main() { u(1); if 0 < 1 { } }"
    ));

    // The same shape with a trailing comma keeps the current call's closer
    // and drops the enclosing one.
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn u(x: Int) {}
fn main() { if !n(u(1,",
    );
    assert!(
        d.help.contains("remove the `,` after the last argument")
            && d.help.contains("move the call before the condition")
            && !d
                .help
                .contains("add `)` to close the argument list at the end of the file"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn u(x: Int) {}
fn main() { u(1); if 0 < 1 { } }"
    ));

    // A group between the calls is discarded with the replaced condition
    // too: its closer is not owed.
    let d = parse_err(
        "fn u(x: Int) {}
fn pred(x: Int) -> Bool { true }
fn main() { if pred((u(1",
    );
    assert!(
        d.help.contains("move the call before the condition")
            && !d.help.contains("parenthesised expression")
            && d.help
                .contains("close the remaining open blocks or parentheses with `}`."),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {}
fn pred(x: Int) -> Bool { true }
fn main() { u(1); if 0 < 1 { } }"
    ));

    // A `print` feeding an outer `Bool` call moves and closes the outer
    // call: the condition itself is already `Bool` so nothing is replaced.
    let d = parse_err(
        "fn pred(x: Int) -> Bool { true }
fn main() { if pred(print(1",
    );
    assert!(
        d.help
            .contains("add `)` to close the argument list at the end of the file")
            && !d.help.contains("replace the condition"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn pred(x: Int) -> Bool { true }
fn main() { print(1); if pred(0) { } }"
    ));
}

// a print cut off after a trailing comma in a value position names its own
// closing parenthesis once: the value step already asks for it, so the owed
// closer list must not repeat it.
#[test]
fn trailing_comma_print_value_step_names_one_closer() {
    for (source, expected, repaired) in [
        (
            "fn main() {} fn f() -> Int { return print(1,",
            "write an argument after `,` (such as `0`), add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and return a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `}`.",
            "fn main() {} fn f() -> Int { print(1, 0); return 0; }",
        ),
        (
            "fn main() { let x = print(1,",
            "write an argument after `,` (such as `0`), add `)` to close the `print` call, write `;` after it, move the `print` before the `let`, and initialize the variable with a value such as `0` at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn main() { print(1, 0); let x = 0; }",
        ),
        (
            "fn main() { let x: Int = print(1,",
            "write an argument after `,` (such as `0`), add `)` to close the `print` call, write `;` after it, move the `print` before the `let`, and initialize the variable with a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn main() { print(1, 0); let x: Int = 0; }",
        ),
        (
            "fn main() { let mut x = 0; x = print(1,",
            "write an argument after `,` (such as `0`), add `)` to close the `print` call, write `;` after it, move the `print` before the assignment, and assign a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn main() { let mut x = 0; print(1, 0); x = 0; }",
        ),
    ] {
        let d = parse_err(source);
        assert_eq!(d.code, codes::E0201);
        assert_eq!(d.help, expected, "{source}");
        assert!(checks(repaired), "{repaired}");
    }
}

// a Bool call feeding an Int slot is replaced there and the outer Int call
// is still compared for the Bool the operator needs; a unit call in a value
// position names moving it and the value; a group with a replaced inner
// value still names the enclosing call's remaining parameter.
#[test]
fn review32_value_and_group_completions() {
    let d = parse_err(
        "fn n(x: Int) -> Int { x }
fn pred(x: Int) -> Bool { true }
fn main() { if !n(pred(1",
    );
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "then replace the call with an `Int` value (such as `0`), add `)` to close the argument list, then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`)"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x }
fn pred(x: Int) -> Bool { true }
fn main() { if !(n(0) == 0) { } }"
    ));

    // A unit call in a value position moves to a statement and leaves a value.
    let d = parse_err("fn u(x: Int) {} fn main() { let value = u(1");
    assert!(
        d.help.contains(
            "add `)` to close the call, write `;` after it, move the call before the `let`, and initialize the variable with a value such as `0`"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn u(x: Int) {} fn main() { u(1); let value = 0; }"));
    let d = parse_err("fn u(x: Int) {} fn main() { let value: Int = u(1");
    assert!(
        d.help
            .contains("initialize the variable with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { u(1); let value: Int = 0; }"
    ));
    let d = parse_err("fn u(x: Int) {} fn main() { let mut x = 0; x = u(1");
    assert!(
        d.help.contains(
            "move the call before the assignment, and assign a value of type `Int` (such as `0`)"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { let mut x = 0; u(1); x = 0; }"
    ));
    let d = parse_err("fn u(x: Int) {} fn main() {} fn f() -> Int { return u(1");
    assert!(
        d.help.contains(
            "move the call before the `return`, and return a value of type `Int` (such as `0`)"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() {} fn f() -> Int { u(1); return 0; }"
    ));
    // A trailing comma on the same unit call names the argument and the move.
    let d = parse_err("fn u(x: Int) {} fn main() { let mut x = 0; x = u(1,");
    assert!(
        d.help.contains("remove the `,` after the last argument")
            && d.help.contains("move the call before the assignment"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { let mut x = 0; u(1); x = 0; }"
    ));

    // A replaced inner value still names the enclosing call's parameter.
    let d = parse_err("fn pair(x: Int, y: Bool) {} fn main() { pair((true");
    assert!(
        d.help.contains(
            "replace the value inside the parentheses with an expression of type `Int` (such as `0`), write `)` to close the parenthesised expression, add `, false` for the remaining parameter and `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn pair(x: Int, y: Bool) {} fn main() { pair((0), false); }"
    ));
    let d = parse_err("fn pred(x: Int) -> Bool { true } fn main() { if pred((true");
    assert!(
        d.help.contains(
            "replace the value inside the parentheses with an expression of type `Int` (such as `0`), write `)` to close the parenthesised expression, add `)` to close the argument list at the end of the file, then write `{ }` for the block after the condition"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn pred(x: Int) -> Bool { true } fn main() { if pred((0)) { } }"
    ));
}

// a call cut off at end of file in a value position names the step the
// position still needs: an Int result in a Bool slot is compared (in
// parentheses only as an operator operand), a Bool result in an Int slot
// is replaced, a unit call in another call's argument moves, and a unit
// call in an operator operand moves and writes the operand type.
#[test]
fn value_position_call_completion_names_the_position_step() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let b: Bool = n(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "add `)` to close the argument list, then compare the call's result with an `Int` value (such as `== 0`) at the end of the file"
        ) && !d.help.contains("in parentheses"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let b: Bool = n(1) == 0; }"
    ));
    let d = parse_err("fn b(x: Int) -> Bool { true } fn main() { let a: Int = b(1");
    assert!(
        d.help.contains(
            "add `)` to close the argument list, then replace the call with an `Int` value (such as `0`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true } fn main() { let a: Int = 0; }"
    ));
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z = !n(1");
    assert!(
        d.help.contains("put the comparison in parentheses"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z = !(n(1) == 0); }"
    ));
    let d = parse_err("fn u(x: Int) {} fn take(x: Int) {} fn main() { take(u(1");
    assert!(
        d.help.contains(
            "add `)` to close the call, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {} fn take(x: Int) {} fn main() { u(1); take(0); }"
    ));
    let d = parse_err("fn u(x: Int) {} fn main() { let x = 1 + u(1");
    assert!(
        d.help.contains(
            "add `)` to close the call, write `;` after it, move the call before the statement, and write an expression of type `Int` (such as `0`) instead"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn u(x: Int) {} fn main() { u(1); let x = 1 + 0; }"));
}

// an enclosing operator whose result conflicts with the value position around
// it names the replacement after closing the call: an arithmetic expression in
// a Bool slot, a comparison in an Int slot.
#[test]
fn value_position_operator_conflict_names_the_replacement() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z: Bool = 1 + n(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z: Bool = true; }"
    ));
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z: Int = 1 < n(1");
    assert!(
        d.help.contains(
            "add `)` to close the argument list, then replace the expression with a value of type `Int` (such as `0`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z: Int = 0; }"
    ));
    // Inside a condition the condition step already names the edit, so the
    // operator step is not repeated.
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { if 1 + n(1");
    assert!(
        d.help
            .contains("compare the condition with an `Int` value (such as `== 0`)")
            && !d.help.contains("replace the expression with a value"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { if 1 + n(1) == 0 { } }"
    ));
}

// an argument whose literal type differs from its declared parameter type
// names the replacement when the argument list is cut off at end of file:
// for a returning callee, a unit callee, a trailing comma and a second
// parameter.
#[test]
fn argument_type_mismatch_at_eof_names_the_replacement() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z = n(true");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "replace argument 1 with a value of type `Int` (such as `0`), then add `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z = n(0); }"
    ));
    let d = parse_err("fn take(x: Int) {} fn main() { take(true");
    assert!(
        d.help.contains(
            "replace argument 1 with a value of type `Int` (such as `0`) then add `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn take(x: Int) {} fn main() { take(0); }"));
    let d = parse_err("fn take(x: Int) {} fn main() { take(true,");
    assert!(
        d.help.contains(
            "remove the `,` after the last argument, then replace argument 1 with a value of type `Int` (such as `0`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn take(x: Int) {} fn main() { take(0); }"));
    let d = parse_err("fn n(x: Int, y: Bool) -> Int { x } fn main() { let z = n(1, 2");
    assert!(
        d.help.contains(
            "replace argument 2 with a value of type `Bool` (such as `false`), then add `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int, y: Bool) -> Int { x } fn main() { let z = n(1, false); }"
    ));
    let d = parse_err("fn n(x: Bool) -> Bool { x } fn main() { let z = n(1");
    assert!(
        d.help
            .contains("replace argument 1 with a value of type `Bool` (such as `false`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Bool) -> Bool { x } fn main() { let z = n(false); }"
    ));
}

// a trailing comma on a call already past its declared arity names the
// extra argument to remove as well as the comma: removing only the comma
// would leave E1103.
#[test]
fn excess_argument_trailing_comma_names_the_removal() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z = n(1, true,");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "remove the `,` after the last argument, then remove the extra argument at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z = n(1); }"
    ));
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z = n(1, 2, 3,");
    assert!(
        d.help
            .contains("then remove the 2 extra arguments at the end of the file"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z = n(1); }"
    ));
}

// an operator operand inside a call argument whose type differs from the
// operator's operand type names the replacement when the argument list is
// cut off at end of file, on either side of the operator, for a unary
// operand, and after a trailing comma.
#[test]
fn argument_operand_mismatch_at_eof_names_the_replacement() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z = n(1 + true");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "replace argument 1 with a value of type `Int` (such as `0`), then add `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z = n(1 + 0); }"
    ));
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z = n(true + 1");
    assert!(
        d.help
            .contains("replace argument 1 with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z = n(0 + 1); }"
    ));
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z = n(-true");
    assert!(
        d.help
            .contains("replace argument 1 with a value of type `Int` (such as `0`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z = n(-0); }"
    ));
    let d = parse_err("fn n(x: Bool) -> Bool { x } fn main() { let z = n(true && 1");
    assert!(
        d.help
            .contains("replace argument 1 with a value of type `Bool` (such as `false`)"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Bool) -> Bool { x } fn main() { let z = n(true && false); }"
    ));
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z = n(1 + true,");
    assert!(
        d.help.contains(
            "remove the `,` after the last argument, then replace argument 1 with a value of type `Int` (such as `0`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z = n(1 + 0); }"
    ));
}

// an enclosing operator whose result conflicts with the value position
// around it drops the parenthesised groups it replaces from the owed
// closer list: the replaced expression's `)` is no longer owed.
#[test]
fn grouped_operator_conflict_drops_the_replaced_parenthesis() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z: Bool = 1 + (n(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
        ) && !d.help.contains("with `)`, `;` and `}`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z: Bool = true; }"
    ));
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z: Int = 1 < (n(1");
    assert!(
        d.help.contains(
            "then replace the expression with a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z: Int = 0; }"
    ));
}

// an enclosing operator whose result conflicts with the value position
// still names the replacement when the call is cut off after a trailing
// comma, with and without a parenthesised group around the call.
#[test]
fn trailing_comma_operator_conflict_names_the_replacement() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z: Bool = 1 + n(1,");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "remove the `,` after the last argument, add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z: Bool = true; }"
    ));
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z: Bool = 1 + (n(1,");
    assert!(
        d.help.contains(
            "remove the `,` after the last argument, add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
        ) && !d.help.contains("with `)`, `;` and `}`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z: Bool = true; }"
    ));
}

// the local type index restores the outer binding when an inner block
// shadows a name with another type, and the lookup stays exact across
// many bindings.
#[test]
fn local_type_index_restores_outer_binding_after_shadowing() {
    let d = parse_err("fn main() { let x: Bool = true; { let x: Int = 0; } let y: Int = (x");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "replace the value inside the parentheses with an expression of type `Int` (such as `0`)"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn main() { let x: Bool = true; { let x: Int = 0; } let y: Int = (0); }"
    ));
    // A parameter is visible to the body, and an inner shadow does not
    // leak past its block.
    let d = parse_err("fn f(x: Bool) { let y: Int = (x");
    assert!(
        d.help
            .contains("replace the value inside the parentheses with an expression of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks("fn f(x: Bool) { let y: Int = (0); }\nfn main() { }"));
}

// a trailing comma on a call in a value position still names the position
// step (compare an `Int` result in a `Bool` slot, replace a `Bool` result
// in an `Int` slot), and a call cut off right after its opening `(` names
// the callee's remaining parameters or that it takes no arguments.
#[test]
fn trailing_comma_value_step_and_empty_argument_list() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let b: Bool = n(1,");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "remove the `,` after the last argument, add `)` to close the argument list, then compare the call's result with an `Int` value (such as `== 0`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let b: Bool = n(1) == 0; }"
    ));
    let d = parse_err("fn b(x: Int) -> Bool { true } fn main() { let a: Int = b(1,");
    assert!(
        d.help.contains(
            "then replace the call with an `Int` value (such as `0`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true } fn main() { let a: Int = 0; }"
    ));

    // A call cut off right after its opening `(`.
    let d = parse_err("fn zero() {} fn main() { zero(");
    assert!(
        d.help.contains(
            "add `)` to close the argument list, because the call takes no arguments at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn zero() {} fn main() { zero(); }"));
    let d = parse_err("fn take(x: Int) {} fn main() { take(");
    assert!(
        d.help.contains(
            "add `0` for the parameter and `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn take(x: Int) {} fn main() { take(0); }"));
    let d = parse_err("fn pair(x: Int, y: Bool) {} fn main() { pair(");
    assert!(
        d.help.contains(
            "add `0, false` for the parameters and `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn pair(x: Int, y: Bool) {} fn main() { pair(0, false); }"
    ));
}

// an operand mismatch in an earlier argument survives a later argument,
// a chained unary operand names the innermost layer's requirement, and a
// replaced operator expression inside a call argument still names the
// enclosing call's remaining parameter.
#[test]
fn earlier_argument_and_chained_unary_and_replaced_expression_completion() {
    let d = parse_err("fn take(a: Int, b: Int) {} fn main() { take(1 + true, 0");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "replace argument 1 with a value of type `Int` (such as `0`) then add `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn take(a: Int, b: Int) {} fn main() { take(1 + 0, 0); }"
    ));
    let d = parse_err("fn take(x: Bool) {} fn main() { take(!-true");
    assert!(
        d.help
            .contains("replace argument 1 with a value of type `Bool` (such as `false`)"),
        "{}",
        d.help
    );
    assert!(checks("fn take(x: Bool) {} fn main() { take(false); }"));
    let d = parse_err("fn pair(x: Int, y: Bool) {} fn main() { pair(1 < (2");
    assert!(
        d.help.contains(
            "write `)` to close the parenthesised expression and replace the expression with a value of type `Int` (such as `0`), add `, false` for the remaining parameter and `)` to close the argument list at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn pair(x: Int, y: Bool) {} fn main() { pair(0, false); }"
    ));
}

// a unit call in a `let` initializer still names the move and value when
// its argument is another call cut off at end of file, and a `print` or
// unit call in the value of a unit or `main` return names the move and
// `return;` (or the returned value in a value function).
#[test]
fn unit_return_and_nested_unit_call_completion() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn u(x: Int) {} fn main() { let value = u(n(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "add `)` to close the argument list, add `)` to close the argument list, write `;` after it, move the call before the `let`, and initialize the variable with a value such as `0` at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn u(x: Int) {} fn main() { u(n(1)); let value = 0; }"
    ));
    let d = parse_err("fn main() { return print(1");
    assert!(
        d.help.contains(
            "add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and write `return;` without a value at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1); return; }"));
    let d = parse_err("fn main() { return print(1,");
    assert!(
        d.help.contains(
            "write an argument after `,` (such as `0`), add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and write `return;` without a value"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn main() { print(1, 0); return; }"));
    let d = parse_err("fn u(x: Int) {} fn main() { return u(1");
    assert!(
        d.help.contains(
            "add `)` to close the call, write `;` after it, move the call before the `return`, and write `return;` without a value"
        ),
        "{}",
        d.help
    );
    assert!(checks("fn u(x: Int) {} fn main() { u(1); return; }"));
    let d = parse_err("fn u() {} fn f() -> Int { return u(1");
    assert!(
        d.help.contains(
            "remove the extra argument and add `)` to close the argument list, write `;` after it, move the call before the `return`, and return a value of type `Int` (such as `0`)"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u() {} fn f() -> Int { u(); return 0; }
fn main() { }"
    ));
}

// an enclosing operator whose result conflicts with the value position
// names only the whole-expression replacement: the inner call, argument or
// comparison step repairs an expression that replacement discards, and a
// unit call inside the operator names the outer position's type. A value
// tail is checked against the declared return type the same way.
#[test]
fn operator_conflict_replaces_the_expression_once() {
    let d = parse_err("fn b(x: Int) -> Bool { true } fn main() { let z: Bool = 1 + b(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help
            .contains("add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file")
            && !d.help.contains("replace the call"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true } fn main() { let z: Bool = true; }"
    ));

    let d = parse_err("fn b(x: Int) -> Bool { true } fn main() { let z: Int = 1 < b(1");
    assert!(
        d.help.contains(
            "then replace the expression with a value of type `Int` (such as `0`) at the end of the file"
        ) && !d.help.contains("replace the call"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true } fn main() { let z: Int = 0; }"
    ));

    let d = parse_err("fn b(x: Int) -> Bool { true } fn main() { let z: Bool = 1 + b(1,");
    assert!(
        d.help.contains(
            "remove the `,` after the last argument, add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file"
        ) && !d.help.contains("replace the call"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true } fn main() { let z: Bool = true; }"
    ));

    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z: Int = !n(1");
    assert!(
        d.help.contains(
            "then replace the expression with a value of type `Int` (such as `0`) at the end of the file"
        ) && !d.help.contains("compare the call's result"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z: Int = 0; }"
    ));

    let d = parse_err("fn n(x: Int) -> Int { x } fn take(x: Int) {} fn main() { take(1 < n(1");
    assert!(
        d.help.contains(
            "add `)` to close the argument list, add `)` to close the argument list, then replace the expression with a value of type `Int` (such as `0`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn take(x: Int) {} fn main() { take(0); }"
    ));

    let d = parse_err("fn n(x: Int) -> Int { x } fn main() { let z: Bool = 1 + n(1 + true");
    assert!(
        d.help.contains(
            "add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file"
        ) && !d.help.contains("replace argument"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn main() { let z: Bool = true; }"
    ));

    let d = parse_err("fn b(x: Int) -> Bool { true } fn main() { let z: Int = 1 + b(b(1");
    assert!(
        d.help.contains(
            "then replace the call with an `Int` value (such as `0`) at the end of the file"
        ) && d.help.matches("replace the call").count() == 1,
        "{}",
        d.help
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true } fn main() { let z: Int = 0; }"
    ));
}

// a unit call inside an operator whose result conflicts with the value
// position names the outer position's type.
#[test]
fn unit_call_in_conflicting_operator_names_the_outer_type() {
    let d = parse_err("fn u(x: Int) {} fn main() { let z: Bool = 1 + u(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "add `)` to close the call, write `;` after it, move the call before the statement, and replace the expression with a value of type `Bool` (such as `true`) at the end of the file"
        ) && !d.help.contains("write an expression of type `Int`"),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { u(1); let z: Bool = true; }"
    ));

    let d = parse_err("fn u(x: Int) {} fn main() { let z: Int = !u(1");
    assert!(
        d.help.contains(
            "move the call before the statement, and replace the expression with a value of type `Int` (such as `0`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { u(1); let z: Int = 0; }"
    ));

    let d = parse_err("fn u(x: Int) {} fn take(x: Bool) {} fn main() { take(1 + u(1");
    assert!(
        d.help.contains(
            "pass a value of type `Bool` such as `false` instead, add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file"
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {} fn take(x: Bool) {} fn main() { u(1); take(true); }"
    ));

    let d = parse_err("fn u(x: Int) {} fn f() -> Bool { 1 + u(1");
    assert!(
        d.help.contains(
            "move the call before the statement, and replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `}`."
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn u(x: Int) {} fn f() -> Bool { u(1); true }\nfn main() { }"
    ));
}

// a value tail is checked against the declared return type: an operator
// whose result conflicts with it names the whole-expression replacement.
#[test]
fn value_tail_operator_conflict_names_the_declared_type() {
    let d = parse_err("fn n(x: Int) -> Int { x } fn f() -> Bool { 1 + n(1");
    assert_eq!(d.code, codes::E0201);
    assert!(
        d.help.contains(
            "add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `}`."
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn f() -> Bool { true }\nfn main() { }"
    ));

    let d = parse_err("fn b(x: Int) -> Bool { true } fn f() -> Int { 1 + b(1");
    assert!(
        d.help.contains(
            "add `)` to close the argument list, then replace the call with an `Int` value (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `}`."
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true } fn f() -> Int { 0 }\nfn main() { }"
    ));

    let d = parse_err("fn n(x: Int) -> Int { x } fn f() -> Bool { 1 + n(1,");
    assert!(
        d.help.contains(
            "remove the `,` after the last argument, add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `}`."
        ),
        "{}",
        d.help
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn f() -> Bool { true }\nfn main() { }"
    ));
}

// a grouped value tail names the inner replacement once: the tail text
// already names it, so the prefix is not repeated, and a unit call in the
// group still names the `print(...);` replacement.
#[test]
fn grouped_tail_replacement_is_named_once() {
    let d = parse_err("fn f() -> Bool { (1");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.help,
        "replace the value inside the parentheses with an expression of type `Bool` (such as `true`), write `)` to close the parenthesised expression, and close the block with `}`."
    );
    assert!(checks("fn f() -> Bool { (true) }\nfn main() { }"));

    let d = parse_err("fn f() -> Int { (true");
    assert_eq!(
        d.help,
        "replace the value inside the parentheses with an expression of type `Int` (such as `0`), write `)` to close the parenthesised expression, and close the block with `}`."
    );
    assert!(checks("fn f() -> Int { (0) }\nfn main() { }"));

    let d = parse_err("fn n(x: Int) -> Int { x } fn f() -> Bool { (n(1)");
    assert_eq!(
        d.help,
        "replace the value inside the parentheses with an expression of type `Bool` (such as `true`), write `)` to close the parenthesised expression, and close the block with `}`."
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn f() -> Bool { (true) }\nfn main() { }"
    ));

    let d = parse_err("fn f() -> Bool { (print(1)");
    assert_eq!(
        d.help,
        "replace the unfinished parenthesised expression with `print(...);`, then write a tail value of type `Bool` (such as `true`) and close the block with `}`."
    );
    assert!(checks("fn f() -> Bool { print(1); true }\nfn main() { }"));

    let d = parse_err("fn u(x: Int) {} fn f() -> Bool { (u(1)");
    assert_eq!(
        d.help,
        "replace the unfinished parenthesised expression with `print(...);`, then write a tail value of type `Bool` (such as `true`) and close the block with `}`."
    );
    assert!(checks(
        "fn u(x: Int) {} fn f() -> Bool { u(1); true }\nfn main() { }"
    ));
}

// A replaced enclosing call frame drops the steps inside it, and the frames
// outside it still check their positions against the replacement value: the
// inner argument and call steps are not repeated, while an outer compare step
// remains.
#[test]
fn replaced_enclosing_call_keeps_only_the_replacing_step() {
    let d = parse_err("fn b(x: Int) -> Bool { true } fn main() { let z: Int = b(b((1");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.help,
        "write `)` to close the parenthesised expression, add `)` to close the argument list, add `)` to close the argument list, then replace the call with an `Int` value (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true } fn main() { let z: Int = 0; }"
    ));

    let d = parse_err("fn b(x: Int) -> Bool { true } fn main() { let z: Int = b(b(true,");
    assert_eq!(
        d.help,
        "remove the `,` after the last argument, add `)` to close the argument list, add `)` to close the argument list, then replace the call with an `Int` value (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
    );
    assert!(checks(
        "fn b(x: Int) -> Bool { true } fn main() { let z: Int = 0; }"
    ));

    let d = parse_err(
        "fn n(x: Int) -> Int { x } fn b(x: Int) -> Bool { true } fn main() { let z: Bool = n(b(b(1",
    );
    assert_eq!(
        d.help,
        "add `)` to close the argument list, add `)` to close the argument list, then replace the call with an `Int` value (such as `0`), add `)` to close the argument list, then compare the call's result with an `Int` value (such as `== 0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn b(x: Int) -> Bool { true } fn main() { let z: Bool = n(0) == 0; }"
    ));

    let d =
        parse_err("fn n(x: Int) -> Int { x } fn b(x: Int) -> Bool { true } fn main() { if n(b(b(1");
    assert_eq!(
        d.help,
        "add `)` to close the argument list, add `)` to close the argument list, then replace the call with an `Int` value (such as `0`), add `)` to close the argument list, then compare the condition with an `Int` value (such as `== 0`) at the end of the file, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`."
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn b(x: Int) -> Bool { true } fn main() { if n(0) == 0 { } }"
    ));
}

// A trailing comma on a unit call inside a condition names the move and the
// condition replacement, and a nested unit call in a value position names
// the move before the enclosing call and the value that position owes.
#[test]
fn trailing_comma_condition_and_unit_call_completions() {
    let d = parse_err("fn u(x: Int) {} fn main() { if 1 + u(1,");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.help,
        "remove the `,` after the last argument, add `)` to close the argument list, write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1` at the end of the file, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`."
    );
    assert!(checks("fn u(x: Int) {} fn main() { u(1); if 0 < 1 { } }"));

    let d = parse_err("fn u(x: Int) {} fn main() { if 1 + u(print(1,");
    assert_eq!(
        d.help,
        "write an argument after `,` (such as `0`), add `)` to close the `print` call, move the `print(...)` statement before the condition, and pass a value such as `0` instead, add `)` to close the argument list, write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1` at the end of the file, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`."
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { print(1, 0); u(0); if 0 < 1 { } }"
    ));

    let d = parse_err("fn u(x: Int) {} fn main() { let z: Bool = u(u(1,");
    assert_eq!(
        d.help,
        "remove the `,` after the last argument, then add `)` to close the call, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead, add `)` to close the argument list, write `;` after it, move the call before the `let`, and initialize the variable with a value of type `Bool` (such as `false`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { u(1); u(0); let z: Bool = false; }"
    ));

    let d = parse_err("fn u(x: Int) {} fn main() { let z: Bool = u(1, true");
    assert_eq!(
        d.help,
        "remove the extra argument and add `)` to close the argument list, write `;` after it, move the call before the `let`, and initialize the variable with a value of type `Bool` (such as `false`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { u(1); let z: Bool = false; }"
    ));

    let d = parse_err("fn u(x: Int) {} fn main() { let z: Bool = 1 + print(1");
    assert_eq!(
        d.help,
        "add `)` to close the `print` call, write `;` after it, move the `print` before the statement, and replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { print(1); let z: Bool = true; }"
    ));

    let d = parse_err("fn u(x: Int) {} fn main() { print(u(true,");
    assert_eq!(
        d.help,
        "remove the `,` after the last argument, then replace argument 1 with a value of type `Int` (such as `0`), then add `)` to close the call, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead at the end of the file, and close the remaining open blocks or parentheses with `)`, `;` and `}`."
    );
    assert!(checks("fn u(x: Int) {} fn main() { u(0); print(0); }"));
}

// A trailing comma after an operand whose comparison result mismatches the
// parameter names the argument replacement once, not twice.
#[test]
fn trailing_comma_argument_replacement_named_once() {
    let d = parse_err("fn pair(x: Int, y: Bool) {} fn main() { pair(1 != true, ");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.help,
        "write an argument after `,` (such as `false`), then replace argument 1 with a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `)`, `;` and `}`."
    );
    assert_eq!(d.help.matches("replace argument 1").count(), 1);
    assert!(checks(
        "fn pair(x: Int, y: Bool) {} fn main() { pair(0, false); }"
    ));
}

// Replacing the whole argument names the declared parameter type, not the
// operator's operand type: `pair(true != 1,` compares a Bool with an Int,
// but the argument that stands in the `Int` slot must become an Int value.
// The same holds in nested calls and with the comparison reversed.
#[test]
fn argument_replacement_uses_the_parameter_type() {
    let cases = [
        (
            "fn pair(x: Int, y: Bool) {} fn main() { pair(true != 1, ",
            "fn pair(x: Int, y: Bool) {} fn main() { pair(0, false); }",
        ),
        (
            "fn pair(x: Int, y: Bool) {} fn main() { pair(true != 1",
            "fn pair(x: Int, y: Bool) {} fn main() { pair(0, false); }",
        ),
        (
            "fn pair(x: Int, y: Bool) {} fn main() { pair(1 == true, ",
            "fn pair(x: Int, y: Bool) {} fn main() { pair(0, false); }",
        ),
        (
            "fn take(x: Bool) {} fn main() { take(1 != true, ",
            "fn take(x: Bool) {} fn main() { take(false); }",
        ),
        (
            "fn pair(x: Int, y: Bool) {} fn main() { pair(true != 1, false",
            "fn pair(x: Int, y: Bool) {} fn main() { pair(0, false); }",
        ),
    ];
    for (source, repaired) in cases {
        let d = parse_err(source);
        assert_eq!(d.code, codes::E0201, "{source}");
        let expected = if source.contains("take(") {
            "replace argument 1 with a value of type `Bool` (such as `false`)"
        } else {
            "replace argument 1 with a value of type `Int` (such as `0`)"
        };
        assert!(d.help.contains(expected), "{source}: {}", d.help);
        assert!(
            checks(repaired),
            "the repaired program should check: {repaired}"
        );
    }
    // A comparison whose operand type matches the parameter keeps that type.
    let d = parse_err("fn pair(x: Int, y: Bool) {} fn main() { pair(1 != true, ");
    assert!(d.help.contains("`Int`"), "{}", d.help);
    assert!(checks(
        "fn pair(x: Int, y: Bool) {} fn main() { pair(0, false); }"
    ));
}

// A `print` cut off before its `(` is unit in every context, so the help
// names the move to a statement and the value the position needs instead of
// only writing `()`, which would leave E1111; a standalone statement keeps
// the plain empty-argument completion.
#[test]
fn truncated_print_names_the_value_of_its_position() {
    let cases = [
        (
            "fn main() { let x: Bool = print",
            "write `()` after `print`, write `;` after it, move the `print` before the `let`, and initialize the variable with a value of type `Bool` (such as `false`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn main() { print(); let x: Bool = false; }",
        ),
        (
            "fn main() { let mut x = 0; x = print",
            "write `()` after `print`, write `;` after it, move the `print` before the assignment, and assign a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn main() { let mut x = 0; print(); x = 0; }",
        ),
        (
            "fn main() {} fn f() -> Int { return print",
            "write `()` after `print`, write `;` after it, move the `print` before the `return`, and return a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `}`.",
            "fn main() {} fn f() -> Int { print(); return 0; }",
        ),
        (
            "fn main() { let z: Bool = 1 + print",
            "write `()` after `print`, write `;` after it, move the `print` before the statement, and replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn main() { print(); let z: Bool = true; }",
        ),
        (
            "fn main() { let x: Int = 1 + print",
            "write `()` after `print`, write `;` after it, move the `print` before the statement, and write an expression of type `Int` (such as `0`) instead at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn main() { print(); let x: Int = 1 + 0; }",
        ),
        (
            "fn main() { let x: Bool = print(",
            "add `)` to close the `print` call, write `;` after it, move the `print` before the `let`, and initialize the variable with a value of type `Bool` (such as `false`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn main() { print(); let x: Bool = false; }",
        ),
        (
            "fn main() { print(",
            "add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn main() { print(); }",
        ),
        (
            "fn take(x: Bool) {} fn main() { take(print",
            "write `()` after `print`, move the `print(...)` statement before the enclosing call, and pass a value of type `Bool` such as `false` instead, add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
            "fn take(x: Bool) {} fn main() { print(); take(false); }",
        ),
    ];
    for (source, expected, repaired) in cases {
        let d = parse_err(source);
        assert_eq!(d.code, codes::E0201, "{source}");
        assert_eq!(d.help, expected, "{source}");
        assert!(checks(repaired), "{repaired}");
    }
    let d = parse_err("fn main() { print");
    assert!(d.help.contains("write `()` after `print`"), "{}", d.help);
    assert!(checks("fn main() { print(); }"));
}

// An enclosing call frame past its declared arity names removing the extra
// argument, and an enclosing unit call feeding another call's argument names
// its move and the value that slot needs.
#[test]
fn enclosing_frame_steps_for_overfull_and_unit_calls() {
    let d = parse_err(
        "fn n(x: Int) -> Int { x } fn n2(x: Int, y: Int) -> Int { x } fn main() { let z = n2(1, 2, n(1",
    );
    assert_eq!(d.code, codes::E0201);
    assert_eq!(
        d.help,
        "add `)` to close the argument list, remove the extra argument and add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn n2(x: Int, y: Int) -> Int { x } fn main() { let z = n2(1, 2); }"
    ));

    let d = parse_err(
        "fn n(x: Int) -> Int { x } fn u(x: Int) {} fn take(x: Bool) {} fn main() { take(u(n(1",
    );
    assert_eq!(
        d.help,
        "add `)` to close the argument list, add `)` to close the argument list, write `;` after it, move the call before the enclosing call, and pass a value of type `Bool` such as `false` instead, add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
    );
    assert!(checks(
        "fn n(x: Int) -> Int { x } fn u(x: Int) {} fn take(x: Bool) {} fn main() { u(0); take(false); }"
    ));

    let d = parse_err("fn u(x: Int) {} fn main() { let z: Bool = u(u(u(1");
    assert_eq!(
        d.help,
        "add `)` to close the call, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead, add `)` to close the argument list, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead, add `)` to close the argument list, write `;` after it, move the call before the `let`, and initialize the variable with a value of type `Bool` (such as `false`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`."
    );
    assert!(checks(
        "fn u(x: Int) {} fn main() { u(1); u(0); u(0); let z: Bool = false; }"
    ));
}

// The M2 edition accepts one trailing comma in a nonempty parameter list and
// in a call argument list, while the M1 edition keeps rejecting both with the
// same E0201 a paired M1 control shows. A list that is empty or has a second
// trailing comma stays rejected in both editions.
#[test]
fn m2_edition_accepts_one_trailing_comma_in_lists() {
    // M2 accepts the trailing comma and the program checks.
    for source in [
        "fn f(a: Int,) -> Int { a }\nfn main() { print(f(1,)); }",
        "fn take(x: Int, y: Bool,) { }\nfn main() { take(1, true,); }",
        "fn main() { print(1,); }",
        "fn main() { print(\"a\", 1,); }",
    ] {
        assert!(
            m2_error(source).is_none(),
            "M2 should accept {source:?}: {:?}",
            m2_error(source)
        );
    }
    // The same sources stay rejected in M1 at the same token, and the M1
    // diagnostic text is unchanged.
    for source in [
        "fn f(a: Int,) -> Int { a }\nfn main() { print(f(1,)); }",
        "fn take(x: Int, y: Bool,) { }\nfn main() { take(1, true,); }",
        "fn main() { print(1,); }",
    ] {
        let d = parse_err(source);
        assert_eq!(d.code, codes::E0201, "{source:?}: {}", d.help);
        assert!(
            d.help.contains("a parameter name") || d.help.contains("an expression"),
            "{source:?}: {}",
            d.help
        );
    }
    // An empty list or a second trailing comma is rejected in both editions.
    for source in [
        "fn main() { print(,); }",
        "fn f(a: Int,,) -> Int { a }\nfn main() { print(f(1,,)); }",
        "fn main() { print(1,,); }",
    ] {
        let d = parse_err(source);
        assert_eq!(d.code, codes::E0201, "{source:?}: {}", d.help);
        assert_eq!(
            m2_error(source).map(|error| error.code),
            Some(codes::E0201),
            "{source:?}"
        );
    }
    // A list without a trailing comma is unchanged in M2.
    assert_eq!(
        m2_error("fn f(a: Int) -> Int { a }\nfn main() { print(f(1)); }").map(|error| error.code),
        None
    );
}
// The M2 edition requires the semicolon on `return`, `break` and
// `continue` even directly before `}`; the M1 edition keeps accepting the
// omitted semicolon. Each M2 rejection is paired with the same source under
// M1, where it parses.
#[test]
fn m2_edition_requires_semicolon_before_closing_brace() {
    for (source, keyword) in [
        ("fn f() -> Int { return 1 }", "return"),
        ("fn f() { return }", "return"),
        ("fn f() { loop { break } }", "break"),
        ("fn f() { loop { continue } }", "continue"),
        ("fn main() { loop { break } }", "break"),
    ] {
        let d = parse_m2(source).expect_err("M2 should require the semicolon");
        assert_eq!(d.code, codes::E0201, "{source:?}");
        assert!(
            d.message.contains("expected `;`"),
            "{source:?}: {}",
            d.message
        );
        assert!(
            d.help.contains(&format!("write `;` after the `{keyword}`")),
            "{source:?}: {}",
            d.help
        );
        // The M1 control parses the same source unchanged.
        assert!(parse(&lex(source).expect("M1 lexes")).is_ok(), "{source:?}");
    }
    // With the semicolon written, both editions accept the statement.
    for source in [
        "fn f() -> Int { return 1; }",
        "fn f() { return; }",
        "fn f() { loop { break; } }",
        "fn f() { loop { continue; } }",
    ] {
        assert!(parse_m2(source).is_ok(), "{source:?}");
        assert!(parse(&lex(source).expect("M1 lexes")).is_ok(), "{source:?}");
    }
    // A missing semicolon before another statement stays rejected in both
    // editions with the unchanged M1 diagnostic text.
    let source = "fn f() -> Int { return 1 let x = 2; }";
    let m1 = parse(&lex(source).expect("M1 lexes")).expect_err("M1 rejects");
    let m2 = parse_m2(source).expect_err("M2 rejects");
    assert_eq!(m2.code, m1.code);
    assert_eq!(m2.message, m1.message);
    assert_eq!(m2.location, m1.location);
}
// The M2 edition rejects a comparison operator that is the direct operand of
// another comparison operator without parentheses (RFC 0007 REQ-004):
// `a == b == c`, `a < b < c` and `a < b == flag` report E0206 at the second
// comparison operator. Grouping the inner comparison, or joining two
// comparisons with `&&`, is accepted; the M1 edition keeps both left-
// associated comparisons and its E0205/E1104 behaviour unchanged.
#[test]
fn m2_edition_rejects_chained_comparisons() {
    for (source, column) in [
        ("fn main() { let x = 1 == 2 == 3; }", 28),
        ("fn main() { let x = 1 < 2 < 3; }", 27),
        ("fn main() { let x = 1 < 2 == true; }", 27),
        ("fn main() { let x = true != false != true; }", 35),
    ] {
        let d = parse_m2(source).expect_err("M2 should reject the chained comparison");
        assert_eq!(d.code, codes::E0206, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(1, column), "{source:?}");
        assert!(
            d.help.contains("group the inner comparison in parentheses"),
            "{source:?}: {}",
            d.help
        );
        // The M1 edition keeps its existing behaviour: it parses the source
        // (and the checker may report its own type mismatch).
        let m1 = parse(&lex(source).expect("M1 lexes"));
        assert!(m1.is_ok(), "{source:?}");
    }
    // Grouping the inner comparison or using `&&` is accepted under M2.
    for source in [
        "fn main() { let x = (1 == 2) == true; }",
        "fn main() { let x = (1 < 2) == true; }",
        "fn main() { let x = 1 < 2 && 2 < 3; }",
        "fn main() { let x = 1 == 1 && 2 == 2; }",
    ] {
        assert!(parse_m2(source).is_ok(), "{source:?}");
    }
}

// The M2 edition makes `if` an expression (RFC 0007 REQ-001): it parses in
// every expression position, keeps its optional `else`, and a bare `if`
// without `else` before another statement is a statement. The M1 parser
// keeps treating `if` as a statement only, so `let x = if ...` is E0201
// there. A semicolon directly after a bare M2 `if` is rejected at that
// semicolon because a block-like statement takes none.
#[test]
fn m2_edition_parses_if_expressions() {
    // A block-level value `if` with an `else` is the block's tail expression.
    assert_eq!(
        tail_m2("fn f(b: Bool) -> Int { if b { 1 } else { 2 } }"),
        "(if b -> 1, else -> 2)"
    );
    // An `else if` chain keeps every branch in order, and no `else`.
    assert_eq!(
        tail_m2("fn f(b: Bool) -> Int { if b { 1 } else if false { 2 } }"),
        "(if b -> 1, if false -> 2, no else)"
    );
    // A parenthesised value `if` is a group.
    assert_eq!(
        tail_m2("fn f(b: Bool) -> Int { (if b { 1 } else { 2 }) }"),
        "(if b -> 1, else -> 2)"
    );
    // A value `if` in an initializer, an argument, an operand and an
    // `if` condition parses, and a branch without a tail has no tail value.
    for source in [
        "fn main() { let x = if true { 1 } else { 2 }; }",
        "fn main() { let x = 1 + if true { 2 } else { 3 }; }",
        "fn main() { let x = -if true { 2 } else { 3 }; }",
        "fn take(x: Int) { }\nfn main() { take(if true { 1 } else { 2 }); }",
        "fn main() { print(if true { 1 } else { 2 }); }",
        "fn main() { if if true { true } else { false } { print(1); } }",
        "fn main() { let x = (if true { 1 } else { 2 }) + 1; }",
        "fn main() { let x = if true { return; } else { 1 }; }",
    ] {
        assert!(parse_m2(source).is_ok(), "M2 should parse {source:?}");
    }
    // A branch's statements are kept; its tail is the part after them.
    let program = parse_m2("fn f(b: Bool) -> Int { if b { let x = 2; x + 1 } else { 0 } }")
        .expect("M2 parses the branch statements");
    let tail = program.functions[0]
        .body
        .tail
        .as_ref()
        .expect("the if is the tail");
    let ExprKind::If {
        branches,
        else_block,
    } = &tail.kind
    else {
        panic!("expected an if expression: {tail:?}");
    };
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0].1.statements.len(), 1);
    assert!(branches[0].1.tail.is_some());
    assert!(
        else_block
            .as_ref()
            .is_some_and(|block| block.tail.is_some())
    );

    // A bare `if` without `else` used as a statement needs no semicolon:
    // another statement may follow it directly.
    for source in [
        "fn main() { if true { print(1); } print(2); }",
        "fn main() { let x = 1; if x == 1 { print(x); } let y = 2; print(y); }",
        "fn main() { loop { if true { break; } } }",
    ] {
        assert!(parse_m2(source).is_ok(), "M2 should parse {source:?}");
        assert!(
            parse(&lex(source).expect("M1 lexes")).is_ok(),
            "M1 should parse {source:?}"
        );
    }
    // A semicolon after a bare `if` is rejected at the semicolon under M2.
    for (source, column) in [
        ("fn main() { if true { print(1); }; }", 34),
        (
            "fn main() { if true { print(1); } else { print(2); }; }",
            53,
        ),
    ] {
        let d = parse_m2(source).expect_err("M2 should reject the semicolon");
        assert_eq!(d.code, codes::E0201, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(1, column), "{source:?}");
        assert!(d.message.contains("found `;`"), "{source:?}: {}", d.message);
    }
    // The M1 edition keeps `if` a statement: it is not an expression there.
    for source in [
        "fn main() { let x = if true { 1 } else { 2 }; }",
        "fn main() { print(if true { 1 } else { 2 }); }",
    ] {
        let d = parse_err(source);
        assert_eq!(d.code, codes::E0201, "{source:?}");
    }
    // An `if` cut off at end of file keeps the M1 completion wording: the
    // M2 parser reaches the same block and condition completions.
    let d = parse_m2("fn f(b: Bool) -> Int { if b { 1 }").expect_err("M2 rejects the open block");
    assert_eq!(d.code, codes::E0201, "{}", d.help);
}

/// Renders the tail of a value-returning function parsed under the M2
/// edition with `show`.
fn tail_m2(source: &str) -> String {
    let program = parse_m2(source).expect("source should parse under M2");
    let body = &program.functions[0].body;
    show(body.tail.as_ref().expect("function should have a tail"))
}

// Under the M2 edition a value-returning call cut off at end of file cannot be
// completed into a discarded statement, so the end-of-file help names printing
// its result rather than only closing the list (REQ-072, RFC 0007 REQ-002).
// The M1 edition keeps its unchanged completion and append action.
#[test]
fn m2_eof_help_consumes_a_value_returning_call() {
    // A zero-parameter value call in a statement position: the closing edit
    // alone would leave E1112, so no mechanical append is recorded and the
    // help names the consuming statement.
    let source = "fn one() -> Int { 1 }\nfn main() { one(";
    let d = parse_m2(source).expect_err("M2 should reject the cut-off call");
    assert_eq!(d.code, codes::E0201, "{}", d.help);
    assert!(
        d.help
            .contains("print its `Int` result in a statement `print(one(...));`"),
        "{}",
        d.help
    );
    assert!(
        d.repairs().is_empty(),
        "M2 withheld the append: {:?}",
        d.repairs()
    );
    assert!(m2_error("fn one() -> Int { 1 }\nfn main() { print(one()); }").is_none());
    // The M1 control keeps its append and short help unchanged.
    let d = parse(&lex(source).expect("M1 lexes")).expect_err("M1 rejects the cut-off call");
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Append {
            text: "); }".to_string()
        }]
    );
    assert!(
        d.help
            .contains("add `)` to close the argument list, because the call takes no arguments"),
        "{}",
        d.help
    );
    assert!(checks(&d.repairs()[0].apply(source)));

    // A value callee that still owes an argument: the missing argument plus
    // the closing and consuming step.
    let source = "fn id(x: Int) -> Int { x }\nfn main() { id(1";
    let d = parse_m2(source).expect_err("M2 should reject the cut-off call");
    assert!(
        d.help
            .contains("print its `Int` result in a statement `print(id(...));`"),
        "{}",
        d.help
    );
    assert!(
        d.help
            .contains("close the remaining open blocks or parentheses with `;` and `}`"),
        "{}",
        d.help
    );
    assert!(
        d.repairs().is_empty(),
        "M2 withheld the append: {:?}",
        d.repairs()
    );
    assert!(m2_error("fn id(x: Int) -> Int { x }\nfn main() { print(id(1)); }").is_none());

    // A trailing comma on a value call in a statement position names the
    // same consuming step.
    let source = "fn id(x: Int) -> Int { x }\nfn main() { id(1,";
    let d = parse_m2(source).expect_err("M2 should reject the trailing comma");
    assert!(
        d.help
            .contains("print its `Int` result in a statement `print(id(...));`"),
        "{}",
        d.help
    );
    assert!(m2_error("fn id(x: Int) -> Int { x }\nfn main() { print(id(1)); }").is_none());

    // A unit callee in the same position needs no consuming step; the append
    // stays available under M2.
    let source = "fn log() { }\nfn main() { log(";
    let d = parse_m2(source).expect_err("M2 should reject the cut-off call");
    assert!(!d.help.contains("print its"), "{}", d.help);
    assert!(
        !d.repairs().is_empty(),
        "a unit call keeps the append under M2"
    );

    // A value call as the tail expression of `main`: the call stays the tail
    // and printing it is named.
    let d = parse_m2("fn one() -> Int { 1 }\nfn main() { one()")
        .expect_err("M2 should reject the open block");
    assert!(
        d.help
            .contains("print the call's `Int` result with `print(one(...))`"),
        "{}",
        d.help
    );
    assert!(m2_error("fn one() -> Int { 1 }\nfn main() { print(one()) }").is_none());
    // The same tail inside a unit function.
    let d = parse_m2("fn one() -> Int { 1 }\nfn helper() { one()")
        .expect_err("M2 should reject the open block");
    assert!(
        d.help
            .contains("print the call's `Int` result with `print(one(...))`"),
        "{}",
        d.help
    );
    // A value call as the tail of a value-returning function names printing
    // it before the tail value.
    let d = parse_m2("fn one() -> Int { 1 }\nfn f() -> Int { one()")
        .expect_err("M2 should reject the open block");
    assert!(
        d.help
            .contains("print its `Int` result in a statement `print(one(...));`"),
        "{}",
        d.help
    );
    // The M1 control keeps its existing wording.
    let d = parse(&lex("fn one() -> Int { 1 }\nfn main() { one()").expect("M1 lexes"))
        .expect_err("M1 rejects the open block");
    assert!(
        d.help
            .contains("write `;` after the call and close the block with `}`"),
        "{}",
        d.help
    );
}

// The M2 edition adds the explicit `discard expr;` statement and makes
// `discard` a reserved word there (RFC 0007 REQ-002). A `discard` statement
// ends with `;` even directly before `}` (REQ-003), `discard;` and `discard }`
// request an expression, a value-returning call in the expression is kept,
// and `discard` cannot name a function, parameter, binding or assignment
// target. The M1 edition keeps `discard` an ordinary identifier.
#[test]
fn m2_edition_parses_discard_statements() {
    // An explicit discard statement holds the expression it consumes.
    let program = parse_m2("fn one() -> Int { 1 }\nfn main() { discard one(); }")
        .expect("M2 should parse the discard statement");
    let Stmt::Discard { expr, kw_loc } = &program.functions[1].body.statements[0] else {
        panic!("expected a discard statement");
    };
    assert_eq!(*kw_loc, Location::new(2, 13));
    assert!(matches!(&expr.kind, ExprKind::Call { name, .. } if name == "one"));
    assert_eq!(expr.location, Location::new(2, 21));
    assert!(program.functions[1].body.tail.is_none());

    // Every expression form parses after `discard`.
    for source in [
        "fn one() -> Int { 1 }\nfn main() { discard one(); }",
        "fn one() -> Int { 1 }\nfn main() { discard one() + 1; }",
        "fn one() -> Int { 1 }\nfn main() { discard (one()); }",
        "fn main() { let x = 1; discard x; }",
        "fn main() { discard if true { 1 } else { 2 }; }",
        "fn main() { discard -1; }",
        "fn main() { if true { discard 1; } }",
        "fn main() { while false { discard 1; } }",
        "fn main() { loop { discard 1; break; } }",
    ] {
        assert!(parse_m2(source).is_ok(), "M2 should parse {source:?}");
    }

    // `discard;` and `discard }` request an expression after the keyword.
    for (source, column) in [
        ("fn main() { discard; }", 20),
        ("fn main() { discard }", 21),
    ] {
        let d = parse_m2(source).expect_err("M2 should reject an empty discard");
        assert_eq!(d.code, codes::E0201, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(1, column), "{source:?}");
        assert!(
            d.message.contains("expected an expression after `discard`"),
            "{source:?}: {}",
            d.message
        );
        assert!(
            d.help.contains("write an expression after `discard`"),
            "{source:?}: {}",
            d.help
        );
    }
    // A `discard` cut off right after the keyword names the expression and
    // the statement's `;`, and still closes the open blocks.
    let d = parse_m2("fn main() { discard").expect_err("M2 should reject the cut-off discard");
    assert_eq!(d.code, codes::E0201);
    assert!(d.message.contains("found end of file"), "{}", d.message);
    assert!(
        d.help
            .contains("write an expression and `;` for the `discard` statement"),
        "{}",
        d.help
    );
    assert!(
        d.help
            .contains("close the remaining open blocks or parentheses with `}`"),
        "{}",
        d.help
    );
    assert!(
        d.repairs().is_empty(),
        "the cut-off discard must not append: {:?}",
        d.repairs()
    );

    // A `discard` statement is a simple statement: the `;` is required even
    // directly before `}`, and another statement cannot follow without it.
    for (source, column) in [
        ("fn main() { discard one() }", 27),
        ("fn main() { discard one() let x = 1; }", 27),
    ] {
        let d = parse_m2(source).expect_err("M2 should require the discard semicolon");
        assert_eq!(d.code, codes::E0201, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(1, column), "{source:?}");
        assert!(
            d.message.contains("expected `;`"),
            "{source:?}: {}",
            d.message
        );
    }
    // `discard` is a reserved word in M2: it cannot name a function, a
    // parameter, a `let` binding or an assignment target, nor be read as an
    // expression or passed as a `print` argument.
    for (source, line, column) in [
        ("fn discard() {}", 1, 4),
        ("fn f(discard: Int) {}", 1, 6),
        ("fn main() { let discard = 1; }", 1, 17),
        ("fn main() { discard = 1; }", 1, 13),
        ("fn main() { let x = discard; }", 1, 21),
        ("fn main() { print(discard); }", 1, 19),
    ] {
        let d = parse_m2(source).expect_err("M2 should reject discard as a name");
        assert_eq!(d.code, codes::E0201, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(line, column), "{source:?}");
        assert!(
            d.message.contains("found reserved word `discard`"),
            "{source:?}: {}",
            d.message
        );
        assert!(
            d.reason
                .contains("`discard` is a reserved word in the M2 edition"),
            "{source:?}: {}",
            d.reason
        );
        assert!(
            d.help
                .contains("rename the identifier to a name other than `discard`"),
            "{source:?}: {}",
            d.help
        );
        // The M1 control keeps `discard` an ordinary identifier.
        assert!(parse(&lex(source).expect("M1 lexes")).is_ok(), "{source:?}");
    }

    // `discard` is not a keyword in M1: a function and a call named
    // `discard` parse there unchanged.
    let program = parse(&lex("fn discard() {} fn main() { discard(); }").expect("M1 lexes"))
        .expect("M1 keeps discard an ordinary name");
    assert_eq!(program.functions[0].name, "discard");
}

// The M2 edition makes a block an expression in every value position
// (RFC 0007 REQ-001): `{ ... tail }` produces its tail, so a value block
// appears in an initializer, an operand, an argument, a condition and a
// return operand, and as a block tail. A bare block before other code is a
// statement with no terminator, a semicolon directly after a block
// expression is rejected at that semicolon, and an empty block is a block
// expression with no tail. The M1 parser keeps rejecting a block where an
// expression is expected.
#[test]
fn m2_edition_parses_value_blocks() {
    // A block as the function tail is a block expression.
    assert_eq!(tail_m2("fn f() -> Int { { 1 } }"), "{ 1 }");
    // Every value position accepts a value block, and a block with its own
    // bindings keeps them in the tree.
    for source in [
        "fn main() { let x = { 1 }; print(x); }",
        "fn main() { let x = { let y = 2; y }; print(x); }",
        "fn main() { let x = { 1 } + 2; print(x); }",
        "fn main() { let x = -{ 1 }; print(x); }",
        "fn take(x: Int) { }\nfn main() { take({ 1 }); }",
        "fn main() { print({ 1 }); }",
        "fn main() { if { true } { print(1); } }",
        "fn f() -> Int { return { 1 }; }\nfn main() { print(f()); }",
        "fn f() -> Int { if true { { 1 } } else { { 2 } } }\nfn main() { print(f()); }",
        "fn main() { let x = ({ 1 }) + 2; print(x); }",
        "fn main() { let x = { }; }",
    ] {
        assert!(parse_m2(source).is_ok(), "M2 should parse {source:?}");
    }
    // A block statement before another statement needs no terminator. The
    // M1 control keeps its nested-block statement parse for the same
    // sources.
    for source in [
        "fn main() { { 1 } }",
        "fn main() { { 1 } print(2); }",
        "fn main() { { 1 } let x = 2; }",
    ] {
        assert!(parse_m2(source).is_ok(), "M2 should parse {source:?}");
        assert!(
            parse(&lex(source).expect("M1 lexes")).is_ok(),
            "the M1 control keeps parsing {source:?}"
        );
    }
    // A semicolon directly after a block expression is rejected at that
    // semicolon under M2: a block-like expression takes no semicolon.
    let d = parse_m2("fn main() { { 1 }; }").expect_err("M2 should reject the semicolon");
    assert_eq!(d.code, codes::E0201, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 18));
    assert!(d.message.contains("found `;`"), "{}", d.message);
    // The M1 parser rejects a block where an expression is expected.
    for source in [
        "fn main() { let x = { 1 }; }",
        "fn main() { let x = { }; }",
        "fn main() { print({ 1 }); }",
    ] {
        let d = parse_err(source);
        assert_eq!(d.code, codes::E0201, "{source:?}");
    }
    // An incomplete block expression at end of file reports the open block.
    let d = parse_m2("fn main() { let x = { 1").expect_err("M2 rejects the open block");
    assert_eq!(d.code, codes::E0201, "{}", d.help);
}

// The M2 edition makes parentheses affect grouping only, never validity
// (RFC 0007 REQ-011): a parenthesised call or `print` is an expression
// statement like the unwrapped call, while a block-like `if` or block keeps
// its statement rule and its semicolon rejection through outer parentheses. A
// non-call expression statement stays E0202 in both editions, and the M1
// control keeps rejecting a parenthesised call with E0202 at the opening
// parenthesis.
#[test]
fn m2_edition_grouping_preserves_statement_validity() {
    for source in [
        "fn main() { (print(1)); }",
        "fn main() { ((print(1))); }",
        "fn g() { } fn main() { (g()); }",
        "fn g() { } fn main() { ((g())); }",
        "fn one() -> Int { 1 } fn main() { (one()); }",
        "fn main() { (print(1)); print(2); }",
        "fn main() { (print(1)) }",
        "fn main() { (if true { print(1); } else { print(2); }) print(3); }",
        "fn main() { ({ print(1); }) print(2); }",
    ] {
        assert!(
            parse_m2(source).is_ok(),
            "M2 should parse {source:?}: {:?}",
            parse_m2(source).err()
        );
    }
    // The parsed statement keeps the parenthesised expression.
    let program =
        parse_m2("fn main() { (print(1)); }").expect("M2 should parse the grouped print statement");
    let Stmt::Expr { expr } = &program.functions[0].body.statements[0] else {
        panic!("expected an expression statement");
    };
    assert!(
        matches!(&expr.kind, ExprKind::Paren(inner) if matches!(inner.kind, ExprKind::Print { .. }))
    );

    // A non-call expression statement is E0202 in both editions, grouped or
    // not.
    for source in [
        "fn main() { (1 + 2); }",
        "fn main() { (x); }",
        "fn main() { (\"a\"); }",
    ] {
        let d = parse_m2(source).expect_err("M2 should reject a non-call statement");
        assert_eq!(d.code, codes::E0202, "{source:?}: {}", d.help);
    }

    // A semicolon after a parenthesised block-like expression is rejected at
    // that semicolon, like the bare form.
    for source in [
        "fn main() { (if true { print(1); }); }",
        "fn main() { ({ 1 }); }",
    ] {
        let d = parse_m2(source).expect_err("M2 should reject the semicolon");
        assert_eq!(d.code, codes::E0201, "{source:?}: {}", d.help);
        assert!(d.message.contains("found `;`"), "{source:?}: {}", d.message);
    }

    // The M1 control keeps rejecting a parenthesised call with E0202 at the
    // opening parenthesis and the unchanged message and help.
    for (source, column) in [
        ("fn main() { (print(1)); }", 13),
        ("fn main() { ((print(1))); }", 13),
        ("fn g() { } fn main() { (g()); }", 24),
    ] {
        let d = parse_err(source);
        assert_eq!(d.code, codes::E0202, "{source:?}");
        assert_eq!(d.location, Location::new(1, column), "{source:?}");
        assert_eq!(
            d.message, "only a call may be used as an expression statement",
            "{source:?}"
        );
        assert!(
            d.help.contains("remove the parentheses around the call"),
            "{source:?}: {}",
            d.help
        );
    }
}

// M2 step 05: `record Name { field: Type, ... }` is a top-level declaration
// under the M2 edition, with one trailing comma allowed in the field list
// (RFC 0007 REQ-006). `record` is a reserved word there, while the M1
// edition keeps it an ordinary identifier and rejects the declaration as
// syntax.
#[test]
fn m2_edition_parses_record_declarations() {
    let program =
        parse_m2("record Point { x: Int, y: Bool, }\nrecord Wrap { p: Point }\nfn main() { }\n")
            .expect("M2 should parse record declarations");
    assert_eq!(program.records.len(), 2);
    let point = &program.records[0];
    assert_eq!(point.name, "Point");
    assert_eq!(point.name_loc, Location::new(1, 8));
    let fields: Vec<(&str, Type)> = point
        .fields
        .iter()
        .map(|field| (field.name.as_str(), field.ty))
        .collect();
    assert_eq!(fields, vec![("x", Type::Int), ("y", Type::Bool)]);
    assert_eq!(point.fields[1].name_loc, Location::new(1, 24));
    let wrap = &program.records[1];
    assert_eq!(
        wrap.fields[0].ty,
        Type::Record("Point", Location::new(2, 18))
    );
    assert_eq!(wrap.fields[0].ty.name(), "Point");

    // An empty field list, a missing type and a non-name are syntax errors.
    for source in [
        "record P { }\nfn main() { }",
        "record P { x: }\nfn main() { }",
        "record P { x: Int\nfn main() { }",
        "record print { x: Int }\nfn main() { }",
    ] {
        let d = parse_m2(source).expect_err("M2 should reject the record syntax");
        assert_eq!(d.code, codes::E0201, "{source:?}: {}", d.message);
    }

    // `record` is reserved under M2 and an ordinary name under M1.
    for source in [
        "fn record() { }\nfn main() { }",
        "fn main() { let record = 1; }",
        "fn main() { let record: Int = 1; }",
        "fn f(record: Int) { }\nfn main() { }",
        "record record { x: Int }\nfn main() { }",
        "fn main() { let x = record; }",
    ] {
        let d = parse_m2(source).expect_err("M2 should reserve `record`");
        assert_eq!(d.code, codes::E0201, "{source:?}: {}", d.message);
        assert!(
            d.message.contains("reserved word `record`"),
            "{source:?}: {}",
            d.message
        );
    }
    assert_eq!(
        parse_ok("fn record() -> Int { 1 }\nfn main() { print(record()); }")
            .functions
            .len(),
        2
    );

    // The M1 control rejects a record declaration as a top-level syntax
    // error at `record`.
    let d = parse_err("record Point { x: Int }\nfn main() { }");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::new(1, 1));
    assert_eq!(
        d.message,
        "expected a function definition starting with `fn`, found identifier `record`"
    );
}

// M2 step 05: a named list starts with `id :` and parses as a record
// construction; `.field` is a postfix projection binding tighter than unary
// and binary operators, and chains left to right. The M1 edition keeps `.`
// an unexpected character and rejects the named list at its colon.
#[test]
fn m2_edition_parses_record_construction_and_fields() {
    let program = parse_m2("fn main() {\n    let p = Point(x: 1, y: false,);\n    p.x\n}\n")
        .expect("M2 should parse a record constructor");
    let main = &program.functions[0];
    let Stmt::Let { init, .. } = &main.body.statements[0] else {
        panic!("expected a let statement");
    };
    let ExprKind::Construct {
        name,
        fields,
        close_loc,
        ..
    } = &init.kind
    else {
        panic!("expected a record construction: {init:?}");
    };
    assert_eq!(name, "Point");
    assert_eq!(close_loc, &Location::new(2, 34));
    let shown: Vec<String> = fields
        .iter()
        .map(|field| format!("{}: {}", field.name, show(&field.value)))
        .collect();
    assert_eq!(shown, vec!["x: 1", "y: false"]);
    let tail = main.body.tail.as_ref().expect("main should have a tail");
    let ExprKind::Field { name, base, .. } = &tail.kind else {
        panic!("expected a field projection: {tail:?}");
    };
    assert_eq!(name, "x");
    assert!(matches!(base.kind, ExprKind::Var { .. }));

    // Postfix projections bind tighter than unary and binary operators and
    // chain left to right.
    let m2_tail = |source: &str| {
        let program = parse_m2(source).expect("source should parse under M2");
        show(
            program.functions[0]
                .body
                .tail
                .as_ref()
                .expect("function should have a tail"),
        )
    };
    assert_eq!(m2_tail("fn f() -> Int { -p.x }"), "(-p.x)");
    assert_eq!(m2_tail("fn f() -> Int { p.x + 1 }"), "(p.x + 1)");
    assert_eq!(m2_tail("fn f() -> Bool { !p.flag }"), "(!p.flag)");
    assert_eq!(m2_tail("fn f() -> Int { p.inner.x }"), "p.inner.x");

    // A positional list stays a call, and a named list on any name parses
    // as a construction; the checker tells them apart.
    let positional = parse_m2("fn f() -> Int { Point(1, 2) }").expect("parses");
    let tail = positional.functions[0].body.tail.as_ref().expect("tail");
    assert!(matches!(tail.kind, ExprKind::Call { .. }));
    let named = parse_m2("fn f() -> Int { f(x: 1) }").expect("parses");
    let tail = named.functions[0].body.tail.as_ref().expect("tail");
    assert!(matches!(tail.kind, ExprKind::Construct { .. }));

    // A cut-off construction reports end of file at the open list.
    let d = parse_m2("fn main() { let p = Point(x: 1").expect_err("M2 rejects the open list");
    assert_eq!(d.code, codes::E0201);

    // The M1 control keeps `.` an unexpected character and rejects the
    // named list at its colon.
    let d = lex("fn main() { let p = 1; p.x }").expect_err("M1 rejects the dot");
    assert_eq!(d.code, codes::E0101);
    assert_eq!(d.location, Location::new(1, 25));
    let d = parse_err("fn main() { let p = Point(x: 1); }");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::new(1, 28));
}

// M2 step 06: `variant` declarations, `::` case constructors, `Option<T>`
// annotations and `match` expressions parse under M2; `variant` and `match`
// are reserved in M2 only, and M1 rejects every new token form.
#[test]
fn m2_edition_parses_result_types_and_question_mark() {
    let edition = Edition::M2;
    let src = "variant E { Bad, Worse }\nfn f(x: Int) -> Result<Int, E> { Result::Ok(x) }\nfn g() -> Result<Int, E> { let y = f(1)?; return f(y)?; }\nfn main() { }\n";
    let tokens = crate::lexer::lex_with_edition(src, edition).expect("lexes");
    let program = parse_with_edition(&tokens, edition).expect("parses Result and ?");
    assert_eq!(program.functions.len(), 3);
    match program.functions[0].return_type {
        Some(Type::Result(ok, err, _)) => {
            assert_eq!(*ok, Type::Int);
            assert_eq!(err.name(), "E");
        }
        other => panic!("expected Result<Int, E>, got {other:?}"),
    }

    let nested = "fn f(x: Int) -> Result<Option<Int>, E> { Result::Ok(Option::Some(x)) }\n";
    let tokens2 = crate::lexer::lex_with_edition(nested, edition).expect("lexes nested");
    let p2 = parse_with_edition(&tokens2, edition).expect("parses nested Result<Option<Int>, E>");
    assert!(matches!(
        p2.functions[0].return_type,
        Some(Type::Result(..))
    ));

    let m1_tok = crate::lexer::lex_with_edition("fn main() { let x = f()?; }", Edition::M1);
    assert_eq!(m1_tok.err().map(|d| d.code), Some(codes::E0101));
}

#[test]
fn option_ast_inner_types_are_interned_across_parses() {
    // P2-05: parsing Option<T> annotations repeatedly must not Box::leak a
    // fresh inner Type allocation on every parse.
    let mut ptrs = Vec::new();
    for _ in 0..5 {
        let src = "fn f(x: Option<Bool>) -> Int { 1 }\nfn main() { }\n";
        let edition = crate::edition::Edition::M2;
        let tokens = crate::lexer::lex_with_edition(src, edition).expect("lexes");
        let program = crate::parser::parse_with_edition(&tokens, edition).expect("parses");
        let param = &program.functions[0].params[0];
        let ty = param.ty;
        match ty {
            Type::Option(inner, _) => {
                assert_eq!(*inner, Type::Bool);
                ptrs.push(inner as *const Type as usize);
            }
            other => panic!("expected Option type, got {other:?}"),
        }
    }
    assert!(
        ptrs.windows(2).all(|w| w[0] == w[1]),
        "Option<T> inner Type pointers must be interned, got {ptrs:?}"
    );
}

#[test]
fn m2_edition_parses_variants_options_and_match() {
    let source = "variant Color { Red, Green, Blue(Int), }\nfn pick(o: Option<Int>) -> Int {\n    match o {\n        Option::Some(n) => { n },\n        Option::None => { 0 },\n    }\n}\nfn main() { let c = Color::Blue(3); }\n";
    let program = parse_m2(source).expect("M2 should parse variants and match");
    assert_eq!(program.variants.len(), 1);
    let v = &program.variants[0];
    assert_eq!(v.name, "Color");
    assert_eq!(v.cases.len(), 3);
    assert_eq!(v.cases[2].name, "Blue");
    assert_eq!(v.cases[2].payload, Some((Type::Int, Location::new(1, 34))));

    let pick = &program.functions[0];
    let tail = pick.body.tail.as_ref().expect("match tail");
    let ExprKind::Match {
        scrutinee,
        arms,
        kw_loc,
        ..
    } = &tail.kind
    else {
        panic!("expected match expression, got {tail:?}");
    };
    assert_eq!(kw_loc, &Location::new(3, 5));
    assert!(matches!(scrutinee.kind, ExprKind::Var { .. }));
    assert_eq!(arms.len(), 2);
    assert!(matches!(
        arms[0].pattern.kind,
        PatternKind::Case {
            parenthesised: true,
            ..
        }
    ));

    // Option<T> annotation in params, returns and let.
    let p2 = parse_m2(
        "fn f(x: Option<Bool>) -> Option<Int> { let y: Option<Int> = Option::None; Option::Some(x = y) }\n",
    );
    assert!(p2.is_err(), "assignment inside Some is not an expression");
    let ok = parse_m2("fn f(x: Option<Bool>) -> Option<Int> { let y: Option<Int> = Option::None; Option::Some(1) }\nfn main() { }\n")
        .expect("Option types in signatures and annotations");
    match ok.functions[0].params[0].ty {
        Type::Option(inner, _) => assert_eq!(*inner, Type::Bool),
        other => panic!("expected Option<Bool>, got {other:?}"),
    }

    // Negative Int patterns and Bool patterns.
    let ok3 = parse_m2("fn f(n: Int) -> Int { match n { 0 => { 0 }, -1 => { 1 }, _ => { 2 }, } }\nfn g(b: Bool) -> Int { match b { true => { 1 }, false => { 0 }, } }\nfn main() { }\n")
        .expect("Int and Bool match patterns");
    assert_eq!(ok3.functions.len(), 3);

    // Syntax errors: bare identifier pattern, missing `=>`, empty arm list,
    // trailing comma without `}` (two commas), empty variant case list.
    for bad in [
        "fn main() { match x { y => { 1 }, } }",
        "fn main() { match x { _ { 1 } } }",
        "fn main() { match x {} }",
        "fn main() { match x { _ => { 1 },, } }",
        "variant V { } fn main() { }",
        "fn main() { let x = Option<; }",
    ] {
        let d = parse_m2(bad).expect_err("expected syntax rejection");
        assert_eq!(d.code, codes::E0201, "{bad}: {}", d.message);
    }

    // Reserved words in M2, ordinary identifiers in M1.
    for src in [
        "fn variant() {}\nfn main() { }",
        "fn match() {}\nfn main() { }",
        "fn main() { let variant = 1; }",
        "fn main() { let match = 1; }",
    ] {
        let d = parse_m2(src).expect_err("reserved under M2");
        assert_eq!(d.code, codes::E0201);
        assert!(d.message.contains("reserved word"), "{}", d.message);
        let ok_m1 = parse_ok(src);
        let expected_fns = if src.starts_with("fn variant") || src.starts_with("fn match") {
            2
        } else {
            1
        };
        assert_eq!(ok_m1.functions.len(), expected_fns);
    }

    // M1 controls: `variant` top level is E0201 at line 1 col 1; `::` lexes as
    // two `:` tokens and is rejected at the first colon (column 22).
    let d = parse_err("variant C { A }\nfn main() { }");
    assert_eq!(d.code, codes::E0201);
    assert_eq!(d.location, Location::new(1, 1));
    let m1_colon_source = "fn main() { let x = A::B; }";
    let d2 = parse_err(m1_colon_source);
    assert_eq!(d2.code, codes::E0201);
    let first_colon = m1_colon_source.find("::").expect("has ::") + 1;
    assert_eq!(
        d2.location,
        Location::new(1, first_colon as u64),
        "{}",
        d2.message
    );
    let d3 = lex("fn main() { let x = 1; }").expect("lex");
    assert!(parse(&d3).is_ok());
}

#[test]
fn m2_field_and_propagate_spans_cover_last_token() {
    let src = concat!(
        "record Point { x: Int, y: Int }\n",
        "variant ParseError { Bad }\n",
        "fn get(b: Bool) -> Result<Point, ParseError> { Result::Ok(Point(x: 1, y: 2)) }\n",
        "fn f(p: Point, b: Bool) -> Int {\n",
        "    let a = p.x;\n",
        "    let c = (p).y;\n",
        "    let d = get(b)?.x;\n",
        "    a + c + d\n",
        "}\n",
        "fn main() {}\n",
    );
    let program = parse_m2(src).expect("field access program parses");
    assert_eq!(program.functions[1].name, "f");
    let body = &program.functions[1].body;
    let slice_of = |e: &Expr| &src[e.span.start..e.span.end];

    let init_of = |i: usize| match &body.statements[i] {
        Stmt::Let { init, .. } => init,
        other => panic!("expected let statement, got {other:?}"),
    };
    assert_eq!(slice_of(init_of(0)), "p.x");
    assert_eq!(slice_of(init_of(1)), "(p).y");
    assert_eq!(slice_of(init_of(2)), "get(b)?.x");

    let d_init = init_of(2);
    let ExprKind::Field { base, name, .. } = &d_init.kind else {
        panic!("expected field projection, got {d_init:?}");
    };
    assert_eq!(name, "x");
    assert_eq!(&src[base.span.start..base.span.end], "get(b)?");
    let x_pos = src.rfind("?.x").expect("contains ?.x") + 2;
    assert_eq!(d_init.span.end, x_pos + 1, "span ends after field name `x`");
}

#[test]
fn m2_edition_parses_copy_bounded_generic_functions() {
    let src = concat!(
        "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T { if first { left } else { right } }\n",
        "fn wrap<T: Copy>(v: Option<T>) -> Option<T> { v }\n",
        "fn concrete(a: Int) -> Int { a }\n",
        "fn main() {}\n",
    );
    let program = parse_m2(src).expect("generic functions parse under M2");
    assert_eq!(program.functions.len(), 4);
    let choose = &program.functions[0];
    let tp = choose
        .type_param
        .as_ref()
        .expect("choose has a type parameter");
    assert_eq!(tp.name, "T");
    assert_eq!(choose.params.len(), 3);
    assert!(matches!(choose.params[0].ty, Type::Record(name, _) if name == "T"));
    assert!(matches!(choose.params[1].ty, Type::Record(name, _) if name == "T"));
    assert_eq!(choose.params[2].ty, Type::Bool);
    assert!(matches!(choose.return_type, Some(Type::Record(name, _)) if name == "T"));

    let wrap = &program.functions[1];
    assert_eq!(wrap.type_param.as_ref().map(|p| p.name.as_str()), Some("T"));
    assert!(matches!(wrap.params[0].ty, Type::Option(_, _)));

    assert!(program.functions[2].type_param.is_none());
    assert!(program.functions[3].type_param.is_none());

    // M1 keeps `<` after a function name invalid with E0201.
    let m1 = parse_err("fn choose<T: Copy>(left: T) -> T { left }\nfn main() {}");
    assert_eq!(m1.code, codes::E0201);
}

#[test]
fn m2_generic_function_syntax_rejects_bad_bounds_and_arity() {
    for src in [
        "fn f<T: Copy, U: Copy>(a: T, b: U) {}\nfn main() {}",
        "fn f<T: Clone>(a: T) {}\nfn main() {}",
        "fn f<T>(a: T) {}\nfn main() {}",
        "fn f<>(a: Int) {}\nfn main() {}",
        "fn f<T: Copy U: Copy>(a: T) {}\nfn main() {}",
    ] {
        let d = parse_m2(src).expect_err("invalid generic syntax is rejected");
        assert_eq!(d.code, codes::E0201, "for {src}: {d:?}");
    }
}

#[test]
fn m2_parses_str_parameter_types_only() {
    let src =
        "fn parse(text: Str) -> Int { byte_len(text) }\nfn main() { print(parse(\"42\")); }\n";
    let tokens = lex_with_edition(src, Edition::M2).expect("lexes in M2");
    let program = parse_with_edition(&tokens, Edition::M2).expect("Str parameter parses in M2");
    assert!(matches!(program.functions[0].params[0].ty, Type::Str(_)));

    // M1 rejects `Str` in type position with E0201 and keeps `<` / literals unchanged.
    let m1_err = parse_err("fn parse(text: Str) -> Int { 1 }\nfn main() {}\n");
    assert_eq!(m1_err.code, codes::E0201);
}
