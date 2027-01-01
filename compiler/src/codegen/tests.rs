//! Unit tests for code generation and backend lowering invariants.

use super::*;
use crate::lexer::lex;
use crate::parser::parse;
use crate::sema;

fn checked(source: &str) -> hir::Program {
    let tokens = lex(source).expect("source lexes");
    let program = parse(&tokens).expect("source parses");
    sema::check(&program).expect("source checks")
}

fn checked_m2(source: &str) -> hir::Program {
    let edition = crate::edition::Edition::M2;
    let tokens = crate::lexer::lex_with_edition(source, edition).expect("source lexes");
    let program = crate::parser::parse_with_edition(&tokens, edition).expect("source parses");
    sema::check_with_edition(&program, edition).expect("source checks")
}

#[test]
fn diverging_non_unit_functions_do_not_lower_bare_return_to_returning_zero() {
    // Item 4 of the review's correctness plan: if HIR ever reaches the
    // backend with `Stmt::Return { value: None }` or an open non-unit
    // function exit, the backend must trap rather than silently returning
    // `0` (or returning from a record-returning function without
    // initializing the sret buffer).
    //
    // Compare the object code emitted for `Stmt::Return { value: None }`
    // against a function that explicitly returns literal `0` with
    // identical `completes_normally: false` metadata: on the buggy
    // backend both lower to the exact same `iconst(0); return_` sequence.
    let make_fn = |name: &str, explicit_zero: bool, return_type: HType| {
        let value = if explicit_zero {
            Some(hir::Expr {
                kind: hir::ExprKind::Int(0),
                ty: HType::Int,
                location: Location::start(),
            })
        } else {
            None
        };
        hir::Function {
            name: name.to_string(),
            param_types: if return_type != HType::Int && return_type != HType::Bool {
                vec![HType::Int]
            } else {
                Vec::new()
            },
            return_type,
            body: hir::Block {
                statements: vec![hir::Stmt::Return { value }],
                tail: None,
            },
            slot_count: 0,
            completes_normally: false,
            binding_count: 0,
            uses: Vec::new(),
        }
    };
    let build_pair = |return_type: HType| {
        let main_fn = hir::Function {
            name: "main".to_string(),
            param_types: Vec::new(),
            return_type: HType::Unit,
            body: hir::Block {
                statements: Vec::new(),
                tail: None,
            },
            slot_count: 0,
            completes_normally: true,
            binding_count: 0,
            uses: Vec::new(),
        };
        let bare = hir::Program {
            functions: vec![make_fn("f", false, return_type), main_fn.clone()],
        };
        let zero = hir::Program {
            functions: vec![make_fn("f", true, return_type), main_fn],
        };
        let bare_obj = generate(&bare, "same.rf").expect("bare generates");
        let zero_obj = generate(&zero, "same.rf").expect("zero generates");
        assert_ne!(
            bare_obj, zero_obj,
            "a bare return in a non-unit function must not emit the exact same machine code as returning an explicit zero ({return_type:?})"
        );
    };
    build_pair(HType::Int);
    build_pair(HType::Bool);
}

#[test]
fn real_diverging_non_unit_sources_check_and_generate_cleanly() {
    for src in [
        "fn f() -> Int { loop {} }\nfn main() { print(f()); }\n",
        "fn f() -> Bool { loop { continue; } }\nfn main() { print(f()); }\n",
        "fn f(b: Bool) -> Int { if b { return 1; } loop {} }\nfn main() { print(f(true)); }\n",
        "fn f(b: Bool) -> Int { if b { return 1; } else { loop {} } }\nfn main() { print(f(false)); }\n",
    ] {
        let program = checked_m2(src);
        let f = program.functions.iter().find(|f| f.name == "f").unwrap();
        assert!(
            !f.completes_normally,
            "fixture diverges on open exits: {src}"
        );
        let bytes = generate(&program, "diverge.rf").expect("codegen succeeds");
        assert!(!bytes.is_empty());
    }
}

