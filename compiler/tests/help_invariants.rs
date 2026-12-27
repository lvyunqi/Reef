//! Combinatorial invariants over diagnostic help text.
//!
//! Each prefix is compiled through the library pipeline and, when it is
//! rejected, its help text is checked for malformed or contradictory wording:
//! an edit that is asked for twice, two replacement steps that discard each
//! other, missing punctuation or unbalanced code spans. The matrices pair
//! declarations, statement heads and cut-off tails or nested operators, and a
//! fixed-seed random program generator, half of them truncated, checks the
//! diagnostic field rules on every rejected program as well.

use reef::lexer::lex;
use reef::parser::parse;
use reef::sema::check;

fn help_of(source: &str) -> Option<String> {
    match lex(source) {
        Ok(tokens) => match parse(&tokens) {
            Ok(program) => match check(&program) {
                Ok(_) => None,
                Err(diagnostic) => Some(diagnostic.help),
            },
            Err(diagnostic) => Some(diagnostic.help),
        },
        Err(diagnostic) => Some(diagnostic.help),
    }
}

fn problems(help: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    let expression = "replace the expression with a value";
    let inner = "replace the value inside the parentheses";
    if help.matches(inner).count() > 1 {
        out.push("inner replacement named twice");
    }
    if help.contains(inner) && help.contains("replace the unfinished parenthesised expression") {
        out.push("inner and unfinished replacement together");
    }
    if help.contains(expression) {
        if help.contains("replace the call") {
            out.push("call replacement beside expression replacement");
        }
        if help.contains("replace argument") {
            out.push("argument replacement beside expression replacement");
        }
        if help.contains("compare the call's result") {
            out.push("comparison beside expression replacement");
        }
        if help.contains("write an expression of type") {
            out.push("operand write beside expression replacement");
        }
        if help.matches(expression).count() > 1 {
            out.push("expression replacement named twice");
        }
    }
    if help.contains("replace the call") && help.matches("replace the call").count() > 1 {
        out.push("call replacement named twice");
    }
    if help.matches("replace argument 1").count() > 1 {
        out.push("argument replacement named twice");
    }
    if help.matches("replace argument 2").count() > 1 {
        out.push("argument replacement named twice");
    }
    if help.contains("replace the condition") && help.contains("compare the call's result") {
        out.push("condition replacement beside call comparison");
    }
    if help.contains("replace the condition") && help.contains("compare the condition") {
        out.push("condition replacement beside condition comparison");
    }
    if help.matches("move the call before the condition").count() > 1 {
        out.push("condition move named twice");
    }
    if help
        .matches("move the `print` statement before the condition")
        .count()
        > 1
    {
        out.push("print condition move named twice");
    }
    if help.matches("replace the condition").count() > 1 {
        out.push("condition replacement named twice");
    }
    if help.contains("at the end of the file at the end of the file") {
        out.push("end of file phrase repeated");
    }
    if help.contains(", ,")
        || help.contains(", .")
        || help.contains("then .")
        || help.contains("and .")
    {
        out.push("misplaced punctuation");
    }
    if help.contains("  ") {
        out.push("double space");
    }
    if help.contains("``") {
        out.push("empty code span");
    }
    if !help.ends_with('.') {
        out.push("missing final period");
    }
    if help.matches('`').count() % 2 != 0 {
        out.push("unbalanced code spans");
    }
    if help.contains(", ,")
        || help.contains("and ,")
        || help.contains(", and ,")
        || help.contains(", and .")
    {
        out.push("misplaced conjunction");
    }
    if help.contains("then then") || help.contains(", then ,") {
        out.push("repeated then");
    }
    if help.matches("replace the other operand").count() > 1 {
        out.push("other operand named twice");
    }
    if help.matches("declare `main` as").count() > 1 {
        out.push("main declaration named twice");
    }
    if help.contains("the the ") || help.contains("a a ") || help.contains("an an ") {
        out.push("repeated article");
    }
    out
}

