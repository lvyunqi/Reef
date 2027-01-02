use super::check::*;
use crate::diag::{Diagnostic, Location, codes};
use crate::hir::{self, HType};
use crate::lexer::lex;
use crate::parser::parse;

fn checked(source: &str) -> Result<hir::Program, Diagnostic> {
    // Lex and parse errors are part of the result: several tests assert on
    // them (for example an out-of-range literal is a lexical error).
    let tokens = lex(source)?;
    let program = parse(&tokens)?;
    check(&program)
}

fn ok(source: &str) -> hir::Program {
    checked(source).unwrap_or_else(|d| {
        panic!(
            "expected the program to check, got {}: {}",
            d.code, d.message
        )
    })
}

fn err(source: &str) -> Diagnostic {
    checked(source).expect_err("expected the program to be rejected")
}

#[test]
fn three_types() {
    let program = ok("fn main() { let a: Int = 1; let b: Bool = true; }");
    let main = &program.functions[0];
    assert_eq!(main.return_type, HType::Unit);
    assert_eq!(main.slot_count, 2);
    // The unit type is written `()` in diagnostics.
    assert_eq!(HType::Unit.name(), "()");
    // No implicit conversions: `let a: Int = true` is a mismatch.
    let d = err("fn main() { let a: Int = true; }");
    assert_eq!(d.code, codes::E1101);
    // Strings are not values.
    let d = err("fn main() { let a = \"x\"; }");
    assert_eq!(d.code, codes::E1109);
}

#[test]
fn operator_operand_types() {
    assert!(checked("fn main() { let x = 1 + 2 * 3 - 4 / 2 % 3; }").is_ok());
    assert!(checked("fn main() { let x = 1 < 2; let y = x && !x || true; }").is_ok());
    assert!(checked("fn main() { let x = -1; let y = 1 == 2; let z = true == false; }").is_ok());
    let d = err("fn main() { let x = 1 + true; }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.message.contains("`Bool`") && d.message.contains("`Int`"));
    let d = err("fn main() { let x = !1; }");
    assert_eq!(d.code, codes::E1104);
    let d = err("fn main() { let x = -true; }");
    assert_eq!(d.code, codes::E1104);
    let d = err("fn main() { let x = 1 < true; }");
    assert_eq!(d.code, codes::E1104);
    let d = err("fn main() { let x = true && 1; }");
    assert_eq!(d.code, codes::E1104);
    let d = err("fn main() { let x = 1 == true; }");
    assert_eq!(d.code, codes::E1104);
    // A tainted operand is checked before the operator: `print` in
    // operand position wins over the operator error.
    let d = err("fn main() { let x = print(1) + true; }");
    assert_eq!(d.code, codes::E1111);
    // A unit operand is a wrong operand type.
    let d = err("fn f() { }\nfn main() { let x = f() + 1; }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.message.contains("`()`"));
}

#[test]
fn literal_types() {
    assert!(checked("fn main() { let a = 1; let b = true; let c = false; }").is_ok());
    assert!(checked("fn main() { let a = 9223372036854775807; }").is_ok());
    // Out-of-range literals are lexical errors.
    let d = err("fn main() { let a = 9223372036854775808; }");
    assert_eq!(d.code, codes::E0104);
}

#[test]
fn let_rules() {
    assert!(checked("fn main() { let a = 1; let b: Int = a; }").is_ok());
    let d = err("fn main() { let a: Bool = 1; }");
    assert_eq!(d.code, codes::E1101);
    // Reported at the start of the initializer, per REQ-023.
    assert_eq!(d.location, Location::new(1, 27));
    let d = err("fn main() { let a = 1; let b: Int = a; let a: Bool = 1; }");
    assert_eq!(d.code, codes::E1101);
    let d = err("fn main() { let a = f(); }\nfn f() { }");
    assert_eq!(d.code, codes::E1105);
    let d = err("fn main() { let a = print(1); }");
    assert_eq!(d.code, codes::E1111);
    // Subexpressions are checked before the result type (diagnostics.md).
    let d = err("fn main() { let x: Int = print(missing); }");
    assert_eq!(d.code, codes::E1001);
    let d = err("fn main() { if print(missing) { } }");
    assert_eq!(d.code, codes::E1001);
    // A `let` without a semicolon is a parse error.
    let d = err("fn main() { let a = 1 }");
    assert_eq!(d.code, codes::E0201);
    // The initializer is evaluated once; here it is just checked.
    assert!(checked("fn main() { let mut a = 1; a = 2; }").is_ok());
}

#[test]
fn scopes_and_shadowing() {
    // Shadowing in the same block, and in a nested block.
    let program = ok("fn main() { let a = 1; let a = true; let b = a; }");
    let main = &program.functions[0];
    // The newest binding wins and gets its own slot.
    let hir::Stmt::Let { slot: a_slot, .. } = &main.body.statements[0] else {
        panic!("expected let");
    };
    let hir::Stmt::Let {
        slot: shadow_slot, ..
    } = &main.body.statements[1]
    else {
        panic!("expected let");
    };
    assert_ne!(a_slot, shadow_slot);
    let hir::Stmt::Let { init, .. } = &main.body.statements[2] else {
        panic!("expected let");
    };
    assert_eq!(init.ty, HType::Bool);
    // A nested block's binding does not escape it.
    let d = err("fn main() { { let a = 1; } let b = a; }");
    assert_eq!(d.code, codes::E1001);
    // A parameter may be shadowed by a `let`.
    assert!(checked("fn f(a: Int) -> Int { let a = 2; a }\nfn main() { }").is_ok());
    // A parameter is immutable, so assignment is rejected.
    let d = err("fn f(a: Int) { a = 2; }\nfn main() { }");
    assert_eq!(d.code, codes::E1106);
    // The tail expression sees the bindings of its block.
    assert!(checked("fn f() -> Int { let a = 1; a }\nfn main() { }").is_ok());
    // the parser's E0202 help for a non-call statement names
    // rewrites that also type check: a string goes into print(...), a
    // parenthesised call drops its parentheses, and another expression is
    // bound with let or printed. Each rewrite below is one the help
    // names, checked in the context the original statement sat in.
    assert!(checked("fn main() { print(\"a\"); }").is_ok());
    assert!(checked("fn f() { }\nfn main() { f(); }").is_ok());
    assert!(checked("fn main() { let x = 1 + 2; print(x); }").is_ok());
    assert!(checked("fn main() { print(1 + 2); }").is_ok());
    // REQ-023, REQ-024: a new binding is not visible in its own
    // initializer; the initializer is resolved in the scope before the
    // statement, so `let x = x;` without an outer x is E1001, and
    // `let x = x + 1;` after an outer x reads the old binding (the new
    // binding gets a fresh slot).
    let d = err("fn main() { let x = x; }");
    assert_eq!(d.code, codes::E1001);
    let program = ok("fn main() { let x = 1; let x = x + 1; }");
    let statements = &program.functions[0].body.statements;
    let hir::Stmt::Let { slot: first, .. } = &statements[0] else {
        panic!("expected let");
    };
    let hir::Stmt::Let {
        init, slot: second, ..
    } = &statements[1]
    else {
        panic!("expected let");
    };
    assert_ne!(first, second, "a shadowing let gets its own slot");
    assert!(
        matches!(init.kind, hir::ExprKind::Binary { ref lhs, .. }
            if matches!(lhs.kind, hir::ExprKind::Var(slot) if slot == *first)),
        "the initializer must read the old binding: {init:?}"
    );
}

// Every resolved use of a binding records the binding it names and what the
// use does. Two bindings with the same spelling in different scopes have
// different ids, and each parameter, `let`, read and assignment is listed
// once in source order.
#[test]
fn binding_uses_record_ids_kinds_and_locations() {
    let program = ok(
        "fn f(x: Int) -> Int { let x = x + 1; { let y = x; } let mut z = x; z = z + x; z }\nfn main() { }",
    );
    let function = &program.functions[0];
    assert_eq!(function.binding_count, 4, "parameter plus three lets");
    let uses = &function.uses;
    let kinds: Vec<hir::BindingUseKind> = uses.iter().map(|u| u.kind).collect();
    use hir::BindingUseKind::{Declare, Read, Write};
    assert_eq!(
        kinds,
        vec![
            // The parameter `x` is binding 0.
            Declare,
            // `let x = x + 1`: the new binding `x` is declared as binding 1
            // at its name token, then the initializer reads the parameter.
            Declare, Read,
            // `let y = x`: declares `y` as binding 2, reads the shadowing
            // `x` (binding 1).
            Declare, Read,
            // `let mut z = x`: declares `z` as binding 3, reads binding 1.
            Declare, Read, // `z = z + x`: writes `z`, reads `z` then `x`.
            Write, Read, Read, // The tail `z` reads `z`.
            Read,
        ]
    );
    let ids: Vec<u32> = uses.iter().map(|u| u.binding.0).collect();
    assert_eq!(ids, vec![0, 1, 0, 2, 1, 3, 1, 3, 3, 1, 3]);
    // The initializer of a shadowing let reads the old binding, not its own.
    assert_ne!(ids[1], ids[2], "the shadowing let reads the parameter");
    // Locations are one-based and each sits on the name it uses: the
    // parameter's declaration at its own name, the shadowing declaration at
    // the new name, and the initializer read at the old binding.
    let text = "fn f(x: Int) -> Int { let x = x + 1; { let y = x; } let mut z = x; z = z + x; z }";
    let at = |offset: usize| Location::new(1, offset as u64 + 1);
    assert_eq!(uses[0].location, at(text.find("(x").unwrap() + 1));
    assert_eq!(uses[1].location, at(text.find("let x").unwrap() + 4));
    assert_eq!(uses[2].location, at(text.find("= x + 1").unwrap() + 2));
}

// Resolving a name walks the visible scopes from the innermost out, and each
// reference resolves once. The number of scope entries visited over a body
// grows with the number of references times the number of visible scopes,
// not quadratically with the number of bindings: a program with 50, 100, 200
// and 400 used bindings stays linear per reference.
#[test]
fn repeated_names_resolve_once_per_reference() {
    let mut visits = Vec::new();
    for count in [50usize, 100, 200, 400] {
        let mut source = String::from("fn main() {\n");
        for index in 0..count {
            source.push_str(&format!("    let v{index} = {index};\n"));
        }
        for index in 0..count {
            source.push_str(&format!("    print(v{index});\n"));
        }
        source.push('}');
        reset_scope_visits();
        assert!(
            checked(&source).is_ok(),
            "program with {count} bindings checks"
        );
        // One read per binding, each resolved against the visible scopes.
        let total = scope_visits();
        visits.push((count, total));
    }
    // Each doubling of the binding count at most doubles the visits (plus a
    // small constant for the function body scope), so the walk stays linear.
    for pair in visits.windows(2) {
        let (small, small_visits) = pair[0];
        let (large, large_visits) = pair[1];
        assert!(
            large_visits <= small_visits * 2 + 8,
            "{small} bindings visited {small_visits} scopes, {large} visited {large_visits}"
        );
    }
}

// The scope-visit counter counts the scope entries a lookup actually
// examines: a name found in the innermost scope costs one entry however deep
// the stack is, a name found in the function body costs one entry per open
// block plus the body, and a parameter costs the body and every open block
// plus the parameter scope. The earlier count charged the whole stack depth
// before the walk started, which over-reported shallow hits in deep blocks.
#[test]
fn scope_visits_count_only_examined_scopes() {
    let depth = 12usize;
    let nested = |inner: &str| {
        let mut source = String::from("fn f() {\n");
        for _ in 0..depth {
            source.push_str("    { ");
        }
        source.push_str(inner);
        for _ in 0..depth {
            source.push_str(" }");
        }
        source.push_str("\n}\nfn main() { }");
        source
    };

    // A binding declared in the innermost block is found there on the first
    // probe: one examined scope, not depth plus two.
    let source = nested("let x = 1; print(x);");
    reset_scope_visits();
    assert!(checked(&source).is_ok(), "the innermost read checks");
    assert_eq!(
        scope_visits(),
        1,
        "a binding read in its own block examines one scope"
    );

    // A binding declared in the function body is found after the open block
    // scopes: the depth block scopes plus the body scope.
    let source = format!("fn f() {{\n    let x = 1;\n{}\n}}\nfn main() {{ }}", {
        let mut s = String::new();
        for _ in 0..depth {
            s.push_str("    { ");
        }
        s.push_str("print(x);");
        for _ in 0..depth {
            s.push_str(" }");
        }
        s
    });
    reset_scope_visits();
    assert!(checked(&source).is_ok(), "the body-scope read checks");
    assert_eq!(
        scope_visits(),
        depth + 1,
        "a body binding read from {depth} nested blocks examines the block scopes and the body"
    );

    // A parameter is found in the parameter scope, the last scope searched:
    // the depth block scopes, the body scope and the parameter scope.
    let source = format!("fn f(x: Int) {{\n{}\n}}\nfn main() {{ }}", {
        let mut s = String::new();
        for _ in 0..depth {
            s.push_str("    { ");
        }
        s.push_str("print(x);");
        for _ in 0..depth {
            s.push_str(" }");
        }
        s
    });
    reset_scope_visits();
    assert!(checked(&source).is_ok(), "the parameter read checks");
    assert_eq!(
        scope_visits(),
        depth + 2,
        "a parameter read from {depth} nested blocks examines every open scope"
    );
}

#[test]
fn name_resolution_errors() {
    let d = err("fn main() { let b = a; }");
    assert_eq!(d.code, codes::E1001);
    assert_eq!(d.location, Location::new(1, 21));
    let d = err("fn main() { let b = main; }");
    assert_eq!(d.code, codes::E1008);
    let d = err("fn main() { let f = 1; f(); }");
    assert_eq!(d.code, codes::E1007);
    // REQ-024: a name followed by `(` denotes a function, so a declared
    // function wins over a variable of the same name.
    assert!(checked("fn f() -> Int { 7 }\nfn main() { let f = 1; print(f, f()); }").is_ok());
    assert!(checked("fn f() -> Int { 7 }\nfn g(f: Int) -> Int { f() }\nfn main() { }").is_ok());
    let d = err("fn main() { nope(); }");
    assert_eq!(d.code, codes::E1002);
    // REQ-025: reported at the callee name.
    assert_eq!(d.location, Location::new(1, 13));
    // Functions may be called before their declaration.
    assert!(checked("fn main() { f(); }\nfn f() { }").is_ok());
    // Variables and functions are separate namespaces.
    let d = err("fn main() { { let f = 1; } f(); }");
    assert_eq!(d.code, codes::E1002);
    // A function name is not a variable even inside its own body.
    let d = err("fn f() { let x = f; }\nfn main() { }");
    assert_eq!(d.code, codes::E1008);
}

#[test]
fn assignment_rules() {
    assert!(checked("fn main() { let mut a = 1; a = 2; }").is_ok());
    let d = err("fn main() { let a = 1; a = 2; }");
    assert_eq!(d.code, codes::E1106);
    assert_eq!(d.location, Location::new(1, 24));
    let d = err("fn main() { a = 2; }");
    assert_eq!(d.code, codes::E1001);
    let d = err("fn main() { main = 2; }");
    assert_eq!(d.code, codes::E1008);
    let d = err("fn main() { let mut a = 1; a = true; }");
    assert_eq!(d.code, codes::E1101);
    let d = err("fn main() { let mut a = 1; a = print(1); }");
    assert_eq!(d.code, codes::E1111);
    // Shadowing redirects assignment to the newest binding.
    assert!(checked("fn main() { let mut a = 1; let mut a = true; a = false; }").is_ok());
    let d = err("fn main() { let mut a = 1; let a = true; a = false; }");
    assert_eq!(d.code, codes::E1106);
}

// An assignment to a parameter names a mutable local that shadows it at the
// start of the function body. The shadow must not sit immediately before the
// assignment: inside a loop that would reset the value on every pass and the
// loop would never finish. Applying the named edit in a branch, a loop or a
// nested block leaves the program accepted.
#[test]
fn parameter_assignment_shadow() {
    let cases = [
        (
            "fn f(a: Int) { a = 2; } fn main() { }",
            "fn f(a: Int) { let mut a = a; a = 2; } fn main() { }",
        ),
        (
            "fn f(a: Int) { if a == 0 { a = 2; } } fn main() { }",
            "fn f(a: Int) { let mut a = a; if a == 0 { a = 2; } } fn main() { }",
        ),
        (
            "fn f(a: Int) { while a > 0 { a = a - 1; } } fn main() { }",
            "fn f(a: Int) { let mut a = a; while a > 0 { a = a - 1; } } fn main() { }",
        ),
        (
            "fn f(a: Int) { loop { a = 1; break; } } fn main() { }",
            "fn f(a: Int) { let mut a = a; loop { a = 1; break; } } fn main() { }",
        ),
        (
            "fn f(a: Int) { if true { { a = 2; } } } fn main() { }",
            "fn f(a: Int) { let mut a = a; if true { { a = 2; } } } fn main() { }",
        ),
    ];
    for (source, repaired) in cases {
        let d = err(source);
        assert_eq!(d.code, codes::E1106, "{source}");
        assert!(
            d.help
                .contains("`let mut a = a;` at the start of the function body"),
            "{source}: {}",
            d.help
        );
        assert!(!d.help.contains("before the assignment"), "{}", d.help);
        assert!(
            checked(repaired).is_ok(),
            "the repaired program should check: {repaired}"
        );
    }
    // A `let` that shadows the parameter is a plain binding, so the edit is
    // the `let mut` form on that binding rather than a parameter shadow.
    let d = err("fn f(a: Int) { let a = 1; a = 2; } fn main() { }");
    assert_eq!(d.code, codes::E1106);
    assert!(
        d.help.contains("`let mut a = ...;`") && !d.help.contains("shadows the parameter"),
        "{}",
        d.help
    );
    let d = err("fn f(a: Int) { if true { let a = 1; a = 2; } } fn main() { }");
    assert_eq!(d.code, codes::E1106);
    assert!(!d.help.contains("shadows the parameter"), "{}", d.help);
}

// Under the M2 edition a `let` may not shadow a parameter (RFC 0007
// REQ-005), so the M1 edit `let mut a = a;` would be rejected with E1009.
// The E1106 help names an independent mutable local with a fresh name
// instead, and applying that edit with the assignment target renamed passes
// the M2 checker. The M1 edition keeps the shadowing wording unchanged.
#[test]
fn m2_parameter_assignment_names_a_fresh_local() {
    // The reported example: the help names `remaining_mut`, not a shadow of
    // `n`, and following the help passes the M2 checker.
    let d = checked_m2("fn f(n: Int) -> Int { n = n - 1; n }\nfn main() { print(f(3)); }")
        .expect_err("M2 should reject the assignment to the parameter");
    assert_eq!(d.code, codes::E1106, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 23));
    assert!(d.help.contains("`let mut n_mut = n;`"), "{}", d.help);
    assert!(!d.help.contains("`let mut n = n;`"), "{}", d.help);
    assert!(
        d.help.contains("assign to `n_mut` instead of `n`"),
        "{}",
        d.help
    );
    assert!(
        d.reason
            .contains("does not allow a `let` to shadow a parameter"),
        "{}",
        d.reason
    );
    let repaired = "fn f(n: Int) -> Int { let mut n_mut = n; n_mut = n_mut - 1; n_mut }\nfn main() { print(f(3)); }";
    assert!(
        checked_m2(repaired).is_ok(),
        "the repaired program should pass M2: {:?}",
        checked_m2(repaired).err()
    );
    // The M2 edit on a parameter in every position M1 handles.
    for (source, local, repaired) in [
        (
            "fn f(a: Int) { a = 2; } fn main() { }",
            "a_mut",
            "fn f(a: Int) { let mut a_mut = a; a_mut = 2; } fn main() { }",
        ),
        (
            "fn f(a: Int) { if a == 0 { a = 2; } } fn main() { }",
            "a_mut",
            "fn f(a: Int) { let mut a_mut = a; if a == 0 { a_mut = 2; } } fn main() { }",
        ),
        (
            "fn f(a: Int) { while a > 0 { a = a - 1; } } fn main() { }",
            "a_mut",
            "fn f(a: Int) { let mut a_mut = a; while a > 0 { a_mut = a_mut - 1; } } fn main() { }",
        ),
    ] {
        let d = checked_m2(source).expect_err("M2 should reject the parameter assignment");
        assert_eq!(d.code, codes::E1106, "{source:?}");
        assert!(
            d.help.contains(&format!("`let mut {local} = a;`")),
            "{source:?}: {}",
            d.help
        );
        assert!(
            checked_m2(repaired).is_ok(),
            "the repaired M2 program should check: {repaired}: {:?}",
            checked_m2(repaired).err()
        );
    }
    // A name the function already mentions is skipped, so the suggested
    // local never collides: `n_mut` is taken, so `n_mut2` is named.
    let d = checked_m2(
        "fn f(n: Int) -> Int { let n_mut = 1; n = n - 1; n + n_mut }\nfn main() { print(f(3)); }",
    )
    .expect_err("M2 should reject the parameter assignment");
    assert_eq!(d.code, codes::E1106, "{}", d.help);
    assert!(d.help.contains("`let mut n_mut2 = n;`"), "{}", d.help);
    let repaired = "fn f(n: Int) -> Int { let mut n_mut2 = n; let n_mut = 1; n_mut2 = n_mut2 - 1; n_mut2 + n_mut }\nfn main() { print(f(3)); }";
    assert!(
        checked_m2(repaired).is_ok(),
        "the repaired program should pass M2: {:?}",
        checked_m2(repaired).err()
    );
    // The M1 edition keeps its shadowing wording and edit unchanged.
    let d = err("fn f(n: Int) -> Int { n = n - 1; n }\nfn main() { print(f(3)); }");
    assert_eq!(d.code, codes::E1106);
    assert!(
        d.help
            .contains("`let mut n = n;` at the start of the function body"),
        "{}",
        d.help
    );
    assert!(
        checked("fn f(n: Int) -> Int { let mut n = n; n = n - 1; n }\nfn main() { print(f(3)); }")
            .is_ok()
    );
    // An assignment to a plain immutable binding under M2 keeps the M1 help:
    // changing that binding to `let mut` does not shadow a parameter.
    let d = checked_m2("fn main() { let a = 1; a = 2; }")
        .expect_err("M2 rejects the immutable assignment");
    assert_eq!(d.code, codes::E1106);
    assert!(d.help.contains("`let mut a = ...;`"), "{}", d.help);
    assert!(checked_m2("fn main() { let mut a = 1; a = 2; }").is_ok());
    // A `let` that shadows the parameter is E1009 under M2 before the
    // assignment to it is reached.
    let d = checked_m2("fn f(a: Int) { let a = 1; a = 2; } fn main() { }")
        .expect_err("M2 rejects the shadow");
    assert_eq!(d.code, codes::E1009);
}

#[test]
fn block_values_and_scopes() {
    assert!(checked("fn f() -> Int { 1 }\nfn main() { }").is_ok());
    assert!(checked("fn f() { }\nfn main() { }").is_ok());
    // A bare block statement may have a tail; its value is discarded.
    assert!(checked("fn main() { { 1 } }").is_ok());
    assert!(checked("fn main() { { print(1) } }").is_ok());
    // A block is not an expression (`grammar.md` REQ-019), so `let a = { }`
    // is a syntax error at the `{`, not a unit-value type error.
    let d = err("fn main() { let a = { }; }");
    assert_eq!(d.code, codes::E0201);
    // A value tail in a unit function is a mismatch against `()`.
    let d = err("fn f() { 1 }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(d.message.contains("expected `()`"));
}

#[test]
fn if_rules() {
    assert!(checked("fn main() { if true { } }").is_ok());
    assert!(checked("fn main() { if 1 < 2 { } else if false { } else { } }").is_ok());
    let d = err("fn main() { if 1 { } }");
    assert_eq!(d.code, codes::E1102);
    assert_eq!(d.location, Location::new(1, 16));
    let d = err("fn main() { if print(1) { } }");
    assert_eq!(d.code, codes::E1111);
    assert_eq!(d.location, Location::new(1, 16));
    assert!(
        d.help.contains("condition") && d.help.contains("`true`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(1); if true { } }").is_ok());
    let d = err("fn main() { if (print(1)) { } }");
    assert_eq!(d.code, codes::E1111);
    assert!(d.help.contains("condition"), "{}", d.help);
    assert!(checked("fn main() { print(1); if true { } }").is_ok());
    // An undefined argument is still reported before the print itself.
    let d = err("fn main() { if print(missing) { } }");
    assert_eq!(d.code, codes::E1001);
    let d = err("fn main() { if true { } else if 1 { } }");
    assert_eq!(d.code, codes::E1102);
    // An `if` is a statement, not an expression.
    let d = err("fn main() { let a = if true { 1 } else { 2 }; }");
    assert_eq!(d.code, codes::E0201);
    // Branches are separate scopes.
    let d = err("fn main() { if true { let a = 1; } let b = a; }");
    assert_eq!(d.code, codes::E1001);
}

#[test]
fn while_rules() {
    assert!(checked("fn main() { let mut i = 0; while i < 3 { i = i + 1; } }").is_ok());
    let d = err("fn main() { while 0 { } }");
    assert_eq!(d.code, codes::E1102);
    let d = err("fn main() { while print(1) { } }");
    assert_eq!(d.code, codes::E1111);
    assert!(d.help.contains("condition"), "{}", d.help);
    let d = err("fn main() { while (print(1)) { } }");
    assert_eq!(d.code, codes::E1111);
    assert!(d.help.contains("condition"), "{}", d.help);
    assert!(checked("fn main() { print(1); while true { } }").is_ok());
}

#[test]
fn loop_rules() {
    assert!(checked("fn main() { loop { break; } }").is_ok());
    assert!(checked("fn main() { loop { continue; } }").is_ok());
    // `loop` requires no condition, so `loop true { }` does not parse.
    let d = err("fn main() { loop true { } }");
    assert_eq!(d.code, codes::E0201);
    // A `loop` with a reachable `break` completes normally, so a non-unit
    // function that ends in one still needs a value.
    let d = err("fn f() -> Int { loop { break; } }\nfn main() { }");
    assert_eq!(d.code, codes::E1107);
    // A `loop` with no reachable break never completes, so any return type
    // is satisfied.
    assert!(checked("fn f() -> Int { loop { } }\nfn main() { }").is_ok());
    assert!(checked("fn f() -> Int { loop { continue; } }\nfn main() { }").is_ok());
}

#[test]
fn return_rules() {
    assert!(checked("fn f() -> Int { return 1; }\nfn main() { }").is_ok());
    assert!(checked("fn f() { return; }\nfn main() { }").is_ok());
    assert!(checked("fn f() { return }\nfn main() { }").is_ok());
    let d = err("fn f() -> Int { return; }\nfn main() { }");
    assert_eq!(d.code, codes::E1107);
    assert_eq!(d.location, Location::new(1, 17));
    let d = err("fn f() -> Int { return true; }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    let d = err("fn f() { return 1; }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(d.message.contains("expected `()`"));
    let d = err("fn f() -> Int { return print(1); }\nfn main() { }");
    assert_eq!(d.code, codes::E1111);
    // REQ-031: a return operand is a value position in a unit function too.
    let d = err("fn f() { return print(1); }\nfn main() { }");
    assert_eq!(d.code, codes::E1111);
    let d = err("fn f() -> Int { return g(); }\nfn g() { }\nfn main() { }");
    assert_eq!(d.code, codes::E1105);
    // A unit expression is E1105 in a unit function's return operand too.
    let d = err("fn f() { return g(); }\nfn g() { }\nfn main() { }");
    assert_eq!(d.code, codes::E1105);
    // A body that cannot complete normally satisfies any return type.
    assert!(
        checked("fn f() -> Int { if true { return 1; } else { return 2; } }\nfn main() { }")
            .is_ok()
    );
    assert!(checked("fn f() -> Int { return 1; 2 }\nfn main() { }").is_ok());
    // An unreachable tail is still checked, but need not match the return type.
    assert!(checked("fn f() -> Int { return 1; false }\nfn main() { }").is_ok());
    let d = err("fn f() -> Int { return 1; missing }\nfn main() { }");
    assert_eq!(d.code, codes::E1001);
}

#[test]
fn function_declaration_rules() {
    assert!(checked("fn f(a: Int, b: Bool) -> Int { a }\nfn main() { }").is_ok());
    let d = err("fn f() { }\nfn f() { }\nfn main() { }");
    assert_eq!(d.code, codes::E1003);
    assert_eq!(d.location, Location::new(2, 4));
    let d = err("fn print() { }\nfn main() { }");
    assert_eq!(d.code, codes::E1003);
    let d = err("fn f(a: Int, a: Bool) { }\nfn main() { }");
    assert_eq!(d.code, codes::E1004);
    // A function declared inside a block is rejected by the parser.
    let d = err("fn main() { fn inner() { } }");
    assert_eq!(d.code, codes::E0203);
    // A missing return value is reported at the function name.
    let d = err("fn f() -> Bool { }\nfn main() { }");
    assert_eq!(d.code, codes::E1107);
    assert_eq!(d.location, Location::new(1, 4));
    // A `print` tail in a non-unit function is E1111.
    let d = err("fn f() -> Int { print(1) }\nfn main() { }");
    assert_eq!(d.code, codes::E1111);
    // A unit tail in a non-unit function is E1105.
    let d = err("fn f() -> Int { g() }\nfn g() { }\nfn main() { }");
    assert_eq!(d.code, codes::E1105);
    // A wrong tail type is E1101 at the tail.
    let d = err("fn f() -> Int { true }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    // REQ-032: a mismatched tail is reported at the start of the tail.
    assert_eq!(d.location, Location::new(1, 17));
    // a parenthesised binary tail is reported at its
    // opening parenthesis, and a parenthesised binary return operand at
    // its opening parenthesis too, not at the operator inside.
    let d = err("fn f() -> Bool { (1 + 2) }
fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert_eq!(d.location, Location::new(1, 18));
    let d = err("fn f() -> Bool { return (1 + 2); }
fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert_eq!(d.location, Location::new(1, 25));
    let d = err("fn f() -> Bool { 1 + 2 }
fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert_eq!(d.location, Location::new(1, 18));
    // The operand-error control still reports at the operator.
    let d = err("fn main() { let x = 1 + true; }");
    assert_eq!(d.code, codes::E1104);
    assert_eq!(d.location, Location::new(1, 23));
}

#[test]
fn parameter_count_limit() {
    let params = |n: usize| -> String {
        (0..n)
            .map(|i| format!("p{i}: Int"))
            .collect::<Vec<String>>()
            .join(", ")
    };
    let at_limit = format!(
        "fn f({}) {{ }}\nfn main() {{ }}",
        params(MAX_FUNCTION_PARAMETERS as usize)
    );
    assert!(checked(&at_limit).is_ok());
    let over = format!(
        "fn f({}) {{ }}\nfn main() {{ }}",
        params(MAX_FUNCTION_PARAMETERS as usize + 1)
    );
    let d = err(&over);
    assert_eq!(d.code, codes::E0205);
    // The diagnostic is at the name of the first parameter past the limit.
    let name = format!("p{}:", MAX_FUNCTION_PARAMETERS);
    let column = over
        .find(&name)
        .expect("the refused parameter is in the source")
        + 1;
    assert_eq!(d.location, Location::new(1, column as u64));
    // The limit applies to a function that is called, too.
    let called = format!(
        "fn f({}) -> Int {{ p0 }}\nfn main() {{ f({}); }}",
        params(MAX_FUNCTION_PARAMETERS as usize + 1),
        vec!["1"; MAX_FUNCTION_PARAMETERS as usize + 1].join(", ")
    );
    assert_eq!(err(&called).code, codes::E0205);

    // The limit is a declaration check: it is reported at the oversized
    // declaration even when an earlier body calls it with the wrong
    // number of arguments first.
    let forward = format!(
        "fn main() {{ f(1); }}\nfn f({}) {{ }}",
        params(MAX_FUNCTION_PARAMETERS as usize + 1)
    );
    assert_eq!(err(&forward).code, codes::E0205);
}

#[test]
fn call_rules() {
    assert!(checked("fn f(a: Int, b: Bool) { }\nfn main() { f(1, true); }").is_ok());
    let d = err("fn f(a: Int) { }\nfn main() { f(1, 2); }");
    assert_eq!(d.code, codes::E1103);
    assert_eq!(d.location, Location::new(2, 13));
    let d = err("fn f(a: Int) { }\nfn main() { f(true); }");
    assert_eq!(d.code, codes::E1101);
    let d = err("fn f(a: Int) { }\nfn main() { f(print(1)); }");
    assert_eq!(d.code, codes::E1111);
    let d = err("fn f(a: Int) { }\nfn g() { }\nfn main() { f(g()); }");
    assert_eq!(d.code, codes::E1105);
    // A call to a unit function used where a value is required.
    let d = err("fn g() { }\nfn main() { let a = g(); }");
    assert_eq!(d.code, codes::E1105);
    // A call to a value function used as a statement is fine.
    assert!(checked("fn g() -> Int { 1 }\nfn main() { g(); }").is_ok());
    // Arguments are checked left to right: the first error wins.
    let d = err("fn f(a: Int, b: Bool) { }\nfn main() { f(true, 1); }");
    assert_eq!(d.code, codes::E1101);
    assert_eq!(d.location, Location::new(2, 15));
}

#[test]
fn main_rules() {
    let d = err("fn f() { }");
    assert_eq!(d.code, codes::E1005);
    assert_eq!(d.location, Location::start());
    let d = err("fn main(a: Int) { }");
    assert_eq!(d.code, codes::E1006);
    let d = err("fn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    assert_eq!(d.location, Location::new(1, 4));
    // Declaration checks run before body checks, in the documented order.
    let d = err("fn f(a: Int, a: Int) { }\nfn g() -> Int { true }\nfn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    let d = err("fn f(a: Int, a: Int) { }\nfn main() { }");
    assert_eq!(d.code, codes::E1004);
    let d = err("fn main() { let x = 1 + true; }\nfn f(a: Int, a: Int) { }");
    assert_eq!(d.code, codes::E1104);
    // A value at the end of main is E1101 with a help sentence that does
    // not advise changing the expected type: main cannot declare one.
    let d = err("fn main() {\n    1\n}\n");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help.contains("remove the value") && d.help.contains("print"),
        "main tail help should be actionable: {}",
        d.help
    );
    assert!(!d.help.contains("change the expected type"));
}

#[test]
fn break_and_continue() {
    assert!(checked("fn main() { let mut i = 0; while i < 3 { i = i + 1; continue; } }").is_ok());
    let d = err("fn main() { break; }");
    assert_eq!(d.code, codes::E1110);
    let d = err("fn main() { continue; }");
    assert_eq!(d.code, codes::E1110);
    // A break inside a nested loop targets the inner loop only.
    assert!(checked("fn main() { loop { loop { break; } break; } }").is_ok());
    // Break outside a loop but inside an `if`.
    let d = err("fn f() -> Int { if true { return 1; } break; }\nfn main() { }");
    assert_eq!(d.code, codes::E1110);
}

#[test]
fn flow_analysis() {
    // Purely syntactic: `if true { return 1 } else { return 2 }` never
    // completes normally, because both branches never complete normally.
    let program = ok("fn f() -> Int { if true { return 1; } else { return 2; } }\nfn main() { }");
    assert!(!program.functions[0].completes_normally);
    let program = ok("fn main() { }");
    assert!(program.functions[0].completes_normally);
    let program = ok("fn main() { return; }");
    assert!(!program.functions[0].completes_normally);
    // An `if` without `else` always completes.
    assert!(completes_if_without_else(
        "fn main() { if true { return; } }"
    ));
    // A `loop` with an unreachable break never completes.
    assert!(!completes(
        "fn f() -> Int { loop { return 1; break; } }\nfn main() { }"
    ));
    // Deeply nested loops and blocks are analysed in one pass: before the
    // flow analysis was linear this nesting was exponential.
    let mut nested = String::from("fn f() -> Int {\n");
    for _ in 0..30 {
        nested.push_str("loop { {");
    }
    nested.push_str("return 1;");
    for _ in 0..30 {
        nested.push_str("} }");
    }
    nested.push_str("\n}\nfn main() { }\n");
    assert!(checked(&nested).is_ok());
}

fn completes_if_without_else(source: &str) -> bool {
    ok(source).functions[0].completes_normally
}

fn completes(source: &str) -> bool {
    ok(source).functions[0].completes_normally
}

#[test]
fn declaration_order_and_recursion() {
    assert!(checked("fn main() { print(fib(10)); }\nfn fib(n: Int) -> Int { if n < 2 { return n; } fib(n - 1) + fib(n - 2) }").is_ok());
    assert!(checked("fn a() { b(); }\nfn b() { a(); }\nfn main() { }").is_ok());
}

#[test]
fn local_inference() {
    let program = ok("fn main() { let a = 1; let b = a < 2; let c = b && true; }");
    let statements = &program.functions[0].body.statements;
    let types: Vec<HType> = statements
        .iter()
        .map(|s| match s {
            hir::Stmt::Let { init, .. } => init.ty,
            _ => panic!("expected let"),
        })
        .collect();
    assert_eq!(types, vec![HType::Int, HType::Bool, HType::Bool]);
    // No inference flows back from later uses: `a` stays `Int`.
    let d = err("fn main() { let a = 1; let b: Bool = a; }");
    assert_eq!(d.code, codes::E1101);
}

#[test]
fn print_arguments() {
    assert!(
        checked("fn main() { print(); print(1); print(true); print(\"x\", 1, false); }").is_ok()
    );
    assert!(checked("fn main() { let a = 1; let b = a < 2; print(a, b); }").is_ok());
    assert!(checked("fn main() { print(\"a\", \"b\"); }").is_ok());
    let d = err("fn main() { print(f()); }\nfn f() { }");
    assert_eq!(d.code, codes::E1105);
    let d = err("fn main() { print(print(1)); }");
    assert_eq!(d.code, codes::E1111);
    let d = err("fn main() { print((\"x\")); }");
    assert_eq!(d.code, codes::E1109);
    // `print` may be the tail of a unit block.
    assert!(checked("fn f() { print(1) }\nfn main() { }").is_ok());
    assert!(checked("fn main() { { print(1) } }").is_ok());
    // A parenthesised group is transparent to the tail position: a group
    // around `print` is valid where a bare `print` is.
    assert!(checked("fn main() { (print(1)) }").is_ok());
    assert!(checked("fn f() { (print(1)) }\nfn main() { }").is_ok());
    assert!(checked("fn main() { ((print(1))) }").is_ok());
    assert!(checked("fn main() { if true { (print(1)) } }").is_ok());
    // It does not change the value position: a group around print is
    // still E1111 there.
    let d = err("fn main() { let x = (print(1)); }");
    assert_eq!(d.code, codes::E1111);
    let d = err("fn f() -> Int { (print(1)) }\nfn main() { }");
    assert_eq!(d.code, codes::E1111);
}

#[test]
fn predefined_names() {
    // `print` is a builtin and not a user function.
    assert!(checked("fn main() { print(1); }").is_ok());
    // `print` is a keyword, so it cannot begin an assignment target: the
    // parser rejects it before any name resolution happens (E0201).
    let d = err("fn main() { print = 1; }");
    assert_eq!(d.code, codes::E0201);
    // A parameter may not be named `print`, because it is a keyword.
    let d = err("fn f(print: Int) { }\nfn main() { }");
    assert_eq!(d.code, codes::E0201);
    // Keywords are not identifiers.
    let d = err("fn main() { let fn = 1; }");
    assert_eq!(d.code, codes::E0201);
}

// The help sentence of a context-specific diagnostic must name an edit
// that actually checks: each positive program below is the fix that the
// corresponding help suggests.
#[test]
fn diagnostic_help_suggestions_check() {
    // "return;" without a value, or declaring "-> Int", replaces a value
    // returned from a unit function.
    assert!(checked("fn f() { return; }\nfn main() { }").is_ok());
    assert!(checked("fn f() -> Int { return 1; }\nfn main() { }").is_ok());
    let d = err("fn f() { return 1; }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(d.help.contains("return;"), "{}", d.help);
    assert!(d.help.contains("-> Int"), "{}", d.help);
    assert!(!d.help.contains("produce `()`"), "{}", d.help);

    // "let mut x = ...;" before an assignment makes the assignment legal.
    assert!(checked("fn main() { let mut x = 1; x = 1; }").is_ok());
    assert!(checked("fn main() { let x = 1; }").is_ok());
    let d = err("fn main() { x = 1; }");
    assert_eq!(d.code, codes::E1001);
    assert!(d.help.contains("let mut x = ...;"), "{}", d.help);
    assert!(d.help.contains("let x = ...;"), "{}", d.help);

    // A call statement naming a variable: the help no longer says to drop
    // the argument list (which would be E0202); the statement edit that
    // does check is removing it.
    let d = err("fn main() { let a = 1; a(); }");
    assert_eq!(d.code, codes::E1007);
    assert!(d.help.contains("remove this expression"), "{}", d.help);
    assert!(!d.help.contains("remove the argument list"), "{}", d.help);
    assert!(checked("fn main() { let a = 1; }").is_ok());
    // In a value position, removing the argument list is still right.
    let d = err("fn main() { let a = 1; let b = a(); }");
    assert_eq!(d.code, codes::E1007);
    assert!(d.help.contains("remove the argument list"), "{}", d.help);
    assert!(checked("fn main() { let a = 1; let b = a; }").is_ok());

    // Assigning to a function name: the help names a mutable variable; a
    // call is a valid statement, so "call the function ... without
    // assigning to it" checks.
    let d = err("fn f() { }\nfn main() { f = 1; }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.help.contains("mutable variable"), "{}", d.help);
    assert!(checked("fn f() { }\nfn main() { f(); }").is_ok());
    // A function used as a value names that function in its help.
    let d = err("fn f() -> Int { 1 }\nfn main() { let a = f; }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.help.contains("`f(...)`"), "{}", d.help);
    assert!(checked("fn f() -> Int { 1 }\nfn main() { let a = f(); }").is_ok());

    // A unit operand of an operator: the help names a value expression
    // and a separate statement, both of which check.
    let d = err("fn g() { }\nfn main() { let x = 1 + g(); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("separate statement"), "{}", d.help);
    assert!(!d.help.contains("use a different operator"), "{}", d.help);
    assert!(checked("fn g() { }\nfn main() { g(); let x = 1 + 1; }").is_ok());
    let d = err("fn g() { }\nfn main() { let x = -g(); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("separate statement"), "{}", d.help);
    assert!(
        !d.help.contains("an operator that accepts `()`"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); let x = -1; }").is_ok());

    // The table: a function name in a return operand of a unit
    // function no longer suggests "call it" alone (E1105) or a variable
    // of another type (E1101); the help names bare "return;" and the
    // statement form.
    let d = err("fn main() { let n = 1; return main; }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.help.contains("return;"), "{}", d.help);
    assert!(!d.help.contains("Int` or `Bool"), "{}", d.help);
    assert!(checked("fn main() { return; }").is_ok());
    // A unit function used as a value: the help says statement form.
    let d = err("fn f() { }\nfn main() { let x = f; }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.help.contains("statement"), "{}", d.help);
    assert!(checked("fn f() { }\nfn main() { f(); }").is_ok());
    // A variable call as a main tail: the help names print(a), which
    // checks, instead of dropping the parentheses (an Int tail is E1101).
    let d = err("fn main() { let a = 1; a() }");
    assert_eq!(d.code, codes::E1007);
    assert!(d.help.contains("print(a)"), "{}", d.help);
    assert!(checked("fn main() { let a = 1; print(a) }").is_ok());
    // A variable call as an if condition: removing the parentheses is
    // not enough for an Int; the help names a comparison instead.
    let d = err("fn main() { let a = 1; if a() {} }");
    assert_eq!(d.code, codes::E1007);
    assert!(d.help.contains("a != 0"), "{}", d.help);
    assert!(checked("fn main() { let a = 1; if a != 0 {} }").is_ok());
    // A unit call returned from main: the help names bare "return;" and
    // the statement form, both of which check.
    let d = err("fn main() { return g(); }\nfn g() { }\nfn f() -> Int { 1 }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("return;"), "{}", d.help);
    assert!(checked("fn main() { g(); return; }\nfn g() { }\nfn f() -> Int { 1 }").is_ok());
    // Mixed Int and Bool operands: no operator accepts both, so the help
    // says to make them the required type instead of "a different
    // operator".
    let d = err("fn main() { let x = 1 + true; }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("make both operands `Int`"), "{}", d.help);
    assert!(!d.help.contains("different operator"), "{}", d.help);
    assert!(checked("fn main() { let x = 1 + 2; }").is_ok());
    // A function used as a value in a non-unit return of matching type.
    let d = err("fn f() -> Int { return g; }\nfn g() -> Int { 1 }\nfn main() { }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.help.contains("g(...)"), "{}", d.help);
    assert!(checked("fn f() -> Int { return g(); }\nfn g() -> Int { 1 }\nfn main() { }").is_ok());

    // the operator's operand requirement reaches the
    // diagnostic help. `-b()` must not be told to drop the argument list
    // (that is `-b` with a Bool, E1104); `1 + g` must not be told only to
    // call g (g returns Bool, still E1104); `g() + true` has a unit
    // operand whose other side is also wrong for +, so the help names
    // both operands.
    let d = err("fn main() { let b = true; print(-b()); }");
    assert_eq!(d.code, codes::E1007);
    assert!(!d.help.contains("remove the argument list"), "{}", d.help);
    assert!(d.help.contains("Int"), "{}", d.help);
    assert!(checked("fn main() { print(-1); }").is_ok());
    let d = err("fn g() -> Bool { true }\nfn main() { let x = 1 + g; }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.help.contains("Int"), "{}", d.help);
    assert!(
        !d.help
            .contains("call the function as `g(...)` to produce the `Int`"),
        "{}",
        d.help
    );
    assert!(checked("fn g() -> Int { 1 }\nfn main() { let x = 1 + g(); }").is_ok());
    let d = err("fn g() { }\nfn main() { let x = g() + true; }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("and the other operand"), "{}", d.help);
    assert!(checked("fn g() -> Int { 1 }\nfn main() { let x = g() + 2; }").is_ok());

    // a unit function's return operand and the unit tail of
    // main suggest `return;` or a print statement, never a let value.
    let d = err("fn main() { return \"x\"; }");
    assert_eq!(d.code, codes::E1109);
    assert!(d.help.contains("return;"), "{}", d.help);
    assert!(!d.help.contains("let "), "{}", d.help);
    assert!(checked("fn main() { print(\"x\"); return; }").is_ok());
    let d = err("fn main() { return missing; }");
    assert_eq!(d.code, codes::E1001);
    assert!(d.help.contains("return;"), "{}", d.help);
    assert!(
        d.help.contains("declare `let missing = ...;`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { return; }").is_ok());
    assert!(checked("fn main() { let missing = 1; print(missing); return; }").is_ok());
    let d = err("fn main() { missing }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("remove this expression") || d.help.contains("print"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let missing = 1; print(missing); }").is_ok());
    // A non-unit return keeps the type-directed let help.
    let d = err("fn f() -> Int { return missing; }\nfn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(d.help.contains("let missing: Int = ...;"), "{}", d.help);
    assert!(
        checked("fn f() -> Int { let missing: Int = 1; return missing; }\nfn main() { }").is_ok()
    );
    // A string in an if condition names a Bool condition, not a print
    // argument.
    let d = err("fn main() { if \"x\" { } }");
    assert_eq!(d.code, codes::E1109);
    assert!(d.help.contains("Bool"), "{}", d.help);
    assert!(checked("fn main() { if 1 < 2 { } }").is_ok());

    // the left side of == /!= gets help that checks with
    // the original declarations and the other operand unchanged in type:
    // a unit function is never told to be called as an operand, a Bool
    // function is told to match the other side's type, and a variable
    // call is told its type before suggesting to drop the parentheses.
    let d = err("fn g() {} fn main() { print(g == true); }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help.contains("statement")
            && d.help
                .contains("replace this operand with a `Bool` expression"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("to produce a `()` operand"), "{}", d.help);
    // the help is one sentence and keeps the comparison,
    // naming the same-type requirement of the other side.
    assert!(
        !d.help.contains(". "),
        "help is more than one sentence: {}",
        d.help
    );
    assert!(
        d.help
            .contains("replace this operand with a `Bool` expression"),
        "{}",
        d.help
    );
    assert!(checked("fn g() {} fn main() { g(); print(false == true); }").is_ok());
    let d = err("fn g() -> Int { 1 } fn main() { print(g != true); }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.help.contains("Int"), "{}", d.help);
    assert!(d.help.contains("same type"), "{}", d.help);
    assert!(
        !d.help.contains(". "),
        "help is more than one sentence: {}",
        d.help
    );
    assert!(checked("fn g() -> Int { 1 } fn main() { print(g() != 1); }").is_ok());
    let d = err("fn main() { let x = 1; print(x() == true); }");
    assert_eq!(d.code, codes::E1007);
    assert!(d.help.contains("Int"), "{}", d.help);
    assert!(d.help.contains("both operands"), "{}", d.help);
    assert!(checked("fn main() { let x = 1; print(x == 1); }").is_ok());
    // Right side with a known type still names that type.
    let d = err("fn g() {} fn main() { print(1 == g()); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("an `Int` expression"), "{}", d.help);
    assert!(checked("fn g() -> Int { 1 } fn main() { print(1 == g()); }").is_ok());
    let d = err("fn main() { let x = 1; print(true == x()); }");
    assert_eq!(d.code, codes::E1007);
    assert!(
        d.help.contains("Int") && d.help.contains("Bool"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let x = 1; print(true == true); }").is_ok());

    // a non-unit function's tail keeps its required value
    // in the help: a print tail, a unit call tail, a unit function name
    // or a wrong-typed name in a tail all name a statement plus a tail
    // or explicit return of the declared type, which checks.
    let d = err("fn f() -> Int { print(1) }\nfn main() { }");
    assert_eq!(d.code, codes::E1111);
    assert!(d.help.contains("tail value of type `Int`"), "{}", d.help);
    assert!(d.help.contains("explicit `return`"), "{}", d.help);
    assert!(checked("fn f() -> Int { print(1); 0 }\nfn main() { }").is_ok());
    assert!(checked("fn f() -> Int { print(1); return 0; }\nfn main() { }").is_ok());
    let d = err("fn f() -> Bool { print(1) }\nfn main() { }");
    assert_eq!(d.code, codes::E1111);
    assert!(d.help.contains("tail value of type `Bool`"), "{}", d.help);
    assert!(checked("fn f() -> Bool { print(1); true }\nfn main() { }").is_ok());
    let d = err("fn g() { }\nfn f() -> Int { g() }\nfn main() { }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("tail value of type `Int`"), "{}", d.help);
    assert!(checked("fn g() { }\nfn f() -> Int { g(); 0 }\nfn main() { }").is_ok());
    // Parenthesised print/unit call keeps the tail-aware help.
    let d = err("fn f() -> Int { (print(1)) }\nfn main() { }");
    assert_eq!(d.code, codes::E1111);
    assert!(d.help.contains("tail value of type `Int`"), "{}", d.help);
    let d = err("fn g() { }\nfn f() -> Int { (g()) }\nfn main() { }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("tail value of type `Int`"), "{}", d.help);
    // A unit function name in a non-unit tail names the statement form.
    let d = err("fn g() { }\nfn f() -> Int { g }\nfn main() { }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.help.contains("tail value of type `Int`"), "{}", d.help);
    assert!(checked("fn g() { }\nfn f() -> Int { g(); 0 }\nfn main() { }").is_ok());
    // A string tail suggests print as a statement plus the tail value.
    let d = err("fn f() -> Int { \"x\" }\nfn main() { }");
    assert_eq!(d.code, codes::E1109);
    assert!(d.help.contains("tail value of type `Int`"), "{}", d.help);
    assert!(checked("fn f() -> Int { print(\"x\"); 0 }\nfn main() { }").is_ok());
    // A unit-returning function's tail keeps the ordinary unit rule.
    assert!(checked("fn f() { print(1) }\nfn main() { }").is_ok());
    // both operands unit names both positions and says to
    // replace both; the same-type wording is required for == /!=.
    let d = err("fn g() { }\nfn main() { print(g() + g()); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("both `()` operands"), "{}", d.help);
    assert!(d.help.contains("separate statements"), "{}", d.help);
    assert!(checked("fn g() -> Int { 1 }\nfn main() { print(g() + g()); }").is_ok());
    let d = err("fn g() { }\nfn main() { print(g() == g()); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("both `()` operands"), "{}", d.help);
    assert!(d.help.contains("same type"), "{}", d.help);
    assert!(checked("fn g() -> Int { 1 }\nfn main() { print(g() == g()); }").is_ok());
    let d = err("fn g() { }\nfn main() { print(g() && g()); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("both `()` operands"), "{}", d.help);
    assert!(checked("fn g() -> Bool { true }\nfn main() { print(g() && g()); }").is_ok());
    // an argument error inside a non-unit tail calls does
    // not borrow the outer tail's help: the argument's own position
    // (E1105 generic, E1111 print statement) is named, and the fix keeps
    // the call `id(...)` intact.
    let d = err(
        "fn g() { }\nfn id(x: Int) -> Bool { true }\nfn f() -> Bool { id(g()) }\nfn main() { }",
    );
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help.contains("supply an expression of type `Int` here"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("tail"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }\nfn id(x: Int) -> Bool { true }\nfn f() -> Bool { g(); id(0) }\nfn main() { }"
        )
        .is_ok()
    );
    let d = err(
        "fn g() { }\nfn id(x: Int) -> Bool { true }\nfn f() -> Bool { id(print(1)) }\nfn main() { }",
    );
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("keep the `print(...);` as a statement"),
        "{}",
        d.help
    );
    assert!(
        d.help.contains("supply a value of type `Int` here"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("tail"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }\nfn id(x: Int) -> Bool { true }\nfn f() -> Bool { print(1); id(0) }\nfn main() { }"
        )
        .is_ok()
    );
    // A parenthesised print argument gets the same generic help.
    let d = err(
        "fn g() { }\nfn id(x: Int) -> Bool { true }\nfn f() -> Bool { id((print(1))) }\nfn main() { }",
    );
    assert_eq!(d.code, codes::E1111);
    assert!(!d.help.contains("tail"), "{}", d.help);
    // a typed annotation on a parenthesised unit
    // initializer keeps the remove-parentheses help.
    let d = err("fn g() { }\nfn main() { let x: Int = ((g())); }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    let d = err("fn g() { }\nfn main() { let x: Bool = (g()); }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(checked("fn g() { }\nfn main() { g(); let x: Int = 1; }").is_ok());
    // An annotated plain unit initializer keeps the generic help.
    let d = err("fn g() { }\nfn main() { let x: Int = g(); }");
    assert_eq!(d.code, codes::E1105);
    assert!(!d.help.contains("remove the parentheses"), "{}", d.help);
    // a parenthesised unit initializer tells the reader to
    // drop the parentheses before using the call as a statement, because
    // moving `((g()));` verbatim would be E0202.
    let d = err("fn g() { }\nfn main() { let x = ((g())); }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(checked("fn g() { }\nfn main() { g(); }").is_ok());
    // Plain unit initializer keeps the ordinary help.
    let d = err("fn g() { }\nfn main() { let x = g(); }");
    assert_eq!(d.code, codes::E1105);
    assert!(!d.help.contains("remove the parentheses"), "{}", d.help);
    // the two-sentence operand help is now one sentence.
    let d = err("fn main() { let b = true; print(b() + 1); }");
    assert_eq!(d.code, codes::E1007);
    assert_eq!(d.help.matches('.').count(), 1, "{}", d.help);
    assert!(d.help.ends_with('.'), "{}", d.help);
    // a name inside an operator operand whose result
    // cannot satisfy the surrounding position names both steps in its
    // help: the declaration that makes the operand valid and the edit
    // that makes the position valid. Each suggested fix checks.
    let d = err("fn main() { if missing + 1 { } }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Int = ...;") && d.help.contains("compare the result"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let missing: Int = 1; if missing + 1 > 0 { } }").is_ok());
    // a name two operator levels deep still carries the
    // outer position's unmet need, so declaring the name alone no longer
    // leaves a non-Bool condition (or non-Int tail) behind.
    let d = err("fn main() { if missing * 2 + 1 { } }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Int = ...;") && d.help.contains("compare the result"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let missing: Int = 1; if missing * 2 + 1 > 0 { } }").is_ok());
    let d = err("fn main() { if -missing + 1 { } }");
    assert_eq!(d.code, codes::E1001);
    assert!(d.help.contains("compare the result"), "{}", d.help);
    assert!(checked("fn main() { let missing: Int = 1; if -missing + 1 > 0 { } }").is_ok());
    // Two levels with an Int result in a Bool tail: the tail keeps its need.
    let d = err("fn f() -> Bool { missing * 2 + 1 }\nfn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("tail value of type `Bool`") && d.help.contains("comparing the result"),
        "{}",
        d.help
    );
    assert!(
        checked("fn f() -> Bool { let missing: Int = 1; missing * 2 + 1 > 0 }\nfn main() { }")
            .is_ok()
    );
    // Two levels with an annotated `let` expected type.
    let d = err("fn main() { let b: Bool = missing * 2 + 1; }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("required here") && d.help.contains("compare the result"),
        "{}",
        d.help
    );
    assert!(
        checked("fn main() { let missing: Int = 1; let b: Bool = missing * 2 + 1 > 0; }").is_ok()
    );
    // Two levels with a Bool result in an Int tail: the wording names the
    // operator that produced it.
    let d = err("fn f() -> Int { missing && true }\nfn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("the `&&` expression") && d.help.contains("`&&` produces a `Bool`"),
        "{}",
        d.help
    );
    // A unary `!` is not called a comparison.
    let d = err("fn f() -> Int { !missing }\nfn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("the `!` expression") && !d.help.contains("comparison"),
        "{}",
        d.help
    );
    // A positive control: when the inner result already has the needed
    // type, no extra step is added.
    let d = err("fn main() { if missing * 2 < 1 { } }");
    assert_eq!(d.code, codes::E1001);
    assert!(!d.help.contains("compare the result"), "{}", d.help);
    assert!(checked("fn main() { let missing: Int = 1; if missing * 2 < 1 { } }").is_ok());
    let d = err("fn main() { let b: Bool = missing + 1; }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Int = ...;") && d.help.contains("required here"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let missing: Int = 1; let b: Bool = missing + 1 > 0; }").is_ok());
    let d = err("fn f() -> Int { return missing && true; }
fn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Bool = ...;")
            && d.help.contains("return a value of type `Int`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f() -> Int { let missing: Bool = true; return 0; }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn f() -> Int { missing + 1 }
fn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(d.help.contains("let missing: Int = ...;"), "{}", d.help);
    assert!(!d.help.contains("instead of"), "{}", d.help);
    assert!(
        checked(
            "fn f() -> Int { let missing: Int = 1; missing + 1 }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn f() -> Bool { missing + 1 }
fn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("tail value of type `Bool`") && d.help.contains("comparing the result"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f() -> Bool { let missing: Int = 1; missing + 1 > 0 }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn f() -> Int { missing < 1 }
fn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("tail value of type `Int`") && d.help.contains("comparison"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f() -> Int { let missing: Int = 1; missing }
fn main() { }"
        )
        .is_ok()
    );
    // A name inside the operand of an operator whose result matches the
    // position keeps the ordinary single-step help.
    let d = err("fn f() -> Int { missing + 1 }
fn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(!d.help.contains("instead of"));

    // when the operator's own result type cannot satisfy
    // the position, the help names the type the position needs, and the
    // named edit checks. A `Bool` result in a condition or an `Int` tail
    // position is the case the operand help alone could not fix.
    let d = err("fn main() { if true + false {} }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("write `==` or `!=`") && d.help.contains("1 + 0 > 0"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { if true == false {} }").is_ok());
    assert!(checked("fn main() { if 1 + 0 > 0 {} }").is_ok());
    let d = err("fn f() -> Int { return true && false; }
fn main() { }");
    assert_eq!(d.code, codes::E1101);
    // the mismatch is reported at the start of the
    // returned expression, not at the operator inside it.
    assert_eq!(d.location, Location::new(1, 24));
    assert!(
        d.help.contains("return a value of type `Int`"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("change the expected type"), "{}", d.help);
    assert!(
        checked(
            "fn f() -> Int { return 0; }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn main() { if 1 && 2 {} }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("0 < 1"), "{}", d.help);
    assert!(checked("fn main() { if 0 < 1 && 1 < 2 {} }").is_ok());
    // A comparison whose result is an Int tail keeps the position's value.
    // The operands here are the wrong type, so the operand help names a
    // comparison that produces the required value.
    let d = err("fn f() -> Int { true < false }
fn main() { }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("produces a `Bool`, but an `Int` value is required"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f() -> Int { 0 }
fn main() { }"
        )
        .is_ok()
    );
    // A Bool operand of `-` is told to negate an Int, not to look for an
    // operator that accepts `Bool` (there is none).
    let d = err("fn main() { let x = -true; }");
    assert_eq!(d.code, codes::E1104);
    assert!(!d.help.contains("operator that accepts"), "{}", d.help);
    assert!(d.help.contains("Int"), "{}", d.help);
    assert!(checked("fn main() { let x = -1; }").is_ok());

    // a unit operand of `==` or `!=` is named on the side
    // where it sits, and the help replaces it (or both operands) with a
    // value of a comparable type. Both operators are checked.
    let d = err("fn g() { }
fn main() { print(true == g()); }");
    assert_eq!(d.code, codes::E1104);
    assert!(!d.code.eq(codes::E1008), "{}", d.help);
    assert!(
        d.help.contains("`Int` or `Bool`") || d.help.contains("`Bool`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn main() { g(); print(true == true); }"
        )
        .is_ok()
    );
    let d = err("fn g() { }
fn main() { print(true != g()); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("separate statement"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }
fn main() { g(); print(true != false); }"
        )
        .is_ok()
    );
    let d = err("fn g() { }
fn main() { print(g() == 1); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("an `Int` expression"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }
fn main() { g(); print(1 == 1); }"
        )
        .is_ok()
    );
    let d = err("fn g() { }
fn main() { print(1 != g()); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("`Int` expression"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }
fn main() { g(); print(1 != 2); }"
        )
        .is_ok()
    );

    // ,: a parenthesised unit call in a
    // statement position and in a return operand drops the parentheses
    // before becoming a statement, and still supplies the required value.
    let d = err("fn g() { }
fn main() { print((g())); }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(!d.help.contains("move the `print`"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }
fn main() { g(); print(0); }"
        )
        .is_ok()
    );
    let d = err("fn g() { }
fn f(x: Int) { }
fn main() { f((g())); }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }
fn f(x: Int) { }
fn main() { g(); f(0); }"
        )
        .is_ok()
    );
    let d = err("fn g() { }
fn f() -> Int { return (g()); }
fn main() { }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(
        d.help.contains("return a value of type `Int`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn f() -> Int { g(); return 0; }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn g() { }
fn f() { return ((g())); }
fn main() { }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }
fn f() { g(); return; }
fn main() { }"
        )
        .is_ok()
    );
    // An annotated initializer intercepts only its own E1105: an inner
    // argument error keeps its own position and the expected type.
    let d = err("fn g() { }
fn id(n: Int) -> Int { n }
fn main() { let x: Int = (id(g())); }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help.contains("supply an expression of type `Int` here"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }
fn id(n: Int) -> Int { n }
fn main() { g(); let x: Int = id(0); }"
        )
        .is_ok()
    );

    // ,: a call operand of `return` names the
    // return position, and an unknown function names both steps of a
    // fix that checks.
    let d = err("fn g() { }
fn main() { return g(1); }");
    assert_eq!(d.code, codes::E1103);
    assert!(d.help.contains("`return;`"), "{}", d.help);
    assert!(
        checked(
            "fn g() { }
fn main() { g(); return; }"
        )
        .is_ok()
    );
    let d = err("fn main() { return missing(); }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help.contains("declare the function") && d.help.contains("`return;`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { return; }").is_ok());
    let d = err("fn g(x: Int) { }
fn f() -> Int { g() }
fn main() { }");
    assert_eq!(d.code, codes::E1103);
    assert!(d.help.contains("tail value of type `Int`"), "{}", d.help);
    assert!(
        checked(
            "fn g(x: Int) { }
fn f() -> Int { g(1); 0 }
fn main() { }"
        )
        .is_ok()
    );
    // after the argument count is fixed, a call whose
    // result still cannot satisfy the position names the second step.
    let d = err("fn log(n: Int) { }\nfn main() { let x: Int = log(); }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("pass exactly 1 argument to `log`")
            && d.help
                .contains("initialize the variable with a value of type `Int` such as `0`")
            && d.help.contains("returns no value"),
        "{}",
        d.help
    );
    assert!(checked("fn log(n: Int) { }\nfn main() { log(1); let x: Int = 0; }").is_ok());
    let d = err("fn n(x: Int) -> Int { x }\nfn main() { if n() { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(d.help.contains("compare its `Int` result"), "{}", d.help);
    assert!(checked("fn n(x: Int) -> Int { x }\nfn main() { if n(1) > 0 { } }").is_ok());
    // Positive controls: a result type that already satisfies the
    // position adds no second step.
    let d = err("fn p(x: Int) -> Bool { true }\nfn main() { if p() { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(d.help == "pass exactly 1 argument to `p`.", "{}", d.help);
    assert!(checked("fn p(x: Int) -> Bool { true }\nfn main() { if p(1) { } }").is_ok());
    let d = err("fn m(x: Int) -> Int { x }\nfn main() { let y: Int = m(); }");
    assert_eq!(d.code, codes::E1103);
    assert!(d.help == "pass exactly 1 argument to `m`.", "{}", d.help);
    assert!(checked("fn m(x: Int) -> Int { x }\nfn main() { let y: Int = m(1); }").is_ok());
    // An annotated `let` whose initializer is a unit call keeps the
    // expected type in the E1105 help too.
    let d = err("fn g() { }\nfn main() { let x: Int = g(); }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help
            .contains("initialize the variable with a value of type `Int` such as `0`"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); let x: Int = 0; }").is_ok());
    let d = err("fn g() { }\nfn main() { let x: Int = (g()); }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help.contains("remove the parentheses around the call")
            && d.help
                .contains("initialize the variable with a value of type `Int` such as `0`"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); let x: Int = 0; }").is_ok());
    // an operator's reason states its own rule, not a
    // type it does not require, and a result-type conflict never
    // suggests a replacement that produces the wrong result type.
    let d = err("fn main() { let n: Int = 1 && 2; }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.reason.contains("requires two operands of type `Bool`"),
        "{}",
        d.reason
    );
    assert!(d.help.contains("produces a `Bool`"), "{}", d.help);
    let d = err("fn main() { let n: Int = 1 == true; }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.reason.contains("both operands to have the same type"),
        "{}",
        d.reason
    );
    let d = err("fn main() { let n: Int = true + false; }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("replace both operands with `Int` values")
            && !d.help.contains("write `==`"),
        "{}",
        d.help
    );
    // Without an outer requirement the comparison edit is offered.
    let d = err("fn main() { let n = true + false; }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("write `==` or `!=`"), "{}", d.help);
    // A logical result in an Int tail names the logical operator.
    let d = err("fn f() -> Int { (true && false) }
fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help.contains("`&&` produces a `Bool`") && !d.help.contains("comparison"),
        "{}",
        d.help
    );
    // a name inside nested operators carries the outermost
    // mismatch, so the help names the operator the position rejects.
    let d = err("fn f() -> Int { missing + 1 < 2 }
fn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("tail value of type `Int`") && d.help.contains("the comparison"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f() -> Int { let missing: Int = 1; missing + 1 }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn f() -> Int { !(missing && true) }
fn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("the `!` expression") && d.help.contains("tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f() -> Int { let missing: Bool = true; let b = !missing; 0 }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn main() { if !(missing + 1) { } }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("compare the result") && d.help.contains("needs a `Bool` operand"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let missing: Int = 1; if !(missing + 1 > 0) { } }").is_ok());
    let d = err("fn main() { return missing + 1; }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("write `return;` without a value")
            && d.help.contains("let missing: Int = ...;"),
        "{}",
        d.help
    );
    // A positive control: the inner operator already fits the condition.
    let d = err("fn main() { if missing * 2 < 1 { } }");
    assert_eq!(d.code, codes::E1001);
    assert!(!d.help.contains("compare the result"), "{}", d.help);
    // fixing the argument count cannot leave the call
    // rejected at the same position; the E1103 help names the second
    // step for Value, OperandSame(None), OperandCut and Expected(Unit),
    // and a parenthesised call also says to drop the parentheses.
    let d = err("fn log(x: Int) { }
fn main() { let x = log(); }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("pass exactly 1 argument to `log`")
            && d.help.contains("call it as a statement first")
            && d.help.contains("use a value such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn log(x: Int) { }
fn main() { log(1); let x = 0; }"
        )
        .is_ok()
    );
    let d = err("fn log(x: Int) { }
fn main() { print(log()); }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("call it as a statement first"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn log(x: Int) { }
fn main() { log(1); print(0); }"
        )
        .is_ok()
    );
    let d = err("fn log(x: Int) { }
fn main() { if log() == 1 { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("pass exactly 1 argument to `log`")
            && d.help.contains("call it as a statement first")
            && d.help.contains("compare an `Int` value"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn log(x: Int) { }
fn main() { log(1); if 0 == 1 { } }"
        )
        .is_ok()
    );
    let d = err("fn n(x: Int) -> Int { x }
fn main() { if n() + 1 { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("use its `Int` result as the operand")
            && d.help
                .contains("compare the result because a condition needs a `Bool`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn n(x: Int) -> Int { x }
fn main() { if n(1) + 1 > 0 { } }"
        )
        .is_ok()
    );
    let d = err("fn n(x: Int) -> Int { x }
fn u() { n() }
fn main() { }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("call it as a statement") && d.help.contains("cannot be a unit tail"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn n(x: Int) -> Int { x }
fn u() { n(1); }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn log(x: Int) { }
fn main() { let x = (log()); }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("remove the parentheses around the call")
            && d.help.contains("pass exactly 1 argument to `log`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn log(x: Int) { }
fn main() { log(1); let x = 0; }"
        )
        .is_ok()
    );
    // A unit callee in a condition also names the statement step.
    let d = err("fn log(x: Int) { }
fn main() { if log() { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("call it as a statement first"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn log(x: Int) { }
fn main() { log(1); if 0 < 1 { } }"
        )
        .is_ok()
    );
    // a `print` in an operand keeps the operand type, a
    // nested operand also names the outer step, and a parenthesised
    // `print` says to drop the parentheses first.
    let d = err("fn main() { let n = 1 + print(2); }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("use an `Int` expression as the operand"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(2); let n = 1 + 0; }").is_ok());
    let d = err("fn main() { let n = true && print(2); }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("use a `Bool` expression as the operand"),
        "{}",
        d.help
    );
    let d = err("fn main() { let n = 1 == print(2); }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("use an `Int` expression as the operand"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(2); let n = 1 == 0; }").is_ok());
    let d = err("fn main() { if (print(1)) + 1 { } }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("remove the parentheses around the `print`")
            && d.help.contains("use an `Int` expression as the operand")
            && d.help
                .contains("compare the result because a condition needs a `Bool`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(1); if 0 + 1 > 0 { } }").is_ok());
    let d = err("fn main() { let x = ((print(1))); }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("remove the parentheses around the `print`")
            && d.help.contains("run it as a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(1); let x = 0; }").is_ok());
    let d = err("fn main() { if (print(1)) { } }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("remove the parentheses around the `print`") && d.help.contains("`Bool`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(1); if true { } }").is_ok());
    // name help in a comparison before the other side's
    // type is known never says "the other side's type" when the function
    // is unit; a unit function in a condition keeps the Bool condition;
    // and an unknown callee in any position names the second step.
    let d = err("fn g() { }
fn main() { print(g == g()); }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help
            .contains("replace the `()` operand with a value of type `Int` or `Bool`")
            && d.help.contains("neither `()` operand can be compared"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn main() { g(); print(true == false); }"
        )
        .is_ok()
    );
    let d = err("fn log() { }
fn main() { if log { } }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help.contains("statement") && d.help.contains("`Bool` condition"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn log() { }
fn main() { log(); if true { } }"
        )
        .is_ok()
    );
    let d = err("fn main() { if unknown() { } }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help.contains("return type of `Bool`") && d.help.contains("needs a `Bool`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn unknown() -> Bool { true }
fn main() { if unknown() { } }"
        )
        .is_ok()
    );
    let d = err("fn main() { if unknown() + 1 { } }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help.contains("return type of `Int`")
            && d.help
                .contains("compare the result because a condition needs a `Bool`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn unknown() -> Int { 1 }
fn main() { if unknown() + 1 > 0 { } }"
        )
        .is_ok()
    );
    let d = err("fn f() -> Int { unknown() }
fn main() { }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help.contains("return type of `Int`") && d.help.contains("tail value of type `Int`"),
        "{}",
        d.help
    );
    let d = err("fn main() { let x = unknown(); }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help.contains("value type") && d.help.contains("statement"),
        "{}",
        d.help
    );
    let d = err("fn main() { return unknown(); }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help.contains("statement") && d.help.contains("return;"),
        "{}",
        d.help
    );
}

// an undefined name inside an operand of a unit tail
// keeps the block's `()` requirement, and a name in the comparison of an
// equality check names both comparable types while the other side's type
// is still unknown. Each help names an edit that checks.
#[test]
fn unit_tail_and_comparison_help_name_every_step() {
    let d = err("fn main() { missing + 1 }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Int = ...;")
            && d.help.contains(
                "print the result in a statement, because the block's value must be `()`"
            ),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let missing: Int = 0; print(missing + 1); }").is_ok());
    // Declaring the name alone would still fail in the unit tail: the
    // help must name the print step too.
    let d = err("fn main() { let missing: Int = 0; missing + 1 }");
    assert_eq!(d.code, codes::E1101);

    // A name on either side of `==` in a unit tail gets both steps:
    // the right side is a literal `Int`, so only an `Int` declaration
    // makes the comparison check.
    let d = err("fn main() { missing == 1 }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Int = ...;")
            && !d.help.contains("let missing: Bool = ...;")
            && d.help.contains(
                "print the result in a statement, because the block's value must be `()`"
            ),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let missing: Int = 0; print(missing == 1); }").is_ok());

    // The right side is a literal `Int`, so only an `Int` declaration
    // makes the comparison check.
    let d = err("fn main() { print(missing == 1); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Int = ...;") && !d.help.contains("let missing: Bool = ...;"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let missing: Int = 0; print(missing == 1); }").is_ok());
    let d = err("fn f() -> Int { missing == 1 }
fn main() { }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Int = ...;")
            && !d.help.contains("let missing: Bool = ...;")
            && d.help.contains("tail value of type `Int`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f() -> Int { let missing: Int = 0; missing + 1 }
fn main() { }"
        )
        .is_ok()
    );

    // A known other side still names that one type.
    let d = err("fn main() { print(1 == missing); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Int = ...;") && !d.help.contains("let missing: Bool = ...;"),
        "{}",
        d.help
    );
}

// after the argument count is fixed, a value callee in
// the left side of `==` or `!=` still needs the other operand to have the
// same type, so the help names that second step instead of only the
// count.
#[test]
fn comparison_count_help_names_the_matching_type_step() {
    let d = err("fn n(x: Int) -> Int { x }
fn main() { if n() == true { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("pass exactly 1 argument to `n`")
            && d.help
                .contains("compare its `Int` result with another `Int` expression")
            && d.help.contains("both operands must have the same type"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn n(x: Int) -> Int { x }
fn main() { if n(1) == 1 && true { } }"
        )
        .is_ok()
    );
    // A unit callee keeps the statement step plus the comparison edit.
    let d = err("fn log(x: Int) { }
fn main() { if log() == true { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("call it as a statement first")
            && d.help.contains("compare a `Bool` value"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn log(x: Int) { }
fn main() { log(1); if 0 == 0 { } }"
        )
        .is_ok()
    );
    // The unknown right side keeps the single-type form of the same
    // step: there is no other operand to name yet.
    let d = err("fn n(x: Int) -> Bool { true }
fn main() { if n() == missing { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("compare its `Bool` result with another `Bool` expression"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn n(x: Int) -> Bool { true }
fn main() { let missing: Bool = false; if n(1) == missing { } }"
        )
        .is_ok()
    );
    // The other operand is unit: fixing only the count would still leave
    // the comparison rejected as E1104, so the help names both steps.
    let d = err("fn g() { }
fn log(x: Int) { }
fn main() { if g() == log() { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("pass exactly 1 argument to `log`")
            && d.help
                .contains("call both it and the `()` operand as statements first")
            && d.help.contains("unit cannot be an operand of `==` or `!=`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn log(x: Int) { }
fn main() { g(); log(1); if 0 == 0 { } }"
        )
        .is_ok()
    );
    let d = err("fn g() { }
fn n(x: Int) -> Int { x }
fn main() { if g() == n() { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("pass exactly 1 argument to `n` to produce an `Int` value")
            && d.help
                .contains("replace the `()` operand with an `Int` expression"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn n(x: Int) -> Int { x }
fn main() { if 0 == n(1) { } }"
        )
        .is_ok(),
        "the named edit checks"
    );
}

// a help sentence never shows a formatting placeholder.
#[test]
fn help_text_never_contains_an_unsubstituted_placeholder() {
    // An arithmetic result in a `Bool` position whose operands are also
    // wrong takes the mixed-operand branch that names the symbol.
    let d = err("fn main() { if 1 + true { } }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("`+` produces an `Int`")
            && !d.help.contains("{symbol}")
            && !d.help.contains('{'),
        "{}",
        d.help
    );
    // The corpus check in `tests/diagnostics.rs` scans the expected
    // strings of its own cases; branches absent from the corpus are not
    // visited there, so this test pins the arithmetic branch and the
    // renderers below cover the other help sources.
    assert!(
        checked("fn main() { if 1 + 0 > 0 { } }").is_ok(),
        "the named edit checks"
    );
}

// help templates must agree with the article the type name
// needs. `Int` takes "an" and `Bool` or `()` take "a", so a template
// that hard-codes the article reads "a `Int`" or "an `Bool`".
#[test]
fn operand_help_articles_match_the_type_name() {
    // The first three are the wrong article for the type name; the
    // last phrasing is avoided by design, because the compiler says a
    // unit function "returns no value" instead of "a `()` value".
    let wrong = ["a `Int`", "an `Bool`", "an `()`", "a `()` value"];
    // A string literal in a Bool operand slot.
    let d = err("fn main() { let x = \"s\" && true; }");
    assert_eq!(d.code, codes::E1109);
    assert!(d.help.contains("use a `Bool` operand"), "{}", d.help);
    for bad in wrong {
        assert!(!d.help.contains(bad), "{bad} in {}", d.help);
    }
    // A unit callee whose wanted operand type is Int.
    let d = err("fn g(x: Int) { }\nfn main() { let x = g() + 1; }");
    assert_eq!(d.code, codes::E1103);
    assert!(d.help.contains("use an `Int` operand"), "{}", d.help);
    for bad in wrong {
        assert!(!d.help.contains(bad), "{bad} in {}", d.help);
    }
    // A unit operand compared with an Int value.
    let d = err("fn g() { }\nfn main() { let x = g() == 1; }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("replace the `()` operand with an `Int` expression"),
        "{}",
        d.help
    );
    for bad in wrong {
        assert!(!d.help.contains(bad), "{bad} in {}", d.help);
    }
    // A unit operand combined with a Bool value.
    let d = err("fn g() { }\nfn main() { let x = g() && true; }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("replace the `()` operand with a `Bool` expression"),
        "{}",
        d.help
    );
    for bad in wrong {
        assert!(!d.help.contains(bad), "{bad} in {}", d.help);
    }
    // An undefined variable in a function tail hits the `Context::Tail`
    // branch, whose phrase must carry the declared type's article: an
    // `Int` tail, a `Bool` tail. A positive assertion pins that the
    // branch renders, not only that it omits the wrong article.
    let d = err("fn f() -> Int { missing }\nfn main() { f(); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("give the function an `Int` tail value"),
        "{}",
        d.help
    );
    for bad in wrong {
        assert!(!d.help.contains(bad), "{bad} in {}", d.help);
    }
    assert!(
        checked("fn f() -> Int { let missing: Int = 1; missing }\nfn main() { f(); }").is_ok(),
        "the named edit checks"
    );
    // The same branch against a `Bool` tail must read "a `Bool`".
    let d = err("fn f() -> Bool { missing }\nfn main() { f(); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("give the function a `Bool` tail value"),
        "{}",
        d.help
    );
    for bad in wrong {
        assert!(!d.help.contains(bad), "{bad} in {}", d.help);
    }
    assert!(
        checked("fn f() -> Bool { let missing: Bool = true; missing }\nfn main() { f(); }").is_ok(),
        "the named edit checks"
    );
}

// a help sentence that names a repair must
// leave the program accepted after the repair is applied, and the
// mismatched non-unit join must not repeat the conjunction.
#[test]
fn help_repairs_leave_the_program_accepted() {
    // the `and {step}` join no longer doubles the conjunction.
    let d = err("fn b(x: Int) -> Bool { true }\nfn main() { if b() + 1 { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("and compare the result because a condition needs a `Bool`")
            && !d.help.contains("and and"),
        "{}",
        d.help
    );
    // The typed-return join uses the same template and also stays single.
    let d = err("fn b(x: Int) -> Bool { true }\nfn f() -> Bool { return b() + 1; }\nfn main() { }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("return a value of type `Bool` by comparing the result")
            && !d.help.contains("and and"),
        "{}",
        d.help
    );
    assert!(
        checked("fn b(x: Int) -> Bool { true }\nfn main() { if b(1) && true { } }").is_ok(),
        "the arithmetic condition edit checks"
    );

    // an unknown callee in a unit tail keeps a unit callee or
    // moves the value into a statement; declaring a value-returning
    // function and calling it unchanged would still fail as a tail.
    let d = err("fn main() { missing() }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help.contains("return nothing and call it as a statement")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn missing() { }\nfn main() { missing(); }").is_ok());
    assert!(checked("fn missing() -> Int { 1 }\nfn main() { print(missing()); }").is_ok());

    // a unit operand compared with a Bool operand needs both
    // replacements, not only the unit side.
    let d = err("fn g() { }\nfn main() { if g() < true { } }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("replace the `()` operand with an `Int` expression and the other operand")
            && d.help.contains("a comparison compares two `Int` values"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); if 0 < 1 { } }").is_ok());
    // Two unit operands name both sides.
    let d = err("fn g() { }\nfn main() { if g() < g() { } }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("replace both `()` operands"), "{}", d.help);

    // a string compared with a unit operand names the print and
    // statement steps together with the comparable values.
    let d = err("fn g() { }\nfn main() { if g() == \"s\" { } }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help.contains("print the text with")
            && d.help.contains("call the unit function as a statement")
            && d.help.contains("compare two values of the same type"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); print(\"s\"); if 0 == 0 { } }").is_ok(),
        "the string comparison edit checks"
    );

    // a string inside an operator whose result cannot satisfy
    // the condition names the operand edit and the comparing step.
    let d = err("fn main() { if \"s\" + 1 { } }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help.contains("use an `Int` expression here")
            && d.help
                .contains("compare the result because a condition needs a `Bool`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(\"s\"); if 1 + 1 > 0 { } }").is_ok());
}

// a comparison cut keeps the sibling
// operand's type, so an E1103 help names the operand edit as well, and
// the parentheses advice follows the call that sits inside the group.
#[test]
fn comparison_cut_names_the_operand_and_keeps_the_group() {
    // a value callee beside a unit operand in a discarded tail.
    let d = err("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { g() == n() }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("pass exactly 1 argument to `n` to produce an `Int`")
            && d.help.contains("call the `()` operand as a statement too")
            && d.help
                .contains("compare the result with another `Int` expression")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { g(); print(0 == n(1)); }")
            .is_ok(),
        "the named edit checks"
    );
    // Two unit operands in a cut name the statement path for both sides.
    let d = err("fn g() { }\nfn g2() { }\nfn main() { g() == g2() }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.help.contains("replace both `()` operands"), "{}", d.help);
    // an arity error on one side while the sibling is unit:
    // the help names both statements and the comparison edit.
    let d = err("fn log(x: Int) { }\nfn g() { }\nfn main() { if log() == g() { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("call both it and the `()` operand as statements first")
            && d.help.contains("compare two values of the same type")
            && d.help.contains("unit cannot be an operand of `==` or `!=`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn log(x: Int) { }\nfn g() { }\nfn main() { log(1); g(); if 0 == 0 { } }").is_ok(),
        "the named edit checks"
    );
    // the group wraps the addition, so its parentheses must
    // survive; dropping them would change the precedence.
    let d = err("fn n(x: Int) -> Int { x }\nfn main() { let a = (n() + 1) * 2; print(a); }");
    assert_eq!(d.code, codes::E1103);
    assert!(!d.help.contains("remove the parentheses"), "{}", d.help);
    assert!(
        checked("fn n(x: Int) -> Int { x }\nfn main() { let a = (n(1) + 1) * 2; print(a); }")
            .is_ok(),
        "the named edit checks"
    );
    // A call wrapped directly keeps the parentheses advice.
    let d = err("fn log(x: Int) { }\nfn main() { let x = (log()); }");
    assert_eq!(d.code, codes::E1103);
    assert!(d.help.contains("remove the parentheses"), "{}", d.help);
    // The parenthesised unit side of a comparison: moving `(g());`
    // verbatim would be E0202, so the help names the unwrapping.
    let d = err("fn g() { }\nfn log(x: Int) { }\nfn main() { if (g()) == log() { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("remove the parentheses around the `()` operand")
            && d.help
                .contains("call both it and the call as statements first")
            && d.help.contains("compare two values of the same type"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn log(x: Int) { }\nfn main() { g(); log(1); if 0 == 0 { } }").is_ok(),
        "the named edit checks"
    );
}

// the comparison cut names the operand edit
// for a known mismatched peer, for an unknown peer, and unwraps a
// parenthesised operand that has to move to a statement.
#[test]
fn comparison_cut_names_each_operand_repair() {
    // A known Bool peer beside an Int callee: the peer is replaced, not
    // described as a Bool to compare with an Int.
    let d = err("fn n(x: Int) -> Int { x }\nfn main() { true == n() }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("pass exactly 1 argument to `n` to produce an `Int`")
            && d.help
                .contains("replace the `Bool` operand with an `Int` expression")
            && d.help.contains("so both operands have type `Int`")
            && !d.help.contains("expression expression"),
        "{}",
        d.help
    );
    assert!(
        checked("fn n(x: Int) -> Int { x }\nfn main() { print(0 == n(1)); }").is_ok(),
        "the named edit checks"
    );
    // A value callee on the left with a known Bool peer: the peer is
    // named as replaceable when it has another type.
    let d = err("fn n(x: Int) -> Int { x }\nfn main() { n() == true }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("to produce an `Int`")
            && d.help
                .contains("replace the `Bool` operand with an `Int` expression"),
        "{}",
        d.help
    );
    assert!(
        checked("fn n(x: Int) -> Int { x }\nfn main() { print(n(1) == 0); }").is_ok(),
        "the named edit checks"
    );
    // A unit callee on the left with an unknown peer: the comparison
    // still needs two comparable values, and the other operand may not
    // be one yet.
    let d = err("fn log(x: Int) { }\nfn g() { }\nfn main() { log() != g() }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("call both it and the `()` operand as statements first")
            && d.help.contains("compare two values of the same type"),
        "{}",
        d.help
    );
    assert!(
        checked("fn log(x: Int) { }\nfn g() { }\nfn main() { log(1); g(); print(0 != 0); }")
            .is_ok(),
        "the named edit checks"
    );
    // A print argument inside a parenthesised call is not itself
    // wrapped, so its help must not name the outer parentheses.
    let d = err("fn take(x: Int) { }\nfn main() { (take(print(1))) }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("keep the `print(...);` as a statement")
            && !d.help.contains("remove the parentheses"),
        "{}",
        d.help
    );
}

// every comparison diagnostic names the unit peer's
// replacement as well, not only the current operand's edit.
#[test]
fn comparison_unit_peer_names_both_repairs() {
    // A string on one side with a unit callee on the other.
    let d = err("fn g() { }\nfn main() { g() == \"s\" }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help.contains("call the unit function as a statement too")
            && d.help.contains("compare two values of the same type"),
        "{}",
        d.help
    );
    // The string on the left with a unit callee on the right.
    let d = err("fn g() { }\nfn main() { if \"s\" == g() { } }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help.contains("compare two values of the same type")
            && d.help.contains("print the text with"),
        "{}",
        d.help
    );
    // An undefined name on the right with a unit callee on the left.
    let d = err("fn g() { }\nfn main() { g() == missing }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("replace the `()` operand with a value of the same type"),
        "{}",
        d.help
    );
    // An unknown callee on the right with a unit callee on the left.
    let d = err("fn g() { }\nfn main() { g() == missing() }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help
            .contains("replace the `()` operand with a value of the same type"),
        "{}",
        d.help
    );
    // A called variable on the right with a unit callee on the left.
    let d = err("fn g() { }\nfn main() { let x = 1; g() == x() }");
    assert_eq!(d.code, codes::E1007);
    assert!(
        d.help
            .contains("replace the `()` operand with a value of the same type"),
        "{}",
        d.help
    );
    // A function name on the right with a unit callee on the left.
    let d = err("fn g() { }\nfn n() -> Int { 1 }\nfn main() { g() == n }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help
            .contains("replace the `()` operand with a value of the same type"),
        "{}",
        d.help
    );
    // A print on the right with a unit callee on the left.
    let d = err("fn g() { }\nfn main() { g() == print(1) }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("call the unit function as a statement too")
            && d.help.contains("compare two values of the same type"),
        "{}",
        d.help
    );
}

// an E1104 in a position that rejects the operator's
// result names the position's step too, and a condition alternative
// supplies the missing condition.
#[test]
fn e1104_names_the_outer_position_step() {
    // A comparison in a unit tail: fixing the operands leaves a `Bool`
    // tail, so the help also names printing the result in a statement.
    let d = err("fn g() { }\nfn main() { g() < true }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("replace the `()` operand with an `Int` expression")
            && d.help
                .contains("print a `Bool` expression such as `0 < 1` in a statement")
            && d.help.contains("because the block's value must be `()`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); print(0 < 1); }").is_ok(),
        "the named edit checks"
    );
    // A nested conjunction in an Int position: the outer edit is kept
    // and the inner operator produces a `Bool` that needs printing.
    let d = err("fn main() { (true && 1) == false }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("make both operands `Bool`")
            && d.help.contains("then print the result in a statement"),
        "{}",
        d.help
    );
    assert!(
        checked("fn main() { print((true && true) == false); }").is_ok(),
        "the named edit checks"
    );
    // Two unit calls compared in a condition: moving both to statements
    // leaves an empty condition, so the help names the condition too.
    let d = err("fn g() { }\nfn main() { if g() < g() { } }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains(
            "or call the functions as separate statements first, then write a `Bool` condition"
        ),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); g(); if 0 < 1 { } }").is_ok(),
        "the named edit checks"
    );
    // A unit and Bool operand in a condition: the separate-statement
    // alternative names the condition as well.
    let d = err("fn g() { }\nfn main() { if g() < true { } }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains(
            "or call the function as a separate statement first, then write a `Bool` condition"
        ),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); if 0 < 1 { } }").is_ok(),
        "the named edit checks"
    );
}

// an E1105/E1111 in an unannotated `let` initializer must
// keep the binding in its help. Moving the call or `print` to a statement
// and leaving `let x = ;` would be E0201, and removing the binding leaves
// the later use undefined.
#[test]
fn let_initializer_help_keeps_the_binding() {
    let d = err("fn g() { }\nfn main() { let x = g(); print(x); }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.reason.contains("cannot initialize a variable")
            && d.help
                .contains("initialize the variable with a value such as `0`"),
        "{}: {}",
        d.reason,
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); let x = 0; print(x); }").is_ok(),
        "the named edit checks"
    );
    // A parenthesised unit call also names removing the parentheses first.
    let d = err("fn g() { }\nfn main() { let x = (g()); print(x); }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help.contains("remove the parentheses around the call")
            && d.help
                .contains("initialize the variable with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); let x = 0; print(x); }").is_ok(),
        "the named edit checks"
    );
    // A `print` initializer keeps the binding too.
    let d = err("fn main() { let x = print(1); print(x); }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.reason.contains("cannot initialize a variable")
            && d.help
                .contains("initialize the variable with a value such as `0`"),
        "{}: {}",
        d.reason,
        d.help
    );
    assert!(
        checked("fn main() { print(1); let x = 0; print(x); }").is_ok(),
        "the named edit checks"
    );
    // A parenthesised `print` initializer unwraps before the statement.
    let d = err("fn main() { let x = (print(1)); print(x); }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("remove the parentheses around the `print`")
            && d.help
                .contains("initialize the variable with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn main() { print(1); let x = 0; print(x); }").is_ok(),
        "the named edit checks"
    );
}

// a parenthesised peer in a comparison names the
// unwrapping step, because moving `(g());` verbatim would be E0202.
#[test]
fn wrapped_peer_names_the_unwrapping() {
    let d = err("fn g() { }\nfn main() { if (g()) == \"s\" { } }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help
            .contains("remove the parentheses around the `()` operand"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); print(\"s\"); if 0 == 0 { } }").is_ok(),
        "the named edit checks"
    );
    let d = err("fn g() { }\nfn main() { print((g()) == print(1)); }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help
            .contains("remove the parentheses around the `()` operand"),
        "{}",
        d.help
    );
    // An ungrouped peer keeps the previous wording without the unwrapping.
    let d = err("fn g() { }\nfn main() { if g() == \"s\" { } }");
    assert_eq!(d.code, codes::E1109);
    assert!(!d.help.contains("remove the parentheses"), "{}", d.help);
}

// the remaining comparison and E1104 branches
// name an edit that passes the checker in its surrounding position.
#[test]
fn comparison_and_e1104_help_checks_in_context() {
    // A known Bool peer with an unknown Int callee: the peer replacement
    // is named, not only the declaration.
    let d = err("fn main() { true == missing() }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help
            .contains("declare it to return the other operand's type"),
        "{}",
        d.help
    );
    assert!(
        checked("fn missing() -> Bool { true }\nfn main() { print(true == missing()); }").is_ok(),
        "the named edit checks"
    );
    // A function name on the right with a mismatched Bool peer.
    let d = err("fn one() -> Int { 1 }\nfn main() { true == one }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help.contains("change the `Bool` operand to `Int`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn one() -> Int { 1 }\nfn main() { print(0 == one()); }").is_ok(),
        "the named edit checks"
    );
    // A called variable with a mismatched Bool peer.
    let d = err("fn main() { let x = 1; true == x() }");
    assert_eq!(d.code, codes::E1007);
    assert!(
        d.help.contains("change the `Bool` operand to `Int`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn main() { let x = 1; print(0 == x); }").is_ok(),
        "the named edit checks"
    );
    // `!1` in a unit tail names the print step after fixing the operand.
    let d = err("fn main() { !1 }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("change the operand to `Bool`")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(
        checked("fn main() { print(!true); }").is_ok(),
        "the named edit checks"
    );
    // `!g()` in a condition names the condition after the statement.
    let d = err("fn g() { }\nfn main() { if !g() { } }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("call the function as a separate statement first")
            && d.help
                .contains("then write a `Bool` condition such as `0 < 1`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); if 0 < 1 { } }").is_ok(),
        "the named edit checks"
    );
    // `g() + 1` in a condition names the condition after the operands.
    let d = err("fn g() { }\nfn main() { if g() + 1 { } }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("then write a `Bool` condition such as `0 < 1`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); if 0 < 1 { } }").is_ok(),
        "the named edit checks"
    );
    // A comparison in a unit tail: the separate-statement alternative
    // also says to compare the two values again before printing.
    let d = err("fn g() { }\nfn main() { g() < true }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("call the function as a separate statement first")
            && d.help
                .contains("print a `Bool` expression such as `0 < 1` in a statement"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); print(0 < 1); }").is_ok(),
        "the named edit checks"
    );
}

// grouped value peers, unary/binary
// positions and the Init wording for functions, unknown calls and strings.
#[test]
fn grouped_value_peer_and_init_help_are_legal() {
    // A grouped Int peer with a unit callee: the parenthesised value is
    // kept, not unwrapped as a unit call.
    let d = err("fn log(x: Int) { }\nfn main() { print((1) == log()); }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        !d.help
            .contains("remove the parentheses around the `()` operand"),
        "{}",
        d.help
    );
    assert!(
        checked("fn log(x: Int) { }\nfn main() { log(1); print(1 == 0); }").is_ok(),
        "the named edit checks"
    );
    // A grouped unit peer is still unwrapped.
    let d = err("fn g() { }\nfn log(x: Int) { }\nfn main() { print((g()) == log()); }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("remove the parentheses around the `()` operand"),
        "{}",
        d.help
    );
    // `return !1;` names the print step and a bare return.
    let d = err("fn main() { return !1; }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("print the result in a statement")
            && d.help.contains("write `return;` without a value"),
        "{}",
        d.help
    );
    assert!(
        checked("fn main() { print(!true); return; }").is_ok(),
        "the named edit checks"
    );
    // A nested conjunction in a unit tail names replacing the whole
    // expression as well.
    let d = err("fn main() { (true && 1) + 1 }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("replace the `&&` expression with an `Int` expression")
            && d.help.contains("then print the result in a statement"),
        "{}",
        d.help
    );
    assert!(
        checked("fn main() { print(0 + 1); }").is_ok(),
        "the named edit checks"
    );
    // A typed let initializer: the statement alternative supplies a
    // value of the expected type.
    let d = err("fn g() { }\nfn main() { let x: Int = g() + 1; print(x); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("initialize the variable with a value of type `Int` such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); let x: Int = 0; print(x); }").is_ok(),
        "the named edit checks"
    );
    // A grouped unit operand in a condition names the unwrapping.
    let d = err("fn g() { }\nfn main() { if (g()) == 1 { } }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("remove the parentheses around the `()` operand"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); if 0 < 1 { } }").is_ok(),
        "the named edit checks"
    );
    // Init wording for a function name, an unknown call and a string.
    let d = err("fn g() { }\nfn main() { let x = g; print(x); }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help
            .contains("then initialize the variable with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn main() { g(); let x = 0; print(x); }").is_ok(),
        "the named edit checks"
    );
    let d = err("fn main() { let x = missing(); print(x); }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help
            .contains("then initialize the variable with a value such as `0`"),
        "{}",
        d.help
    );
    let d = err("fn main() { let x = \"s\"; print(x); }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help
            .contains("then initialize the variable with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn main() { print(\"s\"); let x = 0; print(x); }").is_ok(),
        "the named edit checks"
    );
    let d = err("fn main() { if \"s\" { } }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help
            .contains("print the text in a separate statement first")
            && d.help.contains("then write a `Bool` condition"),
        "{}",
        d.help
    );
    assert!(
        checked("fn main() { print(\"s\"); if true { } }").is_ok(),
        "the named edit checks"
    );
}

// a known comparison peer survives an
// inner operator, a same-type substitution is not offered for an unknown
// peer, and the return-type alternative names every completing path.
#[test]
fn nested_comparison_peer_and_return_help_are_legal() {
    // An inner Bool operator inside an Int comparison: the help names
    // changing the peer operand as well as fixing the count.
    let d = err("fn b(x: Int) -> Bool { true }\nfn main() { if 1 == (true && b()) { } }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("change the `Int` operand to a `Bool` expression"),
        "{}",
        d.help
    );
    assert!(
        checked("fn b(x: Int) -> Bool { true }\nfn main() { if false == (true && b(1)) { } }")
            .is_ok(),
        "the named edit checks"
    );
    // A known Bool peer with an unknown callee: the same-type
    // substitution is not offered because the peer already has that type.
    let d = err("fn main() { if true == missing() { } }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        !d.help.contains("replace the `Bool` operand with `Bool`"),
        "{}",
        d.help
    );
    assert!(
        checked("fn missing() -> Bool { true }\nfn main() { if true == missing() { } }").is_ok(),
        "the named edit checks"
    );
    // A function name on the left with an unknown peer: the sibling is
    // replaced if it is not a value.
    let d = err("fn g() {} fn main() { print(g == true); }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help
            .contains("replace this operand with a `Bool` expression")
            && !d.help.contains("to produce a `()` operand"),
        "{}",
        d.help
    );
    // A unit function on the left of a function name: both operands must
    // become comparable values.
    let d = err("fn g() {} fn main() { print(g() == g); }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help
            .contains("replace the `()` operand with a value of type `Int` or `Bool`"),
        "{}",
        d.help
    );
    // E1101 in a unit return names every completing path.
    let d = err("fn f(c: Bool) { if c { return 1; } }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("give every completing path a value of that type"),
        "{}",
        d.help
    );
    assert!(
        checked("fn f(c: Bool) -> Int { if c { return 1; } 0 }\nfn main() { }").is_ok(),
        "the named edit checks"
    );
    // E1107 for a bare return in a value function names removing the
    // return type, not changing it to another value type.
    let d = err("fn f() -> Int { return; }\nfn main() { }");
    assert_eq!(d.code, codes::E1107);
    assert!(
        d.help.contains("remove the return type")
            && d.help.contains("write `return;` without a value"),
        "{}",
        d.help
    );
    assert!(
        checked("fn f() { return; }\nfn main() { }").is_ok(),
        "the named edit checks"
    );
}

// the help for a nested argument,
// unary or binary child, direct equality operand, initializer move and
// signature change names every edit the surrounding position still needs.
#[test]
fn enclosing_position_and_signature_help_are_legal() {
    // an argument error inside a call that is an operand of a
    // comparison with a unit sibling names the sibling edit too, in both
    // operand orders.
    for source in [
        "fn g() {}\nfn n(x: Int) -> Int { x }\nfn main() { if g() == n(g()) {} }",
        "fn g() {}\nfn n(x: Int) -> Int { x }\nfn main() { if n(g()) == g() {} }",
    ] {
        let d = err(source);
        assert_eq!(d.code, codes::E1105, "{source}: {}", d.help);
        assert!(
            d.help.contains("call the `()` operand as a statement")
                && d.help.contains("replace it with an `Int` expression"),
            "{source}: {}",
            d.help
        );
    }
    assert!(
        checked("fn g() {}\nfn n(x: Int) -> Int { x }\nfn main() { g(); g(); if 0 == n(0) {} }")
            .is_ok()
    );
    assert!(
        checked("fn g() {}\nfn n(x: Int) -> Int { x }\nfn main() { g(); g(); if n(0) == 0 {} }")
            .is_ok()
    );
    let d = err("fn g() {}\nfn n(x: Int) -> Int { x }\nfn main() { if g() == n(print(1)) {} }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help.contains("call the `()` operand as a statement"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() {}\nfn n(x: Int) -> Int { x }\nfn main() { g(); print(1); if 0 == n(0) {} }"
        )
        .is_ok()
    );
    let d = err("fn g() {}\nfn n(x: Int) -> Int { x }\nfn main() { if g() == n(n()) {} }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("call the `()` operand as a statement"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() {}\nfn n(x: Int) -> Int { x }\nfn main() { g(); if 0 == n(n(1)) {} }")
            .is_ok()
    );
    // A unary child of a comparison with a known peer carries the peer
    // mismatch into the E1103 help.
    for source in [
        "fn b(x: Int) -> Bool { true }\nfn main() { if 1 == !b() {} }",
        "fn b(x: Int) -> Bool { true }\nfn main() { if !b() == 1 {} }",
    ] {
        let d = err(source);
        assert_eq!(d.code, codes::E1103, "{source}: {}", d.help);
        assert!(
            d.help
                .contains("change the `Int` operand to a `Bool` expression"),
            "{source}: {}",
            d.help
        );
    }
    assert!(checked("fn b(x: Int) -> Bool { true }\nfn main() { if false == !b(1) {} }").is_ok());
    // A nested binary child keeps the comparison's unit peer.
    for source in [
        "fn b(x: Int) -> Bool { true }\nfn g() {}\nfn main() { g() == (true && b()) }",
        "fn b(x: Int) -> Bool { true }\nfn g() {}\nfn main() { (true && b()) == g() }",
    ] {
        let d = err(source);
        assert_eq!(d.code, codes::E1103, "{source}: {}", d.help);
        assert!(
            d.help.contains("call the `()` operand as a statement")
                && d.help.contains("replace it with a `Bool` expression"),
            "{source}: {}",
            d.help
        );
    }
    assert!(
        checked("fn b(x: Int) -> Bool { true }\nfn g() {}\nfn main() { g(); print(true == (true && b(1))); }")
            .is_ok()
    );

    // direct equality operands select both edits before the
    // outer print step.
    let d = err("fn one() -> Int { 1 }\nfn main() { one == true }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help.contains("change the `Bool` operand to `Int`")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn one() -> Int { 1 }\nfn main() { print(one() == 0); }").is_ok());
    let d = err("fn main() { let x = 1; x() == true }");
    assert_eq!(d.code, codes::E1007);
    assert!(
        d.help.contains("remove the argument list after `x`")
            && d.help.contains("change the `Bool` operand to `Int`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let x = 1; print(x == 0); }").is_ok());
    let d = err("fn main() { true == missing }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("let missing: Bool = ...;")
            && !d.help.contains("let missing: Int = ...;")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let missing: Bool = false; print(true == missing); }").is_ok());
    let d = err("fn g() {}\nfn main() { g() == g }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help.contains("call both") || d.help.contains("call the `()` operand as a statement too"),
        "{}",
        d.help
    );
    assert!(checked("fn g() {}\nfn main() { g(); g(); print(0 == 0); }").is_ok());
    for source in [
        "fn g() {}\nfn main() { print(1) == g() }",
        "fn g() {}\nfn main() { g() == print(1) }",
        "fn g() {}\nfn main() { \"s\" == g() }",
    ] {
        let d = err(source);
        assert!(
            d.help.contains("compare two values of the same type"),
            "{source}: {}",
            d.help
        );
    }
    assert!(checked("fn g() {}\nfn main() { print(1); g(); print(0 == 0); }").is_ok());
    assert!(checked("fn g() {}\nfn main() { g(); print(1); print(0 == 0); }").is_ok());

    // an operator inside an outer operator whose result type
    // differs from its operand type names the operand type.
    for (source, fix) in [
        ("fn main() { (true + 1) < 2 }", "make both operands `Int`"),
        ("fn main() { 2 > (true + 1) }", "make both operands `Int`"),
        ("fn main() { (-true) < 2 }", "change the operand to `Int`"),
        ("fn main() { 2 > (-true) }", "change the operand to `Int`"),
    ] {
        let d = err(source);
        assert_eq!(d.code, codes::E1104, "{source}: {}", d.help);
        assert!(
            d.help.contains(fix) && d.help.contains("print the result"),
            "{source}: {}",
            d.help
        );
        assert!(
            !d.help.contains("a `Bool` expression instead"),
            "{source}: {}",
            d.help
        );
    }
    assert!(checked("fn main() { print(0 < 2); }").is_ok());
    assert!(checked("fn main() { print((-1) < 2); }").is_ok());

    // moving a call to a statement keeps the binding and the
    // surrounding value in every initializer position.
    let d = err("fn g() {}\nfn main() { let x: Int = g; print(x); }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help
            .contains("initialize the variable with a value of type `Int` such as `0`"),
        "{}",
        d.help
    );
    assert!(checked("fn g() {}\nfn main() { g(); let x: Int = 0; print(x); }").is_ok());
    let d = err("fn main() { let x = missing(); print(x); }");
    assert_eq!(d.code, codes::E1002);
    assert!(
        d.help
            .contains("declare it to return nothing and call it as a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn missing() {}\nfn main() { missing(); let x = 0; print(x); }").is_ok());
    for source in [
        "fn g() {}\nfn main() { let x = g() + 1; print(x); }",
        "fn g() {}\nfn main() { let x = 1 + g(); print(x); }",
    ] {
        let d = err(source);
        assert_eq!(d.code, codes::E1104, "{source}: {}", d.help);
        assert!(
            d.help.contains("separate statement first")
                && d.help
                    .contains("initialize the variable with a value of type `Int` such as `0`"),
            "{source}: {}",
            d.help
        );
    }
    assert!(checked("fn g() {}\nfn main() { g(); let x = 0; print(x); }").is_ok());
    let d = err("fn g() {}\nfn main() { let x: Bool = g() + 1; print(x); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("initialize the variable with a value of type `Bool` such as `false`"),
        "{}",
        d.help
    );
    assert!(checked("fn g() {}\nfn main() { g(); let x: Bool = 0 < 1; print(x); }").is_ok());
    let d = err("fn g() {}\nfn main() { let x: Int = -(g()); print(x); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("remove the parentheses around the call")
            && d.help.contains("use a value such as `0` as the operand"),
        "{}",
        d.help
    );
    assert!(checked("fn g() {}\nfn main() { g(); let x: Int = -0; print(x); }").is_ok());
    let d = err("fn main() { let x = \"s\" + 1; print(x); }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help
            .contains("as a statement first, then use an `Int` operand"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(\"s\"); let x = 0 + 1; print(x); }").is_ok());
    let d = err("fn g() {}\nfn main() { g() + 1 }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("print an `Int` expression such as `0 + 1` in a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn g() {}\nfn main() { g(); print(0 + 1); }").is_ok());
    let d = err("fn g() {}\nfn main() { g() < true }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("print a `Bool` expression such as `0 < 1` in a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn g() {}\nfn main() { g(); print(0 < 1); }").is_ok());
    let d = err("fn g() {}\nfn main() { if (g()) + 1 {} }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("remove the parentheses around the `()` operand"),
        "{}",
        d.help
    );
    let d = err("fn main() { if \"s\" {} }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help.contains("such as `0 < 1`") && !d.help.contains("x < 0"),
        "{}",
        d.help
    );

    // a signature-change option accounts for existing returns,
    // the reachable tail and removed parameter uses.
    let d = err("fn f(c: Bool) -> Int { if c { return; } 1 }\nfn main() { }");
    assert_eq!(d.code, codes::E1107);
    assert!(
        d.help.contains("return 0;") && !d.help.contains("remove the return type"),
        "{}",
        d.help
    );
    assert!(checked("fn f(c: Bool) -> Int { if c { return 0; } 1 }\nfn main() { }").is_ok());
    let d = err("fn f(c: Bool) -> Int { if c { return 1; } true }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("change every `return` statement to return a `Bool` value"),
        "{}",
        d.help
    );
    assert!(checked("fn f(c: Bool) -> Bool { if c { return true; } true }\nfn main() { }").is_ok());
    let d = err("fn main(x: Int) { print(x); }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains("let x = 0;") && d.help.contains("before its use"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let x = 0; print(x); }").is_ok());
    let d = err("fn main(x: Int) { }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help == "declare `main` as `fn main() { ... }`.",
        "{}",
        d.help
    );
    let d = err("fn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("print or remove the returned value in the body"),
        "{}",
        d.help
    );
}

// an equality chain fails once at its leftmost
// operand without rechecking that subtree, and an annotated initializer
// keeps its dedicated help reachable.
#[test]
fn equality_chain_help_is_bounded_and_annotated_let_keeps_its_context() {
    // A long failing chain checks the left subtree once: this completes
    // quickly and reports the leftmost name, not an exponential walk.
    let mut chain = String::from("missing");
    for _ in 0..40 {
        chain.push_str(" == true");
    }
    let source = format!("fn main() {{ let x = {chain}; }}");
    let d = err(&source);
    assert_eq!(d.code, codes::E1001);
    assert_eq!(d.location, Location::new(1, 21));
    assert!(
        d.help.contains("let missing: Bool = ...;") && !d.help.contains("let missing: Int = ...;"),
        "{}",
        d.help
    );
    let d = err("fn main() { let x = missing == true == true; }");
    assert_eq!(d.code, codes::E1001);
    assert_eq!(d.location, Location::new(1, 21));
    // Two failing operands still report the left one first.
    let d = err("fn main() { let x = nope == alsonope; }");
    assert_eq!(d.code, codes::E1001);
    assert!(d.message.contains("nope"), "{}", d.message);
    // An associated chain uses the same single pass.
    let d = err("fn main() { let x = one == two == three; }");
    assert_eq!(d.code, codes::E1001);
    assert!(d.message.contains("one"), "{}", d.message);

    // Annotated initializers name the binding's value in their help.
    let d = err("fn g() { }\nfn main() { let x: Int = print(1); }");
    assert_eq!(d.code, codes::E1111);
    assert!(
        d.help
            .contains("initialize the variable with a value of type `Int` such as `0`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(1); let x: Int = 0; }").is_ok());
    let d = err("fn main() { let x: Bool = missing; }");
    assert_eq!(d.code, codes::E1001);
    assert!(d.help.contains("let missing: Bool = ...;"), "{}", d.help);
    assert!(checked("fn main() { let missing: Bool = false; let x: Bool = missing; }").is_ok());
}

// nested argument, operator, statement and
// signature help names the enclosing position's remaining edits.
#[test]
fn enclosing_operator_and_signature_help_name_remaining_edits() {
    // a unit function beside a string interpolates its
    // own name instead of leaking the literal `{name}` placeholder.
    let d = err("fn g() { }\nfn main() { g == \"s\" }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help
            .contains("call the function as a statement `g(...);`")
            && !d.help.contains("{name}")
            && !d.help.contains('{'),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(\"s\"); }").is_ok());
    let d = err("fn g() { }\nfn main() { g == missing }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help
            .contains("call the function as a statement `g(...);`")
            && !d.help.contains("{name}"),
        "{}",
        d.help
    );
    // the argument repair uses the call's own result type for the
    // sibling and keeps the enclosing position step.
    let d = err("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { g() == n(g()) }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help.contains(
            "call the `()` operand as a statement and replace it with an `Int` expression"
        ) && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(
        checked("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { g(); g(); print(0 == n(0)); }")
            .is_ok()
    );
    let d = err("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { true == n(g()) }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help
            .contains("change the `Bool` operand to an `Int` expression")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    let d = err("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { if n(g()) {} }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help
            .contains("compare its result because a condition needs a `Bool`"),
        "{}",
        d.help
    );
    let d = err("fn g() { }\nfn n(x: Int) -> Int { x }\nfn f() -> Bool { n(g()) }\nfn main() { }");
    assert_eq!(d.code, codes::E1105);
    assert!(d.help.contains("compare its result"), "{}", d.help);
    let d = err("fn g() { }\nfn main() { if print(g()) {} }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help
            .contains("move the `print(...);` to a statement first and write a `Bool` condition"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(0); if 0 < 1 { } }").is_ok());
    let d = err("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { print(n(g)); }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help
            .contains("then pass a value of type `Int` such as `0` to `n`"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { print(n(0)); }").is_ok());

    // unit peer, nested operators and samples of the wanted type.
    let d = err("fn b(x: Int) -> Bool { true }\nfn g() { }\nfn main() { if g() == !b() {} }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains(
            "call the `()` operand as a statement and replace it with a `Bool` expression"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn b(x: Int) -> Bool { true }\nfn g() { }\nfn main() { g(); if false == !b(1) {} }"
        )
        .is_ok()
    );
    let d = err("fn b(x: Int) -> Bool { true }\nfn main() { 1 == !b() }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("print the result in a statement, because the block's value must be `()`"),
        "{}",
        d.help
    );
    let d = err("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { g() == (n() < 2) }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("replace it with a `Bool` expression")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { g(); print(false == (n(1) < 2)); }"
        )
        .is_ok()
    );
    let d = err("fn g() { }\nfn main() { !g() && true }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("such as `false` as the operand")
            && d.help.contains("then print the result in a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(!false && true); }").is_ok());
    let d = err("fn main() { let x: Int = (-true) < 2; }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("change the operand to `Int`")
            && d.help.contains("a comparison produces a `Bool`")
            && !d.help.contains("produce `Int` instead of `Int`"),
        "{}",
        d.help
    );
    let d = err("fn main() { let x: Int = (true && 1) < 2; }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("replace the `&&` expression with an `Int` expression")
            && d.help.contains("instead of the comparison"),
        "{}",
        d.help
    );

    // statement alternatives carry the final step and use the
    // operator's operand type; same-type peers are not changed.
    let d = err("fn main() { true + 1 }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("then print the result in a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { print(0 + 1); }").is_ok());
    let d = err("fn g() { }\nfn main() { print(g() + true); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("then use an `Int` expression as the operand"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(0 + 1); }").is_ok());
    let d = err("fn g() { }\nfn main() { print(g() && 1); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("then use a `Bool` expression as the operand"),
        "{}",
        d.help
    );
    let d = err("fn g() { }\nfn main() { g == true }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help.contains("call the function as a statement")
            && d.help
                .contains("replace this operand with a `Bool` expression")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(false == true); }").is_ok());
    let d = err("fn main() { if missing {} }");
    assert_eq!(d.code, codes::E1001);
    assert!(d.help.contains("such as `0 < 1`"), "{}", d.help);
    let d = err("fn g() { }\nfn main() { let x = 1; x() == g() }");
    assert_eq!(d.code, codes::E1007);
    assert!(
        d.help
            .contains("replace the `()` operand with a value of the same type")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { let x = 1; g(); print(x == 0); }").is_ok());
    let d = err("fn one() -> Int { 1 }\nfn main() { let x = 1; x() == 1 }");
    assert_eq!(d.code, codes::E1007);
    assert!(
        !d.help.contains("change the `Int` operand to `Int`"),
        "{}",
        d.help
    );

    // signature and binding edits preserve the function and binding type.
    let d = err("fn main(x: Int) { if x > 0 { main(x - 1); } }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("remove the argument from every call to `main`"),
        "{}",
        d.help
    );
    let d = err("fn main() -> Int { let x: Int = main(); 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );
    let d = err("fn f() -> Int { let x: Int = f(); return; }\nfn main() { }");
    assert_eq!(d.code, codes::E1107);
    assert!(
        d.help
            .contains("recursive call in this function needs that result type")
            && !d.help.contains("remove the return type"),
        "{}",
        d.help
    );
    let d = err("fn f(c: Bool) -> Int { if c { return; } }\nfn main() { }");
    assert_eq!(d.code, codes::E1107);
    assert!(
        d.help.contains("return a value on every completing path"),
        "{}",
        d.help
    );
    let d = err("fn f() -> Int { let x: Int = f(); true }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("changing the return type would invalidate the recursive call"),
        "{}",
        d.help
    );
    let d = err("fn f(c: Bool) { if c { return; } 1 }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("the function's bare `return;` keeps the unit return type"),
        "{}",
        d.help
    );
    let d = err("fn main() { let x: Bool = 1; if x {} }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help.contains("produce `Bool` such as `false`")
            && !d.help.contains("change the expected type"),
        "{}",
        d.help
    );
}

// enclosing steps use the call's
// own result, unit returns and tails do not print, operand clauses name
// distinct types, signature edits preserve bindings, and annotation help
// follows the binding's real uses.
#[test]
fn recheck27_help_uses_callee_result_and_scope() {
    // a unit callee is called as a statement, not printed.
    let d = err("fn u(x: Int) { }\nfn g() { }\nfn main() { if u(g()) {} }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help.contains("call the function as a statement first")
            && !d.help.contains("print the function call"),
        "{}",
        d.help
    );
    assert!(checked("fn u(x: Int) { }\nfn g() { }\nfn main() { g(); u(0); if 0 < 1 {} }").is_ok());
    let d = err("fn u(x: Int) { }\nfn g() { }\nfn main() { u(g()) }");
    assert!(!d.help.contains("print the result"), "{}", d.help);
    assert!(checked("fn u(x: Int) { }\nfn g() { }\nfn main() { g(); u(0); }").is_ok());
    let d = err("fn u(x: Int) { }\nfn g() { }\nfn main() { return u(g()); }");
    assert!(!d.help.contains("print the result"), "{}", d.help);
    assert!(checked("fn u(x: Int) { }\nfn g() { }\nfn main() { g(); u(0); return; }").is_ok());
    // A nested comparison operand keeps the enclosing comparison step.
    let d = err("fn n(x: Int) -> Int { x }\nfn g() { }\nfn main() { if !n(g()) {} }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help.contains("replace it with a `Bool` expression")
            && d.help.contains("compare the call's result")
            || d.help.contains("call the function as a statement"),
        "{}",
        d.help
    );
    // A parenthesised print condition names the parentheses and the move.
    let d = err("fn main() { if (print(missing)) {} }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("remove the parentheses around the `print`")
            && d.help
                .contains("move the `print(...);` to a statement first"),
        "{}",
        d.help
    );

    // the unit peer is replaced with the enclosing result type.
    let d = err("fn g() { }\nfn main() { g() == (missing < 2) }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("declare the variable with `let missing: Int = ...;`")
            && d.help
                .contains("replace the `()` operand with a `Bool` expression"),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(false == (0 < 2)); }").is_ok());

    // no duplicated identical-type clause.
    let d = err("fn g() { }\nfn main() { g() == missing }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        !d.help
            .contains("value of the same type and replace the `()` operand"),
        "{}",
        d.help
    );

    // a written removed parameter becomes mutable, and a used
    // main result is replaced by a value rather than dropping the let.
    let d = err("fn main(x: Int) { x = 1; }");
    assert_eq!(d.code, codes::E1006);
    assert!(d.help.contains("let mut x = 0;"), "{}", d.help);
    let d = err("fn main() -> Int { let x: Int = main(); print(x); 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );

    // the recursive guard covers explicit returns, a completing
    // fallthrough adds a tail, and annotation help follows the uses.
    let d = err("fn f() -> Int { let x: Int = f(); return true; }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("changing the return type would invalidate the recursive call"),
        "{}",
        d.help
    );
    let d = err("fn f(c: Bool) -> Int { let x: Int = f(false); if c { return; } }\nfn main() { }");
    assert_eq!(d.code, codes::E1107);
    assert!(
        d.help.contains(
            "add a tail value of type `Int` before the closing brace on the completing path"
        ),
        "{}",
        d.help
    );
    let d = err("fn main() { let x: Int = true; print(x + 1); }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("change the expression to produce `Int` such as `0`")
            && !d.help.contains("change the expected type"),
        "{}",
        d.help
    );
    let d = err("fn main() { let x: Int = true; if x {} }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help.contains("change the expected type to `Bool`"),
        "{}",
        d.help
    );
    let d = err("fn f() -> Int { f(); true }\nfn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        !d.help.contains("invalidate the recursive call"),
        "{}",
        d.help
    );
}

// joined steps never leave `, .`, a unary inside a
// comparison changes the comparison peer instead of contradicting its own
// operand edit, a nested block tail is not a consumed call, and the moved-call
// alternative and unit-tail operand advice each name a complete edit.
#[test]
fn recheck28_step_join_and_alternatives_are_complete() {
    let d = err("fn b(x: Int) -> Bool { true }
fn g() { }
fn main() { if g() == !b() {} }");
    assert_eq!(d.code, codes::E1103);
    assert!(!d.help.ends_with(", ."), "{}", d.help);
    assert!(
        d.help.contains(
            "call the `()` operand as a statement and replace it with a `Bool` expression"
        ),
        "{}",
        d.help
    );
    let d = err("fn g() { }
fn main() { if g() == !missing {} }");
    assert_eq!(d.code, codes::E1001);
    assert!(!d.help.ends_with(", ."), "{}", d.help);
    // A Bool callee in an Int comparison: the comparison peer changes; the
    // help no longer also asks `!` to produce `Int`.
    let d = err("fn b(x: Int) -> Bool { true }
fn main() { if 1 == !b() {} }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        !d.help
            .contains("write an `Int` expression instead of the `!` expression"),
        "{}",
        d.help
    );
    // A discarded nested block tail is not a consumed recursion.
    let d = err("fn f() -> Int { { f() } true }
fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        !d.help.contains("invalidate the recursive call"),
        "{}",
        d.help
    );
    // Arithmetic operator with one unit operand in a unit tail: the first
    // alternative also names the print step.
    let d = err("fn g() { }
fn main() { g() + 1 }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains(
            "replace the `()` operand with an `Int` expression and print the result in a statement"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn main() { g(); print(0 + 1); }"
        )
        .is_ok()
    );
    // The moved-call alternative fills both operands of a mixed comparison.
    let d = err("fn g() { }
fn main() { print(g() + true); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help
            .contains("then use an `Int` expression as the operand and make both operands `Int`"),
        "{}",
        d.help
    );
    // A string compared with an Int: the print alternative also supplies the
    // Int operand.
    let d = err("fn main() { if \"s\" == 1 {} }");
    assert_eq!(d.code, codes::E1109);
    assert!(
        d.help
            .contains("as a statement first and then use an `Int` operand"),
        "{}",
        d.help
    );
    // `x < 0` is no longer suggested without a variable in scope.
    let d = err("fn main() { if 1 {} }");
    assert!(!d.help.contains("x < 0"), "{}", d.help);
    assert!(d.help.contains("0 < 1"), "{}", d.help);
}

// after an argument error inside a unit call is fixed, the
// enclosing position still needs its own edit, and every help below names it.
#[test]
fn unit_call_argument_help_names_the_enclosing_position() {
    // A unit return operand: the call becomes a statement and the `return`
    // loses its operand.
    let d = err("fn u(x: Int) { }
fn g() { }
fn main() { return u(g()); }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help
            .contains("call it as a statement first, then write `return;` without a value"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn u(x: Int) { }
fn g() { }
fn main() { g(); u(0); return; }"
        )
        .is_ok()
    );
    let d = err("fn u(x: Int) { }
fn g() { }
fn f() -> Int { return u(g()); }
fn main() { }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help
            .contains("call it as a statement first, then supply an `Int` expression here"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn u(x: Int) { }
fn g() { }
fn f() -> Int { g(); u(0); return 0; }
fn main() { }"
        )
        .is_ok()
    );

    // An unannotated initializer keeps its binding.
    let d = err("fn u(x: Int) { }
fn g() { }
fn main() { let x = u(g()); }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help
            .contains("initialize the variable with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn u(x: Int) { }
fn g() { }
fn main() { g(); u(0); let x = 0; }"
        )
        .is_ok()
    );

    // A `print` argument supplies a replacement value.
    let d = err("fn u(x: Int) { }
fn g() { }
fn main() { print(u(g())); }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help
            .contains("then supply a value here, because the call returns no value"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn u(x: Int) { }
fn g() { }
fn main() { g(); u(0); print(0); }"
        )
        .is_ok()
    );

    // A comparison in a unit tail: the unit peer is replaced with a value of
    // the repaired side's type and the comparison is printed.
    let d = err("fn u(x: Int) { }
fn g() { }
fn main() { true == u(g()) }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help
            .contains("call the function as a statement and replace it with a `Bool` expression")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(!d.help.contains(".."), "{}", d.help);
    assert!(
        checked(
            "fn u(x: Int) { }
fn g() { }
fn main() { g(); u(0); print(true == false); }"
        )
        .is_ok()
    );

    // A repaired operand inside an arithmetic operator keeps the operator's
    // own step and the unit-tail print step.
    let d = err("fn u(x: Int) { }
fn g() { }
fn main() { 1 + u(g()) }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help.contains(
            "the operator needs an operand of type `Int`, so use an `Int` expression instead, then"
        ) && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn u(x: Int) { }
fn g() { }
fn main() { g(); u(0); print(1 + 0); }"
        )
        .is_ok()
    );

    // A discarded statement and a unit tail need no position step.
    let d = err("fn u(x: Int) { }
fn g() { }
fn main() { u(g()) }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        !d.help.contains("print the result") && !d.help.contains("initialize"),
        "{}",
        d.help
    );
}

// a repaired operand takes the type the inner operator
// produces, not the enclosing comparison's `Bool` result.
#[test]
fn nested_operand_help_uses_the_inner_result_type() {
    // Arithmetic inside a comparison: the unit sibling must become `Int`.
    let d = err("fn g() { }
fn main() { g() == (missing + 2) }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("replace the `()` operand with an `Int` expression"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn main() { let missing: Int = 0; g(); print(false == (missing + 2 > 0)); }"
        )
        .is_ok()
    );
    // The same shape with a comparison inside still needs a `Bool` sibling.
    let d = err("fn g() { }
fn main() { g() == (missing < 2) }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("replace the `()` operand with a `Bool` expression"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn main() { let missing: Int = 0; g(); print(false == (missing < 2)); }"
        )
        .is_ok()
    );

    // A function name and an argument count inside the same shape.
    let d = err("fn g() { }
fn one() -> Int { 1 }
fn main() { g() == (one < 2) }");
    assert_eq!(d.code, codes::E1008);
    assert!(
        d.help.contains("replace it with an `Int` expression")
            && !d.help.contains("replace it with a `Bool` expression"),
        "{}",
        d.help
    );
    let d = err("fn g() { }
fn n(x: Int) -> Int { x }
fn main() { g() == (n() + 2) }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains("replace it with an `Int` expression")
            && !d.help.contains("replace it with a `Bool` expression"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn n(x: Int) -> Int { x }
fn main() { g(); print(false == (n(1) + 2 > 0)); }"
        )
        .is_ok()
    );

    // A call inside an operator operand: the operand step names the
    // repaired side's own type, keeps the unit sibling replacement, and
    // never ends with a dangling connector when the position needs no
    // further step.
    let d = err("fn g() { }
fn b(x: Int) -> Bool { x == 0 }
fn main() { let k = g() == (b(missing) + 1); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains(
            "the operator needs an operand of type `Int`, so use an `Int` expression instead, then call the `()` operand as a statement and replace it with an `Int` expression so both operands of `==` or `!=` have the same type."
        ) && !d.help.ends_with(", .") && !d.help.contains("then ."),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn b(x: Int) -> Bool { x == 0 }
fn main() { g(); let missing: Int = 0; let k = 0 == (missing + 1); }"
        )
        .is_ok()
    );
    // A comparison inside the operand names the `Bool` sibling instead.
    let d = err("fn g() { }
fn b(x: Int) -> Bool { x == 0 }
fn main() { let k = g() == (b(missing) < 2); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("replace it with a `Bool` expression") && !d.help.contains(", ."),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn b(x: Int) -> Bool { x == 0 }
fn main() { g(); let missing: Int = 0; let k = false == (missing < 2); }"
        )
        .is_ok()
    );
    // A grouped unit sibling is unwrapped before it moves.
    let d = err("fn g() { }
fn b(x: Int) -> Bool { x == 0 }
fn main() { (g()) == (b(missing) + 1) }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("remove the parentheses around the `()` operand")
            && !d.help.contains(", ."),
        "{}",
        d.help
    );

    // Matching non-unit equality siblings under an incompatible outer
    // annotation: the sibling step is empty, but the comparison's Bool
    // result still needs the outer Int step (REQ-072).
    let d = err("fn id(x: Int) -> Int { x }
fn main() { let result: Int = id(1) == id(missing); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains(
            "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling, and write an `Int` expression instead of the comparison, because a comparison produces a `Bool`."
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn id(x: Int) -> Int { x }
fn main() { let missing: Int = 0; let result: Int = 0; }"
        )
        .is_ok()
    );
    // The right-hand and grouped forms name the same outer step.
    let d = err("fn id(x: Int) -> Int { x }
fn main() { let result: Int = 1 == id(missing); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("write an `Int` expression instead of the comparison"),
        "{}",
        d.help
    );
    let d = err("fn id(x: Int) -> Int { x }
fn main() { let result: Int = (id(missing) == 1); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("write an `Int` expression instead of the comparison"),
        "{}",
        d.help
    );
    // When the outer position already accepts the comparison's Bool, the
    // simple declaration help stays unchanged.
    let d = err("fn id(x: Int) -> Int { x }
fn main() { let result: Bool = id(1) == id(missing); }");
    assert_eq!(d.code, codes::E1001);
    assert_eq!(
        d.help,
        "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling."
    );

    // A repaired call beside a known sibling keeps the comparison's step.
    let d = err("fn g() { }
fn n(x: Int) -> Int { x }
fn main() { g() == n(g()) }");
    assert_eq!(d.code, codes::E1105);
    assert!(
        d.help.contains("replace it with an `Int` expression")
            && d.help.contains("print the result in a statement"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn g() { }
fn n(x: Int) -> Int { x }
fn main() { g(); g(); print(0 == n(0)); }"
        )
        .is_ok()
    );

    // A call whose own result already has the type the position needs:
    // repairing its inner error is the whole edit, so the help names no
    // return-type change in an annotated let, return, tail or argument.
    for source in [
        "fn id(x: Int) -> Int { x }
fn main() { let a: Int = id(missing); }",
        "fn id(x: Int) -> Int { x }
fn f() -> Int { return id(missing); }
fn main() { }",
        "fn id(x: Int) -> Int { x }
fn f() -> Int { id(missing) }
fn main() { }",
        "fn id(x: Int) -> Int { x }
fn pair(y: Int) { }
fn main() { pair(id(missing)); }",
    ] {
        let d = err(source);
        assert_eq!(d.code, codes::E1001, "{source}");
        assert_eq!(
            d.help,
            "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling.",
            "{source}"
        );
    }
    let d = err("fn b(x: Int) -> Bool { x == 0 }
fn main() { let a: Bool = b(missing); }");
    assert_eq!(d.code, codes::E1001);
    assert_eq!(
        d.help,
        "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling."
    );
    // A mismatched return type still names the needed type.
    let d = err("fn id(x: Int) -> Int { x }
fn main() { let a: Bool = id(missing); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("compare its result because the position needs a `Bool`"),
        "{}",
        d.help
    );
    let d = err("fn b(x: Int) -> Bool { x == 0 }
fn main() { let a: Int = b(missing); }");
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains(
            "use an `Int` expression instead of the call, because the call returns a value of type `Bool`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn id(x: Int) -> Int { x }
fn main() { let missing: Int = 1; let a: Int = id(missing); }"
        )
        .is_ok()
    );
}

// a consumed `main` result names a sample of the type its
// use requires, discarded calls and unit tails need no replacement, and only
// a parameter the body writes becomes a mutable local.
#[test]
fn main_signature_help_uses_each_result_type_and_discarded_tails() {
    let d = err("fn main() -> Bool { let x: Bool = main(); print(x); true }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let x: Bool = false; print(x); }").is_ok());
    let d = err("fn main() -> Bool { if main() {} true }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `false`"
        ),
        "{}",
        d.help
    );
    assert!(checked("fn main() { if false {} }").is_ok());

    // A discarded statement and a unit tail call need no replacement, and a
    // removed parameter the body does not write stays immutable.
    let d = err("fn main(x: Int) { main(x) }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains("let x = 0;") && !d.help.contains("let mut x = 0;"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("replace every other call"), "{}", d.help);
    assert!(checked("fn main() { let x = 0; print(x); main(); }").is_ok());
    let d = err("fn main(x: Int) { main(x - 1); }");
    assert_eq!(d.code, codes::E1006);
    assert!(!d.help.contains("replace every other call"), "{}", d.help);
    assert!(checked("fn main() { let x = 0; print(x); main(); }").is_ok());

    // Only the parameter the body assigns to becomes mutable.
    let d = err("fn main(x: Int, y: Bool) { print(x); print(y); x = 1; }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains("let mut x = 0;") && d.help.contains("let y = false;"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("let mut y"), "{}", d.help);
    assert!(
        checked("fn main() { let mut x = 0; let y = false; print(x); print(y); x = 1; }").is_ok()
    );

    // An initializer in the body supplies `0` for an `Int` binding.
    let d = err("fn main(x: Int) { let y: Int = main(x); print(y); }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let x = 0; let y: Int = 0; print(x); print(y); }").is_ok());
}

// A `let` that shadows a removed `main` parameter hides it: the shadow's
// uses neither keep a replacement binding alive nor make that binding
// mutable, while the shadowing initializer still reads the parameter.
#[test]
fn main_parameter_shadow_uses_respect_scope() {
    // The parameter is never referenced: no replacement binding is needed.
    let d = err("fn main(x: Int) { let mut x = 1; x = 2; print(x); }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help == "declare `main` as `fn main() { ... }`.",
        "{}",
        d.help
    );
    assert!(checked("fn main() { let mut x = 1; x = 2; print(x); }").is_ok());

    // The shadowing initializer reads the parameter once; the later
    // assignment targets the shadow, so the replacement stays immutable.
    let d = err("fn main(x: Int) { let mut x = x; x = 2; }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains("declare `let x = 0;`") && !d.help.contains("let mut x = 0;"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let x = 0; let mut x = x; x = 2; }").is_ok());

    // A shadow inside an inner block ends with that block, so a use after
    // it still refers to the parameter.
    let d = err("fn main(x: Int) { { let x = 1; print(x); } print(x); }");
    assert_eq!(d.code, codes::E1006);
    assert!(d.help.contains("declare `let x = 0;`"), "{}", d.help);
    assert!(checked("fn main() { let x = 0; { let x = 1; print(x); } print(x); }").is_ok());

    // A use only inside a block that shadows the parameter adds no binding.
    let d = err("fn main(x: Int) { { let x = 1; print(x); } }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help == "declare `main` as `fn main() { ... }`.",
        "{}",
        d.help
    );
}

// annotation help starts at the declaring block
// and reads the binding's real uses (shadowing initializer, condition,
// argument, tail, equality peer, assignment), and a discarded statement
// call's argument or a completing path keeps the recursive and tail steps.
#[test]
fn annotation_and_recursion_help_use_the_real_scope_and_paths() {
    // A binding in a nested block: its own block's use is seen.
    let d = err("fn main() { { let x: Int = true; print(x + 1); } }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("change the expression to produce `Int` such as `0`")
            && d.help.contains("used where an `Int` is required"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { { let x: Int = 0; print(x + 1); } }").is_ok());

    // The shadowing initializer reads the old binding (REQ-023).
    let d = err("fn main() { let x: Int = true; let x = x + 1; print(x); }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("change the expression to produce `Int` such as `0`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let x: Int = 0; let x = x + 1; print(x); }").is_ok());

    // A function argument, a return operand and a function tail force the type.
    let d = err("fn main() { let x: Int = true; u(x); } fn u(i: Int) {}");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("change the expression to produce `Int` such as `0`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let x: Int = 0; u(x); } fn u(i: Int) {}").is_ok());
    let d = err("fn f() -> Int { let x: Int = true; return x; }
fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("change the expression to produce `Int` such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f() -> Int { let x: Int = 0; return x; }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn f() -> Bool { let x: Int = true; x }
fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help.contains("change the expected type to `Bool`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f() -> Bool { let x: Bool = false; x }
fn main() { }"
        )
        .is_ok()
    );

    // An equality operand takes the sibling's type.
    let d = err("fn main() { let x: Bool = 1; print(x == 1); }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help.contains("change the expected type to `Int`"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let x: Int = 0; print(x == 1); }").is_ok());

    // A mutable binding with a conflicting use: both edits are named.
    let d = err("fn main() { let mut x: Int = true; x = 1; if x {} }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help.contains("change the expected type to `Bool`")
            && d.help.contains("change the assigned value")
            && d.help.ends_with('.'),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let mut x: Bool = false; x = false; if x {} }").is_ok());
    // every branch of the binding mismatch help is a
    // complete sentence ending with a period.
    for source in [
        "fn main() { let x: Int = true; print(x + 1); if x {} }",
        "fn main() { let mut x: Int = true; x = false; x = 1; }",
        "fn main() { let mut x: Bool = 1; x = 0; if x {} }",
    ] {
        let d = err(source);
        assert_eq!(d.code, codes::E1101);
        assert!(d.help.ends_with('.'), "{source}: {}", d.help);
    }
    let d = err("fn main() { let x: Int = true; print(x + 1); if x {} }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("the binding is used where both `Int` and `Bool` are required")
            && d.help.ends_with('.'),
        "{}",
        d.help
    );
    let d = err("fn main() { let mut x: Int = true; x = false; x = 1; }");
    assert!(
        d.help
            .contains("the binding is assigned both `Int` and `Bool` values")
            && d.help.ends_with('.'),
        "{}",
        d.help
    );
    let d = err("fn main() { let mut x: Bool = 1; x = 0; if x {} }");
    assert!(
        d.help
            .contains("change the expression to produce `Bool` such as `false`")
            && d.help.ends_with('.'),
        "{}",
        d.help
    );

    // a discarded statement call's argument is still consumed, so the
    // return type cannot simply change to Bool.
    let d = err("fn f() -> Int { u(f()); return true; } fn u(x: Int) {} fn main() {}");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("changing the return type would invalidate the recursive call"),
        "{}",
        d.help
    );
    assert!(checked("fn f() -> Int { u(f()); return 0; } fn u(x: Int) {} fn main() {}").is_ok());
    let d = err("fn f() -> Int { print(f()); return; } fn main() {}");
    assert_eq!(d.code, codes::E1107);
    assert!(
        d.help
            .contains("recursive call in this function needs that result type"),
        "{}",
        d.help
    );
    assert!(checked("fn f() -> Int { print(f()); return 0; } fn main() {}").is_ok());

    // A bare return in a function that also has value returns still names the
    // completing path when the body can fall off its end.
    let d = err(
        "fn f(c: Bool) -> Int { if c { return 1; } if c { return; } }
fn main() { }",
    );
    assert_eq!(d.code, codes::E1107);
    assert!(
        d.help
            .contains("add a tail value of type `Int` before the closing brace"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn f(c: Bool) -> Int { if c { return 1; } if c { return 0; } 0 }
fn main() { }"
        )
        .is_ok()
    );
}

// changing the `main` signature accounts for calls to
// `main` in other functions too: arguments, a consumed result and a tail.
#[test]
fn main_signature_help_names_calls_in_other_functions() {
    let d = err("fn helper() { main(1); }
fn main(n: Int) {}");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("remove the argument from every call to `main`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() { main(); }
fn main() {}"
        )
        .is_ok()
    );

    let d = err("fn helper() -> Int { main() }
fn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Int { 0 }
fn main() { }"
        )
        .is_ok()
    );

    let d = err("fn helper() { let x = main(); print(x); }
fn main() -> Int { 1 }");
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );
    let d = err("fn helper() { if main() {} }
fn main() -> Bool { true }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `false`"
        ),
        "{}",
        d.help
    );
    // A discarded call in another function still needs no replacement.
    let d = err("fn helper() { main(); }
fn main(n: Int) {}");
    assert!(
        d.help == "declare `main` as `fn main() { ... }`.",
        "{}",
        d.help
    );

    // A unit tail call to `main` in another unit function becomes a legal
    // unit tail once the signature is repaired, so it is not replaced; the
    // case.
    let d = err("fn helper() { main() }
fn main(n: Int) {}");
    assert_eq!(d.code, codes::E1006);
    assert!(!d.help.contains("replace every other call"), "{}", d.help);
    assert!(
        checked(
            "fn helper() { main() }
fn main() {}"
        )
        .is_ok()
    );
    let d = err("fn helper() { main() }
fn main() -> Int { 1 }");
    assert!(!d.help.contains("replace every other call"), "{}", d.help);

    // An equality sibling whose syntactic type is unknown still consumes
    // the call's result, so the replacement is named.
    let d = err("fn helper(x: Int) -> Bool { main() == x }
fn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper(x: Int) -> Bool { 0 == x }
fn main() { }"
        )
        .is_ok()
    );

    // A parameter or a value-returning call on the other side of an
    // equality fixes the sibling's type too, so a Bool parameter names
    // `false` rather than falling back to the former return type, and an
    // Int parameter or an Int-returning call names `0`.
    let d = err("fn helper(x: Bool) -> Bool { main() == x }
fn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `false`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper(x: Bool) -> Bool { false == x }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn helper(x: Int) -> Bool { main() == x }
fn main() -> Bool { true }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );
    let d = err("fn helper() -> Bool { main() == one() }
fn one() -> Bool { true }
fn main() -> Int { 1 }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `false`"
        ),
        "{}",
        d.help
    );
    let d = err("fn helper() -> Bool { main() == one() }
fn one() -> Int { 1 }
fn main() -> Bool { true }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );

    // Local bindings visible at the equality fix the sibling type too,
    // with the initializer read before the binding is introduced and a
    // shadowing binding hiding the outer name.
    let d = err("fn helper() -> Bool { let x = true; main() == x }
fn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `false`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let x = true; false == x }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn helper() -> Bool { let x: Int = 1; main() == x }
fn main() -> Bool { true }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );
    let d = err("fn helper(x: Bool) -> Bool { let x = 1; main() == x }
fn main() -> Bool { true }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );
    // A nested block's tail is discarded, so a bare unit tail call there
    // needs no replacement, but an operator inside that tail still
    // consumes the call's result and is named.
    let d = err(
        "fn helper() -> Bool { let x = true; { let x = 1; main() == x } }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );
    let d = err("fn helper() -> Bool { { main() } true }
fn main() -> Int { 1 }");
    assert!(!d.help.contains("replace every other call"), "{}", d.help);
    let d = err("fn helper() -> Bool { { main() + 1 } true }
fn main() -> Int { 1 }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );

    // An unannotated binding initialized by `main()` takes the type its
    // uses in the block require, so a Bool use names `false` even when
    // `main` formerly returned `Int`.
    let d = err("fn helper() -> Bool { let x = main(); x == true }
fn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let x = false; x == true }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn helper() -> Bool { let x = main(); print(x > 0); true }
fn main() -> Bool { true }");
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );
    let d = err(
        "fn helper() -> Bool { let x = main(); let y: Bool = x; print(y); true }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    // Conflicting uses fall back to the former return type, and a
    // discarded or unconstrained one keeps the fallback too.
    let d = err("fn helper() -> Bool { let x = main(); print(x); true }
fn main() -> Int { 1 }");
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );

    // The nested-block case has an outer tail value and a checked repair,
    // and an inner shadowing binding restores the outer name after the
    // block ends.
    let d = err(
        "fn helper() -> Bool { let x = true; { let x = 1; main() == x } true }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let x = true; { let x = 1; 0 == x } true }
fn main() { }"
        )
        .is_ok()
    );
    let d = err(
        "fn helper() -> Bool { let x = true; { let x = 1; print(x + 1); } main() == x }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `false`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let x = true; { let x = 1; print(x + 1); } false == x }
fn main() { }"
        )
        .is_ok()
    );

    // A comparison on the sibling side is `Bool`, not `Int`, so the sample
    // is `false`; and a `return` inside a nested block keeps the function's
    // return type while the block's own tail stays discarded.
    let d = err("fn helper() -> Bool { let x = main(); x == (1 < 2) }
fn main() -> Bool { true }");
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let x = false; x == (1 < 2) }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn helper() -> Bool { let x = main(); x == (1 <= 2) }
fn main() -> Int { 1 }");
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    let d = err("fn helper() -> Bool { let x = main(); print(x > 0); true }
fn main() -> Bool { true }");
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );
    let d = err(
        "fn helper(x: Bool) -> Bool { if x { let y = main(); return y; } false }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper(x: Bool) -> Bool { if x { let y = false; return y; } false }
fn main() { }"
        )
        .is_ok()
    );

    // A nested block's discarded tail is not the function's return value,
    // so an `Int` use there still selects `0`; and an equality sibling that
    // is a parameter resolves through the shared syntactic type, so `x == b`
    // with `b: Bool` selects `false`.
    let d = err(
        "fn helper() -> Bool { { let x = main(); print(x + 1); x } true }
fn main() -> Bool { true }",
    );
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { { let x = 0; print(x + 1); x } true }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn helper(b: Bool) -> Bool { let x = main(); x == b }
fn main() -> Int { 1 }");
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper(b: Bool) -> Bool { let x = false; x == b }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn helper(b: Bool) -> Bool { let x = main(); b == x }
fn main() -> Int { 1 }");
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    let d = err("fn helper(b: Int) -> Bool { let x = main(); x == b }
fn main() -> Bool { true }");
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );

    // A binding that shadows an outer parameter hides its type: an Int
    // use fixes the sample at `0` even though the self-comparison alone
    // names no type, and an explicit `return main();` in a value function
    // names the function return type as the required sample.
    let d = err(
        "fn helper(x: Bool) -> Bool { let x = main(); print(x + 1); x == x }
fn main() -> Bool { true }",
    );
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper(x: Bool) -> Bool { let x = 0; print(x + 1); x == x }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn helper() -> Bool { return main(); }
fn main() -> Int { 1 }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `false`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { return false; }
fn main() { }"
        )
        .is_ok()
    );
    let d = err("fn helper() -> Int { return main(); }
fn main() -> Bool { true }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );

    // An assignment's value must fit the target binding's type, so
    // `b = main()` with `b: Bool` names `false` even when `main` formerly
    // returned `Int`; an `Int` target names `0`.
    let d = err("fn helper() -> Bool { let mut b = true; b = main(); b }
fn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `false`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let mut b = true; b = false; b }
fn main() { }"
        )
        .is_ok()
    );
    let d = err(
        "fn helper() -> Bool { let mut x: Bool = true; x = main(); x }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `false`"
        ),
        "{}",
        d.help
    );
    let d = err("fn helper() -> Bool { let mut n = 1; n = main(); n == 1 }
fn main() -> Bool { true }");
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with a value such as `0`"
        ),
        "{}",
        d.help
    );

    // Assigning a `main()`-initialized binding to another binding gives the
    // initializer the target's type, so `b = x` with `b: Bool` names `false`
    // even when `main` formerly returned `Int`.
    let d = err(
        "fn helper() -> Bool { let mut b = true; let x = main(); b = x; b }
fn main() -> Int { 1 }",
    );
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let mut b = true; let x = false; b = x; b }
fn main() { }"
        )
        .is_ok()
    );
    let d = err(
        "fn helper() -> Bool { let mut n = 1; let x = main(); n = x; n == 1 }
fn main() -> Bool { true }",
    );
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let mut n = 1; let x = 0; n = x; n == 1 }
fn main() { }"
        )
        .is_ok()
    );
    // Assigning a constant into the tracked binding still reads the target's
    // type for the write, not the constant's syntax.
    let d = err(
        "fn helper() -> Bool { let mut b = true; let x = main(); b = 1; b }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );

    // One group of uses that needs both `Bool` and `Int` cannot share a
    // single sample, so the clause names each type's value instead.
    let d = err("fn helper() -> Int { let mut b = true; b = main(); main() }
fn main() -> Int { 1 }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains(
            "replace every other call to `main` whose result is used with `false` where a `Bool` is required and `0` where an `Int` is required"
        ),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Int { let mut b = true; b = false; 0 }
fn main() { }"
        )
        .is_ok()
    );

    // A used call only in `main`'s own body must not also claim there is a
    // call in another function; a cross-function use is already covered by
    // the single clause.
    let d = err("fn main() -> Int { let y = main(); }");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`")
            && !d.help.contains("another function"),
        "{}",
        d.help
    );
    assert!(checked("fn main() { let y = 0; }").is_ok());
    let d = err("fn main() -> Int { if main() {} }");
    assert!(
        d.help
            .contains("replace every other call to `main` whose result is used")
            && !d.help.contains("another function"),
        "{}",
        d.help
    );
    let d = err("fn helper() -> Int { main() }
fn main() -> Int { }");
    assert!(!d.help.contains("another function"), "{}", d.help);

    // Copying a `main()`-initialized binding into another binding keeps the
    // tracked value, so uses of the alias count for the tracked binding.
    let d = err(
        "fn helper() -> Bool { let x = main(); let y = x; y == true }
fn main() -> Int { 1 }",
    );
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let x = false; let y = x; y == true }
fn main() { }"
        )
        .is_ok()
    );
    let d = err(
        "fn helper() -> Bool { let x = main(); let mut y = true; y = x; y == true }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    let d = err(
        "fn helper() -> Bool { let x = main(); { let y = x; print(y + 1); } true }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `0`"),
        "{}",
        d.help
    );
    // A shadowing binding inside a nested block must not drop the outer
    // alias when the block ends: the outer `y` still holds `x`'s value.
    let d = err(
        "fn helper() -> Bool { let x = main(); let y = x; { let y = 1; } y }
fn main() -> Int { 1 }",
    );
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool { let x = false; let y = x; { let y = 1; } y }
fn main() { }"
        )
        .is_ok()
    );
    // The same holds for a shadowing binding inside an `if` body.
    let d = err(
        "fn helper() -> Bool { let x = main(); let y = x; if true { let y = 1; } y }
fn main() -> Int { 1 }",
    );
    assert!(
        d.help
            .contains("replace `main()` in the `let` initializer with a value such as `false`"),
        "{}",
        d.help
    );
}

// a later re-declaration of the tracked name hides the name itself while an
// alias created before it keeps holding the value and its uses still count.
#[test]
fn alias_after_shadowing_redeclaration_is_still_tracked() {
    let d = err("fn helper() -> Bool {
    let x = main();
    let y = x;
    let x = 1;
    y
}
fn main() -> Int {
    1
}");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains("with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool {
    let x = false;
    let y = x;
    let x = 1;
    y
}
fn main() { }"
        )
        .is_ok()
    );

    // Uses of the re-declared name itself no longer count for the tracked
    // binding: the alias is unused and the former return type picks the sample.
    let d = err("fn helper() -> Bool {
    let x = main();
    let y = x;
    let x = 1;
    x == 1
}
fn main() -> Int {
    1
}");
    assert!(d.help.contains("with a value such as `0`"), "{}", d.help);
}

// an alias initialized from the tracked binding keeps the tracked type
// through a later assignment to the alias, so the assigned value fixes the
// binding's type instead of dropping the alias.
#[test]
fn alias_assignment_keeps_the_tracked_type() {
    let d = err("fn helper() -> Bool {
    let x = main();
    let mut y = x;
    let x = 1;
    y = true;
    y
}
fn main() -> Int {
    1
}");
    assert_eq!(d.code, codes::E1006);
    assert!(
        d.help.contains("with a value such as `false`"),
        "{}",
        d.help
    );
    assert!(
        checked(
            "fn helper() -> Bool {
    let x = false;
    let mut y = x;
    let x = 1;
    y = true;
    y
}
fn main() { }"
        )
        .is_ok()
    );
}

// A non-equality operator whose operand fails also names a wrong-type
// sibling: fixing only the reported operand would still leave the operator
// rejected. A sibling that already fits, or a help that names the other
// operand, is left alone.
#[test]
fn nested_operator_names_the_wrong_sibling() {
    let d = err("fn g() { }\nfn main() { print(1 + g() + true); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains(
            "and replace the other operand of the enclosing operator with an `Int` expression."
        ),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(1 + 0 + 0); }").is_ok());

    let d = err("fn g() { }\nfn main() { print(g() && true && 1); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains("and replace the other operand of the enclosing operator with a `Bool` expression such as `0 < 1`."),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(false && true && false); }").is_ok());

    let d = err("fn g() { }\nfn main() { print(1 + g() < true); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains(
            "and replace the other operand of the enclosing operator with an `Int` expression."
        ),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(1 + 0 < 0); }").is_ok());

    // A sibling that already has the operator's type adds nothing.
    let d = err("fn g() { }\nfn main() { print(1 + g() + 2); }");
    assert!(!d.help.contains("replace the other operand"), "{}", d.help);
    assert!(checked("fn g() { }\nfn main() { g(); print(1 + 0 + 2); }").is_ok());

    // A help that already names the other operand is not repeated.
    let d = err("fn g() { }\nfn main() { print(g() + true + 1); }");
    assert!(
        d.help
            .contains("and the other operand with an `Int` expression")
            && d.help.matches("replace the other operand").count() == 0,
        "{}",
        d.help
    );
}

// A comparison whose unit operand's inner operator failed rewrites the
// statement alternative with both edits: the moved call supplies a value of
// the inner operand type and the unit sibling is called and replaced too.
#[test]
fn comparison_unit_sibling_names_both_edits() {
    let d = err("fn g() { }\nfn main() { print(g() == g() + 1); }");
    assert_eq!(d.code, codes::E1104);
    assert!(
        d.help.contains(
            "then supply a value of type `Int` here, and call the `()` operand as a statement and replace it with an `Int` expression so both operands of `==` or `!=` have the same type."
        ),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(0 == 0 + 1); }").is_ok());

    let d = err("fn g() { }\nfn main() { print(g() + 1 == g()); }");
    assert!(
        d.help.contains(
            "call the `()` operand as a statement and replace it with an `Int` expression"
        ),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(0 + 1 == 0); }").is_ok());

    let d = err("fn g() { }\nfn main() { let x: Bool = g() == 1 + g(); }");
    assert!(
        d.help.contains(
            "then supply a value of type `Int` here, and call the `()` operand as a statement and replace it with an `Int` expression"
        ),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); let x: Bool = 0 == 1 + 0; }").is_ok());

    // A parenthesised unit sibling is unwrapped first.
    let d = err("fn g() { }\nfn main() { print((g()) == g() + 1); }");
    assert!(
        d.help.contains(
            "remove the parentheses around the `()` operand, call the `()` operand as a statement and replace it with an `Int` expression"
        ),
        "{}",
        d.help
    );
    assert!(checked("fn g() { }\nfn main() { g(); print(0 == 0 + 1); }").is_ok());
}

// A recursive call whose result is consumed inside a nested block's tail
// keeps the return type: `if n > 0 { f(n - 1) + 1 }` still needs `f` to
// produce an `Int`, even though the block's own tail is discarded. A bare
// call in a discarded tail (`{ f() }`) still needs no return type.
#[test]
fn nested_block_tail_recursive_use_keeps_the_return_type() {
    let d = err("fn f(n: Int) -> Int { if n > 0 { f(n - 1) + 1 } return; } fn main() { }");
    assert_eq!(d.code, codes::E1107);
    assert!(
        d.help
            .contains("recursive call in this function needs that result type"),
        "{}",
        d.help
    );
    let d = err("fn f(n: Int) -> Int { { f(n - 1) + 1 } true } fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help
            .contains("changing the return type would invalidate the recursive call"),
        "{}",
        d.help
    );
    // A discarded nested block tail whose call's result is not used keeps
    // the permitted edit: removing the return type stays legal.
    let d = err("fn f() -> Int { { f() } true } fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        !d.help.contains("invalidate the recursive call"),
        "{}",
        d.help
    );
    let d = err("fn f() -> Int { { f() } true } fn main() { }");
    assert_eq!(d.code, codes::E1101);
    assert!(
        d.help.contains("change the expected type to `Bool`"),
        "{}",
        d.help
    );
    // A call whose result feeds a discarded operator whose operand is the
    // recursion still keeps the return type.
    let d = err("fn f() -> Int { if true { f() + 1 } return; } fn main() { }");
    assert_eq!(d.code, codes::E1107);
    assert!(
        d.help
            .contains("recursive call in this function needs that result type"),
        "{}",
        d.help
    );
}

// The help-composition facts are carried by the diagnostics themselves:
// a unit function name used as a value marks the unit-function fact, and a
// help that names the other operand (or both operands) marks the sibling
// fact so a later step does not append it again. None of these decisions
// reads the help sentence.
#[test]
fn help_composition_reads_structured_facts() {
    // Unit function as a value: the fact is set, and a call argument appends
    // the value clause from it.
    let d = err("fn g() { }\nfn main() { let x = g; }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.unit_function, "{:?}", d);
    assert!(!d.sibling_operand, "{:?}", d);

    // Value function as a value: the unit-function fact is not set.
    let d = err("fn n() -> Int { 0 }\nfn main() { let x = n; }");
    assert_eq!(d.code, codes::E1008);
    assert!(!d.unit_function, "{:?}", d);

    // Unit function in a call argument: the argument help is appended.
    let d = err("fn g() { }\nfn n(x: Int) -> Int { x }\nfn main() { print(n(g)); }");
    assert_eq!(d.code, codes::E1008);
    assert!(d.unit_function, "{:?}", d);
    assert!(
        d.help
            .contains("then pass a value of type `Int` such as `0` to `n`."),
        "{}",
        d.help
    );

    // A wrong-type sibling is appended once and marks the fact.
    let d = err("fn g() { }\nfn main() { print(1 + g() + true); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.sibling_operand, "{:?}", d);
    assert_eq!(
        d.help.matches("replace the other operand").count(),
        1,
        "{}",
        d.help
    );

    // A fitting sibling adds nothing and leaves the fact clear.
    let d = err("fn g() { }\nfn main() { print(1 + g() + 2); }");
    assert_eq!(d.code, codes::E1104);
    assert!(!d.sibling_operand, "{:?}", d);
    assert!(!d.help.contains("replace the other operand"), "{}", d.help);

    // An inner help that already names the other operand marks the fact and
    // is not extended a second time.
    let d = err("fn g() { }\nfn main() { print(g() + true + 1); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.sibling_operand, "{:?}", d);
    assert!(
        d.help
            .contains("and the other operand with an `Int` expression"),
        "{}",
        d.help
    );
    assert_eq!(
        d.help.matches("replace the other operand").count(),
        0,
        "{}",
        d.help
    );

    // An enclosing comparison step that names both operands marks the fact.
    let d = err("fn g() { }\nfn main() { print(g() == g() + 1); }");
    assert_eq!(d.code, codes::E1104);
    assert!(d.sibling_operand, "{:?}", d);
}

// A unary operator whose operand has the wrong type records the literal
// replacement its help names as a structured Replace over the operand's
// byte span: the operand expression is substituted and the program the
// checker then accepts. A parenthesised operand is replaced as a whole,
// group included, so its precedence is kept. Sentences that also move a
// call to a statement or print the result stay prose-only, and so does an
// operand whose surrounding position rejects the operator's own result.
#[test]
fn unary_operand_repair_replaces_the_operand_span() {
    let source = "fn main() { let x = -true; }";
    let d = err(source);
    assert_eq!(d.code, codes::E1104);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Replace {
            start: 21,
            end: 25,
            text: "0".to_string(),
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn main() { let x = -0; }");
    assert!(checked(&repaired).is_ok(), "{repaired}");

    let source = "fn main() { let x = !1; }";
    let d = err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Replace {
            start: 21,
            end: 22,
            text: "false".to_string(),
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn main() { let x = !false; }");
    assert!(checked(&repaired).is_ok(), "{repaired}");

    // The span is the whole operand expression, including its parentheses.
    let source = "fn main() { let x = -(1 < 2); }";
    let d = err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Replace {
            start: 21,
            end: 28,
            text: "0".to_string(),
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn main() { let x = -0; }");
    assert!(checked(&repaired).is_ok(), "{repaired}");

    // A parenthesised operand is replaced as a whole, group included, so
    // the replacement keeps the operand's precedence.
    let source = "fn main() { let x = !(-1); }";
    let d = err(source);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Replace {
            start: 21,
            end: 25,
            text: "false".to_string(),
        }]
    );
    let repaired = d.repairs()[0].apply(source);
    assert_eq!(repaired, "fn main() { let x = !false; }");
    assert!(checked(&repaired).is_ok(), "{repaired}");

    // A unit operand needs the call moved to a statement and a value
    // supplied, and an operator whose own result cannot satisfy the
    // surrounding position needs a different replacement type: both stay
    // prose-only because one literal edit would not make the program legal.
    for source in [
        "fn g() { }\nfn main() { let x = -g(); }",
        "fn main() { let x: Int = !1; }",
        "fn main() { !1 }",
        "fn main() { return !1; }",
    ] {
        assert!(
            err(source).repairs().is_empty(),
            "{source} should not record an action: {:?}",
            err(source).repairs()
        );
    }
}

// A recorded repair action is dropped once the help grows another step: the
// edit the sentence first named would leave the program rejected, so the
// diagnostic stays prose-only instead of carrying a partial action that
// disagrees with the final sentence.
#[test]
fn appended_help_step_drops_the_partial_repair_action() {
    // -true + false: the unary operand is replaced by 0, then the enclosing
    // operator adds a second step for the Bool sibling. The final help names
    // both edits, so the single Replace is not recorded.
    let d = err("fn main() { print(-true + false); }");
    assert_eq!(d.code, codes::E1104, "{}", d.help);
    assert!(
        d.help.contains("replace the other operand"),
        "the final help names the second edit: {}",
        d.help
    );
    assert!(
        d.repairs().is_empty(),
        "a partial action must not survive the second help step: {:?}",
        d.repairs()
    );
    // A help that keeps one sentence keeps its action: the same unary error
    // alone in an unconstrained initializer still records the Replace.
    let d = err("fn main() { let x = -true; }");
    assert_eq!(d.code, codes::E1104, "{}", d.help);
    assert_eq!(
        d.repairs(),
        &[crate::diag::RepairAction::Replace {
            start: 21,
            end: 25,
            text: "0".to_string(),
        }]
    );
    // A nested operand whose enclosing operator adds a step is prose-only as
    // well: applying only the inner replacement would still fail the operator.
    let d = err("fn main() { print(!1 + 2); }");
    assert_eq!(d.code, codes::E1104, "{}", d.help);
    assert!(
        d.help.contains("an `Int` value is required here"),
        "{}",
        d.help
    );
    assert!(d.repairs().is_empty(), "{:?}", d.repairs());
}

/// Checks `source` under the M2 edition after lexing and parsing it with
/// the M2-aware entry points.
fn checked_m2(source: &str) -> Result<hir::Program, Diagnostic> {
    let tokens = crate::lexer::lex_with_edition(source, crate::edition::Edition::M2)?;
    let program = crate::parser::parse_with_edition(&tokens, crate::edition::Edition::M2)?;
    check_with_edition(&program, crate::edition::Edition::M2)
}

// The M2 edition rejects a `let` that declares a name already bound in the
// same block and a `let` that shadows a parameter (RFC 0007 REQ-005). An
// inner block may still hide an outer local, and the M1 edition keeps
// accepting both, so each M2 rejection is paired with the M1 control.
#[test]
fn m2_edition_rejects_duplicate_and_parameter_shadowing() {
    for source in [
        "fn main() { let x = 1; let x = 2; }",
        "fn main() { let x = 1; let x = 2; let x = 3; }",
        "fn main() { let x = 1; let x = x + 1; }",
    ] {
        let d = checked_m2(source).expect_err("M2 should reject the duplicate binding");
        assert_eq!(d.code, codes::E1009, "{source:?}: {}", d.help);
        assert!(
            d.message.contains("is already declared in this block"),
            "{source:?}: {}",
            d.message
        );
        assert!(
            checked(source).is_ok(),
            "the M1 control should check: {source:?}"
        );
    }
    for source in [
        "fn f(x: Int) -> Int { let x = x + 1; x }\nfn main() { let y = f(1); }",
        "fn f(x: Int) { let x = 1; }\nfn main() { f(1); }",
        "fn f(x: Int) { { let x = 1; } }\nfn main() { f(1); }",
    ] {
        let d = checked_m2(source).expect_err("M2 should reject the parameter shadow");
        assert_eq!(d.code, codes::E1009, "{source:?}: {}", d.help);
        assert!(
            d.message.contains("shadows a parameter"),
            "{source:?}: {}",
            d.message
        );
        assert!(
            checked(source).is_ok(),
            "the M1 control should check: {source:?}"
        );
    }
    // An inner block may hide a local, and different functions may reuse a
    // name.
    for source in [
        "fn main() { let x = 1; { let x = 2; } }",
        "fn f() { let x = 1; } fn g() { let x = 2; } fn main() { let y = 1; }",
        "fn main() { let x = 1; { let y = 2; } let z = 3; }",
    ] {
        assert!(checked_m2(source).is_ok(), "{source:?}");
        assert!(checked(source).is_ok(), "{source:?}");
    }
}
// The M2 edition rejects a non-unit value discarded implicitly by an
// expression statement or a discarded block tail (RFC 0007 REQ-002). Each
// M2 rejection is paired with the M1 edition, which keeps accepting the
// same source; a unit call, `print` and a unit block tail stay accepted in
// both editions. A non-unit value is reported at the first token of the
// discarded expression, with the outermost group when it is parenthesised.
#[test]
fn m2_edition_rejects_implicitly_discarded_values() {
    for (source, line, column) in [
        ("fn one() -> Int { 1 }\nfn main() { one(); }", 2, 13),
        ("fn b() -> Bool { true }\nfn main() { b(); }", 2, 13),
        ("fn main() { { 1 } }", 1, 15),
        ("fn main() { { (1) } }", 1, 15),
        ("fn main() { { ((1)) } }", 1, 15),
        ("fn one() -> Int { 1 }\nfn main() { { one() } }", 2, 15),
        ("fn one() -> Int { 1 }\nfn main() { { (one()) } }", 2, 15),
        ("fn main() { if true { 1 } }", 1, 23),
        ("fn main() { while false { true } }", 1, 27),
        ("fn main() { loop { 1 } }", 1, 20),
        (
            "fn shipping_fee(vip: Bool) -> Int { if vip { 0 } 10 }\nfn main() { }",
            1,
            46,
        ),
        ("fn f() -> Int { return 1; 2 }\nfn main() { }", 1, 27),
    ] {
        let d = checked_m2(source).expect_err("M2 should reject the discarded value");
        assert_eq!(d.code, codes::E1112, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(line, column), "{source:?}");
        assert!(
            d.message.contains("value of type") && d.message.contains("is discarded here"),
            "{source:?}: {}",
            d.message
        );
        assert!(
            d.help.contains("bind the value with `let`"),
            "{source:?}: {}",
            d.help
        );
        // The M1 control keeps accepting the discarded value.
        assert!(checked(source).is_ok(), "{source:?}");
    }
    // "return it" is named only when the enclosing function returns the
    // discarded type; printing and removing the value are always legal.
    for (source, returns_it) in [
        (
            "fn one() -> Int { 1 }\nfn f() -> Int { one(); 0 }\nfn main() { print(f()); }",
            true,
        ),
        (
            "fn b() -> Bool { true }\nfn f() -> Bool { b(); true }\nfn main() { print(f()); }",
            true,
        ),
        (
            "fn b() -> Bool { true }\nfn f() -> Int { b(); 0 }\nfn main() { print(f()); }",
            false,
        ),
    ] {
        let d = checked_m2(source).expect_err("M2 should reject the discarded value");
        assert_eq!(d.code, codes::E1112, "{source:?}: {}", d.help);
        assert_eq!(
            d.help.contains("return it"),
            returns_it,
            "{source:?}: {}",
            d.help
        );
        if returns_it {
            // Following `return it` in a function with a tail leaves that
            // tail unreachable, where the same M2 rule rejects a non-unit
            // value, so the help names removing the tail too (REQ-072).
            assert!(
                d.help.contains("removing the function's tail"),
                "{source:?}: {}",
                d.help
            );
        }
        // `return it` is named only where `return` is legal too: the M1
        // control keeps accepting the source.
        assert!(checked(source).is_ok(), "{source:?}");
    }
    for source in [
        "fn f() { }\nfn main() { f(); }",
        "fn main() { print(1); }",
        "fn main() { { print(1); } }",
        "fn main() { if true { print(1); } }",
        "fn main() { while false { print(1); } }",
        "fn main() { loop { break; } }",
        "fn main() { let x = 1; print(x); }",
        "fn one() -> Int { 1 }\nfn main() { let x = one(); print(x); }",
        "fn one() -> Int { 1 }\nfn main() { print(one()); }",
        // A unit tail, including an unreachable one, stays accepted; a
        // `return` with no remaining tail is the edit the help describes.
        "fn f() -> Int { return 1; print(1) }\nfn main() { print(f()); }",
        "fn g() { }\nfn f() -> Int { return 1; g() }\nfn main() { print(f()); }",
        "fn one() -> Int { 1 }\nfn f() -> Int { return one(); }\nfn main() { print(f()); }",
        "fn b() -> Bool { true }\nfn f() -> Bool { return b(); }\nfn main() { print(f()); }",
    ] {
        assert!(checked_m2(source).is_ok(), "{source:?}");
        assert!(checked(source).is_ok(), "{source:?}");
    }
    // An unreachable tail is still a discarded position: a non-unit value
    // there is rejected under M2 and accepted under M1, and an expression
    // with its own error reports that error first.
    for source in [
        "fn f() -> Int { return 1; 2 }\nfn main() { }",
        "fn one() -> Int { 1 }\nfn f() -> Int { return one(); 0 }\nfn main() { print(f()); }",
        "fn b() -> Bool { true }\nfn f() -> Bool { return b(); true }\nfn main() { print(f()); }",
    ] {
        let d = checked_m2(source).expect_err("M2 should reject the unreachable tail value");
        assert_eq!(d.code, codes::E1112, "{source:?}: {}", d.help);
        assert!(checked(source).is_ok(), "{source:?}");
    }
    let d = checked_m2("fn f() -> Int { return 1; missing }\nfn main() { }");
    assert_eq!(d.err().map(|error| error.code), Some(codes::E1001));
    // An expression that has its own error reports that error first in both
    // editions: `unknown()` is E1002 and `missing` is E1001, not E1112.
    let d = checked_m2("fn main() { unknown(); }");
    assert_eq!(d.err().map(|error| error.code), Some(codes::E1002));
    let d = checked_m2("fn main() { { missing } }");
    assert_eq!(d.err().map(|error| error.code), Some(codes::E1001));
}

// The M2 edition makes `if` an expression (RFC 0007 REQ-001): an `if` with
// an `else` produces the value of a continuing branch, the surrounding
// position or the first continuing branch fixes the branch type, a branch
// that returns, breaks or continues takes no part in the join, and an `else`
// is required in a value position (E1113). A branch of another type is
// rejected with E1114 at the branch's tail expression; a branch that
// produces no value is E1105 at the branch's opening brace or at the unit
// expression. The M1 edition keeps `if` as a statement, so each M2 value `if`
// is paired with an M1 control.
#[test]
fn m2_edition_makes_if_an_expression() {
    // The delivery example: a value `if` returns the selected branch's tail.
    let program = checked_m2(
        "fn fee(vip: Bool) -> Int { if vip { 0 } else { 10 } }\nfn main() { print(fee(true)); }",
    )
    .expect("the delivery example checks under M2");
    let fee = &program.functions[0];
    assert_eq!(fee.return_type, HType::Int);
    let tail = fee.body.tail.as_ref().expect("fee has a tail expression");
    assert_eq!(tail.ty, HType::Int);
    let hir::ExprKind::If {
        branches,
        else_block,
    } = &tail.kind
    else {
        panic!("the fee tail is an if expression: {tail:?}");
    };
    assert_eq!(branches.len(), 1);
    assert!(else_block.is_some());

    // Every value position accepts a value `if`: let initializer,
    // assignment, return operand, call argument, print argument, unary and
    // binary operand, condition, and an `if` inside another `if` branch.
    // These sources use `if` as a value, which the M1 parser rejects, so
    // they are checked under M2 only; the M1 controls follow below.
    for source in [
        "fn main() { let x = if true { 1 } else { 2 }; print(x); }",
        "fn main() { let mut x = 0; x = if true { 1 } else { 2 }; print(x); }",
        "fn f() -> Int { return if true { 1 } else { 2 }; }\nfn main() { print(f()); }",
        "fn take(x: Int) { }\nfn main() { take(if true { 1 } else { 2 }); }",
        "fn main() { print(if true { 1 } else { 2 }); }",
        "fn main() { let x = 1 + if true { 2 } else { 3 }; print(x); }",
        "fn main() { let x = -if true { 2 } else { 3 }; print(x); }",
        "fn main() { if if true { true } else { false } { print(1); } }",
        "fn main() { let x = if true { if false { 1 } else { 2 } } else { 3 }; print(x); }",
        // An `else if` chain joins every branch, and the final `else` block.
        "fn f(n: Int) -> Int { if n < 0 { 0 - 1 } else if n == 0 { 0 } else { 1 } }\nfn main() { print(f(0)); }",
        // The first continuing branch fixes the type when no position does.
        "fn main() { let x = if true { 1 } else if false { 2 } else { 3 }; print(x); }",
        "fn f() -> Bool { if true { false } else { true } }\nfn main() { print(f()); }",
        // A branch block with statements before its tail value.
        "fn f(b: Bool) -> Int { if b { let x = 2; x + 1 } else { 0 } }\nfn main() { print(f(true)); }",
        // A parenthesised value `if` keeps its value.
        "fn f(b: Bool) -> Int { (if b { 1 } else { 2 }) }\nfn main() { print(f(false)); }",
        // A branch that always returns or leaves the loop joins no value, so
        // the other branch fixes the type even through a `let` with no use.
        "fn f(b: Bool) -> Int { if b { return 1; } else { 2 } }\nfn main() { print(f(false)); }",
        "fn f(b: Bool) -> Int { let x = if b { return 1; } else { 2 }; x + 1 }\nfn main() { print(f(false)); }",
        "fn f(b: Bool) -> Int { let x = if b { 2 } else { return 1; }; x + 1 }\nfn main() { print(f(false)); }",
        "fn f() -> Int { let mut i = 0; loop { let x = if i == 0 { break; } else { 2 }; return x + i; } 0 }\nfn main() { print(f()); }",
        "fn f() -> Int { loop { let x = if true { continue; } else { 2 }; return x; } }\nfn main() { print(f()); }",
        // Both branches leaving is legal in a value position: no join value
        // is produced and the function completes nothing.
        "fn f(b: Bool) -> Int { let x = if b { return 1; } else { return 2; }; }\nfn main() { print(f(true)); }",
    ] {
        assert!(
            checked_m2(source).is_ok(),
            "M2 should accept {source:?}: {:?}",
            checked_m2(source)
                .err()
                .map(|d| (d.code, d.message, d.help))
        );
    }
    // Statement `if`s that both editions accept unchanged.
    for source in [
        "fn main() { if true { print(1); } }",
        "fn main() { if true { print(1); } else { print(2); } }",
        "fn main() { if true { return; } else { return; } }",
        "fn main() { if true { print(1); } print(2); }",
        "fn main() { let mut i = 0; loop { if i < 2 { i = i + 1; continue; } break; } }",
        "fn main() { let mut i = 0; while i < 3 { if i == 1 { continue; } else { continue; } i = i + 1; } }",
        "fn main() { let x = 1; if x == 1 { print(x); } }",
    ] {
        assert!(
            checked_m2(source).is_ok(),
            "M2 should accept {source:?}: {:?}",
            checked_m2(source)
                .err()
                .map(|d| (d.code, d.message, d.help))
        );
        assert!(
            checked(source).is_ok(),
            "the M1 control should check {source:?}"
        );
    }

    // A value `if` without an `else` is rejected under M2 at the `if` keyword
    // with E1113, in every value position. When the surrounding position or
    // a checked branch fixes the type, the help names it; otherwise it asks
    // for an `else` branch that produces a value.
    for (source, line, column, expected_type) in [
        ("fn main() { let x = if true { 1 }; }", 1, 21, Some("Int")),
        (
            "fn main() { let x = if true { 1 } else if false { 2 }; }",
            1,
            21,
            Some("Int"),
        ),
        ("fn main() { print(if true { 1 }); }", 1, 19, Some("Int")),
        (
            "fn main() { let x: Bool = if true { true }; }",
            1,
            27,
            Some("Bool"),
        ),
        (
            "fn f(b: Bool) -> Int { if b { 1 } }\nfn main() { }",
            1,
            24,
            Some("Int"),
        ),
        (
            "fn main() { let x = 1 + if true { 2 }; }",
            1,
            25,
            Some("Int"),
        ),
        (
            "fn main() { let x = if true { 1 } else if false { 2 } else if true { 3 }; }",
            1,
            21,
            Some("Int"),
        ),
        ("fn main() { let x = if true { return; }; }", 1, 21, None),
        (
            "fn f(b: Bool) -> Int { let x = if b { return 1; }; x }\nfn main() { }",
            1,
            32,
            None,
        ),
    ] {
        let d = checked_m2(source).expect_err("M2 should reject the missing else");
        assert_eq!(d.code, codes::E1113, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(line, column), "{source:?}");
        assert!(
            d.message.contains("missing an `else` branch"),
            "{source:?}: {}",
            d.message
        );
        match expected_type {
            Some(ty) => assert!(
                d.reason.contains(&format!("`{ty}`")) && d.help.contains(&format!("`{ty}`")),
                "{source:?}: {} / {}",
                d.reason,
                d.help
            ),
            None => assert!(
                d.help
                    .contains("add an `else` branch that produces a value"),
                "{source:?}: {}",
                d.help
            ),
        }
    }
    // The M1 control: a statement `if` without `else` in a discarded
    // position stays accepted (its non-unit branch tail is silently dropped
    // there), while `if` in an initializer is a syntax error.
    assert!(checked("fn main() { if true { 1 } }").is_ok());
    assert_eq!(
        checked("fn main() { let x = if true { 1 }; }")
            .err()
            .map(|d| d.code),
        Some(codes::E0201)
    );

    // A value `if` whose every branch exits takes the type its position
    // requires, so a `return` operand fits the function's return type.
    for source in [
        "fn f(b: Bool) -> Int { return if b { return 1; } else { return 2; }; }\nfn main() { }",
        "fn f(b: Bool) -> Bool { return if b { return true; } else { return false; }; }\nfn main() { }",
    ] {
        assert!(
            checked_m2(source).is_ok(),
            "M2 should accept {source:?}: {:?}",
            checked_m2(source)
                .err()
                .map(|d| (d.code, d.message, d.help))
        );
    }
    // A value `if` whose every branch exits still needs an `else`: the
    // missing path would complete normally.
    let d = checked_m2("fn main() { let x = if true { return; }; }")
        .expect_err("M2 should reject the missing else");
    assert_eq!(d.code, codes::E1113, "{}", d.help);

    // A branch whose tail has another type is E1114 at that tail expression.
    for (source, line, column, found, expected, change_others) in [
        (
            "fn fee(vip: Bool) -> Int { if vip { 0 } else { false } }\nfn main() { }",
            1,
            48,
            "Bool",
            "Int",
            false,
        ),
        (
            "fn fee(vip: Bool) -> Int { if vip { false } else { 10 } }\nfn main() { }",
            1,
            37,
            "Bool",
            "Int",
            false,
        ),
        (
            "fn main() { let x = if true { 1 } else { false }; }",
            1,
            42,
            "Bool",
            "Int",
            true,
        ),
        (
            "fn main() { let x = if true { false } else { 1 }; }",
            1,
            46,
            "Int",
            "Bool",
            true,
        ),
        (
            "fn main() { let x = 1 + if true { 2 } else { true }; }",
            1,
            46,
            "Bool",
            "Int",
            false,
        ),
        (
            "fn main() { print(if true { 1 } else if false { true } else { 2 }); }",
            1,
            49,
            "Bool",
            "Int",
            true,
        ),
    ] {
        let d = checked_m2(source).expect_err("M2 should reject the branch type");
        assert_eq!(d.code, codes::E1114, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(line, column), "{source:?}");
        assert_eq!(
            d.message,
            format!("`if` branch has type `{found}`, expected `{expected}`"),
            "{source:?}"
        );
        assert!(
            d.reason.contains(
                "every value-producing branch of an `if` used as a value must produce the same type"
            ),
            "{source:?}: {}",
            d.reason
        );
        if change_others {
            assert!(
                d.help.contains("or change the other branches"),
                "{source:?}: {}",
                d.help
            );
        } else {
            assert!(
                d.help.contains("change this branch to produce"),
                "{source:?}: {}",
                d.help
            );
            assert!(!d.help.contains("other branches"), "{source:?}: {}", d.help);
        }
    }

    // A continuing branch with no tail value, or whose tail is a unit call,
    // is E1105: it produces no value for the join, at the opening brace or
    // at the unit expression. The help names the branch type when one is
    // known.
    for (source, line, column, expected_type) in [
        (
            "fn main() { let x = if true { 1 } else { }; }",
            1,
            40,
            Some("Int"),
        ),
        (
            "fn main() { let x = if true { 1 } else { let y = 2; }; }",
            1,
            40,
            Some("Int"),
        ),
        (
            "fn g() { }\nfn main() { let x = if true { 1 } else { g() }; }",
            2,
            42,
            Some("Int"),
        ),
        (
            "fn g() { }\nfn main() { let x = if true { g() } else { 1 }; }",
            2,
            31,
            None,
        ),
        (
            "fn f() -> Bool { if true { } else { false } }\nfn main() { }",
            1,
            26,
            Some("Bool"),
        ),
        ("fn main() { let x = if true { } else { 1 }; }", 1, 29, None),
    ] {
        let d = checked_m2(source).expect_err("M2 should reject the unit branch");
        assert_eq!(d.code, codes::E1105, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(line, column), "{source:?}");
        assert!(
            d.message.contains("expression produces no value"),
            "{source:?}: {}",
            d.message
        );
        match expected_type {
            Some(ty) => assert!(
                d.help
                    .contains(&format!("give the branch a tail expression of type `{ty}`")),
                "{source:?}: {}",
                d.help
            ),
            None => assert!(
                d.help
                    .contains("give the branch a tail expression that produces a value"),
                "{source:?}: {}",
                d.help
            ),
        }
    }
    // A `print` branch is rejected for its own result before the branch type
    // is compared, in a typed and an untyped value position.
    for (source, column) in [
        ("fn main() { let x = if true { print(1) } else { 1 }; }", 31),
        ("fn main() { let x = if true { 1 } else { print(1) }; }", 42),
    ] {
        let d = checked_m2(source).expect_err("M2 should reject a print branch");
        assert_eq!(d.code, codes::E1111, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(1, column), "{source:?}");
    }

    // Under M2 an `if` used as a statement keeps the statement rules: no
    // `else` is required, the branches are discarded, and a non-unit branch
    // tail is E1112 while a unit branch passes.
    let d = checked_m2("fn main() { if true { 1 } else { 2 } }")
        .expect_err("M2 should reject the discarded value");
    assert_eq!(d.code, codes::E1112, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 23));
    let d = checked_m2("fn main() { if true { print(1); } else { 2 } }")
        .expect_err("M2 should reject the discarded value");
    assert_eq!(d.code, codes::E1112, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 42));
    let d = checked_m2("fn main() { if true { 1 } }")
        .expect_err("M2 should reject the discarded value");
    assert_eq!(d.code, codes::E1112, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 23));
    // A semicolon after a bare M2 `if` statement is rejected at that
    // semicolon; the M1 control keeps rejecting it as a non-call statement.
    let d =
        checked_m2("fn main() { if true { print(1); }; }").expect_err("M2 rejects the semicolon");
    assert_eq!(d.code, codes::E0201, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 34));
    // An `if` expression in a value position whose branch has its own error
    // reports that error first.
    let d = checked_m2("fn main() { let x = if true { missing } else { 1 }; }")
        .expect_err("M2 should reject the branch");
    assert_eq!(d.code, codes::E1001);
    let d = checked_m2("fn main() { let x = if 1 { 1 } else { 2 }; }")
        .expect_err("M2 should reject the condition");
    assert_eq!(d.code, codes::E1102);
    let d = checked_m2("fn main() { let x = if true { 1 } else { 2 } else { 3 }; }")
        .expect_err("M2 should reject the extra else");
    assert_eq!(d.code, codes::E0201);
    // The M1 control keeps rejecting `if` as a value as syntax.
    for source in [
        "fn main() { let x = if true { 1 } else { 2 }; }",
        "fn main() { print(if true { 1 } else { 2 }); }",
    ] {
        let d = checked(source).expect_err("M1 should reject the value if");
        assert_eq!(d.code, codes::E0201, "{source:?}");
    }
}

// Under the M2 edition a discarded value is rejected with E1112, so an
// E1103 whose fix would leave a value-returning call as a discarded
// statement must name how to consume the result as well (REQ-072). The M1
// edition keeps its shorter help, where a discarded statement accepts any
// return type.
#[test]
fn m2_argument_count_help_names_consuming_a_value_result() {
    // A discarded statement: fixing only the count would leave E1112.
    let d = checked_m2("fn one(x: Int) -> Int { x }\nfn main() { one(); }")
        .expect_err("M2 should reject the call with the wrong count");
    assert_eq!(d.code, codes::E1103, "{}", d.help);
    assert_eq!(d.location, Location::new(2, 13));
    assert!(
        d.help.contains("pass exactly 1 argument to `one`")
            && d.help.contains("consume its `Int` result")
            && d.help.contains("print it with `print(...)`"),
        "{}",
        d.help
    );
    assert!(checked_m2("fn one(x: Int) -> Int { x }\nfn main() { print(one(1)); }").is_ok());
    assert!(
        checked_m2("fn one(x: Int) -> Int { x }\nfn main() { let y = one(1); print(y); }").is_ok()
    );
    // A Bool result is named as such.
    let d = checked_m2("fn flag(x: Int) -> Bool { x == 0 }\nfn main() { flag(); }")
        .expect_err("M2 should reject the call with the wrong count");
    assert_eq!(d.code, codes::E1103, "{}", d.help);
    assert!(d.help.contains("consume its `Bool` result"), "{}", d.help);
    // A unit callee needs no consuming step under M2 either.
    let d = checked_m2("fn log(x: Int) { }\nfn main() { log(); }")
        .expect_err("M2 should reject the call with the wrong count");
    assert_eq!(d.code, codes::E1103, "{}", d.help);
    assert!(!d.help.contains("consume its"), "{}", d.help);
    // The M1 control keeps the count-only help and accepts the discarded
    // value.
    let d = err("fn one(x: Int) -> Int { x }\nfn main() { one(); }");
    assert_eq!(d.code, codes::E1103);
    assert_eq!(d.help, "pass exactly 1 argument to `one`.");
    assert!(checked("fn one(x: Int) -> Int { x }\nfn main() { one(1); }").is_ok());

    // A unit function tail: under M2 the value result cannot become a
    // discarded tail statement, so the help names printing it.
    let d = checked_m2("fn n(x: Int) -> Int { x }\nfn u() { n() }\nfn main() { }")
        .expect_err("M2 should reject the call with the wrong count");
    assert_eq!(d.code, codes::E1103, "{}", d.help);
    assert!(
        d.help.contains("pass exactly 1 argument to `n`")
            && d.help
                .contains("print its `Int` result in a statement `print(n(...));` instead")
            && d.help.contains("cannot be a unit tail")
            && d.help.contains("does not allow it to be discarded"),
        "{}",
        d.help
    );
    assert!(
        checked_m2("fn n(x: Int) -> Int { x }\nfn u() { print(n(1)); }\nfn main() { }").is_ok()
    );
    // A `main` tail is the same position.
    let d = checked_m2("fn n(x: Int) -> Int { x }\nfn main() { n() }")
        .expect_err("M2 should reject the call with the wrong count");
    assert_eq!(d.code, codes::E1103, "{}", d.help);
    assert!(
        d.help
            .contains("print its `Int` result in a statement `print(n(...));` instead"),
        "{}",
        d.help
    );
    // The M1 control keeps its statement-move wording for the unit tail.
    let d = err("fn n(x: Int) -> Int { x }\nfn u() { n() }\nfn main() { }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help.contains(
            "pass exactly 1 argument to `n` and call it as a statement `n(...);` instead"
        ) && d.help.contains("cannot be a unit tail"),
        "{}",
        d.help
    );
    assert!(checked("fn n(x: Int) -> Int { x }\nfn u() { n(1); }\nfn main() { }").is_ok());

    // A `return` operand in a unit function: the value-returning call
    // cannot move to a bare statement under M2, so printing it is named.
    let d = checked_m2("fn g(x: Int) -> Int { x }\nfn main() { return g(); }")
        .expect_err("M2 should reject the call with the wrong count");
    assert_eq!(d.code, codes::E1103, "{}", d.help);
    assert!(
        d.help.contains(
            "print its `Int` result in a statement `print(g(...));` before a bare `return;`"
        ),
        "{}",
        d.help
    );
    assert!(checked_m2("fn g(x: Int) -> Int { x }\nfn main() { print(g(1)); return; }").is_ok());
    // A `return` operand of another type in a value function names printing
    // first too.
    let d =
        checked_m2("fn g(x: Int) -> Bool { true }\nfn f() -> Int { return g(); }\nfn main() { }")
            .expect_err("M2 should reject the call with the wrong count");
    assert_eq!(d.code, codes::E1103, "{}", d.help);
    assert!(
        d.help.contains(
            "print its `Bool` result in a statement first, then return a value of type `Int`"
        ),
        "{}",
        d.help
    );
    assert!(
        checked_m2(
            "fn g(x: Int) -> Bool { true }\nfn f() -> Int { print(g(1)); return 0; }\nfn main() { }"
        )
        .is_ok()
    );
    // The M1 control keeps the statement-move wording.
    let d = err("fn g(x: Int) -> Int { x }\nfn main() { return g(); }");
    assert_eq!(d.code, codes::E1103);
    assert!(
        d.help
            .contains("call it as a statement `g(...);` before a bare `return;`"),
        "{}",
        d.help
    );
}

// Under M2 the explicit `discard expr;` statement consumes a non-unit value
// on purpose (RFC 0007 REQ-002). A value-producing expression is accepted,
// the wrapped `if` is a value `if`, a unit call and `print` are rejected
// (E1105 for a unit expression, E1111 for `print`), and the M1 edition keeps
// `discard` an ordinary name.
#[test]
fn m2_edition_accepts_explicit_discard() {
    for source in [
        "fn one() -> Int { 1 }\nfn main() { discard one(); }",
        "fn flag() -> Bool { true }\nfn main() { discard flag(); }",
        "fn main() { discard 1; }",
        "fn main() { discard 1 + 2; }",
        "fn one() -> Int { 1 }\nfn main() { discard (one()); }",
        "fn main() { let x = 1; discard x; }",
        "fn main() { discard if true { 1 } else { 2 }; }",
        "fn main() { if true { discard 1; } }",
        "fn main() { while false { discard 1; } }",
        "fn main() { loop { discard 1; break; } }",
        "fn one() -> Int { 1 }\nfn main() { discard one(); discard one(); }",
    ] {
        assert!(
            checked_m2(source).is_ok(),
            "M2 should accept {source:?}: {:?}",
            checked_m2(source)
                .err()
                .map(|d| (d.code, d.message, d.help))
        );
    }
    // The lowered HIR keeps the discard statement and its value type.
    let program = checked_m2("fn one() -> Int { 1 }\nfn main() { discard one(); }")
        .expect("M2 should check the discard statement");
    let hir::Stmt::Discard(expr) = &program.functions[1].body.statements[0] else {
        panic!("expected a discard statement");
    };
    assert_eq!(expr.ty, HType::Int);

    // The M1 control keeps `discard` an ordinary identifier: a call to a
    // function named `discard` and a binding named `discard` check there.
    assert!(checked("fn discard() {} fn main() { discard(); }").is_ok());
    assert!(checked("fn main() { let discard = 1; print(discard); }").is_ok());
    // Under M2 a function or binding named `discard` is a reserved word.
    for source in [
        "fn discard() {} fn main() { }",
        "fn main() { let discard = 1; }",
    ] {
        let d = checked_m2(source).expect_err("M2 should reject discard as a name");
        assert_eq!(d.code, codes::E0201, "{source:?}");
        assert!(checked(source).is_ok(), "{source:?}");
    }

    // `discard` of a unit value has nothing to consume: E1105 at the start of
    // the expression (the opening parenthesis when grouped), with a help that
    // removes `discard` and, for a grouped call, the parentheses.
    for (source, line, column, grouped) in [
        ("fn g() { }\nfn main() { discard g(); }", 2, 21, false),
        ("fn g() { }\nfn main() { discard (g()); }", 2, 21, true),
    ] {
        let d = checked_m2(source).expect_err("M2 should reject a unit discard");
        assert_eq!(d.code, codes::E1105, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(line, column), "{source:?}");
        assert!(
            d.message.contains("expression produces no value"),
            "{source:?}: {}",
            d.message
        );
        assert!(
            d.reason
                .contains("there is no value for `discard` to consume"),
            "{source:?}: {}",
            d.reason
        );
        if grouped {
            assert!(
                d.help.contains("remove `discard` and the parentheses"),
                "{}",
                d.help
            );
        } else {
            assert!(d.help.contains("remove `discard`"), "{}", d.help);
        }
        // The help's edit checks under M2: dropping `discard` (and the group)
        // leaves a unit call as a statement.
        let fixed = "fn g() { }\nfn main() { g(); }";
        assert!(checked_m2(fixed).is_ok(), "{fixed}");
    }
    // `discard print(1);` is E1111 at the `print` keyword: `print` writes a
    // line and produces no value to discard. A grouped `print` names the
    // parentheses in the help.
    let d = checked_m2("fn main() { discard print(1); }").expect_err("M2 rejects discarding print");
    assert_eq!(d.code, codes::E1111, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 21));
    assert!(
        d.help
            .contains("remove `discard` and run the `print(...);` as a statement"),
        "{}",
        d.help
    );
    let d = checked_m2("fn main() { discard (print(1)); }")
        .expect_err("M2 rejects discarding a grouped print");
    assert_eq!(d.code, codes::E1111, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 22));
    assert!(
        d.help.contains("and the parentheses around the `print`"),
        "{}",
        d.help
    );
    assert!(checked_m2("fn main() { print(1); }").is_ok());

    // An expression with its own error reports that error before the
    // discard rule, and a value `if` inside `discard` is checked as a value:
    // its missing `else` (E1113), a branch of another type (E1114) and a
    // branch that produces no value (E1105) still fire.
    let d = checked_m2("fn main() { discard missing; }").expect_err("unknown name first");
    assert_eq!(d.code, codes::E1001, "{}", d.help);
    let d = checked_m2("fn main() { discard unknown(); }").expect_err("unknown callee first");
    assert_eq!(d.code, codes::E1002, "{}", d.help);
    let d = checked_m2("fn main() { discard if true { 1 }; }").expect_err("missing else");
    assert_eq!(d.code, codes::E1113, "{}", d.help);
    let d =
        checked_m2("fn main() { discard if true { 1 } else { false }; }").expect_err("branch type");
    assert_eq!(d.code, codes::E1114, "{}", d.help);
    let d = checked_m2("fn g() { }\nfn main() { discard if true { 1 } else { g() }; }")
        .expect_err("unit branch");
    assert_eq!(d.code, codes::E1105, "{}", d.help);

    // Under M2 the implicit-discard help and the E1103 help for a discarded
    // call also name the explicit `discard expr;` statement.
    let d =
        checked_m2("fn one(x: Int) -> Int { x }\nfn main() { one(); }").expect_err("wrong count");
    assert_eq!(d.code, codes::E1103, "{}", d.help);
    assert!(
        d.help.contains("discard it with `discard expr;`"),
        "{}",
        d.help
    );
    let d = checked_m2("fn one() -> Int { 1 }\nfn main() { one(); }").expect_err("discarded value");
    assert_eq!(d.code, codes::E1112, "{}", d.help);
    assert!(
        d.help.contains("discard it with `discard expr;`"),
        "{}",
        d.help
    );
    // The M1 control keeps its wording without `discard`.
    let d = err("fn one(x: Int) -> Int { x }\nfn main() { one(); }");
    assert_eq!(d.code, codes::E1103, "{}", d.help);
    assert!(
        !d.help.contains("discard"),
        "M1 help stays unchanged: {}",
        d.help
    );
    assert!(checked("fn one() -> Int { 1 }\nfn main() { one(); }").is_ok());
}

// Under the M2 edition a block is an expression (RFC 0007 REQ-001): a value
// block produces its tail, and a statement-like block (discarded, unit tail
// or unit expected) keeps the discarded rules so a non-unit tail is E1112.
// A value block without a tail or with a unit tail is E1105, a tail of
// another type is E1101, and a value block that always leaves takes the type
// the position requires. The M1 control rejects a block in a value position
// as syntax.
#[test]
fn m2_edition_checks_value_blocks() {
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
        "fn f() -> Int { { 1 } }\nfn main() { print(f()); }",
        "fn main() { let x = ({ 1 }) + 2; print(x); }",
        "fn main() { let x = if true { { 1 } } else { { 2 } }; print(x); }",
        "fn main() { let x = { if true { 1 } else { 2 } }; print(x); }",
        // A value block whose body always returns produces no value; in an
        // unannotated initializer it takes a harmless fallback type.
        "fn f() -> Int { let x = { return 1; }; return 2; }\nfn main() { print(f()); }",
        // A block statement whose tail is unit stays valid in both editions.
        "fn main() { { print(1); } }",
        "fn main() { { let y = 1; print(y); } }",
    ] {
        assert!(
            checked_m2(source).is_ok(),
            "M2 should accept {source:?}: {:?}",
            checked_m2(source)
                .err()
                .map(|d| (d.code, d.message, d.help))
        );
    }
    // A value block's type flows into the lowered HIR.
    let program = checked_m2("fn main() { let x = { 1 }; print(x); }")
        .expect("M2 should check the value block");
    let hir::Stmt::Let { init, .. } = &program.functions[0].body.statements[0] else {
        panic!("expected a let");
    };
    assert_eq!(init.ty, HType::Int);
    assert!(matches!(init.kind, hir::ExprKind::Block(_)));

    // A statement-like block keeps the discard rule: a non-unit tail is
    // E1112 at that tail, in the block tail and in a block statement.
    for source in ["fn main() { { 1 } }", "fn main() { { 1 } print(2); }"] {
        let d = checked_m2(source).expect_err("M2 rejects the discarded block tail");
        assert_eq!(d.code, codes::E1112, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(1, 15), "{source:?}");
        // The M1 control keeps accepting the block statement.
        assert!(checked(source).is_ok(), "{source:?}");
    }
    // A value block that produces no value is E1105 at its opening brace or
    // at its unit tail, with the required type in the help when one is known.
    for (source, line, column, expected) in [
        ("fn main() { let x = { }; }", 1, 21, None),
        ("fn main() { let x: Bool = { }; }", 1, 27, Some("Bool")),
        ("fn main() { let x = { let y = 1; }; }", 1, 21, None),
        ("fn g() { }\nfn main() { let x = { g() }; }", 2, 23, None),
        ("fn main() { print({ }); }", 1, 19, None),
    ] {
        let d = checked_m2(source).expect_err("M2 rejects the unit block");
        assert_eq!(d.code, codes::E1105, "{source:?}: {}", d.help);
        assert_eq!(d.location, Location::new(line, column), "{source:?}");
        assert!(
            d.message.contains("expression produces no value"),
            "{source:?}: {}",
            d.message
        );
        assert!(
            d.reason.contains("the block produces no value"),
            "{source:?}: {}",
            d.reason
        );
        match expected {
            Some(ty) => assert!(
                d.help.contains(&format!(
                    "make the block's tail produce a value of type `{ty}`"
                )),
                "{source:?}: {}",
                d.help
            ),
            None => assert!(
                d.help.contains("make the block's tail produce a value"),
                "{source:?}: {}",
                d.help
            ),
        }
    }
    // A print tail is rejected as E1111 at the print keyword, matching the
    // ordering a print in a typed position keeps elsewhere.
    let d = checked_m2("fn main() { let x: Bool = { print(1) }; }")
        .expect_err("M2 rejects the print tail");
    assert_eq!(d.code, codes::E1111, "{}", d.help);
    // A tail of another type is E1101 at that tail when the position fixes
    // the type; as an operand of an operator, the operator reports E1104 at
    // its own token, as for any other operand type mismatch.
    let d = checked_m2("fn main() { let x: Int = { false }; }")
        .expect_err("M2 rejects the wrong tail type");
    assert_eq!(d.code, codes::E1101, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 28));
    let d =
        checked_m2("fn main() { let x = { true } + 1; }").expect_err("M2 rejects the Bool operand");
    assert_eq!(d.code, codes::E1104, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 30));
    // The M1 control rejects a block where an expression is expected as
    // syntax.
    for source in ["fn main() { let x = { 1 }; }", "fn main() { let x = { }; }"] {
        let d = checked(source).expect_err("M1 rejects the block expression");
        assert_eq!(d.code, codes::E0201, "{source:?}");
    }
}

// Under M2 an expression that contains an always-exiting value `if` or block
// never completes normally, while a short-circuit operand may be skipped and
// still completes. That divergence decides whether a value function without
// a tail value owes one (E1107), and it is computed through operands and
// arguments as well as through the top-level expression.
#[test]
fn m2_diverging_expressions_do_not_require_a_tail_value() {
    for source in [
        "fn f(b: Bool) -> Int { let x = 1 + if b { return 2; } else { return 3; }; }\nfn main() { print(f(true)); }",
        "fn f(b: Bool) -> Int { print(if b { return 2; } else { return 3; }); }\nfn main() { print(f(true)); }",
        "fn f(b: Bool) -> Int { let x = 1 + { if b { return 2; } else { return 3; } }; }\nfn main() { print(f(true)); }",
        "fn take(x: Int) { }\nfn f(b: Bool) -> Int { take(if b { return 2; } else { return 3; }); }\nfn main() { print(f(true)); }",
    ] {
        assert!(
            checked_m2(source).is_ok(),
            "M2 should accept {source:?}: {:?}",
            checked_m2(source)
                .err()
                .map(|d| (d.code, d.message, d.help))
        );
    }
    // A short-circuit right operand may be skipped, so a body ending in a
    // `&&` expression still completes normally and owes its tail value.
    let d = checked_m2(
        "fn f(b: Bool) -> Bool { let x = true && if b { return true; } else { return false; }; }\nfn main() { }",
    )
    .expect_err("the completing body owes a tail value");
    assert_eq!(d.code, codes::E1107, "{}", d.help);
    assert!(
        checked_m2(
            "fn f(b: Bool) -> Bool { true && if b { return true; } else { return false; } }\nfn main() { print(f(true)); }"
        )
        .is_ok()
    );
}

// The M2 edition makes parentheses affect grouping only, never validity
// (RFC 0007 REQ-011): under M2 a parenthesised call or `print` is a statement,
// a string literal wrapped in parentheses is still a direct `print` argument,
// and a grouped unit call keeps the discarded rules. The M1 control keeps the
// E0202 and E1109 diagnostics for the same sources.
#[test]
fn m2_edition_grouping_preserves_validity() {
    for source in [
        "fn main() { (print(1)); }",
        "fn main() { ((print(1))); }",
        "fn main() { print((\"x\")); }",
        "fn main() { print(((\"x\"))); }",
        "fn main() { (print((\"x\"))); }",
        "fn main() { print((\"a\"), (1), true); }",
        "fn g() { } fn main() { (g()); }",
        "fn main() { (print(1)); print(2); }",
        "fn main() { (print(1)) }",
        "fn g() { } fn main() { if true { (g()); } }",
        "fn main() { (if true { print(1); } else { print(2); }) }",
    ] {
        assert!(
            checked_m2(source).is_ok(),
            "M2 should accept {source:?}: {:?}",
            checked_m2(source)
                .err()
                .map(|d| (d.code, d.message, d.help))
        );
    }
    // The grouped string argument is lowered as a string literal.
    let program = checked_m2("fn main() { print((\"x\")); }")
        .expect("M2 should lower the grouped string argument");
    let hir::Stmt::Expr(expr) = &program.functions[0].body.statements[0] else {
        panic!("expected a print statement");
    };
    let hir::ExprKind::Print { args } = &expr.kind else {
        panic!("expected a print expression: {expr:?}");
    };
    assert!(
        matches!(args.as_slice(), [hir::PrintArg::Str(bytes)] if bytes.len() == 1 && bytes[0] == b'x')
    );

    // A grouped value call is still discarded implicitly: E1112 at the
    // outermost parenthesis.
    let d = checked_m2("fn one() -> Int { 1 } fn main() { (one()); }")
        .expect_err("M2 should reject the grouped discarded value");
    assert_eq!(d.code, codes::E1112, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 35));
    // A grouped unit call in a value position is still E1105, and a grouped
    // string outside print is still E1109.
    let d = checked_m2("fn g() { } fn main() { let x = (g()); }")
        .expect_err("M2 should reject the grouped unit initializer");
    assert_eq!(d.code, codes::E1105, "{}", d.help);
    let d = checked_m2("fn main() { let x = (\"s\"); }")
        .expect_err("M2 should reject the grouped string outside print");
    assert_eq!(d.code, codes::E1109, "{}", d.help);
    let d = checked_m2("fn main() { print((\"x\"), (g())); }\nfn g() { }")
        .expect_err("M2 should reject a grouped unit print argument");
    assert_eq!(d.code, codes::E1105, "{}", d.help);

    // The M1 control keeps rejecting a parenthesised call statement and a
    // parenthesised string print argument with the unchanged diagnostics.
    assert_eq!(
        checked("fn main() { (print(1)); }").err().map(|d| d.code),
        Some(codes::E0202)
    );
    assert_eq!(
        checked("fn main() { print((\"x\")); }")
            .err()
            .map(|d| d.code),
        Some(codes::E1109)
    );
}

/// Checks `source` under the M2 edition, panicking with the diagnostic when
/// it is rejected.
fn ok_m2(source: &str) -> hir::Program {
    checked_m2(source).unwrap_or_else(|d| {
        panic!(
            "expected the M2 program to check, got {}: {}",
            d.code, d.message
        )
    })
}

/// Rejects `source` under the M2 edition.
fn err_m2(source: &str) -> Diagnostic {
    match checked_m2(source) {
        Ok(program) => {
            panic!("expected the M2 program to be rejected, but it checked: {source}\n{program:?}")
        }
        Err(d) => d,
    }
}

/// Builds one record declaration with `count` `Int` fields named `f0`, ...
fn many_int_fields(name: &str, count: usize) -> String {
    let fields: Vec<String> = (0..count).map(|i| format!("    f{i}: Int,\n")).collect();
    format!("record {name} {{\n{}}}\n", fields.concat())
}

#[test]
fn repeated_compilations_intern_identical_type_layouts() {
    // P2-05: compiling the same source repeatedly must reuse interned layout
    // nodes instead of Box::leak-ing a fresh RecordType / VariantType per run.
    let src = concat!(
        "record Inner { a: Int }\n",
        "record Outer { inner: Inner, opt: Option<Int>, maybe_inner: Option<Inner> }\n",
        "variant Choice { Empty, One(Inner), Two(Outer) }\n",
        "fn keep(o: Outer, c: Choice, n: Option<Option<Int>>) -> Option<Outer> { Option::Some(o) }\n",
        "fn main() { }\n",
    );
    let first = ok_m2(src);
    for _ in 0..5 {
        let next = ok_m2(src);
        for (i, f) in first.functions.iter().enumerate() {
            let g = &next.functions[i];
            for (a, b) in f.param_types.iter().zip(&g.param_types) {
                assert_eq!(
                    htype_layout_ptr(*a),
                    htype_layout_ptr(*b),
                    "parameter layout pointer must be interned, not leaked per compilation"
                );
            }
            assert_eq!(
                htype_layout_ptr(f.return_type),
                htype_layout_ptr(g.return_type),
                "return layout pointer must be interned"
            );
        }
    }
}

fn htype_layout_ptr(ty: HType) -> usize {
    match ty {
        HType::Int | HType::Bool | HType::Unit => 0,
        HType::Record(r) => r as *const hir::RecordType as usize,
        HType::Variant(v) => v as *const hir::VariantType as usize,
    }
}

/// The record type of the first parameter of function 0 in `program`.
fn first_param_record(program: &hir::Program) -> &'static hir::RecordType {
    match program.functions[0].param_types[0] {
        HType::Record(record) => record,
        other => panic!("expected a record parameter, got {other:?}"),
    }
}

// M2 step 05, RFC 0006 REQ-001/REQ-007: a record declaration names a nominal
// product type; the checker computes its layout (declaration order, 8-byte
// words, natural alignment) and a sample constructor for help sentences.
// Two records with the same fields but different names are different types.
#[test]
fn m2_records_resolve_nominal_types_and_layout() {
    let program = ok_m2(
        "record Point { x: Int, y: Bool }\nfn keep(p: Point) -> Point { p }\nfn main() { let p = Point(x: 1, y: false); let q = keep(p); print(q.x); print(q.y); }\n",
    );
    let record = first_param_record(&program);
    assert_eq!(record.name, "Point");
    assert_eq!(record.size, 16);
    assert_eq!(record.align, 8);
    let fields: Vec<(&str, HType, u32)> = record
        .fields
        .iter()
        .map(|field| (field.name, field.ty, field.offset))
        .collect();
    assert_eq!(fields, vec![("x", HType::Int, 0), ("y", HType::Bool, 8)]);
    assert_eq!(record.sample, "Point(x: 0, y: false)");
    assert_eq!(program.functions[0].return_type, HType::Record(record));

    // Nested records are laid out inline in declaration order, and a
    // forward reference to a later record declaration resolves.
    let nested = ok_m2(
        "record Outer { tag: Bool, inner: Inner, n: Int }\nrecord Inner { a: Int, b: Int }\nfn keep(o: Outer) { }\nfn main() { }\n",
    );
    let outer = first_param_record(&nested);
    assert_eq!(outer.size, 32);
    let offsets: Vec<(&str, u32)> = outer
        .fields
        .iter()
        .map(|field| (field.name, field.offset))
        .collect();
    assert_eq!(offsets, vec![("tag", 0), ("inner", 8), ("n", 24)]);
    assert_eq!(
        outer.sample,
        "Outer(tag: false, inner: Inner(a: 0, b: 0), n: 0)"
    );
    assert!(matches!(outer.fields[1].ty, HType::Record(_)));

    // Trailing commas are accepted in the field list (RFC 0007 REQ-006).
    assert!(checked_m2("record Point { x: Int, y: Int, }\nfn main() { }\n").is_ok());

    // The M1 control rejects a record declaration as syntax at `record`.
    let d = checked("record Point { x: Int }\nfn main() { }\n")
        .expect_err("M1 should reject a record declaration");
    assert_eq!(d.code, codes::E0201);
    assert!(d.message.contains("starting with `fn`"), "{}", d.message);
}

// M2 step 05: record declarations share the top-level name namespace with
// functions (E1010), fields must be unique (E1012), field types must resolve
// to `Int`, `Bool` or a declared record (E1011), and `main` is still
// required. Each rejection is located at the offending token.
#[test]
fn m2_record_declaration_errors_are_reported() {
    let d = err_m2("record P { x: Int }\nrecord P { y: Int }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1010, "{}", d.help);
    assert_eq!(d.location, Location::new(2, 8));
    assert!(
        d.message.contains("`P` is declared more than once"),
        "{}",
        d.message
    );

    // A record and a function that share a name report at the later one.
    let d = err_m2("record f { x: Int }\nfn f() { }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1010, "{}", d.help);
    assert_eq!(d.location, Location::new(2, 4));
    let d = err_m2("fn f() { }\nrecord f { x: Int }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1010, "{}", d.help);
    assert_eq!(d.location, Location::new(2, 8));

    let d = err_m2("record P {\n    x: Int,\n    x: Bool,\n}\nfn main() { }\n");
    assert_eq!(d.code, codes::E1012, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 5));
    assert!(
        d.message.contains("field `x` is declared more than once"),
        "{}",
        d.message
    );

    let d = err_m2("record P { x: Missing }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1011, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 15));
    assert_eq!(d.message, "unknown type `Missing`");
    assert!(
        d.help.contains("declare a record named `Missing`"),
        "{}",
        d.help
    );

    let d = err_m2("fn f() { }\nrecord P { x: f }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1011, "{}", d.help);
    assert_eq!(d.message, "`f` is a function, not a type");

    // Signature and annotation types resolve the same way, and a record
    // named `main` does not satisfy the entry-point requirement.
    let d = err_m2("fn f(p: Missing) { }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1011, "{}", d.help);
    let d = err_m2("fn f() -> Missing { }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1011, "{}", d.help);
    let d = err_m2("fn main() { let x: Missing = 1; }\n");
    assert_eq!(d.code, codes::E1011, "{}", d.help);
    let d = err_m2("record main { x: Int }\n");
    assert_eq!(d.code, codes::E1005, "{}", d.help);
}

// M2 step 05: a record value stores its fields inline, so a record that
// contains itself directly or through other records is rejected at the
// field type that closes the cycle (E1013), with the whole type path.
#[test]
fn m2_record_cycles_are_rejected() {
    let d = err_m2("record A { a: A }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1013, "{}", d.help);
    assert_eq!(d.location, Location::new(1, 15));
    assert_eq!(d.message, "recursive record layout: `A` -> `A`");
    assert!(d.help.contains("non-recursive type"), "{}", d.help);

    let d = err_m2("record A { b: B }\nrecord B { a: A }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1013, "{}", d.help);
    assert_eq!(d.location, Location::new(2, 15));
    assert_eq!(d.message, "recursive record layout: `A` -> `B` -> `A`");

    let d = err_m2("record A { b: B }\nrecord B { c: C }\nrecord C { a: A }\nfn main() { }\n");
    assert_eq!(d.code, codes::E1013, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 15));
    assert_eq!(
        d.message,
        "recursive record layout: `A` -> `B` -> `C` -> `A`"
    );

    // The M1 control rejects the same source as syntax, not as a cycle.
    let d = checked("record A { a: A }\nfn main() { }\n")
        .expect_err("M1 should reject a record declaration");
    assert_eq!(d.code, codes::E0201);
}

// M2 step 05: the checker enforces the implementation limits before
// allocating a record's expanded layout: at most 1024 fields per record and
// at most 65536 bytes per inline value (E1014), at the first excess field or
// at the record type.
#[test]
fn m2_record_field_limit_is_enforced() {
    let mut accepted = many_int_fields("Big", MAX_RECORD_FIELDS);
    accepted.push_str("fn take(b: Big) { }\nfn main() { }\n");
    let program = ok_m2(&accepted);
    let record = first_param_record(&program);
    assert_eq!(record.fields.len(), MAX_RECORD_FIELDS);
    assert_eq!(record.size, (MAX_RECORD_FIELDS as u32) * 8);

    let mut rejected = many_int_fields("Big", MAX_RECORD_FIELDS + 1);
    rejected.push_str("fn main() { }\n");
    let d = err_m2(&rejected);
    assert_eq!(d.code, codes::E1014, "{}", d.help);
    // The first excess field is the 1025th, on line 1026 at column 5.
    assert_eq!(d.location, Location::new(1026, 5));
    assert!(d.message.contains("more than 1024 fields"), "{}", d.message);
    assert!(d.help.contains("remove fields from `Big`"), "{}", d.help);
}

#[test]
fn m2_record_size_limit_is_enforced() {
    let mut row = many_int_fields("Row", MAX_RECORD_FIELDS);
    let mut grid = String::new();
    for index in 0..8 {
        grid.push_str(&format!("    r{index}: Row,\n"));
    }
    row.push_str(&format!(
        "record Grid {{\n{grid}}}\nfn take(g: Grid) {{ }}\nfn main() {{ }}\n"
    ));
    let program = ok_m2(&row);
    let record = first_param_record(&program);
    assert_eq!(record.size, MAX_INLINE_BYTES);
    let offsets: Vec<u32> = record.fields.iter().map(|field| field.offset).collect();
    assert_eq!(
        offsets,
        vec![0, 8192, 16384, 24576, 32768, 40960, 49152, 57344]
    );

    let mut oversized = many_int_fields("Row", MAX_RECORD_FIELDS);
    let mut grid = String::new();
    for index in 0..9 {
        grid.push_str(&format!("    r{index}: Row,\n"));
    }
    oversized.push_str(&format!("record Grid {{\n{grid}}}\nfn main() {{ }}\n"));
    let d = err_m2(&oversized);
    assert_eq!(d.code, codes::E1014, "{}", d.help);
    // The 1024-field `Row` declaration and its closing brace occupy 1026
    // lines, so `record Grid {` is on line 1027 and the name starts at 8.
    assert_eq!(d.location, Location::new(1027, 8));
    assert!(
        d.message
            .contains("needs 73728 bytes, more than the 65536-byte inline value limit"),
        "{}",
        d.message
    );
    assert!(d.help.contains("within 65536 bytes"), "{}", d.help);
}

// M2 step 05, RFC 0006 REQ-001: a record is built by naming its fields in
// declaration order. Missing (E1115), out-of-order (E1116), unknown (E1117)
// and repeated (E1118) fields are rejected, positional arguments on a record
// and named fields on a function are E1120, and a same-shaped record with
// another name is a type mismatch (E1101).
#[test]
fn m2_record_construction_checks_fields() {
    assert!(
        checked_m2(
            "record Inner { a: Int, b: Int }\nrecord Outer { tag: Bool, inner: Inner, n: Int }\nfn main() {\n    let o = Outer(tag: true, inner: Inner(a: 1, b: 2), n: 3,);\n    print(o.inner.b);\n}\n",
        )
        .is_ok()
    );

    let d = err_m2("record Point { x: Int, y: Bool }\nfn main() {\n    let p = Point(x: 1);\n}\n");
    assert_eq!(d.code, codes::E1115, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 23));
    assert_eq!(d.message, "missing field `y` in `Point`");
    assert!(
        d.help.contains("add `y: false` before the closing `)`"),
        "{}",
        d.help
    );

    let d = err_m2("record Point { x: Int, y: Bool }\nfn main() {\n    let p = Point();\n}\n");
    assert_eq!(d.code, codes::E1115, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 19));
    assert_eq!(d.message, "missing fields `x` and `y` in `Point`");
    assert!(d.help.contains("add `x: 0, y: false`"), "{}", d.help);

    let d = err_m2(
        "record Point { x: Int, y: Bool }\nfn main() {\n    let p = Point(y: false, x: 1);\n}\n",
    );
    assert_eq!(d.code, codes::E1116, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 19));
    assert!(
        d.message
            .contains("field `y` is out of order in `Point`: expected `x`"),
        "{}",
        d.message
    );
    assert!(
        d.help.contains("declaration order `x` and `y`"),
        "{}",
        d.help
    );

    let d = err_m2("record Point { x: Int }\nfn main() {\n    let p = Point(x: 1, z: 2);\n}\n");
    assert_eq!(d.code, codes::E1117, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 25));
    assert_eq!(d.message, "record `Point` has no field `z`");

    let d = err_m2("record Point { x: Int }\nfn main() {\n    let p = Point(x: 1, x: 2);\n}\n");
    assert_eq!(d.code, codes::E1118, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 25));
    assert!(
        d.message.contains("field `x` is given more than once"),
        "{}",
        d.message
    );

    let d =
        err_m2("record Point { x: Int, y: Bool }\nfn main() {\n    let p = Point(1, false);\n}\n");
    assert_eq!(d.code, codes::E1120, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 19));
    assert!(
        d.help.contains("such as `Point(x: 0, y: false)`"),
        "{}",
        d.help
    );

    let d = err_m2("fn f(x: Int) { }\nfn main() {\n    f(x: 1);\n}\n");
    assert_eq!(d.code, codes::E1120, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 7));
    assert!(
        d.message
            .contains("function `f` takes positional arguments"),
        "{}",
        d.message
    );
    assert!(d.help.contains("such as `f(0)`"), "{}", d.help);

    // Each field value is checked against its declared type in written
    // order, and the record name is nominal: a same-shaped record with
    // another name is a type mismatch.
    let d = err_m2(
        "record Point { x: Int, y: Bool }\nfn main() {\n    let p = Point(x: false, y: 1);\n}\n",
    );
    assert_eq!(d.code, codes::E1101, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 22));
    let d = err_m2(
        "record A { x: Int }\nrecord B { x: Int }\nfn take(a: A) { }\nfn main() {\n    take(B(x: 1));\n}\n",
    );
    assert_eq!(d.code, codes::E1101, "{}", d.help);
    assert_eq!(d.message, "type mismatch: expected `A`, found `B`");
}

// M2 step 05: field projections resolve by the receiver's nominal type
// (E1117 unknown field, E1119 non-record base), `print` rejects a record
// (E1108, reachable for the first time under M2), and a discarded record is
// E1112 with no print suggestion.
#[test]
fn m2_record_field_access_and_print_are_checked() {
    let program = ok_m2(
        "record Point { x: Int, y: Bool }\nfn main() {\n    let p = Point(x: 1, y: false);\n    print(p.x);\n    print(p.y);\n    discard p;\n}\n",
    );
    // The projection lowers to a field read with the field's offset.
    let hir::Stmt::Expr(print) = &program.functions[0].body.statements[1] else {
        panic!("expected the first print statement");
    };
    let hir::ExprKind::Print { args } = &print.kind else {
        panic!("expected a print expression");
    };
    let hir::PrintArg::Expr(value) = &args[0] else {
        panic!("expected a printed expression");
    };
    assert!(matches!(value.kind, hir::ExprKind::Field { offset: 0, .. }));
    assert_eq!(value.ty, HType::Int);

    let d = err_m2(
        "record Point { x: Int }\nfn main() {\n    let p = Point(x: 1);\n    print(p.z);\n}\n",
    );
    assert_eq!(d.code, codes::E1117, "{}", d.help);
    assert_eq!(d.location, Location::new(4, 13));
    assert!(
        d.help.contains("read one of the fields of `Point`"),
        "{}",
        d.help
    );

    let d = err_m2("fn main() {\n    let n = 1;\n    print(n.x);\n}\n");
    assert_eq!(d.code, codes::E1119, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 13));
    assert_eq!(
        d.message,
        "cannot read field `x` from a value of type `Int`"
    );

    let d = err_m2(
        "record Point { x: Int }\nfn main() {\n    let p = Point(x: 1);\n    print(p);\n}\n",
    );
    assert_eq!(d.code, codes::E1108, "{}", d.help);
    assert_eq!(d.location, Location::new(4, 11));
    assert!(d.message.contains("found `Point`"), "{}", d.message);
    assert!(
        d.help.contains("print a field of the record separately"),
        "{}",
        d.help
    );

    // A call statement whose result is a record is discarded implicitly;
    // the help must not suggest `print` for a record.
    let d = err_m2(
        "record Point { x: Int }\nfn make() -> Point { Point(x: 1) }\nfn main() {\n    make();\n}\n",
    );
    assert_eq!(d.code, codes::E1112, "{}", d.help);
    assert_eq!(d.location, Location::new(4, 5));
    assert!(
        !d.help.contains("print"),
        "a record cannot be printed: {}",
        d.help
    );
    assert!(d.help.contains("discard expr;"), "{}", d.help);
    // A discarded block tail that is a record is also E1112 without `print`.
    let d =
        err_m2("record Point { x: Int }\nfn main() {\n    let p = Point(x: 1);\n    { p }\n}\n");
    assert_eq!(d.code, codes::E1112, "{}", d.help);
    assert!(!d.help.contains("print"), "{}", d.help);
}

// M2 step 05: records have no automatic operators or equality (E1104), a
// record cannot be a condition (E1102), and a record type name is not a
// value (E1121).
#[test]
fn m2_record_operators_and_type_names_are_checked() {
    let d = err_m2(
        "record Point { x: Int }\nfn main() {\n    let p = Point(x: 1);\n    let q = p == p;\n}\n",
    );
    assert_eq!(d.code, codes::E1104, "{}", d.help);
    assert_eq!(d.location, Location::new(4, 15));
    assert!(
        d.help.contains("compare a field of each record"),
        "{}",
        d.help
    );

    let d = err_m2(
        "record Point { x: Int }\nfn main() {\n    let p = Point(x: 1);\n    let n = p + 1;\n}\n",
    );
    assert_eq!(d.code, codes::E1104, "{}", d.help);
    assert!(
        d.help
            .contains("replace the `Point` operand with an `Int` expression"),
        "{}",
        d.help
    );

    let d = err_m2(
        "record Point { x: Int }\nfn main() {\n    let p = Point(x: 1);\n    let n = -p;\n}\n",
    );
    assert_eq!(d.code, codes::E1104, "{}", d.help);
    assert!(d.help.contains("change the operand to `Int`"), "{}", d.help);

    let d =
        err_m2("record Point { x: Int }\nfn main() {\n    let p = Point(x: 1);\n    if p { }\n}\n");
    assert_eq!(d.code, codes::E1102, "{}", d.help);
    assert_eq!(
        d.message,
        "`if` condition must have type `Bool`, found `Point`"
    );

    let d = err_m2("record Point { x: Int }\nfn main() {\n    let p = Point;\n}\n");
    assert_eq!(d.code, codes::E1121, "{}", d.help);
    assert_eq!(d.location, Location::new(3, 13));
    assert!(d.help.contains("such as `Point(x: 0)`"), "{}", d.help);

    // A record returned from a function supplies the sample of that type in
    // the missing-value help (E1107).
    let d = err_m2(
        "record Point { x: Int }\nfn f(b: Bool) -> Point { if b { return; } Point(x: 1) }\nfn main() { }\n",
    );
    assert_eq!(d.code, codes::E1107, "{}", d.help);
    assert!(d.help.contains("`return Point(x: 0);`"), "{}", d.help);
}

// M2 step 05, RFC 0006 REQ-007: a scalar-only record is copyable. A `let`
// copies the initializer into the binding's own storage, a whole-record
// assignment replaces the binding's bytes, a record `if` joins two record
// values, and a same-shaped branch is E1114. Fields stay read-only: an
// assignment to a field is rejected as syntax.
#[test]
fn m2_record_values_copy_and_assign_as_a_whole() {
    let program = ok_m2(
        "record Point { x: Int, y: Bool }\nfn main() {\n    let mut p = Point(x: 1, y: false);\n    let q = p;\n    p = Point(x: 2, y: true);\n    print(q.x);\n    print(p.x);\n}\n",
    );
    let hir::Stmt::Let { init, .. } = &program.functions[0].body.statements[1] else {
        panic!("expected the copied binding");
    };
    assert!(matches!(init.kind, hir::ExprKind::Var(0)));
    assert!(matches!(
        program.functions[0].body.statements[2],
        hir::Stmt::Assign { slot: 0, .. }
    ));

    // A value `if` over two records of the same type joins them.
    assert!(
        checked_m2(
            "record Point { x: Int }\nfn main() {\n    let p = if true { Point(x: 1) } else { Point(x: 2) };\n    print(p.x);\n}\n",
        )
        .is_ok()
    );
    let d = err_m2(
        "record Point { x: Int }\nrecord Other { x: Int }\nfn main() {\n    let p = if true { Point(x: 1) } else { Other(x: 2) };\n}\n",
    );
    assert_eq!(d.code, codes::E1114, "{}", d.help);
    assert!(
        d.message.contains("`Other`, expected `Point`"),
        "{}",
        d.message
    );

    // Fields are read-only projections: a field assignment is not grammar.
    let d = err_m2(
        "record Point { x: Int }\nfn main() {\n    let mut p = Point(x: 1);\n    p.x = 2;\n}\n",
    );
    assert_eq!(d.code, codes::E0201, "{}", d.help);

    // An immutable binding and a parameter cannot be reassigned.
    let d = err_m2(
        "record Point { x: Int }\nfn main() {\n    let p = Point(x: 1);\n    p = Point(x: 2);\n}\n",
    );
    assert_eq!(d.code, codes::E1106, "{}", d.help);
    let d = err_m2(
        "record Point { x: Int }\nfn f(p: Point) {\n    p = Point(x: 2);\n}\nfn main() { }\n",
    );
    assert_eq!(d.code, codes::E1106, "{}", d.help);
}

// M2 step 06, RFC 0006 REQ-002/REQ-003: closed variant declarations declare
// nominal sum types with 0-based tags, an 8-byte tag + max payload layout,
// `Option<T>` built-in cases (`None` tag 0, `Some` tag 1), and distinct case
// namespaces per variant.
#[test]
fn m2_variants_resolve_layout_and_option() {
    let program = ok_m2(concat!(
        "record Q { v: Int }\n",
        "variant Shape { Empty, Dot(Int), Box(Q), }\n",
        "fn keep(s: Shape) -> Shape { s }\n",
        "fn opt(o: Option<Q>) -> Int {\n",
        "    match o { Option::Some(q) => { q.v }, Option::None => { -1 }, }\n",
        "}\n",
        "fn main() { }\n",
    ));
    assert_eq!(program.functions.len(), 3);
    let HType::Variant(shape) = program.functions[0].param_types[0] else {
        panic!("expected Shape variant param");
    };
    assert_eq!(shape.name, "Shape");
    assert_eq!(shape.cases.len(), 3);
    assert_eq!(shape.cases[0].tag, 0);
    assert_eq!(shape.cases[2].tag, 2);
    assert_eq!(shape.cases[0].payload, None);
    assert_eq!(shape.cases[1].payload, Some(HType::Int));
    assert!(matches!(shape.cases[2].payload, Some(HType::Record(_))));
    // tag (8) + payload Q (8) = 16; all 8-byte aligned.
    assert_eq!(shape.size, 16);
    assert_eq!(shape.align, 8);

    let fn_opt = &program.functions[1];
    let HType::Variant(opt_ty) = fn_opt.param_types[0] else {
        panic!("expected Option<Q> param");
    };
    assert!(opt_ty.builtin);
    assert_eq!(opt_ty.name, "Option<Q>");
    assert_eq!(opt_ty.cases.len(), 2);
    assert_eq!(opt_ty.cases[0].name, "None");
    assert_eq!(opt_ty.cases[0].tag, 0);
    assert_eq!(opt_ty.cases[1].name, "Some");
    assert_eq!(opt_ty.cases[1].tag, 1);
    assert_eq!(opt_ty.size, 16);
}

// M2 step 06: variant declaration, layout, constructor and Option errors:
// E1010 (shared namespace), E1015 (duplicate case), E1016 (Option name),
// E1014 (case/size limits), E1020 (variant/Option cycle), E1017 (case shape),
// E1018 (variant as value), E1019 (unknown case).
#[test]
fn m2_variant_declaration_and_construction_errors() {
    // Shared namespace with record and function.
    let d = err_m2("record A { x: Int }\nvariant A { C }\nfn main() {}\n");
    assert_eq!(d.code, codes::E1010);
    assert_eq!(d.location, Location::new(2, 9));
    let d = err_m2("variant C { A }\nfn C() {}\nfn main() {}\n");
    assert_eq!(d.code, codes::E1010);

    let d = err_m2("variant V { A, A }\nfn main() {}\n");
    assert_eq!(d.code, codes::E1015);
    assert_eq!(d.location, Location::new(1, 16));

    let d = err_m2("variant Option { A }\nfn main() {}\n");
    assert_eq!(d.code, codes::E1016);
    assert_eq!(d.location, Location::new(1, 9));

    // Cycles involving a variant or Option are E1020, and pure record cycle stays E1013.
    let d = err_m2("variant V { A(V) }\nfn main() {}\n");
    assert_eq!(d.code, codes::E1020);
    assert_eq!(d.location, Location::new(1, 15));
    assert!(d.message.contains("`V` -> `V`"), "{}", d.message);

    let d = err_m2("record R { o: Option<R> }\nfn main() {}\n");
    assert_eq!(d.code, codes::E1020);
    assert_eq!(d.location, Location::new(1, 22), "{}", d.message);

    // Constructor shapes.
    let d = err_m2("variant V { A, B(Int) }\nfn main() { let v = V::A(); }\n");
    assert_eq!(d.code, codes::E1017);
    assert!(d.help.contains("without parentheses"), "{}", d.help);
    let d = err_m2("variant V { A, B(Int) }\nfn main() { let v = V::B; }\n");
    assert_eq!(d.code, codes::E1017);
    assert!(d.help.contains("in parentheses"), "{}", d.help);
    let d = err_m2("variant V { B(Int) }\nfn main() { let v = V::B(true); }\n");
    assert_eq!(d.code, codes::E1101);
    assert_eq!(d.location, Location::new(2, 26), "{}", d.message);

    // Unknown case and qualifier.
    let d = err_m2("variant V { A }\nfn main() { let v = V::Z; }\n");
    assert_eq!(d.code, codes::E1019);
    assert_eq!(d.location, Location::new(2, 24));

    // Variant type name as value.
    let d = err_m2("variant V { A }\nfn main() { let v = V; }\n");
    assert_eq!(d.code, codes::E1018);

    // Option::None without expected type.
    let d = err_m2("fn main() { let x = Option::None; }\n");
    assert_eq!(d.code, codes::E1021);
    // With an annotation it works; Some infers T.
    assert!(
        checked_m2("fn main() { let x: Option<Int> = Option::None; let y = Option::Some(5); }\n")
            .is_ok()
    );
    // Nested Option<Option<Int>> outside recursion is finite (24 bytes).
    assert!(
        checked_m2("fn main() { let x: Option<Option<Int>> = Option::None; }\n").is_ok(),
        "nested non-recursive Option<Option<Int>> has a finite layout"
    );
    // Option value cannot be used directly as Int.
    let d = err_m2("fn main() { let x = Option::Some(1); let n: Int = x; }\n");
    assert_eq!(d.code, codes::E1101);
    // Two Option types of different inner types are not interchangeable.
    let d =
        err_m2("fn main() { let x: Option<Int> = Option::Some(1); let y: Option<Bool> = x; }\n");
    assert_eq!(d.code, codes::E1101);
}

// M2 step 06, RFC 0006 REQ-004/REQ-005 and RFC 0007 REQ-009: match coverage
// and unreachable arms are checked before arm bodies.
#[test]
fn m2_match_coverage_unreachable_and_types() {
    // Missing one case -> E1124 at `match` keyword, naming the missing case.
    let d = err_m2(
        "variant V { A, B, C }\nfn f(v: V) -> Int {\n    match v {\n        V::A => { 1 },\n    }\n}\nfn main() {}\n",
    );
    assert_eq!(d.code, codes::E1124);
    assert_eq!(d.location, Location::new(3, 5));
    assert!(
        d.message.contains("`B`") && d.message.contains("`C`"),
        "{}",
        d.message
    );

    // Adding a case makes an earlier exhaustive match stale, naming the new case.
    let v1 = "variant V { A }\nfn f(v: V) -> Int { match v { V::A => { 1 } } }\nfn main() {}\n";
    assert!(checked_m2(v1).is_ok());
    let v2 = v1.replace("variant V { A }", "variant V { A, Added }");
    let d = err_m2(&v2);
    assert_eq!(d.code, codes::E1124);
    assert!(d.message.contains("`Added`"), "{}", d.message);

    // Coverage errors precede arm-body errors.
    let d = err_m2(
        "variant V { A, B }\nfn f(v: V) -> Int { match v { V::A => { true } } }\nfn main() {}\n",
    );
    assert_eq!(
        d.code,
        codes::E1124,
        "coverage is checked before arm body types: {}",
        d.message
    );

    // Wildcard on closed variant and Bool.
    let d = err_m2("variant V { A, B }\nfn main() { let v = V::A; match v { _ => { 1 }, } }\n");
    assert_eq!(d.code, codes::E1125);
    let d = err_m2("fn main() { match true { _ => { 1 }, } }\n");
    assert_eq!(d.code, codes::E1125);

    // Duplicate case arm and duplicate Int literal value (`00` vs `0`).
    let d = err_m2(
        "variant V { A, B }\nfn main() { let v = V::A; match v { V::A => { 1 }, V::A => { 2 }, } }\n",
    );
    assert_eq!(d.code, codes::E1123);
    let d = err_m2("fn main() { match 5 { 00 => { 1 }, 0 => { 2 }, _ => { 3 }, } }\n");
    assert_eq!(d.code, codes::E1123);

    // Unreachable arm after `_` on Int is reported at its pattern.
    let d = err_m2("fn main() { match 5 { _ => { 1 }, 5 => { 2 }, } }\n");
    assert_eq!(d.code, codes::E1126);
    assert_eq!(d.location, Location::new(1, 35), "{}", d.message);

    // Int match without final `_` -> E1124 at match.
    let d = err_m2("fn main() { match 5 { 1 => { 2 }, } }\n");
    assert_eq!(d.code, codes::E1124);
    assert_eq!(d.location, Location::new(1, 13));

    // Bool must cover true and false (even with 2 arms, `true`/`true` is redundant).
    let d = err_m2("fn main() { match true { true => { 1 } } }\n");
    assert_eq!(d.code, codes::E1124);
    assert!(d.message.contains("false"), "{}", d.message);

    // Payload pattern shapes: missing, surplus, `_` binding.
    let d = err_m2(
        "variant V { B(Int), A }\nfn main() { let v = V::A; match v { V::B => { 1 }, V::A => { 2 }, } }\n",
    );
    assert_eq!(d.code, codes::E1127);
    let d = err_m2(
        "variant V { A, B(Int) }\nfn main() { let v = V::A; match v { V::A() => { 1 }, V::B(x) => { x }, } }\n",
    );
    assert_eq!(d.code, codes::E1127);
    let d = err_m2(
        "variant V { B(Int) }\nfn main() { let v = V::B(1); match v { V::B(_) => { 1 }, } }\n",
    );
    assert_eq!(d.code, codes::E1127);

    // Pattern type mismatch: case from another variant, Int literal on variant.
    let d = err_m2(
        "variant A { X }\nvariant B { Y }\nfn main() { let a = A::X; match a { B::Y => { 1 }, } }\n",
    );
    assert_eq!(d.code, codes::E1122);

    // Arm bodies checked after coverage: branch type mismatch E1129, unit tail E1105.
    let d = err_m2(
        "variant V { A, B }\nfn f(v: V) -> Int { match v { V::A => { 1 }, V::B => { false }, } }\nfn main() {}\n",
    );
    assert_eq!(d.code, codes::E1129);
    assert_eq!(d.location, Location::new(2, 56), "{}", d.message);
    let d = err_m2(
        "fn u() {}\nfn f(v: Int) -> Int { match v { 1 => { u() }, _ => { 2 }, } }\nfn main() {}\n",
    );
    assert_eq!(d.code, codes::E1105);
    let d = err_m2(
        "fn f(v: Int) -> Int { match v { 1 => { let x = 1; }, _ => { 2 }, } }\nfn main() {}\n",
    );
    assert_eq!(d.code, codes::E1105);

    // Returning `return` from all arms yields a diverging match (no join needed).
    assert!(checked_m2("fn f(v: V) -> Int { match v { V::A => { return 1; }, V::B => { return 2; } } }\nvariant V { A, B }\nfn main() {}\n").is_ok());

    // Match as a discarded statement without `;`.
    assert!(checked_m2("variant V { A, B }\nfn main() { let v = V::A; match v { V::A => { print(1); }, V::B => { print(2); } } print(3); }\n").is_ok());
}

#[test]
fn m1_builtins_option_result_are_ordinary_function_names() {
    // In M1 `Option` and `Result` are not reserved type constructor names;
    // a function may be named either and called normally.
    let src = "fn Option() -> Int { 42 }\nfn Result() -> Int { Option() }\nfn main() { print(Result()); }\n";
    assert!(
        checked(src).is_ok(),
        "M1 fn Option/Result must stay legal: {:?}",
        checked(src).err()
    );
}

#[test]
fn option_precollect_does_not_wrap_an_extra_option_layer() {
    // R1 is 64 Ints = 512 bytes. Big is 127 * R1 (65024) + 63 * Int (504)
    // = 65528 bytes, so `Option<Big>` is exactly 8 + 65528 = 65536 bytes,
    // right at MAX_INLINE_BYTES. Pre-collecting `Option<Big>` must not
    // accidentally instantiate `Option<Option<Big>>` (65544 bytes, E1014).
    let r1_fields = (0..64)
        .map(|i| format!("f{i}: Int"))
        .collect::<Vec<_>>()
        .join(", ");
    let mut big_fields: Vec<String> = (0..127).map(|i| format!("p{i}: R1")).collect();
    for i in 0..63 {
        big_fields.push(format!("n{i}: Int"));
    }
    let src = format!(
        "record R1 {{ {r1_fields} }}\nrecord Big {{ {} }}\nfn main() {{ let x: Option<Big> = Option::None; }}\n",
        big_fields.join(", ")
    );
    assert!(
        checked_m2(&src).is_ok(),
        "Option<Big> of 65536 bytes must be legal: {:?}",
        checked_m2(&src).err()
    );
}

#[test]
fn break_or_continue_inside_return_operand_keeps_loop_control_flow() {
    // `return <expr>` evaluates <expr> first: a `break` reached while
    // evaluating it exits the loop without returning from the function.
    for src in [
        "fn f(stop: Bool) -> Int {\n    loop {\n        return if stop { break; } else { 7 };\n    }\n}\nfn main() { }\n",
        "fn f(stop: Bool) -> Int {\n    loop {\n        let x = 1;\n        return if stop { { break; } } else { 7 };\n    }\n}\nfn main() { }\n",
        "record P { x: Int }\nfn f(stop: Bool) -> P {\n    loop {\n        return if stop { break; } else { P(x: 7) };\n    }\n}\nfn main() { }\n",
        "fn f(stop: Bool) -> Int {\n    loop {\n        return (if stop { break; } else { 7 }) + 1;\n    }\n}\nfn main() { }\n",
    ] {
        let tokens =
            crate::lexer::lex_with_edition(src, crate::edition::Edition::M2).expect("lexes");
        let program = crate::parser::parse_with_edition(&tokens, crate::edition::Edition::M2)
            .expect("parses");
        let d = check_with_edition(&program, crate::edition::Edition::M2)
            .expect_err("loop with reachable break through return operand must not be treated as non-terminating");
        assert_eq!(
            d.code,
            codes::E1107,
            "expected E1107 for {src:?}, got {d:?}"
        );
    }
    // M1 `return` requires a `return` expression value to be non-unit, and
    // `if` is a statement in M1, so M2-only break-inside-if-expression forms
    // stay M2-only. A plain block-less M1 loop with `return` still checks:
    assert!(checked("fn f() -> Int { loop { return 1; } }\nfn main() { }").is_ok());
    // Conversely, a `continue` inside the return operand jumps back to the
    // loop header, so the function still never falls off its end: legal.
    for src in [
        "fn f(stop: Bool) -> Int {\n    loop {\n        return if stop { continue; } else { 7 };\n    }\n}\nfn main() { }\n",
        "fn f(stop: Bool) -> Int {\n    loop {\n        return if stop { { continue; } } else { 7 };\n    }\n}\nfn main() { }\n",
    ] {
        checked_m2(src)
            .unwrap_or_else(|d| panic!("continue inside return operand stays in loop: {d:?}"));
    }
}

#[test]
fn m2_result_types_constructors_and_match() {
    let prelude = "variant ParseError { InvalidDigit, OutOfRange }\n";
    let src = concat!(
        "variant ParseError { InvalidDigit, OutOfRange }\n",
        "fn parse(ok: Bool) -> Result<Int, ParseError> {\n",
        "    if ok { Result::Ok(7) } else { Result::Err(ParseError::OutOfRange) }\n",
        "}\n",
        "fn describe(ok: Bool) -> Int {\n",
        "    match parse(ok) {\n",
        "        Result::Ok(n) => { n },\n",
        "        Result::Err(e) => {\n",
        "            match e {\n",
        "                ParseError::InvalidDigit => { 0 },\n",
        "                ParseError::OutOfRange => { -1 },\n",
        "            }\n",
        "        },\n",
        "    }\n",
        "}\n",
        "fn main() { print(describe(true)); print(describe(false)); }\n",
    );
    let program = checked_m2(src).expect("valid Result program checks");
    assert!(program.functions.len() >= 3);

    for good in [
        "fn f(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) } }\nfn main() {}",
        "fn f(b: Bool) -> Result<Int, ParseError> { match if b { 1 } else { 0 } { 1 => { Result::Ok(2) }, _ => { Result::Err(ParseError::OutOfRange) }, } }\nfn main() {}",
        "fn g(b: Bool) -> Result<Int, ParseError> { parse_x(b) }\nfn parse_x(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(3) } else { Result::Err(ParseError::InvalidDigit) } }\nfn main() {}",
        "fn g(b: Bool) -> Result<Int, ParseError> { return parse_x(b); }\nfn parse_x(b: Bool) -> Result<Int, ParseError> { Result::Ok(1) }\nfn main() {}",
        "fn g(b: Bool) -> Result<Int, ParseError> { { parse_x(b) } }\nfn parse_x(b: Bool) -> Result<Int, ParseError> { Result::Ok(1) }\nfn main() {}",
        "fn g(b: Bool) -> Result<Int, ParseError> { (parse_x(b)) }\nfn parse_x(b: Bool) -> Result<Int, ParseError> { Result::Ok(1) }\nfn main() {}",
        "fn f(b: Bool) -> Result<Int, ParseError> { Result::Err(ParseError::InvalidDigit) }\nfn main() {}",
        "fn f() -> Result<Option<Int>, ParseError> { Result::Ok(Option::Some(1)) }\nfn main() {}",
    ] {
        let full = format!("{prelude}{good}\n");
        checked_m2(&full)
            .unwrap_or_else(|d| panic!("expected legal Result program, got {d:?}\n{full}"));
    }
}

#[test]
fn m2_propagate_question_mark_checks_and_types() {
    let base = concat!(
        "variant ParseError { InvalidDigit, OutOfRange }\n",
        "fn parse(ok: Bool) -> Result<Int, ParseError> {\n",
        "    if ok { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }\n",
        "}\n",
    );
    for good in [
        "fn scaled(b: Bool) -> Result<Int, ParseError> { let q = parse(b)?; Result::Ok(q * 2) }\nfn main() {}",
        "fn scaled(b: Bool) -> Result<Int, ParseError> { let q = (parse(b))?; if q > 0 { Result::Ok(parse(true)? + q) } else { Result::Ok(0) } }\nfn main() {}",
        "fn scaled(b: Bool) -> Result<Int, ParseError> { let x = parse(b)? + parse(!b)?; Result::Ok(x) }\nfn main() {}",
        "fn scaled(b: Bool) -> Result<Int, ParseError> { match parse(b)? { 0 => { Result::Err(ParseError::OutOfRange) }, _ => { Result::Err(ParseError::InvalidDigit) } } }\nfn main() {}",
        "fn scaled(b: Bool) -> Result<Int, ParseError> { match parse(b)? { 0 => { Result::Ok(0) }, _ => { Result::Ok(0) } } }\nfn main() {}",
        "record P { x: Int, y: Int }\nfn mk(b: Bool) -> Result<P, ParseError> { Result::Ok(P(x: 1, y: 2)) }\nfn take_p(b: Bool) -> Result<Int, ParseError> { let p = mk(b)?; Result::Ok(p.x + p.y) }\nfn main() {}",
    ] {
        let src = format!("{base}{good}");
        checked_m2(&src).unwrap_or_else(|d| panic!("expected legal ? program, got {d:?}\n{src}"));
    }
    // Propagating a `?` result with non-Result tail: `parse(b)?` has type Int -> tail expects Result -> E1101.
    let nested_ok =
        format!("{base}fn f(b: Bool) -> Result<Int, ParseError> {{ parse(b)? }}\nfn main() {{}}\n");
    let d = err_m2(&nested_ok);
    assert_eq!(d.code, codes::E1101);
}

#[test]
fn m2_result_consumption_and_propagation_errors() {
    let prelude = "variant ParseError { InvalidDigit, OutOfRange }\nvariant OtherErr { Oops }\nfn parse(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) } }\n";
    let cases: &[(&str, &str)] = &[
        ("fn main() { let x = parse(true); }\n", "E1130"),
        (
            "fn f(x: Int) -> Int { x }\nfn main() { let r = f(parse(true)); }\n",
            "E1130",
        ),
        (
            "fn main() { let r = if true { parse(true) } else { parse(false) }; }\n",
            "E1130",
        ),
        ("fn main() { if parse(true) { print(1); } }\n", "E1130"),
        ("fn main() { let x = 1 + parse(true); }\n", "E1130"),
        (
            "fn main() { let r: Result<Int, ParseError> = parse(true); }\n",
            "E1130",
        ),
        (
            "fn take(r: Result<Int, ParseError>) {}\nfn main() {}",
            "E1130",
        ),
        ("fn main() { parse(true); }\n", "E1131"),
        ("fn main() { discard parse(true); }\n", "E1131"),
        ("fn main() { print(parse(true)); }\n", "E1131"),
        ("fn main() { discard (parse(false)); }\n", "E1131"),
        ("fn f(b: Bool) -> Int { parse(b) }\nfn main() {}", "E1131"),
        (
            "fn f() -> Result<Int, ParseError> { let x = 1?; Result::Ok(x) }\nfn main() {}",
            "E1132",
        ),
        (
            "fn f() -> Result<Int, ParseError> { let x = Option::Some(1)?; Result::Ok(x) }\nfn main() {}",
            "E1132",
        ),
        ("fn f(b: Bool) -> Int { parse(b)? }\nfn main() {}", "E1133"),
        ("fn main() { let x = parse(true)?; }\n", "E1133"),
        (
            "fn f(b: Bool) { discard parse(b)?; }\nfn main() {}",
            "E1133",
        ),
        (
            "fn other(b: Bool) -> Result<Int, OtherErr> { if b { Result::Ok(1) } else { Result::Err(OtherErr::Oops) } }\nfn f(b: Bool) -> Result<Int, ParseError> { let x = other(b)?; Result::Ok(x) }\nfn main() {}",
            "E1134",
        ),
        ("fn f() -> Int { Result::Ok(1) }\nfn main() {}", "E1135"),
        (
            "fn main() { let x = Result::Err(ParseError::InvalidDigit); }\n",
            "E1135",
        ),
        (
            "fn f() -> Result<Int, ParseError> { let g = 1 + 0; Result::Ok(1); }\nfn main() {}",
            "E1135",
        ),
    ];
    for (body, expected_code) in cases {
        let src = format!("{prelude}{body}");
        let d = err_m2(&src);
        assert_eq!(d.code, *expected_code, "for {src:?} got {d:?}");
        assert!(
            !d.help.contains('{') && !d.help.contains('}'),
            "unsubstituted placeholder in {}",
            d.help
        );
        assert!(!d.message.ends_with('.'), "{}", d.message);
        assert!(
            d.reason.ends_with('.') && d.help.ends_with('.'),
            "{}",
            d.help
        );
    }
}

#[test]
fn m2_result_type_argument_and_layout_errors() {
    let prelude = "variant ParseError { InvalidDigit, OutOfRange }\n";
    for (body, expected_code) in [
        (
            "fn f() -> Result<Int, Int> { Result::Ok(1) }\nfn main() {}",
            "E1136",
        ),
        (
            "fn f() -> Result<Int, Bool> { Result::Ok(1) }\nfn main() {}",
            "E1136",
        ),
        (
            "fn f() -> Result<Int, Option<Int>> { Result::Ok(1) }\nfn main() {}",
            "E1136",
        ),
        (
            "fn f() -> Result<Int, Result<Int, ParseError>> { Result::Ok(1) }\nfn main() {}",
            "E1136",
        ),
        (
            "fn f() -> Int { let x: Option<Result<Int, ParseError>> = Option::None; 0 }\nfn main() {}",
            "E1130",
        ),
        (
            "record Box { r: Result<Int, ParseError> }\nfn main() {}",
            "E1130",
        ),
        (
            "variant Wrap { R(Result<Int, ParseError>) }\nfn main() {}",
            "E1130",
        ),
        (
            "fn f() -> Result<Int, ParseError> { Result::Bogus(1) }\nfn main() {}",
            "E1019",
        ),
        (
            "fn f() -> Result<Int, ParseError> { Result::Ok(true) }\nfn main() {}",
            "E1101",
        ),
        (
            "fn f() -> Result<Int, ParseError> { Result::Err(123) }\nfn main() {}",
            "E1101",
        ),
        (
            "fn f() -> Int { match parse_x(true) { Result::Ok(v) => { v }, } }\nfn parse_x(b: Bool) -> Result<Int, ParseError> { Result::Ok(1) }\nfn main() {}",
            "E1124",
        ),
    ] {
        let full = format!("{prelude}{body}");
        let d = err_m2(&full);
        assert_eq!(d.code, expected_code, "for {full:?} got {d:?}");
    }

    for (src, expected_code) in [
        (
            "fn f() -> Result<Int> { Result::Ok(1) }\nfn main() {}\n",
            codes::E0201,
        ),
        (
            "fn f() -> Result { Result::Ok(1) }\nfn main() {}\n",
            codes::E0201,
        ),
        ("record Result { x: Int }\nfn main() {}\n", codes::E1016),
        ("variant Result { A }\nfn main() {}\n", codes::E1016),
    ] {
        let toks = crate::lexer::lex_with_edition(src, crate::edition::Edition::M2).expect("lexes");
        let prog = crate::parser::parse_with_edition(&toks, crate::edition::Edition::M2)
            .unwrap_or_else(|d| {
                panic!("expected {expected_code} from sema but parser gave {d:?}: {src}")
            });
        let d = crate::sema::check_with_edition(&prog, crate::edition::Edition::M2)
            .expect_err("must fail in sema");
        assert_eq!(d.code, expected_code, "{src}");
    }
}

#[test]
fn m2_aggregate_call_helps_do_not_suggest_printing_aggregates() {
    // Discarded aggregate-returning call with wrong argument count: help must
    // not suggest `print(...)`, which would fail with E1108.
    let d = err_m2("record P { x: Int }\nfn g(x: Int) -> P { P(x: x) }\nfn main() { g(); }\n");
    assert_eq!(d.code, codes::E1103);
    assert!(
        !d.help.contains("print"),
        "aggregate E1103 help must not suggest print: {}",
        d.help
    );
    assert!(
        checked_m2(
            "record P { x: Int }\nfn g(x: Int) -> P { P(x: x) }\nfn main() { discard g(1); }\n"
        )
        .is_ok()
    );

    // Unit tail where an aggregate-returning call is used: help must not say print.
    let d = err_m2("variant V { A }\nfn g(x: Int) -> V { V::A }\nfn main() { g(); }\n");
    assert_eq!(d.code, codes::E1103);
    assert!(
        !d.help.contains("print"),
        "variant unit-tail help must not suggest print: {}",
        d.help
    );

    // Return operand in a unit function returning an aggregate call:
    let d =
        err_m2("record P { x: Int }\nfn g(x: Int) -> P { P(x: x) }\nfn main() { return g(); }\n");
    assert_eq!(d.code, codes::E1103);
    assert!(
        !d.help.contains("print"),
        "return-unit aggregate help must not suggest print: {}",
        d.help
    );
}

#[test]
fn m2_result_return_and_tail_forward_through_value_blocks_and_groups() {
    let prelude = concat!(
        "variant ParseError { InvalidDigit, OutOfRange }\n",
        "fn parse(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(3) } else { Result::Err(ParseError::InvalidDigit) } }\n",
    );
    for body in [
        "fn f() -> Result<Int, ParseError> { return { Result::Ok(1) }; }",
        "fn f() -> Result<Int, ParseError> { return { let x = 1; { Result::Ok(x) } }; }",
        "fn f(b: Bool) -> Result<Int, ParseError> { return { if b { Result::Ok(2) } else { Result::Err(ParseError::OutOfRange) } }; }",
        "fn f() -> Result<Int, ParseError> { return (Result::Ok(4)); }",
        "fn f() -> Result<Int, ParseError> { return ({ Result::Ok(5) }); }",
        "fn f(b: Bool) -> Result<Int, ParseError> { return (if b { Result::Ok(6) } else { Result::Err(ParseError::OutOfRange) }); }",
        "fn f() -> Result<Int, ParseError> { ({ Result::Ok(7) }) }",
        "fn f(b: Bool) -> Result<Int, ParseError> { (if b { Result::Ok(8) } else { Result::Err(ParseError::OutOfRange) }) }",
        "fn f(b: Bool) -> Result<Int, ParseError> { (match b { true => { Result::Ok(9) }, false => { Result::Err(ParseError::InvalidDigit) } }) }",
        "fn f(b: Bool) -> Result<Int, ParseError> { return { let v = parse(b)?; Result::Ok(v + 1) }; }",
        "fn f(b: Bool) -> Result<Int, ParseError> { { let v = parse(b)?; Result::Ok(v + 2) } }",
    ] {
        let src = format!("{prelude}{body}\nfn main() {{}}\n");
        checked_m2(&src).unwrap_or_else(|d| {
            panic!(
                "expected return/block Result forwarding to check, got {} {} (help: {})\n{src}",
                d.code, d.message, d.help
            )
        });
    }

    let bad = format!("{prelude}fn g() -> Int {{ return {{ Result::Ok(1) }}; }}\nfn main() {{}}\n");
    let d = err_m2(&bad);
    assert_eq!(d.code, codes::E1135, "{bad}: {d:?}");
}

#[test]
fn m2_bounded_choose_infers_and_reuses_instances_and_skips_unused() {
    let src = concat!(
        "record Point { x: Int, y: Int }\n",
        "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T {\n",
        "    if first { left } else { right }\n",
        "}\n",
        "fn wrap<T: Copy>(value: T) -> Option<T> { Option::Some(value) }\n",
        "fn unused<T: Copy>(value: T) -> T { value }\n",
        "fn main() {\n",
        "    print(choose(3, 4, true));\n",
        "    print(choose(5, 6, false));\n",
        "    print(choose(true, false, true));\n",
        "    let p = choose(Point(x: 1, y: 2), Point(x: 3, y: 4), false);\n",
        "    print(p.x, p.y);\n",
        "    match wrap(9) {\n",
        "        Option::Some(v) => { print(v); },\n",
        "        Option::None => { print(0); },\n",
        "    }\n",
        "}\n",
    );
    let program = checked_m2(src).expect("bounded generic program checks");
    // Non-generic functions: `main` (records live outside `functions`); instances:
    // choose<Int>, choose<Bool>, choose<Point>, wrap<Int> = 4. `unused` emits none.
    let mono = program
        .functions
        .iter()
        .filter(|f| f.name.contains("__mono"))
        .count();
    assert_eq!(
        mono,
        4,
        "expected 4 distinct monomorphized instances: {:#?}",
        program
            .functions
            .iter()
            .map(|f| &f.name)
            .collect::<Vec<_>>()
    );
    assert_eq!(program.functions.len(), 1 + 4);
    // Every emitted function has concrete parameter and return types (no `T`).
    for f in &program.functions {
        assert!(!f.param_types.iter().any(|t| t.name() == "T"));
        assert_ne!(f.return_type.name(), "T");
    }

    // Option<T> parameter position infers T from Option<Int>.
    let opt_src = concat!(
        "fn first_or<T: Copy>(value: Option<T>, fallback: T) -> T {\n",
        "    match value { Option::Some(v) => { v }, Option::None => { fallback } }\n",
        "}\n",
        "fn main() {\n",
        "    let v: Option<Int> = Option::Some(7);\n",
        "    print(first_or(v, 0));\n",
        "    print(first_or(Option::Some(8), 1));\n",
        "}\n",
    );
    checked_m2(opt_src).expect("Option<T> parameter position infers T");
}

#[test]
fn m2_bounded_functions_enforce_copy_bound_inference_and_instance_limit() {
    // E1137: generic body uses operations Copy bound does not provide, even
    // when every instantiation passes Int.
    for body in [
        "fn bad<T: Copy>(x: T) -> T { x + 1 }\nfn main() { print(bad(1)); }",
        "fn bad<T: Copy>(x: T, y: T) -> Bool { x == y }\nfn main() { print(bad(1, 2)); }",
        "fn bad<T: Copy>(x: T) { print(x); }\nfn main() { bad(1); }",
        "fn take_int(v: Int) -> Int { v }\nfn bad<T: Copy>(x: T) -> Int { take_int(x) }\nfn main() { print(bad(1)); }",
        "fn bad<T: Copy>(x: T) -> Int { if x { 1 } else { 0 } }\nfn main() { print(bad(true)); }",
        "fn bad<T: Copy>(x: T) -> Int { match x { _ => { 0 } } }\nfn main() { print(bad(1)); }",
        "fn bad<T: Copy>(x: T) { let y: Int = x; print(y); }\nfn main() { bad(1); }",
        "fn bad<T: Copy>(x: T) -> Bool { !x }\nfn main() { print(bad(false)); }",
        // Uncalled generic with invalid bound body is still rejected.
        "fn bad<T: Copy>(x: T) -> T { -x }\nfn main() {}",
    ] {
        let src = format!("{body}\n");
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1137, "expected E1137 for {src}: {d:?}");
        assert!(d.reason.ends_with('.') && d.help.ends_with('.'), "{d:?}");
    }

    // E1138: T cannot be uniquely inferred from arguments.
    for body in [
        "fn f<T: Copy>(x: Int) -> Int { x }\nfn main() { print(f(1)); }",
        "fn f<T: Copy>(x: Option<T>) -> Int { 1 }\nfn main() { print(f(Option::None)); }",
    ] {
        let src = format!("{body}\n");
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1138, "expected E1138 for {src}: {d:?}");
    }

    // E1139: mixed / structurally disagreeing argument types at T.
    for body in [
        "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T { if first { left } else { right } }\nfn main() { print(choose(1, true, true)); }",
        "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T { if first { left } else { right } }\nfn main() { print(choose(true, 1, false)); }",
        "fn f<T: Copy>(x: Option<T>, y: T) -> T { y }\nfn main() { let o: Option<Int> = Option::Some(1); print(f(o, true)); }",
    ] {
        let src = format!("{body}\n");
        let d = err_m2(&src);
        assert_eq!(d.code, codes::E1139, "expected E1139 for {src}: {d:?}");
    }

    // Ordinary non-generic parameter mismatch at an instantiated call is still E1101.
    let non_gen = "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T { if first { left } else { right } }\nfn main() { print(choose(1, 2, 3)); }\n";
    let d = err_m2(non_gen);
    assert_eq!(d.code, codes::E1101, "{d:?}");

    // E1140: 1025 distinct Copy substitutions exceed MAX_GENERIC_INSTANCES.
    let mut src = String::from("fn id<T: Copy>(x: T) -> T { x }\n");
    let limit = MAX_GENERIC_INSTANCES;
    for i in 0..=limit {
        src.push_str(&format!("record R{i} {{ v: Int }}\n"));
    }
    src.push_str("fn main() {\n");
    for i in 0..=limit {
        src.push_str(&format!("    let v{i} = id(R{i}(v: {i}));\n"));
    }
    src.push_str("    print(0);\n}\n");
    let d = err_m2(&src);
    assert_eq!(
        d.code,
        codes::E1140,
        "expected E1140 over instance limit, got {} {}",
        d.code,
        d.message
    );

    // Positive control: exactly MAX_GENERIC_INSTANCES distinct types pass the limit check.
    // (Checked via a smaller cap or verifying the limit value is 1024.)
    assert_eq!(MAX_GENERIC_INSTANCES, 1024);
}

#[test]
fn m2_generic_precheck_rejects_non_copy_results_units_and_bad_returns() {
    // Generic-dependent Result is outside the accepted slice (no Result<T, E>).
    for sig in [
        "fn g<T: Copy>(x: Result<T, E>) -> T { x }
",
        "fn g<T: Copy>(x: T) -> Result<T, E> { Result::Ok(x) }
",
    ] {
        let src = format!("variant E {{ Bad }}\n{sig}fn main() {{}}\n");
        let d = err_m2(&src);
        assert_eq!(
            d.code,
            codes::E1137,
            "Result<T,E> must fail E1137: {src}: {d:?}"
        );
    }

    // Result or unit arguments fail E1137 at the offending argument expression,
    // not at the callee, and not with E1138.
    // Direct `Result` argument to `id` still reports E1137 on that call line.
    let non_copy_arg = concat!(
        "variant E { Bad }\n",
        "fn ok_f() -> Result<Int, E> { Result::Ok(1) }\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn main() {\n",
        "    print(id(ok_f()));\n",
        "}\n",
    );
    let d = err_m2(non_copy_arg);
    assert_eq!(d.code, codes::E1137, "{d:?}");
    assert_eq!(d.location.line, 5, "reported at the id(ok_f()) line: {d:?}");

    // When an earlier statement itself violates `Result` storage (`let r = ok_f()`
    // is `E1130` at line 6), that earlier source error wins over the later
    // non-`Copy` instance error at line 7 (`docs/spec/diagnostics.md` order).
    let non_copy = concat!(
        "variant E { Bad }\n",
        "fn ok_f() -> Result<Int, E> { Result::Ok(1) }\n",
        "fn unit_f() {}\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn main() {\n",
        "    let r = ok_f();\n",
        "    print(id(r));\n",
        "}\n",
    );
    let d = err_m2(non_copy);
    assert_eq!(d.code, codes::E1130, "{d:?}");
    assert_eq!(d.location.line, 6, "earlier let statement must win: {d:?}");

    let direct_unit = concat!(
        "fn unit_f() {}\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn main() {\n",
        "    id(unit_f());\n",
        "}\n",
    );
    let d = err_m2(direct_unit);
    assert_eq!(d.code, codes::E1137, "{d:?}");
    assert_eq!(d.location.line, 4, "reported at unit_f() argument: {d:?}");

    // Genuine unknown variable names still report the ordinary name error.
    let unknown = concat!(
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn main() { print(id(missing_name)); }\n",
    );
    let d = err_m2(unknown);
    assert_ne!(d.code, codes::E1137, "{d:?}");
    assert_ne!(d.code, codes::E1138, "{d:?}");

    // Definition-time bound violations rejected even without any call.
    for (src, expected) in [
        (
            "fn bad<T: Copy>(x: T) -> Int { x }\nfn main() {}\n",
            codes::E1137,
        ),
        (
            "fn bad<T: Copy>(x: T) -> Int { return x; }\nfn main() {}\n",
            codes::E1137,
        ),
        (
            "fn bad<T: Copy>(x: T) -> Int { let y = x; y }\nfn main() {}\n",
            codes::E1137,
        ),
        (
            "record P { a: Int }\nfn bad<T: Copy>(x: T) -> Int { x.a }\nfn main() {}\n",
            codes::E1137,
        ),
        (
            "fn take_int(v: Int) -> Int { v }\nfn id<T: Copy>(x: T) -> T { take_int(x); x }\nfn main() {}\n",
            codes::E1137,
        ),
        (
            "fn outer<T: Copy>(x: T) -> T { inner(x, x) }\nfn inner<T: Copy>(y: Int, fallback: T) -> T { print(y); fallback }\nfn main() {}\n",
            codes::E1137,
        ),
    ] {
        let d = err_m2(src);
        assert_eq!(d.code, expected, "{src}: {d:?}");
    }

    // Positive control: generic-to-generic pass-through of matching T works.
    let pass = concat!(
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn pass<T: Copy>(x: T) -> T { id(x) }\n",
        "fn main() { print(pass(42)); }\n",
    );
    checked_m2(pass).expect("generic pass-through with matching T checks");
}

#[test]
fn m2_generic_inference_sees_rewritten_calls_in_match_and_nested_calls() {
    let clean = concat!(
        "fn wrap<T: Copy>(value: T) -> Option<T> { Option::Some(value) }\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn main() {\n",
        "    match wrap(1) {\n",
        "        Option::Some(v) => { print(id(v)); },\n",
        "        Option::None => { print(0); },\n",
        "    }\n",
        "    print(id(id(7)));\n",
        "}\n",
    );
    let program = checked_m2(clean).expect("match payload from generic wrap call infers");
    assert_eq!(
        program
            .functions
            .iter()
            .filter(|f| f.name.contains("__mono_"))
            .count(),
        2,
        "wrap<Int> and id<Int>: {:#?}",
        program
            .functions
            .iter()
            .map(|f| &f.name)
            .collect::<Vec<_>>()
    );
}

#[test]
fn short_circuit_operands_preserve_loop_break_and_continue_facts() {
    // Short-circuit `&&` and `||` with a loop exit in the LEFT operand:
    // when stop is true, `loop` can exit via `break`, so a value-returning
    // function falling out of the loop must report E1107.
    for op in ["&&", "||"] {
        let src = format!(
            "fn f(stop: Bool) -> Bool {{\n    loop {{\n        return (if stop {{ break; }} else {{ true }}) {op} true;\n    }}\n}}\nfn main() {{ print(f(true)); }}\n"
        );
        let d = checked_m2(&src)
            .expect_err("short-circuit left break must make loop exit fall through");
        assert_eq!(d.code, codes::E1107, "{op}: {d:?}");
    }

    // Right operand break/continue also remain tracked (existing behavior).
    for (op, rhs_exit) in [
        ("&&", "if true { break; } else { true }"),
        ("||", "if true { continue; } else { false }"),
    ] {
        let src = format!(
            "fn f() -> Bool {{\n    loop {{\n        return (false) {op} ({rhs_exit});\n    }}\n}}\nfn main() {{}}\n"
        );
        // `continue` on RHS: loop does not break, so body never falls through -> accepted!
        if rhs_exit.contains("continue") {
            checked_m2(&src).expect("continue-only loop never falls through");
        } else {
            let d = checked_m2(&src).expect_err("reachable break in RHS exits loop");
            assert_eq!(d.code, codes::E1107, "{src}: {d:?}");
        }
    }

    // Both operands carry exits: left continue and right break must combine.
    let both = concat!(
        "fn f(stop: Bool) -> Int {\n",
        "    loop {\n",
        "        let b = (if stop { continue; } else { true }) && (if stop { break; } else { true });\n",
        "    }\n",
        "}\n",
        "fn main() {}\n",
    );
    let d = checked_m2(both).expect_err("loop break on RHS must be recorded when LHS can continue");
    assert_eq!(d.code, codes::E1107, "{d:?}");
}

#[test]
fn generic_instances_are_not_callable_by_internal_names_from_source() {
    for src in [
        "fn id<T: Copy>(x: T) -> T { x }\nfn main() {\n    print(id(1));\n    print(id__mono_0(9));\n}\n",
        "fn id<T: Copy>(x: T) -> T { x }\nfn main() {\n    print(id__mono_0(9));\n}\n",
        "fn id<T: Copy>(x: T) -> T { x }\nfn main() {\n    print(id__mono_7(9));\n}\n",
    ] {
        let d = err_m2(src);
        assert_eq!(
            d.code,
            codes::E1002,
            "expected E1002 for internal name call: {src}: {d:?}"
        );
    }
    // Position points at the user-written callee token, independent of instances.
    let s1 = "fn id<T: Copy>(x: T) -> T { x }\nfn main() {\n    print(id(1));\n    print(id__mono_0(9));\n}\n";
    let s2 = "fn id<T: Copy>(x: T) -> T { x }\nfn main() {\n    print(1);\n    print(id__mono_0(9));\n}\n";
    assert_eq!(err_m2(s1).location, err_m2(s2).location);
}

#[test]
fn generic_calls_resolve_match_bindings_for_variants_options_and_results() {
    let clean = concat!(
        "variant V { A(Int), B }\n",
        "variant E { Bad(Int) }\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn get() -> Result<Int, E> { Result::Ok(5) }\n",
        "fn main() {\n",
        "    match V::A(7) {\n",
        "        V::A(x) => { print(id(x)); },\n",
        "        V::B => { print(0); },\n",
        "    }\n",
        "    match get() {\n",
        "        Result::Ok(value) => { print(id(value)); },\n",
        "        Result::Err(err) => { match err { E::Bad(n) => { print(id(n)); } } },\n",
        "    }\n",
        "}\n",
    );
    checked_m2(clean).expect("variant and Result payload bindings infer in generic calls");

    // Shadowing: an outer `x: Bool` must not leak its type into `V::A(x)`'s arm.
    let shadow = concat!(
        "variant V { A(Int), B }\n",
        "fn id<T: Copy>(x: T) -> T { x }\n",
        "fn main() {\n",
        "    let x = true;\n",
        "    match V::A(7) {\n",
        "        V::A(x) => { print(id(x)); },\n",
        "        V::B => { print(id(x)); },\n",
        "    }\n",
        "}\n",
    );
    // Prints 7 from the arm and true from V::B; sema must accept both.
    checked_m2(shadow).expect("arm binding shadows outer variable of another type");
}

#[test]
fn generic_definition_bound_checks_variants_and_return_type_divergence() {
    // V::N(x) with x: T into concrete Int payload fails E1137 even uncalled.
    let v1 = "variant V { N(Int) }\nfn wrap<T: Copy>(x: T) -> V { V::N(x) }\nfn main() { discard wrap(1); }\n";
    let d = err_m2(v1);
    assert_eq!(d.code, codes::E1137, "V::N(T) must fail E1137: {d:?}");

    // Returning concrete Int 0 from a T-returning template fails E1137 even with Int instantiation.
    let v2 = "fn zero<T: Copy>(x: T) -> T { 0 }\nfn main() { print(zero(1)); }\n";
    let d = err_m2(v2);
    assert_eq!(
        d.code,
        codes::E1137,
        "zero returning Int for T must fail E1137: {d:?}"
    );

    // Uncalled return-type divergence is also rejected.
    let v3 = "fn zero<T: Copy>(x: T) -> T { return 42; }\nfn main() {}\n";
    assert_eq!(err_m2(v3).code, codes::E1137);

    // Valid Option<T>::Some(x) construction with x: T is allowed.
    let ok = "fn wrap<T: Copy>(x: T) -> Option<T> { Option::Some(x) }\nfn main() {\n    match wrap(3) { Option::Some(v) => { print(v); }, Option::None => { print(0); } }\n}\n";
    checked_m2(ok).expect("Option::Some(T) is allowed under Copy bound");
}

#[test]
fn generic_local_blocks_and_none_first_inference_check_correctly() {
    // P2-6: nested block tail `{ x }` is a let initializer value, not the
    // enclosing function's tail/return position.
    let local_ok = concat!(
        "fn pick<T: Copy>(x: T) -> Int {\n",
        "    let y = { x };\n",
        "    let z = if true { { x } } else { x };\n",
        "    let w: T = y;\n",
        "    let n = w;\n",
        "    1\n",
        "}\n",
        "fn main() { print(pick(5)); }\n",
    );
    checked_m2(local_ok).expect("local block tails mentioning T are allowed in let initializers");

    // P2-7: Option::None first argument must not block inference from fallback.
    let p27 = concat!(
        "fn first_or<T: Copy>(value: Option<T>, fallback: T) -> T {\n",
        "    match value { Option::Some(v) => { v }, Option::None => { fallback } }\n",
        "}\n",
        "fn main() { print(first_or(Option::None, 42)); }\n",
    );
    checked_m2(p27).expect("T inferred from second argument when first is Option::None");

    // Without any T-supplying argument, Option::None alone still fails E1138.
    let none_only =
        "fn f<T: Copy>(v: Option<T>) -> Int { 0 }\nfn main() { print(f(Option::None)); }\n";
    assert_eq!(err_m2(none_only).code, codes::E1138);

    // P2-8: Result<Int, T> mentions T in the error type parameter.
    let v_err_ty = "variant E { Bad }\nfn example<T: Copy>(x: T) -> Result<Int, T> { Result::Err(x) }\nfn main() {}\n";
    assert_eq!(err_m2(v_err_ty).code, codes::E1137);
}

#[test]
fn shared_variant_layouts_do_not_cause_exponential_copy_traversal() {
    // 35 levels of variant sharing V_{i-1} in two cases: naive recursive
    // `is_copy_htype` visits 2^35 leaves. Memoization finishes instantly.
    let mut src = String::from("variant V0 { End }\n");
    for i in 1..=35 {
        src.push_str(&format!(
            "variant V{i} {{ A(V{}), B(V{}) }}\n",
            i - 1,
            i - 1
        ));
    }
    let mut construct = String::from("V0::End");
    for i in 1..=35 {
        construct = format!("V{i}::A({construct})");
    }
    src.push_str(&format!(
        "fn id<T: Copy>(x: T) -> T {{ x }}\nfn main() {{ discard id({construct}); }}\n"
    ));
    checked_m2(&src).expect("35-level shared Copy variant must check in linear time");
}

#[test]
fn symbolic_option_match_binding_and_branch_consistency_checked_in_templates() {
    // Symbolic Option<T> match arm binding must be typed T even when uncalled:
    // printing x is a Copy bound violation (E1137) regardless of instantiation.
    let opt_bad = concat!(
        "fn f<T: Copy>(o: Option<T>) -> Int {\n",
        "    match o { Option::Some(x) => { print(x); 1 }, Option::None => { 0 } }\n",
        "}\n",
        "fn main() {}\n",
    );
    assert_eq!(
        err_m2(opt_bad).code,
        codes::E1137,
        "symbolic Some(x) bind must be T"
    );

    // Positive control: returning x from the arm and binding a local of type T
    // works even when the template is instantiated with Bool.
    let opt_ok = concat!(
        "fn f<T: Copy>(o: Option<T>, d: T) -> T {\n",
        "    match o { Option::Some(x) => { let y: T = x; y }, Option::None => { d } }\n",
        "}\n",
        "fn main() { print(f(Option::Some(true), false)); }\n",
    );
    checked_m2(opt_ok).expect("valid Option<T> match binding and let of T passes");

    // Symbolic match binding passed into a concrete Int parameter fails E1137.
    let opt_concrete = concat!(
        "fn take(x: Int) -> Int { x }\n",
        "fn f<T: Copy>(o: Option<T>) -> Int {\n",
        "    match o { Option::Some(x) => { take(x) }, Option::None => { 0 } }\n",
        "}\n",
        "fn main() {}\n",
    );
    assert_eq!(err_m2(opt_concrete).code, codes::E1137);

    // Branch divergence: returning T from one branch and a concrete Int from
    // the other must fail E1137 even when T=Int and even when uncalled.
    for (src, label) in [
        (
            "fn f<T: Copy>(x: T, b: Bool) -> T { if b { x } else { 0 } }\nfn main() { print(f(1, true)); }\n",
            "if T else Int instantiated with Int",
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool) -> T { if b { x } else { 0 } }\nfn main() {}\n",
            "if T else Int uncalled",
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool) -> T { if b { 0 } else { x } }\nfn main() {}\n",
            "if Int else T uncalled",
        ),
        (
            "fn f<T: Copy>(x: T, o: Option<Int>) -> T { match o { Option::Some(n) => { x }, Option::None => { 0 } } }\nfn main() {}\n",
            "match arms T and Int uncalled",
        ),
    ] {
        let d = err_m2(src);
        assert_eq!(d.code, codes::E1137, "{label}: {d:?}");
    }

    // Branch agreement positive control: both branches mention T.
    let branch_ok = "fn f<T: Copy>(x: T, b: Bool) -> T { if b { x } else { x } }\nfn main() { print(f(3, false)); }\n";
    checked_m2(branch_ok).expect("both branches return T is valid");

    // Explicit let annotation `: T` initialized with a concrete value fails E1137.
    for src in [
        "fn f<T: Copy>(x: T) -> Int { let y: T = 0; let z: T = y; 1 }\nfn main() {}\n",
        "fn f<T: Copy>(x: T) -> Int { let y: T = 0; let z: T = y; 1 }\nfn main() { print(f(1)); }\n",
    ] {
        assert_eq!(
            err_m2(src).code,
            codes::E1137,
            "let y: T = 0 must fail E1137"
        );
    }
    // Note: binding a concrete non-T variable is still reported with bound_concrete_mismatch.

    // Structural joins: T vs Option<T> across branches or let annotations must
    // not be accepted merely because both mention T.
    for (src, label) in [
        (
            "fn f<T: Copy>(x: T, b: Bool) -> T { if b { x } else { Option::Some(x) } }\nfn main() {}\n",
            "if T else Option<T>",
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool) -> T { if b { Option::Some(x) } else { x } }\nfn main() {}\n",
            "if Option<T> else T",
        ),
        (
            "fn f<T: Copy>(x: T) -> Int { let y: T = Option::Some(x); let z = y; 1 }\nfn main() {}\n",
            "let y: T = Option::Some(x)",
        ),
        (
            "fn f<T: Copy>(x: T, b: Bool) -> Option<T> { if b { x } else { Option::Some(x) } }\nfn main() {}\n",
            "return Option<T> with T branch",
        ),
    ] {
        let d = err_m2(src);
        assert_eq!(d.code, codes::E1137, "{label}: {d:?}");
    }

    // Positive: identical Option<T> on both branches and Option<T> local annotation pass.
    let structural_ok = concat!(
        "fn f<T: Copy>(x: T, b: Bool) -> Option<T> { if b { Option::Some(x) } else { Option::Some(x) } }\n",
        "fn g<T: Copy>(x: T) -> Int { let y: Option<T> = Option::Some(x); let z = y; 1 }\n",
        "fn main() { discard f(1, true); }\n",
    );
    checked_m2(structural_ok).expect("identical Option<T> branches and annotations pass");
}

#[test]
fn generic_return_and_assign_require_matching_symbolic_shapes() {
    // T-returning template returning Option<T> fails even when T=Int and uncalled.
    for (src, label) in [
        (
            "fn f<T: Copy>(x: T) -> T { Option::Some(x) }\nfn main() { print(f(1)); }\n",
            "return tail T from Option<T> called",
        ),
        (
            "fn f<T: Copy>(x: T) -> T { Option::Some(x) }\nfn main() {}\n",
            "tail Option<T> for T uncalled",
        ),
        (
            "fn f<T: Copy>(x: T) -> T { return Option::Some(x); }\nfn main() {}\n",
            "explicit return Option<T> for T uncalled",
        ),
        (
            "fn f<T: Copy>(x: T) -> Option<T> { x }\nfn main() { discard f(1); }\n",
            "tail T for Option<T>",
        ),
    ] {
        let d = err_m2(src);
        assert_eq!(d.code, codes::E1137, "{label}: {d:?}");
    }

    // Assignment between T and Option<T> fails in both directions (called and uncalled).
    for (src, label) in [
        (
            "fn f<T: Copy>(x: T, o: Option<T>) -> T { let mut y: T = x; y = o; y }\nfn main() { discard f(1, Option::Some(2)); }\n",
            "assign Option<T> into T called",
        ),
        (
            "fn f<T: Copy>(x: T, o: Option<T>) -> T { let mut y: T = x; y = o; y }\nfn main() {}\n",
            "assign Option<T> into T uncalled",
        ),
        (
            "fn f<T: Copy>(o: Option<T>, x: T) -> Option<T> { let mut m: Option<T> = o; m = x; m }\nfn main() {}\n",
            "assign T into Option<T> uncalled",
        ),
    ] {
        let d = err_m2(src);
        assert_eq!(d.code, codes::E1137, "{label}: {d:?}");
    }

    // Positive controls: matching Option<T> shapes and explicit Option<T> annotations.
    let ok = concat!(
        "fn f<T: Copy>(x: T) -> Option<T> { Option::Some(x) }\n",
        "fn g<T: Copy>(o: Option<T>, x: T) -> Option<T> { let mut m: Option<T> = o; m = Option::Some(x); m }\n",
        "fn main() { discard f(1); discard g(Option::None, true); }\n",
    );
    checked_m2(ok).expect("matching Option<T> return and assignment pass");
}

#[test]
fn nested_generic_calls_unify_caller_t_symbolically_without_int_probes() {
    // inner expects Option<U> at position 0 and U at position 1; passing x: T and 0: Int
    // inside an uncalled outer<T> must NOT unify T with Int by accident.
    for (src, label) in [
        (
            "fn inner<U: Copy>(o: Option<U>, v: U) -> U { v }\nfn outer<T: Copy>(x: T) -> T { inner(Option::Some(x), 0) }\nfn main() {}\n",
            "inner(Option<T>, Int) uncalled",
        ),
        (
            "fn inner<U: Copy>(o: Option<U>, v: U) -> U { v }\nfn outer<T: Copy>(x: T) -> T { inner(Option::Some(x), 0) }\nfn main() { print(outer(1)); }\n",
            "inner(Option<T>, Int) called",
        ),
        (
            "fn inner<U: Copy>(a: U, b: U) -> U { a }\nfn outer<T: Copy>(x: T) -> T { inner(x, Option::Some(x)) }\nfn main() {}\n",
            "inner(T, Option<T>) uncalled",
        ),
        (
            "fn inner<U: Copy>(o: Option<U>) -> Int { 1 }\nfn outer<T: Copy>(x: T) -> Int { inner(x) }\nfn main() {}\n",
            "inner(Option<U>) given T uncalled",
        ),
    ] {
        let d = err_m2(src);
        assert!(
            matches!(d.code, codes::E1137 | codes::E1139),
            "{label}: expected E1137 or E1139, got {d:?}"
        );
    }

    // T flowing into matching nested positions infers the enclosing instance's T.
    let ok = concat!(
        "fn inner<U: Copy>(o: Option<U>, fallback: U) -> U {\n",
        "    match o { Option::Some(v) => { v }, Option::None => { fallback } }\n",
        "}\n",
        "fn outer<T: Copy>(x: T) -> T { inner(Option::Some(x), x) }\n",
        "fn main() { print(outer(41)); print(outer(true)); }\n",
    );
    let program = checked_m2(ok).expect("symbolic nested pass-through checks");
    assert_eq!(
        program
            .functions
            .iter()
            .filter(|f| f.name.starts_with("outer__mono_"))
            .count(),
        2,
        "outer<T> monomorphizes to Int and Bool without leaking inner<T>",
    );
}

#[test]
fn generic_calls_share_non_param_and_arity_checks_with_plain_calls() {
    // Non-generic parameter of a generic template: a concrete mismatch fails E1101 at
    // the argument expression, even when the call sits inside an uncalled template or
    // when the concrete type happens to be passed from main.
    let plain = "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T { if first { left } else { right } }\nfn main() { print(choose(1, 2, 3)); }\n";
    let from_template = "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T { if first { left } else { right } }\nfn outer<U: Copy>(u: U) -> U { choose(u, u, 1) }\nfn main() {}\n";
    let d_plain = err_m2(plain);
    let d_outer = err_m2(from_template);
    assert_eq!(d_plain.code, codes::E1101);
    assert_eq!(d_outer.code, codes::E1101, "{d_outer:?}");

    // Arity mismatch on a template call inside an uncalled template fails E1103 at callee.
    let arity = "fn id<T: Copy>(x: T) -> T { x }\nfn outer<U: Copy>(u: U) -> U { id(u, u) }\nfn main() {}\n";
    let da = err_m2(arity);
    assert_eq!(da.code, codes::E1103, "{da:?}");

    // Non-Bool condition in an uncalled template fails E1102, matching a plain function.
    let cond_plain = "fn f() -> Int { if 1 { 1 } else { 2 } }\nfn main() {}\n";
    let cond_gen = "fn f<T: Copy>(x: T) -> Int { if 1 { 1 } else { 2 } }\nfn main() {}\n";
    let while_gen = "fn f<T: Copy>(x: T) { while 1 {} }\nfn main() {}\n";
    assert_eq!(err_m2(cond_plain).code, codes::E1102);
    assert_eq!(err_m2(cond_gen).code, codes::E1102);
    assert_eq!(err_m2(while_gen).code, codes::E1102);

    // Undefined variable inside a branch of an uncalled template fails E1001.
    let undef =
        "fn f<T: Copy>(x: T) -> Int { if true { missing_local } else { 0 } }\nfn main() {}\n";
    assert_eq!(err_m2(undef).code, codes::E1001);
}

#[test]
fn uncalled_templates_reject_concrete_errors_matching_plain_functions() {
    let cases = [
        (
            "fn plain() -> Int { true }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { true }\nfn main() {}\n",
            codes::E1101,
        ),
        (
            "fn plain() -> Int { let y: Int = true; y }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { let y: Int = true; y }\nfn main() {}\n",
            codes::E1101,
        ),
        (
            "fn plain() -> Int { -true }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { -true }\nfn main() {}\n",
            codes::E1104,
        ),
        (
            "fn plain() -> Int { 1 + true }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { 1 + true }\nfn main() {}\n",
            codes::E1104,
        ),
        (
            "fn plain() -> Bool { 1 == true }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Bool { 1 == true }\nfn main() {}\n",
            codes::E1104,
        ),
        (
            "fn plain() { let s = \"bad\"; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let s = \"bad\"; }\nfn main() {}\n",
            codes::E1109,
        ),
        (
            "fn takes(v: Int) -> Int { v }\nfn plain() -> Int { takes(true) }\nfn main() {}\n",
            "fn takes(v: Int) -> Int { v }\nfn f<T: Copy>(x: T) -> Int { takes(true) }\nfn main() {}\n",
            codes::E1101,
        ),
        (
            "fn takes(v: Int) -> Int { v }\nfn plain() -> Int { takes(1, 2) }\nfn main() {}\n",
            "fn takes(v: Int) -> Int { v }\nfn f<T: Copy>(x: T) -> Int { takes(1, 2) }\nfn main() {}\n",
            codes::E1103,
        ),
        (
            "fn plain() -> Int { missing_fn(1) }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { missing_fn(1) }\nfn main() {}\n",
            codes::E1002,
        ),
        (
            "record P { a: Int }\nfn plain(p: P) -> Int { p.b }\nfn main() {}\n",
            "record P { a: Int }\nfn f<T: Copy>(x: T, p: P) -> Int { p.b }\nfn main() {}\n",
            codes::E1117,
        ),
        (
            "fn plain() -> Int { (1).a }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { (1).a }\nfn main() {}\n",
            codes::E1119,
        ),
        (
            "record P { a: Int, b: Int }\nfn plain() -> P { P(a: 1) }\nfn main() {}\n",
            "record P { a: Int, b: Int }\nfn f<T: Copy>(x: T) -> P { P(a: 1) }\nfn main() {}\n",
            codes::E1115,
        ),
        (
            "record P { a: Int }\nfn plain() -> P { P(a: true) }\nfn main() {}\n",
            "record P { a: Int }\nfn f<T: Copy>(x: T) -> P { P(a: true) }\nfn main() {}\n",
            codes::E1101,
        ),
    ];
    for (plain_src, gen_src, want_code) in cases {
        let d_plain = err_m2(plain_src);
        assert_eq!(
            d_plain.code, want_code,
            "plain control must produce {want_code} for {plain_src}: {d_plain:?}"
        );
        let d_gen = err_m2(gen_src);
        assert_eq!(
            d_gen.code, want_code,
            "uncalled template must produce {want_code} for {gen_src}: {d_gen:?}"
        );
    }
}

#[test]
fn uncalled_templates_still_accept_valid_symbolic_and_concrete_mixtures() {
    let valid = concat!(
        "record P { a: Int }\n",
        "fn add(a: Int, b: Int) -> Int { a + b }\n",
        "fn f<T: Copy>(x: T, p: P, b: Bool) -> Int {\n",
        "    let n: Int = p.a + 1;\n",
        "    print(\"ok\", n);\n",
        "    if b { add(n, 2) } else { 0 }\n",
        "}\n",
        "fn main() {}\n",
    );
    checked_m2(valid).expect("concrete checks inside uncalled template must not reject valid code");
}

#[test]
fn uncalled_templates_share_match_coverage_and_pattern_checks() {
    let cases = [
        (
            "fn plain(o: Option<Int>) -> Int { match o { Option::Some(v) => { v } } }\nfn main() {}\n",
            "fn f<T: Copy>(o: Option<T>) -> Int { match o { Option::Some(v) => { 1 } } }\nfn main() {}\n",
            codes::E1124,
        ),
        (
            "fn plain(n: Int) -> Int { match n { 0 => { 0 } } }\nfn main() {}\n",
            "fn f<T: Copy>(n: Int, x: T) -> Int { match n { 0 => { 0 } } }\nfn main() {}\n",
            codes::E1124,
        ),
        (
            "fn plain(b: Bool) -> Int { match b { true => { 1 }, true => { 0 } } }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Int { match b { true => { 1 }, true => { 0 } } }\nfn main() {}\n",
            codes::E1123,
        ),
        (
            "fn plain(b: Bool) -> Int { match b { _ => { 1 } } }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Int { match b { _ => { 1 } } }\nfn main() {}\n",
            codes::E1125,
        ),
        (
            "fn plain(o: Option<Int>) -> Int { match o { Option::Some => { 1 }, Option::None => { 0 } } }\nfn main() {}\n",
            "fn f<T: Copy>(o: Option<T>) -> Int { match o { Option::Some => { 1 }, Option::None => { 0 } } }\nfn main() {}\n",
            codes::E1127,
        ),
        (
            "fn plain(n: Int) -> Int { match n { _ => { 0 }, 1 => { 1 } } }\nfn main() {}\n",
            "fn f<T: Copy>(n: Int, x: T) -> Int { match n { _ => { 0 }, 1 => { 1 } } }\nfn main() {}\n",
            codes::E1126,
        ),
    ];
    for (plain_src, gen_src, want_code) in cases {
        let d_plain = err_m2(plain_src);
        assert_eq!(
            d_plain.code, want_code,
            "plain control must produce {want_code}: {d_plain:?}"
        );
        let d_gen = err_m2(gen_src);
        assert_eq!(
            d_gen.code, want_code,
            "uncalled template must produce {want_code} for {gen_src}: {d_gen:?}"
        );
    }

    // Positive controls: exhaustive Option<T>, Bool, Int and variant matches in uncalled templates.
    let ok = concat!(
        "variant V { A(Int), B }\n",
        "fn f<T: Copy>(o: Option<T>, d: T, b: Bool, n: Int, v: V) -> T {\n",
        "    let a1 = match b { true => { 1 }, false => { 0 } };\n",
        "    let b1 = match n { 0 => { 1 }, _ => { 2 } };\n",
        "    match v { V::A(n) => { print(n); }, V::B => {} }\n",
        "    match o { Option::Some(x) => { x }, Option::None => { d } }\n",
        "}\n",
        "fn main() {}\n",
    );
    checked_m2(ok).expect("exhaustive matches on non-T scrutinees in uncalled templates pass");
}

#[test]
fn uncalled_templates_share_statement_discard_and_loop_rules() {
    let cases = [
        (
            "fn plain() { break; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { break; }\nfn main() {}\n",
            codes::E1110,
        ),
        (
            "fn plain() { continue; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { continue; }\nfn main() {}\n",
            codes::E1110,
        ),
        (
            "fn plain() { if true { break; } }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { if true { break; } }\nfn main() {}\n",
            codes::E1110,
        ),
        (
            "fn plain() { discard print(1); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { discard print(1); }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn u() {} fn plain() { discard u(); }\nfn main() {}\n",
            "fn u() {} fn f<T: Copy>(x: T) { discard u(); }\nfn main() {}\n",
            codes::E1105,
        ),
        (
            "fn v() -> Int { 1 } fn plain() { v(); }\nfn main() {}\n",
            "fn v() -> Int { 1 } fn f<T: Copy>(x: T) { v(); }\nfn main() {}\n",
            codes::E1112,
        ),
    ];
    for (plain_src, gen_src, want_code) in cases {
        let d_plain = err_m2(plain_src);
        assert_eq!(
            d_plain.code, want_code,
            "plain control must produce {want_code}: {d_plain:?}"
        );
        let d_gen = err_m2(gen_src);
        assert_eq!(
            d_gen.code, want_code,
            "uncalled template must produce {want_code} for {gen_src}: {d_gen:?}"
        );
    }

    // Positive controls: loop break/continue inside loop (also inside nested blocks and value ifs),
    // explicit discard of non-unit calls, implicit discard of unit calls.
    let ok = concat!(
        "fn v() -> Int { 1 }\n",
        "fn u() {}\n",
        "fn f<T: Copy>(x: T) {\n",
        "    loop {\n",
        "        if true { continue; }\n",
        "        { break; }\n",
        "    }\n",
        "    while false { break; }\n",
        "    discard v();\n",
        "    u();\n",
        "}\n",
        "fn main() {}\n",
    );
    checked_m2(ok).expect("legal loop and discard statements in uncalled templates pass");
}

#[test]
fn uncalled_templates_distinguish_statement_and_value_if_rules() {
    let cases = [
        (
            "fn plain(b: Bool) -> Int { let x = if b { 1 }; x }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Int { let y = if b { 1 }; 2 }\nfn main() {}\n",
            codes::E1113,
        ),
        (
            "fn plain(b: Bool) -> Int { if b { return 1; } }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Int { if b { return 1; } }\nfn main() {}\n",
            codes::E1113,
        ),
        (
            "fn plain(b: Bool) -> Int { if b { return 1; } }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> T { if b { x } }\nfn main() {}\n",
            codes::E1113,
        ),
        (
            "fn plain(b: Bool) -> Int { if b { 1 } else { true } }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Int { if b { 1 } else { true } }\nfn main() {}\n",
            codes::E1114,
        ),
        (
            "fn plain(b: Bool) -> Int { if b { return 1; } else { true } }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Int { if b { return 1; } else { true } }\nfn main() {}\n",
            codes::E1114,
        ),
        (
            "fn plain() { if true { 1 } }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { if true { 1 } }\nfn main() {}\n",
            codes::E1112,
        ),
        (
            "fn plain(b: Bool) -> Int { let x: Int = if b { 1 } else { true }; x }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Int { let y: Int = if b { 1 } else { true }; 2 }\nfn main() {}\n",
            codes::E1114,
        ),
        (
            "fn plain(b: Bool) -> Int { let x = if b { 1 } else { true }; x }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Int { let y = if b { 1 } else { true }; 2 }\nfn main() {}\n",
            codes::E1114,
        ),
        (
            "fn plain(b: Bool) -> Int { return if b { 1 }; }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Int { return if b { 1 }; }\nfn main() {}\n",
            codes::E1113,
        ),
        (
            "fn plain() { if true { 1 } print(1); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { if true { 1 } print(1); }\nfn main() {}\n",
            codes::E1112,
        ),
        (
            "variant V { A(Int), B }\nfn plain(v: V) -> Int { match v { V::A(n) => { n }, V::B => { true }, } }\nfn main() {}\n",
            "variant V { A(Int), B }\nfn f<T: Copy>(v: V, x: T) -> Int { match v { V::A(n) => { n }, V::B => { true }, } }\nfn main() {}\n",
            codes::E1129,
        ),
        (
            "variant V { A(Int), B }\nfn plain(v: V) { match v { V::A(n) => { n }, V::B => { true }, } }\nfn main() {}\n",
            "variant V { A(Int), B }\nfn f<T: Copy>(v: V, x: T) { match v { V::A(n) => { n }, V::B => { true }, } }\nfn main() {}\n",
            codes::E1112,
        ),
    ];
    for (plain_src, gen_src, want_code) in cases {
        let d_plain = err_m2(plain_src);
        assert_eq!(
            d_plain.code, want_code,
            "plain control must produce {want_code}: {d_plain:?}"
        );
        let d_gen = err_m2(gen_src);
        assert_eq!(
            d_gen.code, want_code,
            "uncalled template must produce {want_code} for {gen_src}: {d_gen:?}"
        );
    }

    // Positive controls: statement `if` without `else` with unit branches is allowed even when uncalled;
    // diverging branch with break/continue does not join a value type.
    let ok = concat!(
        "fn u() {}\n",
        "variant V { A(Int), B }\n",
        "fn f<T: Copy>(b: Bool, x: T) -> T {\n",
        "    let v = V::A(4);\n",
        "    if b { print(1); }\n",
        "    if b { u(); } else { print(2); }\n",
        "    { print(3); }\n",
        "    let z: Int = { if b { 1 } else { 2 } };\n",
        "    let m = match v { V::A(n) => { n }, V::B => { 0 }, };\n",
        "    print(z + m);\n",
        "    let y = if b { x } else { return x; };\n",
        "    y\n",
        "}\n",
        "fn main() { print(f(true, 9)); }\n",
    );
    checked_m2(ok).expect("statement if without else and diverging branch in value if pass");
}

#[test]
fn uncalled_templates_share_return_let_and_propagation_rules() {
    let prelude = concat!(
        "variant ParseError { InvalidDigit, OutOfRange }\n",
        "variant OtherErr { Oops }\n",
        "fn u() {}\n",
        "fn parse(b: Bool) -> Result<Int, ParseError> {\n",
        "    if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) }\n",
        "}\n",
        "fn parse_other(b: Bool) -> Result<Int, OtherErr> {\n",
        "    if b { Result::Ok(1) } else { Result::Err(OtherErr::Oops) }\n",
        "}\n",
    );
    let cases = [
        (
            "fn plain() -> Int { return; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { return; }\nfn main() {}\n",
            codes::E1107,
        ),
        (
            "fn plain() -> Int { return; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> T { return; }\nfn main() {}\n",
            codes::E1107,
        ),
        (
            "fn plain() -> Int { let a = 1; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { let a = 1; }\nfn main() {}\n",
            codes::E1107,
        ),
        (
            "fn plain() -> Int { return u(); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { return u(); }\nfn main() {}\n",
            codes::E1105,
        ),
        (
            "fn plain() { return u(); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { return u(); }\nfn main() {}\n",
            codes::E1105,
        ),
        (
            "fn plain() -> Int { return print(1); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { return print(1); }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() { let y = u(); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let y = u(); }\nfn main() {}\n",
            codes::E1105,
        ),
        (
            "fn plain() { let y = print(1); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let y = print(1); }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() -> Int { 1? }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { 1? }\nfn main() {}\n",
            codes::E1132,
        ),
        (
            "fn plain() -> Int { parse(true)? }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { parse(true)? }\nfn main() {}\n",
            codes::E1133,
        ),
        (
            "fn plain() -> Result<Int, OtherErr> { parse(true)? }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Result<Int, OtherErr> { parse(true)? }\nfn main() {}\n",
            codes::E1134,
        ),
        (
            "fn plain() { parse(true)?; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { parse(true)?; }\nfn main() {}\n",
            codes::E1133,
        ),
    ];
    for (plain_src, gen_src, want_code) in cases {
        let plain_full = format!("{prelude}{plain_src}");
        let gen_full = format!("{prelude}{gen_src}");
        let d_plain = err_m2(&plain_full);
        assert_eq!(
            d_plain.code, want_code,
            "plain control must produce {want_code} for {plain_src}: {d_plain:?}"
        );
        let d_gen = err_m2(&gen_full);
        assert_eq!(
            d_gen.code, want_code,
            "uncalled template must produce {want_code} for {gen_src}: {d_gen:?}"
        );
        assert!(
            d_gen.reason.ends_with('.') && d_gen.help.ends_with('.'),
            "{d_gen:?}"
        );
    }

    // Positive controls: unit functions with bare return and unit tail calls,
    // non-unit functions with diverging tail and matching Result error domains.
    let ok = concat!(
        "variant ParseError { InvalidDigit }\n",
        "fn u() {}\n",
        "fn parse(b: Bool) -> Result<Int, ParseError> {\n",
        "    if b { Result::Ok(1) } else { Result::Err(ParseError::InvalidDigit) }\n",
        "}\n",
        "fn f_unit<T: Copy>(x: T) {\n",
        "    if true { return; }\n",
        "    u()\n",
        "}\n",
        "fn f_t<T: Copy>(x: T) -> T {\n",
        "    if true { return x; } else { return x; }\n",
        "}\n",
        "fn f_q<T: Copy>(x: T, b: Bool) -> Result<Int, ParseError> {\n",
        "    let n = parse(b)?;\n",
        "    Result::Ok(n)\n",
        "}\n",
        "fn main() {\n",
        "    f_unit(1);\n",
        "    print(f_t(2));\n",
        "    match f_q(3, true) { Result::Ok(v) => { print(v); }, Result::Err(err_val) => { print(0); } }\n",
        "}\n",
    );
    ok_m2(ok);
}

#[test]
fn uncalled_templates_share_print_value_and_question_operand_rules() {
    let prelude = concat!(
        "variant ParseError { InvalidDigit, OutOfRange }\n",
        "fn u() {}\n",
        "fn parse(b: Bool) -> Result<Int, ParseError> {\n",
        "    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }\n",
        "}\n",
    );
    let cases = [
        (
            "fn plain() -> Int { print(1) }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { print(1) }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() -> Int { (print(1)) }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { (print(1)) }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() { let a: Int = print(1); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let a: Int = print(1); }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() { let a: Int = (print(1)); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let a: Int = (print(1)); }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() { let a = print(1); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let a = print(1); }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() { if print(1) {} }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { if print(1) {} }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() -> Int { 1 + print(2) }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { 1 + print(2) }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() { print(print(1)); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { print(print(1)); }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain(b: Bool) -> Result<Int, ParseError> { u()? }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Result<Int, ParseError> { u()? }\nfn main() {}\n",
            codes::E1132,
        ),
        (
            "fn plain(b: Bool) -> Result<Int, ParseError> { (u())? }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Result<Int, ParseError> { (u())? }\nfn main() {}\n",
            codes::E1132,
        ),
        (
            "fn plain(b: Bool) -> Result<Int, ParseError> { Option::None? }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Result<Int, ParseError> { Option::None? }\nfn main() {}\n",
            codes::E1021,
        ),
        (
            "fn plain(b: Bool) -> Result<Int, ParseError> { Option::Some(1)? }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Result<Int, ParseError> { Option::Some(1)? }\nfn main() {}\n",
            codes::E1132,
        ),
        (
            "fn plain(b: Bool) -> Result<Int, ParseError> { print(1)? }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Result<Int, ParseError> { print(1)? }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain(b: Bool) -> Result<Int, ParseError> { (print(1))? }\nfn main() {}\n",
            "fn f<T: Copy>(b: Bool, x: T) -> Result<Int, ParseError> { (print(1))? }\nfn main() {}\n",
            codes::E1111,
        ),
        (
            "fn plain() -> Int { 1? }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) -> Int { 1? }\nfn main() {}\n",
            codes::E1132,
        ),
    ];
    for (plain_src, gen_src, want_code) in cases {
        let plain_full = format!("{prelude}{plain_src}");
        let gen_full = format!("{prelude}{gen_src}");
        let d_plain = err_m2(&plain_full);
        assert_eq!(
            d_plain.code, want_code,
            "plain control must produce {want_code} for {plain_src}: {d_plain:?}"
        );
        let d_gen = err_m2(&gen_full);
        assert_eq!(
            d_gen.code, want_code,
            "uncalled template must produce {want_code} for {gen_src}: {d_gen:?}"
        );
        assert!(
            d_gen.reason.ends_with('.') && d_gen.help.ends_with('.'),
            "{d_gen:?}"
        );
    }

    // Positive controls: print in statement/discarded/unit-tail positions and
    // concrete Result propagation inside templates (called and uncalled).
    let ok = concat!(
        "variant ParseError { InvalidDigit }\n",
        "fn parse(b: Bool) -> Result<Int, ParseError> {\n",
        "    if b { Result::Ok(4) } else { Result::Err(ParseError::InvalidDigit) }\n",
        "}\n",
        "fn f_tail<T: Copy>(x: T) { if true { print(1); } { print(2); } }\n",
        "fn f_prop<T: Copy>(x: T, b: Bool) -> Result<Int, ParseError> {\n",
        "    let n = (parse(b))? + parse(!b)?;\n",
        "    if n > 0 && b { return Result::Ok(n); }\n",
        "    { print(3); }\n",
        "    Result::Ok(n)\n",
        "}\n",
        "fn main() {\n",
        "    f_tail(0);\n",
        "    match f_prop(1, true) { Result::Ok(v) => { print(v); }, Result::Err(err_val) => { print(0); } }\n",
        "}\n",
    );
    checked_m2(ok).expect("print in discarded/unit positions and concrete ? pass");
}

#[test]
fn uncalled_templates_share_binding_and_case_rules() {
    let prelude = concat!(
        "variant Color { Red, Green(Int), Blue }\n",
        "record Point { x: Int }\n",
    );
    let cases = [
        (
            "fn plain(x: Int) { x = 2; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { x = x; }\nfn main() {}\n",
            codes::E1106,
        ),
        (
            "fn plain(x: Int) { x = 2; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { x = 2; }\nfn main() {}\n",
            codes::E1106,
        ),
        (
            "fn plain() { let y = 1; y = 2; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let y = 1; y = 2; }\nfn main() {}\n",
            codes::E1106,
        ),
        (
            "fn plain() { let y = 1; let y = 2; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let y = 1; let y = 2; }\nfn main() {}\n",
            codes::E1009,
        ),
        (
            "fn plain(b: Bool) { if true { let b = 1; } }\nfn main() {}\n",
            "fn f<T: Copy>(x: T, b: Bool) { if b { let b = 1; } }\nfn main() {}\n",
            codes::E1009,
        ),
        (
            "fn plain() { Point = 2; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { Point = 2; }\nfn main() {}\n",
            codes::E1121,
        ),
        (
            "fn plain() { Color = 2; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { Color = 2; }\nfn main() {}\n",
            codes::E1018,
        ),
        (
            "fn helper() {}\nfn plain() { helper = 2; }\nfn main() {}\n",
            "fn helper() {}\nfn f<T: Copy>(x: T) { helper = 2; }\nfn main() {}\n",
            codes::E1008,
        ),
        (
            "fn plain() { let c = Color::Purple; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let c = Color::Purple; }\nfn main() {}\n",
            codes::E1019,
        ),
        (
            "fn plain() { let c = Color::Red(); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let c = Color::Red(); }\nfn main() {}\n",
            codes::E1017,
        ),
        (
            "fn plain() { let c = Color::Red(1); }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let c = Color::Red(1); }\nfn main() {}\n",
            codes::E1017,
        ),
        (
            "fn plain() { let c = Color::Green; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let c = Color::Green; }\nfn main() {}\n",
            codes::E1017,
        ),
        (
            "fn plain() { let c = Point::Red; }\nfn main() {}\n",
            "fn f<T: Copy>(x: T) { let c = Point::Red; }\nfn main() {}\n",
            codes::E1128,
        ),
    ];
    for (plain_src, gen_src, want_code) in cases {
        let plain_full = format!("{prelude}{plain_src}");
        let gen_full = format!("{prelude}{gen_src}");
        let d_plain = err_m2(&plain_full);
        assert_eq!(
            d_plain.code, want_code,
            "plain control must produce {want_code} for {plain_src}: {d_plain:?}"
        );
        let d_gen = err_m2(&gen_full);
        assert_eq!(
            d_gen.code, want_code,
            "uncalled template must produce {want_code} for {gen_src}: {d_gen:?}"
        );
    }

    // Positive controls: mut locals reassigned, inner block local shadowing an
    // outer local (allowed in M2), valid case constructors and payload patterns.
    let ok = concat!(
        "variant Color { Red, Green(Int), Blue }\n",
        "fn f<T: Copy>(x: T) -> T {\n",
        "    let mut n = 0;\n",
        "    n = 1;\n",
        "    { let n = 2; print(n); }\n",
        "    let c = Color::Green(3);\n",
        "    match c { Color::Red => { print(1); }, Color::Green(v) => { print(v); }, Color::Blue => { print(0); } }\n",
        "    x\n",
        "}\n",
        "fn main() { print(f(true)); }\n",
    );
    ok_m2(ok);
}

#[test]
fn hir_calls_use_function_id_boundary_not_name_strings() {
    let program = checked_m2(
        "fn add(a: Int, b: Int) -> Int { a + b }\nfn main() { print(add(2, 3)); print(add(4, 5)); }\n",
    )
    .expect("program checks");
    let main = program.functions.iter().find(|f| f.name == "main").unwrap();
    let mut ids = Vec::new();
    for stmt in &main.body.statements {
        if let hir::Stmt::Expr(expr) = stmt
            && let hir::ExprKind::Print { args } = &expr.kind
            && let Some(hir::PrintArg::Expr(arg)) = args.first()
            && let hir::ExprKind::Call { function, .. } = &arg.kind
        {
            let id: hir::FunctionId = *function;
            assert_eq!(&program.functions[id.index()].name, "add");
            ids.push(id);
        }
    }
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
}

#[test]
fn type_id_identity_matches_layout_equality_across_compilations() {
    use std::collections::HashSet;
    let src = "record P { x: Int }\nvariant V { A(Int), B }\nfn f(p: P, v: V, o: Option<P>) -> Int { p.x }\nfn main() {}\n";
    let first = ok_m2(src);
    let second = ok_m2(src);
    let mut set = HashSet::new();
    for ty in first.functions[0].param_types.iter() {
        set.insert(hir::TypeId::of(*ty));
    }
    assert_eq!(set.len(), 3, "P, V and Option<P> have distinct TypeIds");
    for ty in second.functions[0].param_types.iter() {
        assert!(
            set.contains(&hir::TypeId::of(*ty)),
            "interned layouts share TypeId identity across compilations"
        );
    }
    assert_eq!(hir::TypeId::of(HType::Int), hir::TypeId::of(HType::Int));
    assert_ne!(hir::TypeId::of(HType::Int), hir::TypeId::of(HType::Bool));
}

#[test]
fn operand_rules_express_exact_and_same_comparable_without_unit_sentinel() {
    use hir::OperandRule;
    for op in [
        crate::ast::BinOp::Add,
        crate::ast::BinOp::Sub,
        crate::ast::BinOp::Mul,
        crate::ast::BinOp::Div,
        crate::ast::BinOp::Rem,
        crate::ast::BinOp::Lt,
        crate::ast::BinOp::Le,
        crate::ast::BinOp::Gt,
        crate::ast::BinOp::Ge,
    ] {
        assert_eq!(
            HType::binary_operand_rule(op),
            OperandRule::Exact(HType::Int),
            "{op:?}"
        );
    }
    for op in [crate::ast::BinOp::And, crate::ast::BinOp::Or] {
        assert_eq!(
            HType::binary_operand_rule(op),
            OperandRule::Exact(HType::Bool),
            "{op:?}"
        );
    }
    for op in [crate::ast::BinOp::Eq, crate::ast::BinOp::Ne] {
        assert_eq!(HType::binary_operand_rule(op), OperandRule::SameComparable);
        assert_eq!(HType::binary_operand_rule(op).exact_type(), None);
    }
    assert_eq!(HType::unary_operand(crate::ast::UnOp::Neg), HType::Int);
    assert_eq!(HType::unary_operand(crate::ast::UnOp::Not), HType::Bool);
}

#[test]
fn matrix_concrete_expr_positions_match_plain_and_template_precheck() {
    let prelude = r#"record Point { x: Int, y: Int }
record Wrap { inner: Point, ok: Bool }
variant Color { Red, Green(Int) }
variant ParseError { InvalidDigit, OutOfRange }
fn u() {}
fn one() -> Int { 1 }
fn take_int(x: Int) -> Int { x }
fn take_bool(b: Bool) -> Bool { b }
fn take_pt(p: Point) -> Int { p.x }
fn take_wrap(w: Wrap) -> Bool { w.ok }
fn parse_res(b: Bool) -> Result<Int, ParseError> {
    if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) }
}
"#;
    let exprs = [
        "1",
        "true",
        "p.x",
        "p.bad",
        "print(2)",
        "(print(2))",
        "u()",
        "(u())",
        "one()",
        "take_int(1)",
        "parse_res(true)",
        "Option::Some(1)",
        "Option::None",
        "Option::Some",
        "Option::Some()",
        "Option::Bad(1)",
        "Option::Some(Option::None)",
        "Option::Some(print(1))",
        "Option::None()",
        "Result::Ok(1)",
        "Result::Err(ParseError::InvalidDigit)",
        "Result::Bad(1)",
        "Result::Ok(true)",
        "Color::Green(1)",
        "Color::Green(true)",
        "Color::Red",
        "Color::Red(1)",
        "Point(x: 1, y: 2)",
        "Point(x: true, y: 2)",
        "Point(y: 2, x: 1)",
        "Point(x: 1)",
        "Wrap(inner: Point(x: 1, y: 2), ok: true)",
        "Wrap(inner: 1, ok: true)",
        "p.x + 1",
        "p.x + true",
        "1 + true",
        "true == 1",
        "true && 1",
        "1 && true",
        "-true",
        "!1",
        "1 < true",
        "1? ",
        "u()?",
        "Option::None?",
        "Option::Some(1)?",
        "parse_res(flag)?",
        "parse_res(flag)??",
        "if flag { 1 }",
        "if flag { 1 } else { true }",
        "if flag { 1 } else { 2 }",
        "if flag { parse_res(true) } else { parse_res(false) }",
        "if flag { if n > 0 { 1 } else { 2 } } else { 3 }",
        "if flag { print(1) } else { 2 }",
        "if flag { 1 } else { print(1) }",
        "match n { 0 => { 1 }, _ => { 2 } }",
        "match n { 0 => { true }, _ => { 2 } }",
        "match n { 0 => { 1 } }",
        "match true { true => { 1 }, false => { 2 } }",
        "match p { _ => { 1 } }",
        "match parse_res(flag) { Result::Ok(v) => { v }, Result::Err(e) => { 0 } }",
        "{ 1 }",
        "{ true }",
        "{ print(1) }",
        "{ print(1); }",
        "{ let z = 1; z }",
        "{ return 3; }",
        "(1)",
        "if 1 > 0 { 1 } else { 2 } == 3",
    ];
    let positions = [
        ("let_unannot", "Int", "let v = ({E}); 1"),
        ("let_annot_int", "Int", "let v: Int = ({E}); 1"),
        ("let_annot_bool", "Int", "let v: Bool = ({E}); 1"),
        ("let_annot_point", "Int", "let v: Point = ({E}); 1"),
        ("let_annot_optint", "Int", "let v: Option<Int> = ({E}); 1"),
        ("assign_int", "Int", "let mut v = 0; v = ({E}); 1"),
        ("assign_bool", "Int", "let mut v = false; v = ({E}); 1"),
        ("return_stmt", "Int", "return {E}; 1"),
        ("return_bool", "Bool", "return {E}; true"),
        ("expr_stmt", "Int", "({E}); 1"),
        ("expr_stmt_bare", "Int", "{E}; 1"),
        ("explicit_discard", "Int", "discard {E}; 1"),
        ("discard_block_tail", "Int", "{ {E} } 1"),
        ("fn_tail_int", "Int", "{E}"),
        ("fn_tail_bool", "Bool", "{E}"),
        ("fn_tail_unit", "", "{E}"),
        ("if_cond", "Int", "if {E} { print(1); } 1"),
        ("while_cond", "Int", "while {E} { break; } 1"),
        (
            "match_scrut_int",
            "Int",
            "match {E} { 0 => { print(1); }, _ => { print(2); } } 1",
        ),
        (
            "match_scrut_bool",
            "Int",
            "match {E} { true => { print(1); }, false => { print(2); } } 1",
        ),
        ("val_block_unannot", "Int", "let v = { {E} }; 1"),
        ("val_block_annot_int", "Int", "let v: Int = { {E} }; 1"),
        ("val_block_discard", "Int", "if flag { 1 } else { {E} }"),
        ("val_if_tail_int", "Int", "if flag { {E} } else { 1 }"),
        ("val_if_let", "Int", "let v = if flag { {E} } else { 1 }; 1"),
        ("stmt_if_branch_tail", "Int", "if flag { {E} } 1"),
        ("stmt_if_else_tail", "Int", "if flag { 1 } else { {E} } 1"),
        ("loop_body_stmt", "Int", "loop { {E} break; } 1"),
        ("while_body_tail", "Int", "while flag { {E} } 1"),
        ("binary_lhs", "Int", "let v = ({E}) + 1; 1"),
        ("binary_rhs", "Int", "let v = 1 + ({E}); 1"),
        ("and_lhs", "Int", "let v = ({E}) && true; 1"),
        ("eq_lhs", "Int", "let v = ({E}) == 1; 1"),
        ("neg_operand", "Int", "let v = -({E}); 1"),
        ("not_operand", "Int", "let v = !({E}); 1"),
        ("some_payload", "Int", "let v = Option::Some({E}); 1"),
        (
            "some_payload_optint",
            "Int",
            "let v: Option<Int> = Option::Some({E}); 1",
        ),
        ("point_x_init", "Int", "let v = Point(x: {E}, y: 0); 1"),
        (
            "point_inner_init",
            "Int",
            "let v = Wrap(inner: {E}, ok: true); 1",
        ),
        ("call_int_arg", "Int", "let v = take_int({E}); 1"),
        ("call_bool_arg", "Int", "let v = take_bool({E}); 1"),
        ("print_arg_2nd", "Int", r#"print("a", {E}); 1"#),
        ("question_operand_int", "Int", "let q = ({E})?; q"),
        ("result_ret_tail", "Result<Int, ParseError>", "{E}"),
        (
            "result_ret_stmt",
            "Result<Int, ParseError>",
            "return {E}; Result::Ok(1)",
        ),
        (
            "question_operand_in_result",
            "Result<Int, ParseError>",
            "let q = ({E})?; Result::Ok(q)",
        ),
    ];
    let mut mismatches: Vec<String> = Vec::new();
    let mut total = 0usize;
    for (pos_name, ret_ty, body_tpl) in positions {
        for e in exprs {
            let body = body_tpl.replace("{E}", e.trim());
            let plain_src = format!(
                "{prelude}fn plain(flag: Bool, n: Int, p: Point) -> {ret_ty} {{ {body} }}
fn main() {{}}
"
            );
            let gen_src = format!(
                "{prelude}fn gen<T: Copy>(t: T, flag: Bool, n: Int, p: Point) -> {ret_ty} {{ {body} }}
fn main() {{}}
"
            );
            total += 1;
            let dp = checked_m2(&plain_src).err();
            let dg = checked_m2(&gen_src).err();
            let code_p = dp.as_ref().map(|d| d.code);
            let code_g = dg.as_ref().map(|d| d.code);
            if code_p != code_g {
                if mismatches.len() < 5000 {
                    mismatches.push(format!(
                        "CODE {pos_name} | E = {e:?} => plain={code_p:?} ({:?}) gen={code_g:?} ({:?})",
                        dp.as_ref().map(|d| &d.message),
                        dg.as_ref().map(|d| &d.message),
                    ));
                }
                continue;
            }
            if let (Some(x), Some(y)) = (&dp, &dg) {
                if (x.message != y.message || x.reason != y.reason || x.help != y.help)
                    && mismatches.len() < 5000
                {
                    mismatches.push(format!(
                        "TEXT {pos_name} | E = {e:?} ({code_p:?}):\n  msg P: {} | G: {}\n  help P: {}\n  help G: {}",
                        x.message, y.message, x.help, y.help
                    ));
                }
                let ra = repair_slices(&plain_src, x);
                let rb = repair_slices(&gen_src, y);
                if ra != rb && mismatches.len() < 5000 {
                    mismatches.push(format!(
                        "REPAIR {pos_name} | E = {e:?}: plain={ra:?} gen={rb:?}"
                    ));
                }
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "MATRIX mismatches {} of {}:\n{}",
        mismatches.len(),
        total,
        mismatches.join("\n")
    );
}

fn repair_slices(source: &str, d: &Diagnostic) -> Vec<(String, String)> {
    d.repairs()
        .iter()
        .map(|r| match r {
            crate::diag::RepairAction::Replace { start, end, text } => {
                (source[*start..*end].to_string(), text.clone())
            }
            crate::diag::RepairAction::Append { text } => (String::new(), text.clone()),
        })
        .collect()
}

#[test]
fn call_result_step_names_actual_needed_and_found_types_for_non_scalar_types() {
    // Inner `E1001` inside a call argument triggers `append_help` -> `call_result_step`.
    // Returning a `Bool` function result into an `Int` parameter:
    let d = err_m2(
        "fn b(x: Int) -> Bool { x == 0 }\nfn take(v: Int) {}\nfn main() { take(b(missing)); }\n",
    );
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("use an `Int` expression instead of the call, because the call returns a value of type `Bool`"),
        "{}",
        d.help
    );

    // A record-returning call placed inside an `Int` parameter position must not say the call returns `Bool`.
    let d = err_m2(
        "record P { x: Int }\nfn make(x: Int) -> P { P(x: x) }\nfn take(v: Int) {}\nfn main() { take(make(missing)); }\n",
    );
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("because the call returns a value of type `P`"),
        "{}",
        d.help
    );
    assert!(!d.help.contains("returns a `Bool`"), "{}", d.help);

    // A `Bool`-returning call placed inside a record-typed parameter position: help names the record type, not `Int`.
    let d = err_m2(
        "record P { x: Int }\nfn flag(x: Int) -> Bool { true }\nfn take_p(p: P) {}\nfn main() { take_p(flag(missing)); }\n",
    );
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help.contains("use a `P` expression instead of the call"),
        "{}",
        d.help
    );
    assert!(
        d.help.contains("returns a value of type `Bool`"),
        "{}",
        d.help
    );
    assert!(
        !d.help
            .contains("use an `Int` expression instead of the call"),
        "{}",
        d.help
    );

    // An `Int`-returning call inside a `Bool` parameter position: `needed` is `Bool` and `result` is `Int`,
    // comparing its result (`== 0`) is a valid `Bool` edit.
    let d = err_m2(
        "fn count(x: Int) -> Int { x }\nfn take_b(v: Bool) {}\nfn main() { take_b(count(missing)); }\n",
    );
    assert_eq!(d.code, codes::E1001);
    assert!(
        d.help
            .contains("compare its result because the position needs a `Bool`"),
        "{}",
        d.help
    );
}

#[test]
fn non_scalar_expected_positions_name_real_type_in_unary_and_binary_help() {
    let prelude = "record Point { x: Int, y: Int }\nrecord Apple { a: Int }\nvariant Color { Red, Rgb(Int) }\n";
    let cases = [
        (
            "fn main() { let p: Point = {{OP}}; }",
            "-true",
            "`-` produces an `Int`, but a `Point` value is required here, so write a `Point` expression instead.",
        ),
        (
            "fn main() { let p: Point = {{OP}}; }",
            "!1",
            "`!` produces a `Bool`, but a `Point` value is required here, so write a `Point` expression instead.",
        ),
        (
            "fn main() { let a: Apple = {{OP}}; }",
            "-true",
            "`-` produces an `Int`, but an `Apple` value is required here, so write an `Apple` expression instead.",
        ),
        (
            "fn f() -> Point { {{OP}} }\nfn main() {}",
            "-true",
            "`-` produces an `Int`, but a `Point` value is required here, so write a `Point` expression instead.",
        ),
        (
            "fn f() -> Point { return {{OP}}; }\nfn main() {}",
            "!1",
            "`!` produces a `Bool`, but a `Point` value is required here, so write a `Point` expression instead.",
        ),
        (
            "fn main() { let p: Point = {{OP}}; }",
            "1 && 2",
            "`&&` produces a `Bool`, but a `Point` value is required here, so write a `Point` expression instead.",
        ),
        (
            "fn main() { let p: Point = {{OP}}; }",
            "1 < true",
            "`<` produces a `Bool`, but a `Point` value is required here, so write a `Point` expression instead.",
        ),
        (
            "fn main() { let p: Point = {{OP}}; }",
            "1 + true",
            "`+` produces an `Int`, but a `Point` value is required here, so write a `Point` expression instead.",
        ),
        (
            "fn f() -> Point { {{OP}} }\nfn main() {}",
            "true < false",
            "`<` produces a `Bool`, but a `Point` value is required here, so write a `Point` expression instead.",
        ),
        (
            "fn main() { let c: Color = {{OP}}; }",
            "!1",
            "`!` produces a `Bool`, but a `Color` value is required here, so write a `Color` expression instead.",
        ),
    ];
    for (template, bad, expected_help) in cases {
        let source = format!("{prelude}{}", template.replace("{{OP}}", bad));
        let d = err_m2(&source);
        assert_eq!(d.code, codes::E1104, "{source} => {}", d.help);
        assert_eq!(d.help, expected_help, "{source}");
        assert!(d.repairs().is_empty(), "prose-only help: {:?}", d.repairs());

        // Replacing the operator expression with a sample of the named type
        // makes the surrounding program check cleanly (REQ-072).
        let sample = if source.contains(": Apple") {
            "Apple(a: 0)"
        } else if source.contains(": Color") {
            "Color::Red"
        } else {
            "Point(x: 0, y: 0)"
        };
        let repaired = format!("{prelude}{}", template.replace("{{OP}}", sample));
        ok_m2(&repaired);
    }

    // Non-scalar outer steps inside `outer_need_step` also name the needed
    // type (record operand in a non-scalar position reaches this helper).
    let cut_source = format!("{prelude}fn main() {{ let p: Point = Point(x: 0, y: 0) + 1; }}");
    let d = err_m2(&cut_source);
    assert_eq!(d.code, codes::E1104, "{}", d.help);
    assert!(
        d.help.contains("a `Point` expression"),
        "non-scalar outer_need_step names the Point position: {}",
        d.help
    );
}