#[test]
fn only_assigned_slots_declare_cranelift_variables() {
    let program = checked(concat!(
        "fn f(a: Int) -> Int {\n",
        "    let x = a;\n",
        "    let mut y = x;\n",
        "    y = y + 1;\n",
        "    if x > 0 {\n",
        "        let z = y;\n",
        "        return z;\n",
        "    }\n",
        "    let mut w = 0;\n",
        "    loop {\n",
        "        w = w + 1;\n",
        "        if w > 2 {\n",
        "            break;\n",
        "        }\n",
        "    }\n",
        "    let mut never_assigned = w;\n",
        "    never_assigned\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    print(f(1));\n",
        "}\n",
    ));
    let f = &program.functions[0];
    // Slots in declaration order: 0 = a, 1 = x, 2 = y, 3 = z, 4 = w,
    // 5 = never_assigned. Only `y` and `w` are assignment targets.
    assert_eq!(
        assigned_slots(f),
        vec![false, false, true, false, true, false]
    );
}

#[test]
fn the_print_buffer_is_sized_to_the_widest_line() {
    // A short line reserves a short buffer, so a recursive function that
    // only prints short lines does not reserve a kilobyte per frame.
    let short = checked("fn main() { print(\"hi\"); }");
    assert_eq!(widest_print_line(&short.functions[0]), 3);
    // A line of a literal, an Int, and a newline is bounded by the literal
    // plus the widest decimal form of an Int.
    let mixed = checked("fn main() { print(\"abc\", 1); }");
    assert_eq!(
        widest_print_line(&mixed.functions[0]),
        3 + PRINT_INT_WIDTH + 1
    );
    // The cap bounds the buffer whatever the source length.
    let long = format!("fn main() {{ print(\"{}\"); }}", "x".repeat(4000));
    let long = checked(&long);
    assert_eq!(widest_print_line(&long.functions[0]), PRINT_BUFFER_SIZE);
}

#[test]
fn a_print_line_that_fits_the_buffer_is_not_split() {
    // 1004 bytes of literal, the integer 1, and a newline is 1006 bytes,
    // which fits in the 1 KiB buffer.
    let literal = "x".repeat(1004);
    let source = format!("fn main() {{ print(\"{literal}\", 1); }}");
    let program = checked(&source);
    let function = &program.functions[0];
    assert_eq!(widest_print_line(function), PRINT_BUFFER_SIZE);
    // Code generation must therefore succeed with a single buffer, and the
    // integer's room check uses its real width of one byte.
    let bytes = generate(&program, "test.rf").expect("code generation succeeds");
    assert!(!bytes.is_empty());
}

// The room reserved for an integer must match its real decimal width, so
// a line that fits the buffer is written with one `write` (REQ-064).
#[test]
fn the_integer_width_covers_its_decimal_form() {
    // One integer per line: the line is charged the widest decimal form of
    // an Int plus the line feed.
    let widest = checked("fn main() { print(-9223372036854775807); }");
    assert_eq!(widest_print_line(&widest.functions[0]), PRINT_INT_WIDTH + 1);
    // Several integers on one line: every value is charged its worst case,
    // because the buffer must hold the line whatever the values turn out to
    // be at run time.
    let program = checked("fn main() { print(0, 9, -9223372036854775807); }");
    assert_eq!(
        widest_print_line(&program.functions[0]),
        3 * PRINT_INT_WIDTH + 1
    );
    let bytes = generate(&program, "test.rf").expect("code generation succeeds");
    assert!(!bytes.is_empty());
}