/// Runs the whole library pipeline on `source` and returns the first
/// diagnostic when the program is rejected.
fn diagnostic_of(source: &str) -> Option<reef::diag::Diagnostic> {
    match lex(source) {
        Ok(tokens) => match parse(&tokens) {
            Ok(program) => match check(&program) {
                Ok(_) => None,
                Err(diagnostic) => Some(diagnostic),
            },
            Err(diagnostic) => Some(diagnostic),
        },
        Err(diagnostic) => Some(diagnostic),
    }
}

/// Returns the help of the diagnostic the checker reports for a complete
/// program. Panics when the source fails to lex or parse, so a matrix that
/// means to exercise the checker cannot silently test the parser instead.
fn checker_help_of(source: &str) -> Option<String> {
    let tokens = match lex(source) {
        Ok(tokens) => tokens,
        Err(diagnostic) => panic!("lex failed on {source:?}: {}", diagnostic.message),
    };
    let program = match parse(&tokens) {
        Ok(program) => program,
        Err(diagnostic) => {
            panic!("parse failed on {source:?}: {}", diagnostic.message)
        }
    };
    match check(&program) {
        Ok(_) => None,
        Err(diagnostic) => Some(diagnostic.help),
    }
}

fn check_all(prefixes: &[String]) -> usize {
    let mut seen = 0;
    for source in prefixes {
        if let Some(help) = help_of(source) {
            seen += 1;
            let found = problems(&help);
            assert!(
                found.is_empty(),
                "{}: {source:?} => {help:?}",
                found.join(", ")
            );
        }
    }
    seen
}

#[test]
fn completion_help_has_no_contradictions_across_operator_shapes() {
    let decls = [
        "",
        "fn n(x: Int) -> Int { x } ",
        "fn b(x: Int) -> Bool { true } ",
        "fn u(x: Int) {} ",
        "fn pair(x: Int, y: Bool) {} ",
        "fn take(x: Bool) {} ",
        "fn pred(x: Int) -> Bool { true } ",
    ];
    let heads = [
        "fn main() { let z: Bool = ",
        "fn main() { let z: Int = ",
        "fn main() { let z = ",
        "fn main() { let mut z = true; z = ",
        "fn main() { let mut z = 0; z = ",
        "fn main() { if ",
        "fn main() { while ",
        "fn main() { return ",
        "fn main() { print(",
        "fn main() { take(",
        "fn main() { pair(",
        "fn main() { ",
        "fn f() -> Bool { ",
        "fn f() -> Int { ",
        "fn f() { ",
        "fn main() { let z: Bool = 1 + ",
        "fn main() { let z: Int = 1 < ",
        "fn main() { let z: Bool = !",
        "fn main() { let z: Int = !",
        "fn main() { let z: Bool = (",
        "fn main() { let z: Int = (",
        "fn main() { if 1 + ",
        "fn main() { take(1 + ",
        "fn main() { take(1 < ",
        "fn main() { pair(1 + ",
        "fn main() { pair(1 < ",
        "fn f() -> Bool { 1 + ",
        "fn f() -> Int { 1 < ",
        "fn f() -> Bool { !",
        "fn f() -> Int { !",
        "fn f() -> Bool { (",
        "fn f() -> Int { (",
        "fn f() { (",
        "fn f() -> Bool { return ",
        "fn f() -> Int { return ",
        "fn main() { let z: Bool = 1 + (",
        "fn main() { let z: Int = 1 < (",
    ];
    let tails = [
        "",
        "1",
        "1,",
        "true",
        "true,",
        "n(1",
        "n(1,",
        "n(",
        "b(1",
        "b(1,",
        "u(1",
        "u(1,",
        "u(",
        "u(true",
        "pair(1",
        "pair(1,",
        "pair(",
        "n(1 + true",
        "n(1 + true,",
        "b(1 + true",
        "b(1 + true,",
        "n(n(1",
        "b(b(1",
        "n(b(1",
        "b(n(1",
        "n(true",
        "b(true",
        "(1",
        "(true",
        "(n(1",
        "(b(1",
        "(u(1",
        "(1 + n(1",
        "(1 + b(1",
        "((1",
        "(n(1)",
        "(b(1)",
        "(u(1)",
        "(print(1)",
        "(1 + true",
        "1 + n(1",
        "1 + b(1",
        "1 + u(1",
        "1 + u(1,",
        "1 + u(true",
        "1 + (n(1",
        "1 + (b(1)",
        "1 + n(1 + true",
        "1 + b(1 + true",
        "1 + u(n(1",
        "n(1) == 0",
        "n(1) +",
        "true &&",
        "1 ==",
        "x",
        "x,",
        "u(n(1",
        "u(n(1,",
        "u(1 + true",
        "n(1 2",
        "n(1 == true",
        "n(1 < true",
        "pred(1",
        "pred(n(1",
        "pred(b(1",
        "pred(u(1",
        "u(1) + 1",
        "b(1) + 1",
        "n(1) + true",
        "n(1) < true",
        "n(1)",
        "b(1)",
        "u(1)",
        "print(1)",
        "1 + (n(1)",
        "1 + (2",
        "1 < (2",
        "n((1",
        "b((1",
        "u((1",
        "1 != true,",
        "1 != true",
        "u(n(1",
        "u(n(1,",
        "u(u(u(1",
        "n2(1, 2, n(1",
        "u(u(1",
        "u(u(1,",
        "u(u(true",
        "u(u(true,",
        "u(print(1",
        "u(print(1,",
        "print(u(1",
        "print(u(1,",
        "u(1, true",
        "u(1, true,",
        "u(u(print(1",
        "u(u(print(1,",
        "print(print(1",
        "print(print(1,",
        "1 + u(u(1",
        "1 + u(print(1",
        "1 + u(print(1,",
        "!u(u(1",
        "!print(1",
    ];
    let mut prefixes = Vec::new();
    for decl in decls {
        for head in heads {
            for tail in tails {
                prefixes.push(format!("{decl}{head}{tail}"));
            }
        }
    }
    let seen = check_all(&prefixes);
    assert!(
        seen > 5_000,
        "the matrix should reject thousands of prefixes, saw {seen}"
    );
}