// A line whose worst case fits the buffer is formatted straight-line: no
// room check, so no flush branch, so its arguments' results never span a
// block boundary.
// The staging slot is shared by every print site and sized to the widest
// site's expression argument count, so a function with several print sites
// does not reserve staging storage per site, and string literals take none.
// The assertions below observe the slots that lowering actually creates.
#[test]
fn the_staging_slot_is_shared_and_counts_only_expressions() {
    // Three expression arguments at the widest site; the literals add none.
    let program = checked(concat!(
        "fn main() {\n",
        "    print(1, 2, 3);\n",
        "    print(\"a\", \"b\", \"c\", \"d\", 4);\n",
        "    print(\"only text\");\n",
        "}\n",
    ));
    assert_eq!(print_staging_by_depth(&program.functions[0]), vec![3]);
    reset_staging_slots();
    let bytes = generate(&program, "staging.rf").expect("code generation succeeds");
    assert!(!bytes.is_empty());
    // One slot of three i64 values, however many print sites there are.
    assert_eq!(staging_slots(), vec![24]);

    // A function that prints only literals needs no staging slot at all.
    let literals = checked("fn main() { print(\"only text\", \"more\"); }");
    assert_eq!(print_staging_by_depth(&literals.functions[0]), vec![0]);
    reset_staging_slots();
    let bytes = generate(&literals, "literals.rf").expect("code generation succeeds");
    assert!(!bytes.is_empty());
    assert!(
        staging_slots().is_empty(),
        "literal-only print needs no slot"
    );

    // Many print sites must not multiply the staging size.
    let mut body = String::new();
    for index in 0..50 {
        body.push_str(&format!("    print({index});\n"));
    }
    let many = checked(&format!("fn main() {{\n{body}}}\n"));
    assert_eq!(print_staging_by_depth(&many.functions[0]), vec![1]);
    reset_staging_slots();
    let bytes = generate(&many, "many.rf").expect("code generation succeeds");
    assert!(!bytes.is_empty());
    assert_eq!(
        staging_slots(),
        vec![8],
        "50 print sites must share one slot"
    );
}

// A `print` nested inside another `print`'s argument evaluation needs its
// own staging storage at that active nesting depth, while sequential
// sites at the same depth share one slot.
#[test]
fn nested_print_sites_allocate_one_staging_slot_per_active_depth() {
    let program = checked_m2(concat!(
        "fn main() {
",
        "    print(1, { print(2); 3 });
",
        "    print(4, { print(5, { print(6); 7 }); 8 });
",
        "    print(9);
",
        "}
",
    ));
    reset_staging_slots();
    let bytes = generate(&program, "nested_staging.rf").expect("code generation succeeds");
    assert!(!bytes.is_empty());
    assert_eq!(
        staging_slots(),
        vec![16, 16, 8],
        "three active print depths share three slots sized per depth"
    );
}
// The print buffer is sized to the widest *lowered* line, so a tail that
// lowering skips cannot inflate the buffer.
#[test]
fn an_unreachable_tail_does_not_size_the_print_buffer() {
    let literal = "x".repeat(4000);
    let program = checked(&format!(
        "fn f(n: Int) -> Int {{\n    print(\"reachable\", n);\n    return n;\n    print(\"{literal}\")\n}}\n\nfn main() {{ print(f(1)); }}\n"
    ));
    // The reachable line is \"reachable\" plus an Int plus the line feed.
    assert_eq!(
        widest_print_line(&program.functions[0]),
        10 + PRINT_INT_WIDTH
    );
    let bytes = generate(&program, "tail.rf").expect("code generation succeeds");
    assert!(!bytes.is_empty());
}

// A print site that lowering skips must not size the staging slot: a tail
// after an explicit return is never emitted.
#[test]
fn an_unreachable_tail_does_not_size_the_staging_slot() {
    let args = (0..64)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let program = checked(&format!(
        "fn f(n: Int) -> Int {{\n    print(\"reachable\", n);\n    return n;\n    print({args})\n}}\n\nfn main() {{ print(f(1)); }}\n"
    ));
    // The reachable site has one expression argument (the literal takes no
    // slot); the unreachable tail has 64 and must not count.
    assert_eq!(print_staging_by_depth(&program.functions[0]), vec![1]);
    reset_staging_slots();
    let bytes = generate(&program, "tail.rf").expect("code generation succeeds");
    assert!(!bytes.is_empty());
    // One slot per function that stages an argument: `f` and `main`.
    assert_eq!(staging_slots(), vec![8, 8]);
}

#[test]
fn a_line_that_fits_emits_no_room_check() {
    let fits = checked("fn main() { print(\"a\", 1, true); }");
    reset_room_checks();
    let fits_bytes = generate(&fits, "fits.rf").expect("code generation succeeds");
    assert!(!fits_bytes.is_empty());
    assert_eq!(
        room_checks(),
        0,
        "a fitting line must not emit a room check"
    );

    // A line that cannot fit still generates valid code through the
    // streaming path, and that path does emit room checks.
    let literal = "x".repeat(4000);
    let wide = checked(&format!("fn main() {{ print(\"{literal}\", 1); }}"));
    reset_room_checks();
    let wide_bytes = generate(&wide, "wide.rf").expect("code generation succeeds");
    assert!(!wide_bytes.is_empty());
    assert!(
        room_checks() > 0,
        "a line that can outgrow the buffer must emit room checks"
    );
}

// One write helper serves every call site: the retry loop is emitted once
// per object file instead of once per print or trap site, so the block
// count a function adds is constant in the number of sites.
#[test]
fn the_write_helper_is_emitted_once() {
    let mut body = String::new();
    for index in 0..100 {
        body.push_str(&format!("    print(\"line {index}\");\n"));
        body.push_str("    if 1 / 1 == 1 { print(0); }\n");
    }
    let program = checked(&format!("fn main() {{\n{body}}}\n"));
    let bytes = generate(&program, "many.rf").expect("code generation succeeds");
    // The helper's name appears once in the object's symbol table, and no
    // call site inlines a copy of the loop under its own name.
    let name = b"reef.write_all";
    let occurrences = bytes
        .windows(name.len())
        .filter(|window| *window == name)
        .count();
    assert_eq!(
        occurrences, 1,
        "the object contains {occurrences} copies of the write helper"
    );
}

// REQ-088: the generated machine code depends only on the source and the
// compiler. Two independent compilations of the same source must produce
// byte-identical objects; a difference means some emitted order came from a
// hash map's iteration order rather than from the program.
#[test]
fn the_object_is_identical_for_identical_source() {
    let source = concat!(
        "fn pick(n: Int) -> Int {\n",
        "    if n < 0 {\n",
        "        return 0 - n;\n",
        "    }\n",
        "    n\n",
        "}\n",
        "\n",
        "fn trace(name: Int) -> Int {\n",
        "    print(\"trace \", name);\n",
        "    name\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    let a = pick(3);\n",
        "    let b = pick(0 - 4);\n",
        "    print(\"a=\", a, \" b=\", b, \" sum=\", a + b);\n",
        "    print(trace(a), trace(b), a * b);\n",
        "    if a > b { print(\"a wins\"); }\n",
        "    print(b / a);\n",
        "}\n",
    );
    let first = checked(source);
    let second = checked(source);
    let first_bytes = generate(&first, "same.rf").expect("code generation succeeds");
    let second_bytes = generate(&second, "same.rf").expect("code generation succeeds");
    assert_eq!(
        first_bytes, second_bytes,
        "two compilations of the same source produced different objects"
    );
    assert!(!first_bytes.is_empty());
}

#[test]
fn single_assignment_slots_generate_valid_ssa() {
    // Parameters, immutable `let` bindings in branches and loops, and
    // unreachable uses all lower to direct SSA values. The Cranelift
    // verifier runs inside `generate`, so a dominance mistake fails here.
    let program = checked(concat!(
        "fn pick(n: Int) -> Int {\n",
        "    if n == 0 {\n",
        "        let zero = 10;\n",
        "        return zero;\n",
        "    } else {\n",
        "        let other = n * 2;\n",
        "        return other + 1;\n",
        "    }\n",
        "}\n",
        "\n",
        "fn main() {\n",
        "    let base = pick(4);\n",
        "    let mut total = 0;\n",
        "    let mut i = 0;\n",
        "    while i < 3 {\n",
        "        let doubled = i * 2;\n",
        "        total = total + doubled;\n",
        "        i = i + 1;\n",
        "    }\n",
        "    print(base + total);\n",
        "}\n",
    ));
    let bytes = generate(&program, "test.rf").expect("code generation succeeds");
    assert!(!bytes.is_empty());
}