// The repair rows in tests/diagnostics.rs pin the checked repairs; this
// guards the help text of nearby shapes those rows do not cover, such as a
// unit call in a conflicting operator and a grouped value tail.
#[test]
fn completion_help_has_no_contradictions_for_tail_and_group_shapes() {
    let decls = [
        "fn n(x: Int) -> Int { x } ",
        "fn b(x: Int) -> Bool { true } ",
        "fn u(x: Int) {} ",
    ];
    let heads = [
        "fn f() -> Bool { ",
        "fn f() -> Int { ",
        "fn f() -> Bool { (",
        "fn f() -> Int { (",
        "fn f() -> Bool { 1 + ",
        "fn f() -> Int { 1 < ",
        "fn main() { let z: Bool = 1 + ",
        "fn main() { let z: Int = 1 < ",
        "fn main() { take(1 + ",
        "fn main() { pair(1 < ",
    ];
    let tails = [
        "1",
        "true",
        "n(1",
        "n(1)",
        "b(1",
        "b(1)",
        "u(1",
        "u(1)",
        "print(1",
        "print(1)",
        "1 + n(1",
        "1 + b(1",
        "1 + u(1",
        "1 + n(1)",
        "1 + b(1)",
        "!n(1",
        "!u(1",
        "!b(1",
        "(1",
        "(true",
        "(n(1",
        "(u(1",
        "(print(1",
        "(1 + n(1",
        "(1 + b(1",
        "1 + (n(1",
        "1 < (2",
        "1 + true",
        "n(1 + true",
        "n(1, true",
        "b(1 + true",
        "u(1 + true",
        "n(1,",
        "b(1,",
        "u(1,",
    ];
    let mut prefixes = Vec::new();
    for decl in decls {
        for head in heads {
            for tail in tails {
                prefixes.push(format!("{decl}{head}{tail}"));
            }
        }
    }
    let seen = check_all(&prefixes);
    assert!(seen > 1_000, "expected many rejected prefixes, saw {seen}");
}