// a runtime trap location past `u32::MAX` and one at
// `u64::MAX` are written to the trap message table with every decimal
// digit, so the message the program writes on standard error is not
// truncated, and the object carries the complete message bytes.
#[test]
fn trap_messages_keep_high_locations() {
    let past_u32 = Location::new(4_294_967_296, 4_294_967_297);
    let at_max = Location::new(u64::MAX, u64::MAX);
    assert_eq!(
        trap_message("case.rf", "division by zero", &past_u32),
        "error: runtime trap: division by zero at case.rf:4294967296:4294967297\n"
    );
    assert_eq!(
        trap_message("case.rf", "integer overflow", &at_max),
        "error: runtime trap: integer overflow at case.rf:18446744073709551615:18446744073709551615\n"
    );

    // The same position flows through the trap table `generate` builds and
    // into the object's data. The program is checked from ordinary source
    // and only the operator's location is replaced, so no huge input is
    // allocated.
    let mut program = checked("fn main() { print(1 / 0); }");
    let statement = &mut program.functions[0].body.statements[0];
    let expression = match statement {
        hir::Stmt::Expr(expression) => expression,
        other => panic!("unexpected statement: {other:?}"),
    };
    let arg = match &mut expression.kind {
        hir::ExprKind::Print { args } => match &mut args[0] {
            hir::PrintArg::Expr(arg) => arg,
            other => panic!("unexpected print argument: {other:?}"),
        },
        other => panic!("unexpected expression: {other:?}"),
    };
    match &mut arg.kind {
        hir::ExprKind::Binary { op_location, .. } => *op_location = past_u32,
        other => panic!("unexpected expression: {other:?}"),
    }
    let messages = trap_messages(&program, "case.rf");
    assert!(
        messages.contains(&trap_message("case.rf", "division by zero", &past_u32)),
        "trap table lost part of the position: {messages:?}"
    );
    let bytes = generate(&program, "case.rf").expect("code generation succeeds");
    let needle = b"division by zero at case.rf:4294967296:4294967297";
    assert!(
        bytes.windows(needle.len()).any(|window| window == needle),
        "the object does not carry the complete trap message"
    );
}

#[test]
fn bounded_generic_instances_match_concrete_functions_and_reuse_repeats() {
    let generic_src = concat!(
        "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T {\n",
        "    if first { left } else { right }\n",
        "}\n",
        "fn unused<T: Copy>(value: T) -> T { value }\n",
        "fn main() {\n",
        "    print(choose(1, 2, true));\n",
        "    print(choose(3, 4, false));\n",
        "    print(choose(true, false, true));\n",
        "}\n",
    );
    let program = checked_m2(generic_src);
    // Two instances of `choose` (Int and Bool) plus `main`; `unused` emits none.
    let names: Vec<&str> = program.functions.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(program.functions.len(), 3, "functions: {names:?}");
    assert!(names.contains(&"main"));
    assert!(!names.iter().any(|n| n.contains("unused")));
    let mono_count = names.iter().filter(|n| n.contains("__mono_")).count();
    assert_eq!(mono_count, 2);

    // Repeated calls with the same T share the same function index.
    let mut called_int_targets = Vec::new();
    for stmt in &program
        .functions
        .iter()
        .find(|f| f.name == "main")
        .unwrap()
        .body
        .statements
    {
        if let hir::Stmt::Expr(expr) = stmt
            && let hir::ExprKind::Print { args } = &expr.kind
            && let Some(hir::PrintArg::Expr(arg)) = args.first()
            && let hir::ExprKind::Call { function, .. } = &arg.kind
        {
            called_int_targets.push(*function);
        }
    }
    assert_eq!(called_int_targets.len(), 3);
    assert_eq!(called_int_targets[0], called_int_targets[1]);
    assert_ne!(called_int_targets[0], called_int_targets[2]);

    // Object bytes for the monomorphized program are non-empty and identical
    // for identical inputs (determinism).
    let bytes_a = generate(&program, "gen.rf").expect("object generation succeeds");
    let bytes_b = generate(&program, "gen.rf").expect("object generation succeeds");
    assert!(!bytes_a.is_empty());
    assert_eq!(bytes_a, bytes_b);

    // A hand-written two-concrete-function program emits the same number of
    // user functions and generates cleanly for comparison.
    let concrete_src = concat!(
        "fn choose_int(left: Int, right: Int, first: Bool) -> Int { if first { left } else { right } }\n",
        "fn choose_bool(left: Bool, right: Bool, first: Bool) -> Bool { if first { left } else { right } }\n",
        "fn main() { print(choose_int(1, 2, true)); print(choose_bool(true, false, false)); }\n",
    );
    let concrete_prog = checked_m2(concrete_src);
    assert_eq!(concrete_prog.functions.len(), program.functions.len());
    let concrete_bytes = generate(&concrete_prog, "conc.rf").expect("concrete object succeeds");
    assert!(!concrete_bytes.is_empty());
}