// The checker's operator and comparison help uses the same invariants:
// no repeated or contradictory edit, no misplaced punctuation and no
// unbalanced code span across positions and nested operator shapes.
// The checker's operator and comparison help uses the same invariants:
// no repeated or contradictory edit, no misplaced punctuation and no
// unbalanced code span across positions and nested operator shapes. Every
// program is complete and syntactically valid, so each case really reaches
// the checker; a parser or lexer failure panics instead of being counted.
#[test]
fn checker_help_has_no_contradictions_across_operator_positions() {
    let decls = [
        "fn g() { } fn take(x: Bool) { } fn pair(x: Int, y: Bool) { } ",
        "fn g() { } fn n(x: Int) -> Int { x } fn take(x: Bool) { } fn pair(x: Int, y: Bool) { } ",
        "fn g() { } fn b(x: Int) -> Bool { true } fn take(x: Bool) { } fn pair(x: Int, y: Bool) { } ",
        "fn g() { } fn u(x: Int) {} fn take(x: Bool) { } fn pair(x: Int, y: Bool) { } ",
    ];
    let heads = [
        ("fn main() { print(", "); }"),
        ("fn main() { let x = ", "; }"),
        ("fn main() { let x: Int = ", "; }"),
        ("fn main() { let x: Bool = ", "; }"),
        ("fn main() { let mut x = 0; x = ", "; }"),
        ("fn main() { if ", " { } }"),
        ("fn main() { while ", " { } }"),
        ("fn main() { return ", "; }"),
        ("fn f() -> Bool { return ", "; } fn main() { }"),
        ("fn f() -> Int { return ", "; } fn main() { }"),
        ("fn f() -> Bool { ", " } fn main() { }"),
        ("fn f() -> Int { ", " } fn main() { }"),
        ("fn main() { take(", "); }"),
        ("fn main() { pair(", ", false); }"),
        ("fn main() { pair(1, ", "); }"),
    ];
    let tails = [
        "g()",
        "g() + 1",
        "1 + g()",
        "g() + true",
        "true + g()",
        "g() && 1",
        "1 && g()",
        "g() < 1",
        "g() == 1",
        "g() == true",
        "g() == g()",
        "g() == g() + 1",
        "g() + 1 == g()",
        "g() == 1 + g()",
        "1 + g() == g()",
        "g() == g() + g()",
        "g() + g() == 1",
        "g() == !g()",
        "g() == -g()",
        "g() == g() < 1",
        "g() == g() == true",
        "g() && g() + 1",
        "g() + 1 && g()",
        "g() < g() + 1",
        "g() == (g() + 1)",
        "(g()) == g() + 1",
        "g() == g() + true",
        "g() == g() && true",
        "g() + 1 == g() + 1",
        "1 + true == g() + 1",
        "n(g())",
        "n(g() + 1)",
        "b(g())",
        "u(g())",
        "u(g() + 1)",
        "1 + g() + true",
        "g() + 1 + true",
        "g() + true + 1",
        "!(g() + 1)",
        "-(g() + 1)",
        "!(g() == 1)",
        "g() + 1 < true",
        "g() + 1 == true",
    ];
    let mut seen = 0usize;
    let mut codes: std::collections::BTreeSet<&'static str> = std::collections::BTreeSet::new();
    for decl in decls {
        for (head, close) in heads {
            for tail in tails {
                let source = format!("{decl}{head}{tail}{close}");
                let tokens = lex(&source)
                    .unwrap_or_else(|d| panic!("lex failed on {source:?}: {}", d.message));
                let program = parse(&tokens)
                    .unwrap_or_else(|d| panic!("parse failed on {source:?}: {}", d.message));
                let diagnostic = check(&program)
                    .err()
                    .unwrap_or_else(|| panic!("expected a checker diagnostic on {source:?}"));
                seen += 1;
                codes.insert(diagnostic.code);
                let found = problems(&diagnostic.help);
                assert!(
                    found.is_empty(),
                    "{}: {} {source:?} => {:?}",
                    found.join(", "),
                    diagnostic.code,
                    diagnostic.help
                );
            }
        }
    }
    assert!(
        seen > 2_000,
        "expected many checker diagnostics, saw {seen}"
    );
    // Every operator and condition position in this matrix is an error; the
    // codes reached are the checker's type and condition diagnostics. A
    // parser or lexer diagnostic would not be in this set, which guards the
    // matrix against falling back to the earlier parse-error mistake.
    for expected in ["E1102", "E1104", "E1105"] {
        assert!(
            codes.contains(expected),
            "the matrix should reach {expected}, saw {codes:?}"
        );
    }
    assert!(
        !codes.contains("E0201") && !codes.contains("E0101"),
        "the matrix must not be rejected before the checker: {codes:?}"
    );
}

// Random character noise and token soup must never panic the pipeline and,
// when rejected, must still obey the diagnostic field rules. The generator
// is fixed-seed so running the test twice checks the same programs.
#[test]
fn malformed_input_never_panics_and_keeps_field_rules() {
    let alphabet: Vec<char> =
        "abcdefghijklmnopqrstuvwxyz0123456789_(){}[];,:=!<>+-*/%&|\"'\\ \n\t#@$?^~."
            .chars()
            .collect();
    let tokens = [
        "fn",
        "main",
        "let",
        "mut",
        "if",
        "else",
        "while",
        "loop",
        "break",
        "continue",
        "return",
        "print",
        "true",
        "false",
        "Int",
        "Bool",
        "1",
        "0",
        "x",
        "(",
        ")",
        "{",
        "}",
        ";",
        ",",
        ":",
        "=",
        "==",
        "!=",
        "<",
        ">",
        "+",
        "-",
        "*",
        "/",
        "%",
        "!",
        "&&",
        "||",
        "->",
        "\"s\"",
        "\"",
        "//",
        "\n",
        "@",
        "#",
        "`",
        "\\",
        "0x1",
        "1.5",
        "01",
        "9999999999999999999999",
        "/*",
        "*/",
        "?",
        "^",
        "~",
        ".",
        "'",
    ];
    let mut rng = Lcg(0x0123_4567_89ab_cdef);
    let mut rejected = 0usize;
    for case in 0..6_000 {
        let mut source = String::new();
        if case % 2 == 0 {
            let len = 1 + rng.below(40);
            for _ in 0..len {
                source.push(alphabet[rng.below(alphabet.len())]);
            }
        } else {
            let count = 1 + rng.below(18);
            for _ in 0..count {
                source.push_str(rng.pick(&tokens));
                if rng.below(3) != 0 {
                    source.push(' ');
                }
            }
        }
        let Some(diagnostic) = diagnostic_of(&source) else {
            // Random tokens can, very rarely, spell a valid program.
            continue;
        };
        rejected += 1;
        assert!(
            reef::diag::codes::ALL.contains(&diagnostic.code),
            "unregistered {} on {source:?}",
            diagnostic.code
        );
        assert!(
            !diagnostic.message.is_empty()
                && !diagnostic.message.ends_with('.')
                && !diagnostic.reason.is_empty()
                && diagnostic.reason.ends_with('.'),
            "field punctuation: {} {source:?}",
            diagnostic.code
        );
        let found = problems(&diagnostic.help);
        assert!(
            found.is_empty(),
            "{}: {} {source:?} => {:?}",
            found.join(", "),
            diagnostic.code,
            diagnostic.help
        );
    }
    assert!(
        rejected > 5_000,
        "most malformed cases are rejected, saw {rejected}"
    );
}