#[test]
fn propagate_error_path_zeroes_inactive_payload_bytes_before_copying_error() {
    // Result<Big, SmallErr> has a 32-byte layout (8-byte tag + 24-byte
    // payload area) while SmallErr::Failed has no payload, so `?` failure
    // propagation must write zero to every byte in [8, 32).
    let src = concat!(
        "record Big { a: Int, b: Int, c: Int }\n",
        "variant SmallErr { Failed }\n",
        "fn inner(ok: Bool) -> Result<Big, SmallErr> {\n",
        "    if ok { Result::Ok(Big(a: 1, b: 2, c: 3)) } else { Result::Err(SmallErr::Failed) }\n",
        "}\n",
        "fn outer(ok: Bool) -> Result<Big, SmallErr> {\n",
        "    let b = inner(ok)?;\n",
        "    Result::Ok(b)\n",
        "}\n",
        "fn main() {\n",
        "    match outer(false) {\n",
        "        Result::Ok(b) => { print(b.a); },\n",
        "        Result::Err(e) => { print(0); },\n",
        "    }\n",
        "}\n",
    );
    let tokens = crate::lexer::lex_with_edition(src, crate::edition::Edition::M2).expect("lexes");
    let ast =
        crate::parser::parse_with_edition(&tokens, crate::edition::Edition::M2).expect("parses");
    let program =
        crate::sema::check_with_edition(&ast, crate::edition::Edition::M2).expect("checks");
    let _ = take_propagate_stores();
    let _ = crate::codegen::generate(&program, "prop_zero.rf").expect("codegen succeeds");
    let stores = take_propagate_stores();
    // Every byte offset 8..32 must be covered by a zero write (either a
    // direct zero store or a store of a zeroed value); non-active bytes
    // are never written from the source payload.
    let mut zero_covered = [false; 32];
    for &(off, width, is_zero) in &stores {
        for b in off..(off + width).min(32) {
            if is_zero {
                zero_covered[b as usize] = true;
            }
        }
    }
    for (byte, covered) in zero_covered.iter().enumerate().skip(8) {
        assert!(
            *covered,
            "byte {byte} after the tag was not zeroed on ? error propagation: {stores:?}"
        );
    }
}

#[test]
fn diverging_match_scrutinee_does_not_reference_an_unentered_join_block() {
    // The scrutinee never completes normally, so no arm reaches the match
    // join and `join_block` is never entered. Arms must not jump to it (or
    // pass it a block argument): Cranelift rejects a branch to a block that
    // is not in the layout.
    for src in [
        "fn f() -> Int { let x = match ({ return 7; }) { _ => { 1 } }; return x; }\nfn main() { print(f()); }\n",
        "fn f() -> Int { let x = match ({ return 7; }) { 0 => { 1 }, _ => { 2 } }; return x; }\nfn main() { print(f()); }\n",
        "record P { x: Int }\nfn f() -> Int { let p = match ({ return 7; }) { _ => { P(x: 1) } }; return p.x; }\nfn main() { print(f()); }\n",
        "fn f() -> Int { match ({ return 7; }) { _ => {} } return 0; }\nfn main() { print(f()); }\n",
        "fn f() -> Int { let mut n = 0; loop { let x = match ({ n = n + 1; break; }) { _ => { 1 } }; n = x; } return n; }\nfn main() { print(f()); }\n",
    ] {
        let program = checked_m2(src);
        let bytes = generate(&program, "divergent_match.rf").expect("codegen succeeds");
        assert!(!bytes.is_empty());
    }
}