// A `main` that declares parameters or a return type combines several
// edits in one help (declaring the body, local bindings for each parameter,
// printing or removing a returned value, fixing calls). The matrix checks
// that every combination stays well formed and names each edit once.
#[test]
fn main_signature_help_has_no_contradictions() {
    let mains = [
        "fn main(x: Int) { }",
        "fn main(x: Int, y: Bool) { }",
        "fn main(x: Int) { x }",
        "fn main(x: Int) { main(x) }",
        "fn main(x: Int) { x; print(x); }",
        "fn main(x: Int) -> Int { x }",
        "fn main() -> Int { 1 }",
        "fn main() -> Bool { true }",
        "fn main(x: Int, y: Int) -> Int { x + y }",
        "fn main(x: Bool) { let y = x; y; }",
        "fn main(x: Int) { let x = 1; print(x); }",
        "fn main(x: Int) { let y = x + 1; print(y); }",
        "fn main(x: Bool) { if x { print(1); } }",
        "fn main(x: Int, y: Bool) { if y { print(x); } }",
        "fn main(x: Int, y: Bool) { print(x); print(y); }",
        "fn main(x: Int) { while x > 0 { x = 1; } }",
        "fn main(x: Int) { main(x); main(x); }",
        "fn helper() { main(1); }",
        "fn main(x: Int) { helper(x); } fn helper(a: Int) { }",
        "fn main(x: Int) { let y = main(x); }",
        "fn main(x: Int) -> Int { main(x) }",
        "fn main() -> Int { main() }",
        "fn f() -> Int { main() } fn main() -> Int { 1 }",
        "fn f() -> Int { main() } fn main() { }",
        "fn f() { main() } fn main() -> Int { 1 }",
        "fn f() { main() } fn main(x: Int) { }",
        "fn main(x: Int) { if x == 0 { print(x); } }",
        "fn main(x: Bool) { let mut y = 0; if x { y = 1; } x && true; }",
        "fn main(x: Int, y: Bool, z: Int) { }",
        "fn main(x: Int, y: Int, z: Int, w: Int) { print(x); }",
        "fn main(x: Int) -> Int { let x = true; return x; }",
        "fn main() -> Int { let x = true; return x; }",
        "fn main() -> Int { return 1; 2 }",
        "fn main() -> Int { x }",
        "fn main() -> Int { print(1); 2 }",
        "fn main() -> Int { print(1); }",
        "fn main() -> Bool { if true { return 1; } 2 }",
        "fn main(x: Bool, y: Int) -> Bool { y == 1 }",
        "fn main(x: Int) { loop { break; } }",
        "fn main(x: Int) { let mut y = 0; y = x; print(y); }",
    ];
    let prefixes: Vec<String> = mains.iter().map(|m| m.to_string()).collect();
    let seen = check_all(&prefixes);
    assert!(seen > 20, "expected many rejected mains, saw {seen}");
}

// A fixed-seed generator of small programs, half of them truncated, checks
// the diagnostic fields of every rejected program: a registered code,
// non-empty message and reason with the required punctuation, and help text
// with no repeated phrase, misplaced punctuation or unbalanced code span.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn pick<'a>(&mut self, choices: &'a [&'a str]) -> &'a str {
        choices[(self.next() as usize) % choices.len()]
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() as usize) % limit
    }
}

fn random_expr(rng: &mut Lcg, depth: usize) -> String {
    if depth == 0 {
        return rng
            .pick(&[
                "1", "true", "false", "x", "y", "p", "g()", "n(1)", "b(1)", "u(1)", "print(1)",
                "(1", "\"s\"",
            ])
            .to_string();
    }
    let op = rng.pick(&[
        "+", "-", "*", "/", "%", "<", "<=", ">", ">=", "==", "!=", "&&", "||",
    ]);
    let lhs = random_expr(rng, depth - 1);
    let rhs = random_expr(rng, depth - 1);
    let folded = format!("{lhs} {op} {rhs}");
    match rng.below(8) {
        0 => format!("({folded}"),
        1 => format!("!{folded}"),
        2 => format!("-{folded}"),
        3 => format!("n({folded}"),
        4 => format!("g() + {folded}"),
        5 => format!("log({folded}"),
        6 => format!("({folded})"),
        _ => folded,
    }
}

fn random_program(rng: &mut Lcg) -> String {
    let mut source = String::new();
    for declaration in [
        "fn g() { } ",
        "fn n(x: Int) -> Int { x } ",
        "fn b(x: Int) -> Bool { true } ",
        "fn u(x: Int) {} ",
        "fn log(x: Int) {} ",
        "fn zero() {} ",
    ] {
        if rng.below(2) == 0 {
            source.push_str(declaration);
        }
    }
    let return_type = rng.pick(&["", " -> Int", " -> Bool"]);
    let params = rng.pick(&["", "p: Int", "p: Bool", "p: Int, q: Bool"]);
    source.push_str(&format!("fn f({params}){return_type} {{ "));
    random_block(rng, 1, &mut source);
    source.push_str("} fn main() { }");
    source
}

fn random_block(rng: &mut Lcg, depth: usize, source: &mut String) {
    for _ in 0..rng.below(4) {
        let depth = rng.below(3);
        let depth = if rng.below(2) == 0 {
            depth
        } else {
            rng.below(2)
        };
        let expr = random_expr(rng, depth);
        match rng.below(9) {
            0 => source.push_str(&format!("let x = {expr}; ")),
            1 => source.push_str(&format!("let mut y = {expr}; ")),
            2 => source.push_str(&format!("if {expr} {{ ")),
            3 => source.push_str(&format!("return {expr}; ")),
            4 => source.push_str(&format!("print({expr}); ")),
            5 => source.push_str(&format!("y = {expr}; ")),
            6 => source.push_str(&format!("while {expr} {{ break; }} ")),
            7 => source.push_str("loop { break; } "),
            _ => source.push_str(&format!("log({expr}); ")),
        }
        if rng.below(3) == 0 {
            source.push_str("} ");
        }
    }
    if depth > 0 && rng.below(3) == 0 {
        let condition = random_expr(rng, 1);
        source.push_str(&format!("if {condition} {{ "));
        random_block(rng, depth - 1, source);
        source.push_str("} else { ");
        random_block(rng, depth - 1, source);
        source.push_str("} ");
    }
    let tail_depth = rng.below(3);
    let tail = random_expr(rng, tail_depth);
    source.push_str(&tail);
    if rng.below(3) == 0 {
        source.push_str("; ");
    }
}

#[test]
fn random_programs_keep_diagnostic_fields_well_formed() {
    let mut rng = Lcg(0x1234_5678_9abc_def1);
    let mut seen = 0usize;
    for _ in 0..20_000 {
        let mut source = random_program(&mut rng);
        if rng.below(2) == 0 && source.len() > 10 {
            let mut cut = rng.below(source.len() - 1);
            while !source.is_char_boundary(cut) {
                cut -= 1;
            }
            source.truncate(cut);
        }
        let diagnostic = match lex(&source) {
            Ok(tokens) => match parse(&tokens) {
                Ok(program) => match check(&program) {
                    Ok(_) => None,
                    Err(diagnostic) => Some(diagnostic),
                },
                Err(diagnostic) => Some(diagnostic),
            },
            Err(diagnostic) => Some(diagnostic),
        };
        let Some(diagnostic) = diagnostic else {
            continue;
        };
        seen += 1;
        assert!(
            reef::diag::codes::ALL.contains(&diagnostic.code),
            "unregistered code {}: {source:?}",
            diagnostic.code
        );
        assert!(
            !diagnostic.message.is_empty() && !diagnostic.reason.is_empty(),
            "empty field: {source:?}"
        );
        assert!(
            !diagnostic.message.ends_with('.') && diagnostic.reason.ends_with('.'),
            "field punctuation: {} {source:?}",
            diagnostic.code
        );
        let found = problems(&diagnostic.help);
        assert!(
            found.is_empty(),
            "{}: {} {source:?} => {:?}",
            found.join(", "),
            diagnostic.code,
            diagnostic.help
        );
    }
    assert!(
        seen > 1_000,
        "the generator should reject most programs, saw {seen}"
    );
}

// Declaration and statement prefixes at end of file use the same invariants:
// a completion added for one declaration shape must stay well formed across
// the shapes around it.
#[test]
fn declaration_help_has_no_contradictions_across_prefixes() {
    let prefixes = [
        "fn",
        "fn ",
        "fn f",
        "fn f(",
        "fn f()",
        "fn f() ",
        "fn f() ->",
        "fn f() -> ",
        "fn f() -> Int",
        "fn f() -> Int ",
        "fn f() -> Int {",
        "fn f() -> Int { ",
        "fn f() -> Int { 1",
        "fn f() -> Int { return",
        "fn f() -> Int { return ",
        "fn f() -> Int { return 1",
        "fn f() -> Int { if",
        "fn f() -> Int { if true",
        "fn f() -> Int { if true {",
        "fn f() -> Int { if true { 1",
        "fn f() -> Int { if true { 1 }",
        "fn f() -> Int { if true { 1 } else",
        "fn f() -> Int { if true { 1 } else {",
        "fn f() -> Int { if true { 1 } else { 2",
        "fn f() -> Int { let",
        "fn f() -> Int { let x",
        "fn f() -> Int { let x =",
        "fn f() -> Int { let x = ",
        "fn f() -> Int { let x: ",
        "fn f() -> Int { let x: Int",
        "fn f() -> Int { let x: Int =",
        "fn f() -> Int { let x: Int = ",
        "fn f() -> Int { let x: Int = 1",
        "fn f() -> Int { let x: Int = 1;",
        "fn f() -> Int { let x: Int = 1; ",
        "fn f() -> Int { let mut",
        "fn f() -> Int { let mut x",
        "fn f() -> Int { let mut x = 1",
        "fn f() -> Int { let mut x = 1;",
        "fn f() -> Int { let mut x = 1; x",
        "fn f() -> Int { let mut x = 1; x =",
        "fn f() -> Int { let mut x = 1; x = ",
        "fn f() -> Int { let mut x = 1; x = 2",
        "fn f() -> Int { while",
        "fn f() -> Int { while true",
        "fn f() -> Int { while true {",
        "fn f() -> Int { loop",
        "fn f() -> Int { loop {",
        "fn f() -> Int { loop { break",
        "fn f() -> Int { loop { break;",
        "fn f() -> Int { loop { break; }",
        "fn f() -> Int { return;",
        "fn f() {",
        "fn f() { print",
        "fn f() { print(",
        "fn f() { print(1",
        "fn f() { print(1)",
        "fn f() { print(1);",
        "fn f() { let x = 1;",
        "fn f() { let x = 1; x =",
        "fn f() { let x = 1; x = 2;",
        "fn f(a: Int",
        "fn f(a: Int,",
        "fn f(a: Int, ",
        "fn f(a: Int, b",
        "fn f(a: Int, b:",
        "fn f(a: Int, b: Bool",
        "fn f(a: Int, b: Bool,",
        "fn f(a: Int, b: Bool, ",
        "fn f(a: Int, b: Bool, c: Int",
        "fn f(a: Int, b: Bool, c: Int,",
        "fn f(a: Int, b: Bool, c: Int, ",
        "fn f(a: Int, b: Bool, c: Int, d",
        "fn f(a: Int, b: Bool, c: Int, d: Bool",
        "fn f(a: Int, b: Bool, c: Int, d: Bool,",
        "fn f(a: Int, b: Bool, c: Int, d: Bool, ",
        "fn f(a: Int, b: Bool, c: Int, d: Bool, e: Int",
        "fn main",
        "fn main(",
        "fn main()",
        "fn main() ",
        "fn main() {",
        "fn main() { ",
        "fn main(x",
        "fn main(x:",
        "fn main(x: Int",
        "fn main(x: Int,",
        "fn main(x: Int, ",
        "fn main(x: Int, y",
        "fn main(x: Int, y: Bool",
        "fn main() ->",
        "fn main() -> Int",
        "fn print",
        "fn print(",
        "fn print()",
        "fn print() {",
        "fn print() { }",
        "fn f() -> Int { return 1 } fn",
        "fn f() -> Int { return 1 } fn g",
    ];
    let seen = check_all(
        &prefixes
            .iter()
            .map(|prefix| prefix.to_string())
            .collect::<Vec<_>>(),
    );
    assert!(seen > 50, "expected most prefixes rejected, saw {seen}");
}
