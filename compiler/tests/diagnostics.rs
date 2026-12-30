//! Diagnostic integration tests: every registered code, exact text and JSON
//! output, golden cases, and the guarantee that one error stops a build.
//!
//! Each case writes a small source program to `case.rf` in its own
//! temporary directory, runs `reef build`, and checks the exact text or
//! compact JSON diagnostic, the exit status, the empty standard output, and
//! that no output program is left behind. The table is the single source for
//! every grouped test below; [diagnostics.md](../../docs/spec/diagnostics.md)
//! specifies the codes, locations, and renderings.

mod support;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use reef::diag::codes;
use support::*;

/// One rejected program and the exact diagnostic it must produce.
struct Case {
    /// Name of the case; unique in the table.
    name: &'static str,
    /// Source text written to `case.rf`.
    source: &'static str,
    /// Expected diagnostic code, such as `E1101`.
    code: &'static str,
    /// Expected one-based line.
    line: u32,
    /// Expected one-based column.
    column: u32,
    /// Expected message line.
    message: &'static str,
    /// Expected reason sentence.
    reason: &'static str,
    /// Expected help sentence.
    help: &'static str,
}

/// Every case in the diagnostic corpus, sorted by name.
const CASES: &[Case] = &[
    Case {
        name: "add_int_bool",
        source: "fn main() {\n    let x = 1 + true;\n}\n",
        code: "E1104",
        line: 2,
        column: 15,
        message: "operator `+` cannot be applied to `Int` and `Bool`",
        reason: "the `+` operator requires two operands of type `Int`.",
        help: "make both operands `Int`; no operator in M1 accepts an `Int` and a `Bool` together.",
    },
    Case {
        name: "add_unit_call",
        source: "fn g() { }\nfn main() {\n    let x = 1 + g();\n}\n",
        code: "E1104",
        line: 3,
        column: 15,
        message: "operator `+` cannot be applied to `Int` and `()`",
        reason: "the `+` operator requires two operands of type `Int`.",
        help: "replace the `()` operand with an `Int` expression, or call the function as a separate statement first, then initialize the variable with a value of type `Int` such as `0`.",
    },
    Case {
        name: "and_bool_int",
        source: "fn main() {\n    let x = true && 1;\n}\n",
        code: "E1104",
        line: 2,
        column: 18,
        message: "operator `&&` cannot be applied to `Bool` and `Int`",
        reason: "the `&&` operator requires two operands of type `Bool`.",
        help: "make both operands `Bool`; a comparison such as `0 < 1` produces a `Bool` from an `Int`.",
    },
    Case {
        name: "argument_too_many_with_undefined_name",
        source: "fn f(a: Int) { }\nfn main() {\n    f(missing, 2);\n}\n",
        code: "E1103",
        line: 3,
        column: 5,
        message: "function `f` takes 1 argument, found 2",
        reason: "the number of arguments in a call must equal the number of parameters in the declaration.",
        help: "pass exactly 1 argument to `f`.",
    },
    Case {
        name: "argument_too_many_and_wrong_type",
        source: "fn f(a: Int) { }\nfn main() {\n    f(true, false);\n}\n",
        code: "E1103",
        line: 3,
        column: 5,
        message: "function `f` takes 1 argument, found 2",
        reason: "the number of arguments in a call must equal the number of parameters in the declaration.",
        help: "pass exactly 1 argument to `f`.",
    },
    Case {
        name: "argument_unit",
        source: "fn g() { }\nfn f(a: Int) { }\nfn main() {\n    f(g());\n}\n",
        code: "E1105",
        line: 4,
        column: 7,
        message: "expression produces no value",
        reason: "the expression has type `()`, so it cannot be used where `Int` is required.",
        help: "call the function as a statement first, then supply an expression of type `Int` here.",
    },
    Case {
        name: "argument_wrong_type",
        source: "fn f(a: Int) { }\nfn main() {\n    f(true);\n}\n",
        code: "E1101",
        line: 3,
        column: 7,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "assign_immutable",
        source: "fn main() {\n    let a = 1;\n    a = 2;\n}\n",
        code: "E1106",
        line: 3,
        column: 5,
        message: "cannot assign to immutable variable `a`",
        reason: "the binding was declared without `mut`, and parameters are always immutable.",
        help: "declare the binding as `let mut a = ...;` if it must change.",
    },
    Case {
        name: "assign_parameter",
        source: "fn f(a: Int) {\n    a = 2;\n}\nfn main() { }\n",
        code: "E1106",
        line: 2,
        column: 5,
        message: "cannot assign to immutable variable `a`",
        reason: "the binding was declared without `mut`, and parameters are always immutable.",
        help: "declare a mutable local that shadows the parameter with `let mut a = a;` at the start of the function body if it must change.",
    },
    Case {
        name: "assign_wrong_type",
        source: "fn main() {\n    let mut a = 1;\n    a = true;\n}\n",
        code: "E1101",
        line: 3,
        column: 9,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "assignment_print",
        source: "fn main() {\n    let mut a = 1;\n    a = print(1);\n}\n",
        code: "E1111",
        line: 3,
        column: 9,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it cannot be used where `Int` is required.",
        help: "keep the `print(...);` as a statement, then supply a value of type `Int` here.",
    },
    Case {
        name: "assignment_unit",
        source: "fn g() { }\nfn main() {\n    let mut a = 1;\n    a = g();\n}\n",
        code: "E1105",
        line: 4,
        column: 9,
        message: "expression produces no value",
        reason: "the expression has type `()`, so it cannot be used where `Int` is required.",
        help: "call the function as a statement first, then supply an expression of type `Int` here.",
    },
    Case {
        name: "assignment_unknown_variable",
        source: "fn main() {\n    x = 1;\n}\n",
        code: "E1001",
        line: 2,
        column: 5,
        message: "undefined variable `x`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare `x` first with `let mut x = ...;` if it changes, or write `let x = ...;` here to bind it once.",
    },
    Case {
        name: "bare_return_in_int_fn",
        source: "fn f() -> Int { return; }\nfn main() { }\n",
        code: "E1107",
        line: 1,
        column: 17,
        message: "`return` without a value in a function returning `Int`",
        reason: "a function that declares a return type must return a value of that type.",
        help: "return a value, as in `return value;`, or remove the return type so the function returns nothing and write `return;` without a value.",
    },
    Case {
        name: "break_in_helper_called_from_loop",
        source: "fn f() {\n    break;\n}\nfn main() {\n    loop { f(); }\n}\n",
        code: "E1110",
        line: 2,
        column: 5,
        message: "`break` outside a loop",
        reason: "`break` applies to the innermost enclosing `while` or `loop`, and this statement has no enclosing loop.",
        help: "remove the `break` statement, or move it inside a loop.",
    },
    Case {
        name: "break_in_if_outside_loop",
        source: "fn main() {\n    if true {\n        break;\n    }\n}\n",
        code: "E1110",
        line: 3,
        column: 9,
        message: "`break` outside a loop",
        reason: "`break` applies to the innermost enclosing `while` or `loop`, and this statement has no enclosing loop.",
        help: "remove the `break` statement, or move it inside a loop.",
    },
    Case {
        name: "break_outside_loop",
        source: "fn main() {\n    break;\n}\n",
        code: "E1110",
        line: 2,
        column: 5,
        message: "`break` outside a loop",
        reason: "`break` applies to the innermost enclosing `while` or `loop`, and this statement has no enclosing loop.",
        help: "remove the `break` statement, or move it inside a loop.",
    },
    Case {
        name: "call_variable",
        source: "fn main() {\n    let a = 1;\n    a();\n}\n",
        code: "E1007",
        line: 3,
        column: 5,
        message: "variable `a` cannot be called",
        reason: "a variable holds a value of type `Int` or `Bool`, and only declared functions can be called.",
        help: "remove this expression, or call a declared function instead; a variable cannot be called.",
    },
    Case {
        name: "compare_int_bool",
        source: "fn main() {\n    let x = 1 < true;\n}\n",
        code: "E1104",
        line: 2,
        column: 15,
        message: "operator `<` cannot be applied to `Int` and `Bool`",
        reason: "the `<` operator compares two operands of type `Int`.",
        help: "make both operands `Int`; no operator in M1 accepts an `Int` and a `Bool` together.",
    },
    Case {
        name: "condition_while_unit_call",
        source: "fn g() { }\nfn main() {\n    while g() { }\n}\n",
        code: "E1102",
        line: 3,
        column: 11,
        message: "`while` condition must have type `Bool`, found `()`",
        reason: "a condition decides whether a block runs, so it must be a `Bool`.",
        help: "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    },
    Case {
        name: "continue_in_if_outside_loop",
        source: "fn main() {\n    if true {\n        continue;\n    }\n}\n",
        code: "E1110",
        line: 3,
        column: 9,
        message: "`continue` outside a loop",
        reason: "`continue` applies to the innermost enclosing `while` or `loop`, and this statement has no enclosing loop.",
        help: "remove the `continue` statement, or move it inside a loop.",
    },
    Case {
        name: "continue_outside_loop",
        source: "fn main() {\n    continue;\n}\n",
        code: "E1110",
        line: 2,
        column: 5,
        message: "`continue` outside a loop",
        reason: "`continue` applies to the innermost enclosing `while` or `loop`, and this statement has no enclosing loop.",
        help: "remove the `continue` statement, or move it inside a loop.",
    },
    Case {
        name: "crlf_line_endings",
        source: "fn main() {\r\n    let x: Bool = 1;\r\n}\r\n",
        code: "E1101",
        line: 2,
        column: 19,
        message: "type mismatch: expected `Bool`, found `Int`",
        reason: "a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Bool`, or change the expected type to `Int`.",
    },
    Case {
        name: "dangling_escape_string",
        source: "fn main() {\n    print(\"abc\\\n); }\n",
        code: "E0102",
        line: 2,
        column: 11,
        message: "unterminated string literal",
        reason: "a string literal must end with a closing double quote on the same line it starts on.",
        help: "finish the escape after the backslash, or remove that backslash, then add the closing `\"`.",
    },
    Case {
        name: "duplicate_after_main",
        source: "fn main() { }\nfn f() { }\nfn f() { }\n",
        code: "E1003",
        line: 3,
        column: 4,
        message: "function `f` is declared more than once",
        reason: "every function name must be unique, because a call names its target by that name alone.",
        help: "rename one of the two functions, or remove the duplicate declaration.",
    },
    Case {
        name: "duplicate_function",
        source: "fn f() { }\nfn f() { }\nfn main() { }\n",
        code: "E1003",
        line: 2,
        column: 4,
        message: "function `f` is declared more than once",
        reason: "every function name must be unique, because a call names its target by that name alone.",
        help: "rename one of the two functions, or remove the duplicate declaration.",
    },
    Case {
        name: "duplicate_parameter",
        source: "fn f(a: Int, a: Bool) { }\nfn main() { }\n",
        code: "E1004",
        line: 1,
        column: 14,
        message: "parameter `a` is declared more than once",
        reason: "two parameters of one function cannot share a name, because a use of that name would be ambiguous.",
        help: "rename one of the parameters.",
    },
    Case {
        name: "duplicate_without_main",
        source: "fn f() { }\nfn f() { }\n",
        code: "E1003",
        line: 2,
        column: 4,
        message: "function `f` is declared more than once",
        reason: "every function name must be unique, because a call names its target by that name alone.",
        help: "rename one of the two functions, or remove the duplicate declaration.",
    },
    Case {
        name: "empty_file",
        source: "",
        code: "E1005",
        line: 1,
        column: 1,
        message: "the program has no `main` function",
        reason: "a Reef program starts executing at the function named `main`, and this file does not define one.",
        help: "add `fn main() { }` at the top level of the program.",
    },
    Case {
        name: "equality_int_bool",
        source: "fn main() {\n    let x = 1 == true;\n}\n",
        code: "E1104",
        line: 2,
        column: 15,
        message: "operator `==` cannot be applied to `Int` and `Bool`",
        reason: "the `==` operator requires both operands to have the same type, either `Int` or `Bool`.",
        help: "make both operands the same type, either `Int` or `Bool`; no operator in M1 accepts an `Int` and a `Bool` together.",
    },
    Case {
        name: "expression_statement_in_block",
        source: "fn main() {\n    { 1; }\n}\n",
        code: "E0202",
        line: 2,
        column: 7,
        message: "only a call may be used as an expression statement",
        reason: "in Reef an expression statement must be a call to a function or to `print`; other expressions are not statements.",
        help: "bind the value with `let`, print it with `print(...)`, or remove the statement.",
    },
    Case {
        name: "first_argument_wrong_type",
        source: "fn f(a: Int, b: Bool) { }\nfn main() {\n    f(true, 1);\n}\n",
        code: "E1101",
        line: 3,
        column: 7,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "fn_named_print_with_param",
        source: "fn print(a: Int) { }\nfn main() { }\n",
        code: "E1003",
        line: 1,
        column: 4,
        message: "function `print` cannot be declared: the name is reserved for the builtin",
        reason: "the builtin `print` is not a user function and its name cannot be declared or shadowed.",
        help: "rename the function to another name.",
    },
    Case {
        name: "function_as_argument",
        source: "fn g() -> Int { 1 }\nfn f(a: Int) { }\nfn main() {\n    f(g);\n}\n",
        code: "E1008",
        line: 4,
        column: 7,
        message: "function `g` cannot be used as a value",
        reason: "a function name may appear only as the callee of a call, and Reef has no first-class functions.",
        help: "call the function as `g(...)` to produce `Int`.",
    },
    Case {
        name: "function_as_assignment_target",
        source: "fn f() { }\nfn main() {\n    f = 1;\n}\n",
        code: "E1008",
        line: 3,
        column: 5,
        message: "function `f` cannot be assigned to",
        reason: "a function name may appear only as the callee of a call, and the target of an assignment must be a mutable variable.",
        help: "assign to a mutable variable instead, or call the function as `f(...)` without assigning to it.",
    },
    Case {
        name: "function_as_value",
        source: "fn f() -> Int { 1 }\nfn main() {\n    let a = f;\n}\n",
        code: "E1008",
        line: 3,
        column: 13,
        message: "function `f` cannot be used as a value",
        reason: "a function name may appear only as the callee of a call, and Reef has no first-class functions.",
        help: "call the function as `f(...)` to initialize the variable with its `Int` result.",
    },
    Case {
        name: "if_int_call_condition",
        source: "fn pick() -> Int { 1 }\nfn main() {\n    if pick() { }\n}\n",
        code: "E1102",
        line: 3,
        column: 8,
        message: "`if` condition must have type `Bool`, found `Int`",
        reason: "a condition decides whether a block runs, so it must be a `Bool`.",
        help: "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    },
    Case {
        name: "if_int_condition",
        source: "fn main() {\n    if 1 { }\n}\n",
        code: "E1102",
        line: 2,
        column: 8,
        message: "`if` condition must have type `Bool`, found `Int`",
        reason: "a condition decides whether a block runs, so it must be a `Bool`.",
        help: "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    },
    Case {
        name: "if_missing_else_value",
        source: "fn f() -> Int {\n    if true { 1 }\n}\nfn main() { }\n",
        code: "E1107",
        line: 1,
        column: 4,
        message: "function `f` may complete without a value",
        reason: "the body declares the return type `Int` but can reach its closing brace, where it produces no value.",
        help: "add a tail expression of type `Int`, or make every path return a value.",
    },
    Case {
        name: "if_unit_condition",
        source: "fn f() { }\nfn main() {\n    if f() { }\n}\n",
        code: "E1102",
        line: 3,
        column: 8,
        message: "`if` condition must have type `Bool`, found `()`",
        reason: "a condition decides whether a block runs, so it must be a `Bool`.",
        help: "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    },
    Case {
        name: "integer_much_too_large",
        source: "fn main() {\n    let x: Int = 10000000000000000000;\n}\n",
        code: "E0104",
        line: 2,
        column: 18,
        message: "integer literal `10000000000000000000` is out of range for `Int`",
        reason: "the largest value an `Int` can hold is 9223372036854775807, and this literal is larger.",
        help: "use a value between 0 and 9223372036854775807, or build the negative value with arithmetic.",
    },
    Case {
        name: "integer_negative_too_large",
        source: "fn main() {\n    let x: Int = -9223372036854775808;\n}\n",
        code: "E0104",
        line: 2,
        column: 19,
        message: "integer literal `9223372036854775808` is out of range for `Int`",
        reason: "the largest value an `Int` can hold is 9223372036854775807, and this literal is larger.",
        help: "use a value between 0 and 9223372036854775807, or build the negative value with arithmetic.",
    },
    Case {
        name: "integer_out_of_range_with_suffix",
        source: "fn main() {\n    let x: Int = 9223372036854775808n;\n}\n",
        code: "E0105",
        line: 2,
        column: 18,
        message: "invalid integer literal `9223372036854775808n`",
        reason: "an integer literal is a sequence of decimal digits and cannot be followed directly by a letter or another identifier character.",
        help: "the digits are also above 9223372036854775807; write an in-range number, then remove the suffix or put an operator before the name.",
    },
    Case {
        name: "integer_too_large",
        source: "fn main() {\n    let x: Int = 9223372036854775808;\n}\n",
        code: "E0104",
        line: 2,
        column: 18,
        message: "integer literal `9223372036854775808` is out of range for `Int`",
        reason: "the largest value an `Int` can hold is 9223372036854775807, and this literal is larger.",
        help: "use a value between 0 and 9223372036854775807, or build the negative value with arithmetic.",
    },
    Case {
        name: "invalid_escape",
        source: "fn main() {\n    print(\"a\\q\");\n}\n",
        code: "E0103",
        line: 2,
        column: 13,
        message: "invalid escape sequence `\\q`",
        reason: "the only escapes in a Reef string literal are `\\\\`, `\\\"`, `\\n`, `\\t`, `\\r`, and `\\0`.",
        help: "remove the backslash if you meant the character itself, or use one of the supported escapes.",
    },
    Case {
        name: "invalid_integer_hex",
        source: "fn main() {\n    let x = 0x10;\n}\n",
        code: "E0105",
        line: 2,
        column: 13,
        message: "invalid integer literal `0x10`",
        reason: "an integer literal is a sequence of decimal digits and cannot be followed directly by a letter or another identifier character.",
        help: "write the number on its own, or put an operator between the number and the following name.",
    },
    Case {
        name: "invalid_integer_keyword_suffix",
        source: "fn main() {\n    print(1fn);\n}\n",
        code: "E0105",
        line: 2,
        column: 11,
        message: "invalid integer literal `1fn`",
        reason: "an integer literal is a sequence of decimal digits and cannot be followed directly by a letter or another identifier character.",
        help: "write the number on its own and remove the following characters, or rewrite it as a decimal number.",
    },
    Case {
        name: "invalid_integer_suffix",
        source: "fn main() {\n    let x = 12abc;\n}\n",
        code: "E0105",
        line: 2,
        column: 13,
        message: "invalid integer literal `12abc`",
        reason: "an integer literal is a sequence of decimal digits and cannot be followed directly by a letter or another identifier character.",
        help: "write the number on its own, or put an operator between the number and the following name.",
    },
    Case {
        name: "invalid_integer_unicode_suffix",
        source: "fn main() {\n    print(1٢);\n}\n",
        code: "E0105",
        line: 2,
        column: 11,
        message: "invalid integer literal `1٢`",
        reason: "an integer literal is a sequence of decimal digits and cannot be followed directly by a letter or another identifier character.",
        help: "write the number on its own and remove the following characters, or rewrite it as a decimal number.",
    },
    Case {
        name: "let_bool_from_int",
        source: "fn main() {\n    let x: Bool = 1;\n}\n",
        code: "E1101",
        line: 2,
        column: 19,
        message: "type mismatch: expected `Bool`, found `Int`",
        reason: "a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Bool`, or change the expected type to `Int`.",
    },
    Case {
        name: "let_int_from_bool",
        source: "fn main() {\n    let x: Int = true;\n}\n",
        code: "E1101",
        line: 2,
        column: 18,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "let_string",
        source: "fn main() {\n    let s = \"text\";\n}\n",
        code: "E1109",
        line: 2,
        column: 13,
        message: "string literal used outside a `print` argument",
        reason: "a string literal is not a value in Reef and may appear only directly as an argument of `print`.",
        help: "a string is not a value; print the text with `print(\"...\");` as a statement first, then initialize the variable with a value such as `0`.",
    },
    Case {
        name: "let_unit_call",
        source: "fn f() { }\nfn main() {\n    let x = f();\n}\n",
        code: "E1105",
        line: 3,
        column: 13,
        message: "expression produces no value",
        reason: "the expression has type `()`, so it cannot initialize a variable.",
        help: "call the function as a statement first, then initialize the variable with a value such as `0`.",
    },
    Case {
        name: "let_without_initializer",
        source: "fn main() {\n    let x: Int;\n}\n",
        code: "E0201",
        line: 2,
        column: 15,
        message: "expected `=` after the variable name, found `;`",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `=` and an initializer here; a `let` binding must have a value, or remove the declaration.",
    },
    Case {
        name: "let_without_equals_at_end_of_file",
        source: "fn main() { let x",
        code: "E0201",
        line: 1,
        column: 18,
        message: "expected `=` after the variable name, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `=` and an initializer, then `;` for this `let` at the end of the file, and close the remaining open blocks or parentheses with `}`.",
    },
    Case {
        name: "nested_let_without_equals_at_end_of_file",
        source: "fn main() { { let x: Int",
        code: "E0201",
        line: 1,
        column: 25,
        message: "expected `=` after the variable name, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `=` and an initializer, then `;` for this `let` at the end of the file, and close the remaining open blocks or parentheses with `}` and `}`.",
    },
    Case {
        name: "main_return_value",
        source: "fn main() {\n    return 1;\n}\n",
        code: "E1101",
        line: 2,
        column: 12,
        message: "type mismatch: expected `()`, found `Int`",
        reason: "a value of type `Int` cannot be used where `()` is required; Reef has no implicit conversions.",
        help: "remove the value from `return`, or print it with `print(...)` instead.",
    },
    Case {
        name: "main_tail_value",
        source: "fn main() {\n    1\n}\n",
        code: "E1101",
        line: 2,
        column: 5,
        message: "type mismatch: expected `()`, found `Int`",
        reason: "a value of type `Int` cannot be used where `()` is required; Reef has no implicit conversions.",
        help: "remove the value from the end of `main`, or print it with `print(...)`.",
    },
    Case {
        name: "main_unit_return",
        source: "fn main() -> () { }\n",
        code: "E0201",
        line: 1,
        column: 14,
        message: "expected a type, `Int` or `Bool`, found `(`",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `Int` or `Bool` after `->`, or remove the whole `->` return type; `()` is written by omitting it.",
    },
    Case {
        name: "main_with_bool_return",
        source: "fn main() -> Bool { true }\n",
        code: "E1006",
        line: 1,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value.",
    },
    Case {
        name: "main_with_int_return",
        source: "fn main() -> Int { 1 }\n",
        code: "E1006",
        line: 1,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value.",
    },
    Case {
        name: "main_with_parameter",
        source: "fn main(x: Int) { }\n",
        code: "E1006",
        line: 1,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`.",
    },
    Case {
        name: "missing_closing_brace",
        source: "fn main() {\n    print(1);\n",
        code: "E0201",
        line: 3,
        column: 1,
        message: "expected `}` to close the block, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `}` to close the block at the end of the file.",
    },
    Case {
        name: "missing_closing_paren",
        source: "fn main() {\n    print(1;\n}\n",
        code: "E0201",
        line: 2,
        column: 12,
        message: "expected `,` or `)` after an argument, found `;`",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, or add `,` and another argument.",
    },
    Case {
        name: "missing_expression",
        source: "fn main() {\n    let x = ;\n}\n",
        code: "E0201",
        line: 2,
        column: 13,
        message: "expected an expression, found `;`",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write an expression at this position, or remove the unexpected token.",
    },
    Case {
        name: "missing_main",
        source: "fn helper() { }\n",
        code: "E1005",
        line: 1,
        column: 1,
        message: "the program has no `main` function",
        reason: "a Reef program starts executing at the function named `main`, and this file does not define one.",
        help: "add `fn main() { }` at the top level of the program.",
    },
    Case {
        name: "missing_main_before_duplicate_parameter",
        source: "fn f(a: Int, a: Int) { }\n",
        code: "E1005",
        line: 1,
        column: 1,
        message: "the program has no `main` function",
        reason: "a Reef program starts executing at the function named `main`, and this file does not define one.",
        help: "add `fn main() { }` at the top level of the program.",
    },
    Case {
        name: "missing_return_value",
        source: "fn f() -> Int { }\nfn main() { }\n",
        code: "E1107",
        line: 1,
        column: 4,
        message: "function `f` may complete without a value",
        reason: "the body declares the return type `Int` but can reach its closing brace, where it produces no value.",
        help: "add a tail expression of type `Int`, or make every path return a value.",
    },
    Case {
        name: "negate_bool",
        source: "fn main() {\n    let x = -true;\n}\n",
        code: "E1104",
        line: 2,
        column: 13,
        message: "operator `-` cannot be applied to `Bool`",
        reason: "the `-` operator requires an operand of type `Int`.",
        help: "replace the operand with the `Int` value to negate, such as a variable or a literal, because a `Bool` has no negated form.",
    },
    Case {
        name: "nested_function",
        source: "fn main() {\n    fn inner() { }\n}\n",
        code: "E0203",
        line: 2,
        column: 5,
        message: "function definitions are not allowed inside a block",
        reason: "a `fn` declaration may appear only at the top level of a program, never inside another function.",
        help: "move this function to the top level, outside every block.",
    },
    Case {
        name: "non_call_statement",
        source: "fn main() {\n    1 + 2;\n}\n",
        code: "E0202",
        line: 2,
        column: 5,
        message: "only a call may be used as an expression statement",
        reason: "in Reef an expression statement must be a call to a function or to `print`; other expressions are not statements.",
        help: "bind the value with `let`, print it with `print(...)`, or remove the statement.",
    },
    Case {
        name: "non_call_statement_string",
        source: "fn main() {\n    \"a\";\n}\n",
        code: "E0202",
        line: 2,
        column: 5,
        message: "only a call may be used as an expression statement",
        reason: "in Reef an expression statement must be a call to a function or to `print`; other expressions are not statements.",
        help: "print the string with `print(...);`, or remove the statement.",
    },
    Case {
        name: "not_int",
        source: "fn main() {\n    let x = !1;\n}\n",
        code: "E1104",
        line: 2,
        column: 13,
        message: "operator `!` cannot be applied to `Int`",
        reason: "the `!` operator requires an operand of type `Bool`.",
        help: "change the operand to `Bool`, because `!` is defined only on `Bool`.",
    },
    Case {
        name: "or_short_circuit_types",
        source: "fn main() {\n    let x = 1 || true;\n}\n",
        code: "E1104",
        line: 2,
        column: 15,
        message: "operator `||` cannot be applied to `Int` and `Bool`",
        reason: "the `||` operator requires two operands of type `Bool`.",
        help: "make both operands `Bool`; a comparison such as `0 < 1` produces a `Bool` from an `Int`.",
    },
    Case {
        name: "parenthesised_print_statement",
        source: "fn main() {\n    (print(1));\n}\n",
        code: "E0202",
        line: 2,
        column: 5,
        message: "only a call may be used as an expression statement",
        reason: "in Reef an expression statement must be a call to a function or to `print`; other expressions are not statements.",
        help: "remove the parentheses around the call; a call is a statement on its own.",
    },
    Case {
        name: "parenthesised_print_nested_statement",
        source: "fn main() {\n    ((print(1)));\n}\n",
        code: "E0202",
        line: 2,
        column: 5,
        message: "only a call may be used as an expression statement",
        reason: "in Reef an expression statement must be a call to a function or to `print`; other expressions are not statements.",
        help: "remove the parentheses around the call; a call is a statement on its own.",
    },
    Case {
        name: "parenthesised_string",
        source: "fn main() {\n    print((\"x\"));\n}\n",
        code: "E1109",
        line: 2,
        column: 12,
        message: "string literal used outside a `print` argument",
        reason: "a string literal is not a value in Reef and may appear only directly as an argument of `print`.",
        help: "move the string into a `print` argument, or use an `Int` or `Bool` value here.",
    },
    Case {
        name: "parenthesised_string_statement",
        source: "fn main() {\n    (\"x\");\n}\n",
        code: "E0202",
        line: 2,
        column: 5,
        message: "only a call may be used as an expression statement",
        reason: "in Reef an expression statement must be a call to a function or to `print`; other expressions are not statements.",
        help: "print the string with `print(...);`, or remove the statement.",
    },
    Case {
        name: "print_argument_unit_block",
        source: "fn main() {\n    print({ 1; });\n}\n",
        code: "E0201",
        line: 2,
        column: 11,
        message: "expected an expression, found `{`",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write an expression at this position, or remove the unexpected token.",
    },
    Case {
        name: "print_as_argument",
        source: "fn f(a: Int) { }\nfn main() {\n    f(print(1));\n}\n",
        code: "E1111",
        line: 3,
        column: 7,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it cannot be used where `Int` is required.",
        help: "keep the `print(...);` as a statement, then supply a value of type `Int` here.",
    },
    Case {
        name: "print_as_if_condition",
        source: "fn main() {\n    if print(1) { }\n}\n",
        code: "E1111",
        line: 2,
        column: 8,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it cannot be a condition.",
        help: "move the `print(...);` to a statement first, then give the condition a `Bool` expression such as `true`.",
    },
    Case {
        name: "print_as_nonunit_tail",
        source: "fn f() -> Int {\n    print(1);\n}\nfn main() { }\n",
        code: "E1107",
        line: 1,
        column: 4,
        message: "function `f` may complete without a value",
        reason: "the body declares the return type `Int` but can reach its closing brace, where it produces no value.",
        help: "add a tail expression of type `Int`, or make every path return a value.",
    },
    Case {
        name: "print_as_return",
        source: "fn f() -> Int {\n    return print(1);\n}\nfn main() { }\n",
        code: "E1111",
        line: 2,
        column: 12,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it cannot be used where `Int` is required.",
        help: "keep the `print(...);` as a statement, then return a value of type `Int`.",
    },
    Case {
        name: "print_as_return_unit_function",
        source: "fn f() {\n    return print(1);\n}\nfn main() { }\n",
        code: "E1111",
        line: 2,
        column: 12,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it cannot be used as the operand of `return`.",
        help: "keep the `print(...);` as a statement, then write `return;` without a value.",
    },
    Case {
        name: "print_as_tail",
        source: "fn f() -> Int {\n    print(1)\n}\nfn main() { }\n",
        code: "E1111",
        line: 2,
        column: 5,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it cannot be the tail of a function that returns `Int`.",
        help: "keep the `print(...);` as a statement, then give the function a tail value of type `Int` or an explicit `return`.",
    },
    Case {
        name: "print_as_value",
        source: "fn main() {\n    let x = print(1);\n}\n",
        code: "E1111",
        line: 2,
        column: 13,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it cannot initialize a variable.",
        help: "run the `print(...);` as a statement first, then initialize the variable with a value such as `0`.",
    },
    Case {
        name: "print_as_value_with_bad_argument",
        source: "fn main() {\n    let x: Int = print(missing);\n}\n",
        code: "E1001",
        line: 2,
        column: 24,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing = ...;` before this use, or fix the spelling.",
    },
    Case {
        name: "print_in_parens_with_bad_argument",
        source: "fn main() {\n    if (print(missing)) { }\n}\n",
        code: "E1001",
        line: 2,
        column: 15,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing = ...;` before this use, or fix the spelling, then remove the parentheses around the `print` and move the `print(...);` to a statement first and write a `Bool` condition such as `0 < 1`.",
    },
    Case {
        name: "print_as_while_condition",
        source: "fn main() {\n    while print(1) { }\n}\n",
        code: "E1111",
        line: 2,
        column: 11,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it cannot be a condition.",
        help: "move the `print(...);` to a statement first, then give the condition a `Bool` expression such as `true`.",
    },
    Case {
        name: "print_bad_operator",
        source: "fn main() {\n    print(1 + true);\n}\n",
        code: "E1104",
        line: 2,
        column: 13,
        message: "operator `+` cannot be applied to `Int` and `Bool`",
        reason: "the `+` operator requires two operands of type `Int`.",
        help: "make both operands `Int`; no operator in M1 accepts an `Int` and a `Bool` together.",
    },
    Case {
        name: "print_inside_print",
        source: "fn main() {\n    print(print(1));\n}\n",
        code: "E1111",
        line: 2,
        column: 11,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it may appear only as a statement or as the tail of a unit block.",
        help: "move the `print` to statement position, or remove it from this expression.",
    },
    Case {
        name: "print_inside_print_bad_argument",
        source: "fn main() {\n    print(print(missing));\n}\n",
        code: "E1001",
        line: 2,
        column: 17,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing = ...;` before this use, or fix the spelling.",
    },
    Case {
        name: "print_unit_call",
        source: "fn f() { }\nfn main() {\n    print(f());\n}\n",
        code: "E1105",
        line: 3,
        column: 11,
        message: "expression produces no value",
        reason: "the expression has type `()`, so it cannot be used where a value is required.",
        help: "call a function that returns a value here, or use this expression as a statement instead.",
    },
    Case {
        name: "redeclare_print_before_syntax_error",
        source: "fn print() {} fn main() { let x = ; }\n",
        code: "E0201",
        line: 1,
        column: 35,
        message: "expected an expression, found `;`",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write an expression at this position, or remove the unexpected token.",
    },
    Case {
        name: "redeclare_print",
        source: "fn print() { }\nfn main() { }\n",
        code: "E1003",
        line: 1,
        column: 4,
        message: "function `print` cannot be declared: the name is reserved for the builtin",
        reason: "the builtin `print` is not a user function and its name cannot be declared or shadowed.",
        help: "rename the function to another name.",
    },
    Case {
        name: "return_at_top_level",
        source: "return 1;\nfn main() { }\n",
        code: "E0201",
        line: 1,
        column: 1,
        message: "expected a function definition starting with `fn`, found `return`",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write a function definition starting with `fn` at this position, or remove the unexpected token.",
    },
    Case {
        name: "binary_result_in_tail",
        source: "fn f() -> Bool {
    1 + 2
}
fn main() { }
",
        code: "E1101",
        line: 2,
        column: 5,
        message: "type mismatch: expected `Bool`, found `Int`",
        reason: "a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.",
        help: "give the function a tail value of type `Bool` or an explicit `return`, because arithmetic produces an `Int`.",
    },
    Case {
        name: "parenthesised_return_binary_result",
        source: "fn f() -> Bool {
    return (1 + 2);
}
fn main() { }
",
        code: "E1101",
        line: 2,
        column: 12,
        message: "type mismatch: expected `Bool`, found `Int`",
        reason: "a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.",
        help: "return a value of type `Bool`, because arithmetic produces an `Int`.",
    },
    Case {
        name: "parenthesised_tail_binary_result",
        source: "fn f() -> Int {
    (true && false)
}
fn main() { }
",
        code: "E1101",
        line: 2,
        column: 5,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "give the function a tail value of type `Int` or an explicit `return`, because `&&` produces a `Bool`.",
    },
    Case {
        name: "return_call_wrong_type",
        source: "fn g() -> Bool { true }\nfn f() -> Int { return g(); }\nfn main() { }\n",
        code: "E1101",
        line: 2,
        column: 24,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "return_unit_call",
        source: "fn g() { }\nfn f() -> Int {\n    return g();\n}\nfn main() { }\n",
        code: "E1105",
        line: 3,
        column: 12,
        message: "expression produces no value",
        reason: "the expression has type `()`, so it cannot be used where `Int` is required.",
        help: "call the function as a statement first, then return a value of type `Int`.",
    },
    Case {
        name: "return_unit_call_in_unit_function",
        source: "fn g() { }\nfn f() {\n    return g();\n}\nfn main() { }\n",
        code: "E1105",
        line: 3,
        column: 12,
        message: "expression produces no value",
        reason: "the expression has type `()`, so it cannot be used as the operand of `return`.",
        help: "write `return;` without a value, or call the function as a statement before returning.",
    },
    Case {
        name: "return_value_in_unit_function",
        source: "fn f() {\n    return 1;\n}\nfn main() { }\n",
        code: "E1101",
        line: 2,
        column: 12,
        message: "type mismatch: expected `()`, found `Int`",
        reason: "a value of type `Int` cannot be used where `()` is required; Reef has no implicit conversions.",
        help: "write `return;` without a value, or declare the function with `-> Int` and give every completing path a value of that type.",
    },
    Case {
        name: "return_wrong_type",
        source: "fn f() -> Int {\n    return true;\n}\nfn main() { }\n",
        code: "E1101",
        line: 2,
        column: 12,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "set_bad_arg",
        source: "fn f(a: Bool) { }\nfn main() {\n    let x = 1;\n    print(x);\n    f(x);\n}\n",
        code: "E1101",
        line: 5,
        column: 7,
        message: "type mismatch: expected `Bool`, found `Int`",
        reason: "a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Bool`, or change the expected type to `Int`.",
    },
    Case {
        name: "string_as_argument",
        source: "fn f(s: Int) { }\nfn main() {\n    f(\"x\");\n}\n",
        code: "E1109",
        line: 3,
        column: 7,
        message: "string literal used outside a `print` argument",
        reason: "a string literal is not a value in Reef and may appear only directly as an argument of `print`.",
        help: "a string is not a value; print the text with `print(\"...\");` as a statement, then supply a value of type `Int` here.",
    },
    Case {
        name: "string_as_print_nested",
        source: "fn main() {\n    print(print(\"x\"));\n}\n",
        code: "E1111",
        line: 2,
        column: 11,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it may appear only as a statement or as the tail of a unit block.",
        help: "move the `print` to statement position, or remove it from this expression.",
    },
    Case {
        name: "string_assigned",
        source: "fn main() {\n    let mut a = 1;\n    a = \"x\";\n}\n",
        code: "E1109",
        line: 3,
        column: 9,
        message: "string literal used outside a `print` argument",
        reason: "a string literal is not a value in Reef and may appear only directly as an argument of `print`.",
        help: "a string is not a value; print the text with `print(\"...\");` as a statement, then supply a value of type `Int` here.",
    },
    Case {
        name: "string_condition",
        source: "fn main() {\n    while \"x\" { }\n}\n",
        code: "E1109",
        line: 2,
        column: 11,
        message: "string literal used outside a `print` argument",
        reason: "a string literal is not a value in Reef and may appear only directly as an argument of `print`.",
        help: "a string is not a value; print the text in a separate statement first, then write a `Bool` condition such as `0 < 1`.",
    },
    Case {
        name: "string_in_condition",
        source: "fn main() {\n    if \"x\" { }\n}\n",
        code: "E1109",
        line: 2,
        column: 8,
        message: "string literal used outside a `print` argument",
        reason: "a string literal is not a value in Reef and may appear only directly as an argument of `print`.",
        help: "a string is not a value; print the text in a separate statement first, then write a `Bool` condition such as `0 < 1`.",
    },
    Case {
        name: "string_returned",
        source: "fn f() -> Int {\n    return \"x\";\n}\nfn main() { }\n",
        code: "E1109",
        line: 2,
        column: 12,
        message: "string literal used outside a `print` argument",
        reason: "a string literal is not a value in Reef and may appear only directly as an argument of `print`.",
        help: "a string is not a value; print the text with `print(\"...\");` as a statement, then return a value of type `Int`.",
    },
    Case {
        name: "subtract_bools",
        source: "fn main() {\n    let x = true - false;\n}\n",
        code: "E1104",
        line: 2,
        column: 18,
        message: "operator `-` cannot be applied to `Bool` and `Bool`",
        reason: "the `-` operator requires two operands of type `Int`.",
        help: "write `==` or `!=` to compare the two `Bool` values, or replace both operands with `Int` values to do arithmetic.",
    },
    Case {
        name: "tab_in_string_error",
        source: "fn main() {\n    let x = \"a\\tb\";\n}\n",
        code: "E1109",
        line: 2,
        column: 13,
        message: "string literal used outside a `print` argument",
        reason: "a string literal is not a value in Reef and may appear only directly as an argument of `print`.",
        help: "a string is not a value; print the text with `print(\"...\");` as a statement first, then initialize the variable with a value such as `0`.",
    },
    Case {
        name: "tab_indent",
        source: "fn main() {\n\tlet x: Bool = 1;\n}\n",
        code: "E1101",
        line: 2,
        column: 16,
        message: "type mismatch: expected `Bool`, found `Int`",
        reason: "a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Bool`, or change the expected type to `Int`.",
    },
    Case {
        name: "tail_call_wrong_type",
        source: "fn g() -> Bool { true }\nfn f() -> Int { g() }\nfn main() { }\n",
        code: "E1101",
        line: 2,
        column: 17,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "tail_unit_call",
        source: "fn g() { }\nfn f() -> Int {\n    g()\n}\nfn main() { }\n",
        code: "E1105",
        line: 3,
        column: 5,
        message: "expression produces no value",
        reason: "the expression has type `()`, so it cannot be the tail of a function that returns `Int`.",
        help: "call the function as a statement first, then give the function a tail value of type `Int` or an explicit `return`.",
    },
    Case {
        name: "tail_wrong_type",
        source: "fn f() -> Int {\n    true\n}\nfn main() { }\n",
        code: "E1101",
        line: 2,
        column: 5,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "too_few_arguments",
        source: "fn f(a: Int, b: Int) { }\nfn main() {\n    f();\n}\n",
        code: "E1103",
        line: 3,
        column: 5,
        message: "function `f` takes 2 arguments, found 0",
        reason: "the number of arguments in a call must equal the number of parameters in the declaration.",
        help: "pass exactly 2 arguments to `f`.",
    },
    Case {
        name: "too_many_arguments",
        source: "fn f(a: Int) -> Int { a }\nfn main() {\n    print(f(1, 2));\n}\n",
        code: "E1103",
        line: 3,
        column: 11,
        message: "function `f` takes 1 argument, found 2",
        reason: "the number of arguments in a call must equal the number of parameters in the declaration.",
        help: "pass exactly 1 argument to `f`.",
    },
    Case {
        name: "unary_minus_of_bool_expr",
        source: "fn main() {\n    let x = -(1 < 2);\n}\n",
        code: "E1104",
        line: 2,
        column: 13,
        message: "operator `-` cannot be applied to `Bool`",
        reason: "the `-` operator requires an operand of type `Int`.",
        help: "replace the operand with the `Int` value to negate, such as a variable or a literal, because a `Bool` has no negated form.",
    },
    Case {
        name: "undefined_variable",
        source: "fn main() {\n    print(missing);\n}\n",
        code: "E1001",
        line: 2,
        column: 11,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing = ...;` before this use, or fix the spelling.",
    },
    Case {
        name: "undefined_variable_in_unit_tail_arithmetic",
        source: "fn main() { missing + 1 }\n",
        code: "E1001",
        line: 1,
        column: 13,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling, and print the result in a statement, because the block's value must be `()`.",
    },
    Case {
        name: "undefined_variable_in_print_comparison",
        source: "fn main() { print(missing == 1); }\n",
        code: "E1001",
        line: 1,
        column: 19,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling.",
    },
    Case {
        name: "undefined_variable_in_unit_tail_comparison",
        source: "fn main() { missing == 1 }\n",
        code: "E1001",
        line: 1,
        column: 13,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling, and print the result in a statement, because the block's value must be `()`.",
    },
    Case {
        name: "undefined_variable_in_value_tail_comparison",
        source: "fn f() -> Int { missing == 1 }\nfn main() { }\n",
        code: "E1001",
        line: 1,
        column: 17,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling, and give the function a tail value of type `Int` instead of the comparison, because a comparison produces a `Bool`.",
    },
    Case {
        name: "unexpected_char",
        source: "fn main() {\n    @\n}\n",
        code: "E0101",
        line: 2,
        column: 5,
        message: "unexpected character `@`",
        reason: "this character is not part of a Reef token, a string literal, or a comment.",
        help: "remove the character, or put the text in a string literal or a `//` comment.",
    },
    Case {
        name: "unicode_identifier",
        source: "fn main() {\n    let café = 1; let x: Bool = café;\n}\n",
        code: "E1101",
        line: 2,
        column: 33,
        message: "type mismatch: expected `Bool`, found `Int`",
        reason: "a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Bool`, or change the expected type to `Int`.",
    },
    Case {
        name: "unicode_in_string",
        source: "fn main() {\n    print(\"日本語\"); @\n}\n",
        code: "E0101",
        line: 2,
        column: 19,
        message: "unexpected character `@`",
        reason: "this character is not part of a Reef token, a string literal, or a comment.",
        help: "remove the character, or put the text in a string literal or a `//` comment.",
    },
    Case {
        name: "unicode_string_message",
        source: "fn main() {\n    let x = \"日本語\";\n}\n",
        code: "E1109",
        line: 2,
        column: 13,
        message: "string literal used outside a `print` argument",
        reason: "a string literal is not a value in Reef and may appear only directly as an argument of `print`.",
        help: "a string is not a value; print the text with `print(\"...\");` as a statement first, then initialize the variable with a value such as `0`.",
    },
    Case {
        name: "unicode_undefined",
        source: "fn main() {\n    print(café);\n}\n",
        code: "E1001",
        line: 2,
        column: 11,
        message: "undefined variable `café`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let café = ...;` before this use, or fix the spelling.",
    },
    Case {
        name: "unknown_function",
        source: "fn main() {\n    missing();\n}\n",
        code: "E1002",
        line: 2,
        column: 5,
        message: "unknown function `missing`",
        reason: "a call must name a declared function, and no function of this name is declared in the program.",
        help: "declare the function at the top level, or fix the spelling of the name.",
    },
    Case {
        name: "unterminated_string",
        source: "fn main() {\n    print(\"oops);\n}\n",
        code: "E0102",
        line: 2,
        column: 11,
        message: "unterminated string literal",
        reason: "a string literal must end with a closing double quote on the same line it starts on.",
        help: "add the closing `\"` before the end of the line.",
    },
    Case {
        name: "variable_before_binding",
        source: "fn main() {\n    print(a);\n    let a = 1;\n}\n",
        code: "E1001",
        line: 2,
        column: 11,
        message: "undefined variable `a`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let a = ...;` before this use, or fix the spelling.",
    },
    Case {
        name: "variable_out_of_scope",
        source: "fn main() {\n    { let a = 1; }\n    print(a);\n}\n",
        code: "E1001",
        line: 3,
        column: 11,
        message: "undefined variable `a`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let a = ...;` before this use, or fix the spelling.",
    },
    Case {
        name: "while_expression_condition",
        source: "fn main() {\n    while 1 + 2 { }\n}\n",
        code: "E1102",
        line: 2,
        column: 11,
        message: "`while` condition must have type `Bool`, found `Int`",
        reason: "a condition decides whether a block runs, so it must be a `Bool`.",
        help: "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    },
    Case {
        name: "while_int_call_condition",
        source: "fn pick() -> Int { 1 }\nfn main() {\n    while pick() { }\n}\n",
        code: "E1102",
        line: 3,
        column: 11,
        message: "`while` condition must have type `Bool`, found `Int`",
        reason: "a condition decides whether a block runs, so it must be a `Bool`.",
        help: "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    },
    Case {
        name: "while_int_condition",
        source: "fn main() {\n    while 1 { }\n}\n",
        code: "E1102",
        line: 2,
        column: 11,
        message: "`while` condition must have type `Bool`, found `Int`",
        reason: "a condition decides whether a block runs, so it must be a `Bool`.",
        help: "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    },
    Case {
        name: "while_unit_condition",
        source: "fn f() { }\nfn main() {\n    while f() { }\n}\n",
        code: "E1102",
        line: 3,
        column: 11,
        message: "`while` condition must have type `Bool`, found `()`",
        reason: "a condition decides whether a block runs, so it must be a `Bool`.",
        help: "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    },
    // a binary result in a parenthesised group inside an
    // annotated let, an assignment, and a call argument is reported at the
    // outermost `(` of the group, not at the operator inside it. The
    // argument case is the first `(` of the argument, not the call's own
    // argument list. The last two are operand and condition checks that keep
    // their own positions: E1104 at the operator and E1102 at the condition's
    // `(`.
    Case {
        name: "let_parenthesised_binary_result",
        source: "fn main() { let n: Int = ((1 < 2)); }\n",
        code: "E1101",
        line: 1,
        column: 26,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "assign_parenthesised_binary_result",
        source: "fn main() { let mut n = 0; n = ((1 < 2)); }\n",
        code: "E1101",
        line: 1,
        column: 32,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "argument_parenthesised_binary_result",
        source: "fn main() { take(((1 < 2))); }\nfn take(x: Int) {}\n",
        code: "E1101",
        line: 1,
        column: 18,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int`, or change the expected type to `Bool`.",
    },
    Case {
        name: "let_parenthesised_add_bool",
        source: "fn main() { let n: Int = ((1 + true)); }\n",
        code: "E1104",
        line: 1,
        column: 30,
        message: "operator `+` cannot be applied to `Int` and `Bool`",
        reason: "the `+` operator requires two operands of type `Int`.",
        help: "make both operands `Int`; no operator in M1 accepts an `Int` and a `Bool` together.",
    },
    Case {
        name: "if_parenthesised_add_condition",
        source: "fn main() { if (1 + 2) {} }\n",
        code: "E1102",
        line: 1,
        column: 16,
        message: "`if` condition must have type `Bool`, found `Int`",
        reason: "a condition decides whether a block runs, so it must be a `Bool`.",
        help: "write a comparison such as `0 < 1`, or use a variable of type `Bool`.",
    },
];

/// Case names exercised by one grouped diagnostic test.
const LEXICAL_ERRORS: &[&str] = &[
    "dangling_escape_string",
    "invalid_escape",
    "unexpected_char",
    "unicode_in_string",
    "unterminated_string",
];

/// Case names exercised by one grouped diagnostic test.
const LOCATION_CASES: &[&str] = &[
    "crlf_line_endings",
    "tab_in_string_error",
    "tab_indent",
    "unicode_identifier",
    "unicode_string_message",
    "unicode_undefined",
];

/// Case names exercised by one grouped diagnostic test.
const INTEGER_LITERAL_CASES: &[&str] = &[
    "integer_much_too_large",
    "integer_negative_too_large",
    "integer_out_of_range_with_suffix",
    "integer_too_large",
    "invalid_integer_hex",
    "invalid_integer_keyword_suffix",
    "invalid_integer_suffix",
    "invalid_integer_unicode_suffix",
];

/// Case names exercised by one grouped diagnostic test.
const SYNTAX_ERRORS: &[&str] = &[
    "expression_statement_in_block",
    "redeclare_print_before_syntax_error",
    "main_unit_return",
    "missing_closing_brace",
    "missing_closing_paren",
    "missing_expression",
    "non_call_statement",
    "non_call_statement_string",
    "parenthesised_print_nested_statement",
    "parenthesised_print_statement",
    "parenthesised_string_statement",
];

/// Case names exercised by one grouped diagnostic test.
const DECLARATION_ERRORS: &[&str] = &[
    "duplicate_after_main",
    "duplicate_function",
    "duplicate_parameter",
    "duplicate_without_main",
    "fn_named_print_with_param",
    "nested_function",
    "redeclare_print",
];

/// Case names exercised by one grouped diagnostic test.
const MAIN_ERRORS: &[&str] = &[
    "empty_file",
    "main_with_bool_return",
    "main_with_int_return",
    "main_with_parameter",
    "missing_main",
    "missing_main_before_duplicate_parameter",
];

/// Case names exercised by one grouped diagnostic test.
const UNDEFINED_VARIABLE_CASES: &[&str] = &[
    "undefined_variable",
    "undefined_variable_in_unit_tail_arithmetic",
    "undefined_variable_in_print_comparison",
    "undefined_variable_in_unit_tail_comparison",
    "undefined_variable_in_value_tail_comparison",
];

/// Case names exercised by one grouped diagnostic test.
const NAME_ERRORS: &[&str] = &[
    "assignment_unknown_variable",
    "call_variable",
    "function_as_argument",
    "function_as_assignment_target",
    "function_as_value",
    "undefined_variable",
    "unknown_function",
    "variable_before_binding",
    "variable_out_of_scope",
];

/// Case names exercised by one grouped diagnostic test.
const LET_ERRORS: &[&str] = &[
    "let_bool_from_int",
    "let_int_from_bool",
    "let_string",
    "let_unit_call",
    "let_without_initializer",
    "let_without_equals_at_end_of_file",
    "nested_let_without_equals_at_end_of_file",
];

/// Case names exercised by one grouped diagnostic test.
const ASSIGNMENT_ERRORS: &[&str] = &[
    "assign_immutable",
    "assign_parameter",
    "assign_wrong_type",
    "assignment_unit",
    "string_assigned",
];

/// Case names exercised by one grouped diagnostic test.
const BAD_OPERATOR_TYPES: &[&str] = &[
    "add_int_bool",
    "add_unit_call",
    "and_bool_int",
    "compare_int_bool",
    "equality_int_bool",
    "negate_bool",
    "not_int",
    "or_short_circuit_types",
    "subtract_bools",
    "unary_minus_of_bool_expr",
];

/// Case names exercised by one grouped diagnostic test.
const NON_BOOL_CONDITION_CASES: &[&str] = &[
    "if_int_call_condition",
    "if_int_condition",
    "if_unit_condition",
];

/// Case names exercised by one grouped diagnostic test.
const WHILE_CONDITION_CASES: &[&str] = &[
    "condition_while_unit_call",
    "while_expression_condition",
    "while_int_call_condition",
    "while_int_condition",
    "while_unit_condition",
];

/// Case names exercised by one grouped diagnostic test.
const WRONG_ARG_COUNT_CASES: &[&str] = &[
    "argument_too_many_and_wrong_type",
    "argument_too_many_with_undefined_name",
    "too_few_arguments",
    "too_many_arguments",
];

/// Case names exercised by one grouped diagnostic test.
const CALL_ERRORS: &[&str] = &[
    "argument_unit",
    "argument_wrong_type",
    "first_argument_wrong_type",
    "set_bad_arg",
];

/// Case names exercised by one grouped diagnostic test.
const RETURN_ERRORS: &[&str] = &[
    "bare_return_in_int_fn",
    "binary_result_in_tail",
    "if_missing_else_value",
    "missing_return_value",
    "parenthesised_return_binary_result",
    "parenthesised_tail_binary_result",
    "print_as_nonunit_tail",
    "return_at_top_level",
    "return_call_wrong_type",
    "return_unit_call",
    "return_unit_call_in_unit_function",
    "return_value_in_unit_function",
    "return_wrong_type",
    "string_returned",
    "tail_call_wrong_type",
    "tail_unit_call",
    "tail_wrong_type",
];

/// Case names exercised by one grouped diagnostic test.
const PRINT_ERRORS: &[&str] = &[
    "assignment_print",
    "print_argument_unit_block",
    "print_as_argument",
    "print_as_if_condition",
    "print_as_return",
    "print_as_return_unit_function",
    "print_as_tail",
    "print_as_value",
    "print_as_value_with_bad_argument",
    "print_as_while_condition",
    "print_in_parens_with_bad_argument",
    "print_bad_operator",
    "print_inside_print",
    "print_unit_call",
    "string_as_print_nested",
];

/// Case names exercised by one grouped diagnostic test.
const STRING_OUTSIDE_PRINT_CASES: &[&str] = &[
    "let_string",
    "parenthesised_print_nested_statement",
    "parenthesised_string",
    "string_as_argument",
    "string_assigned",
    "string_condition",
    "string_in_condition",
    "string_returned",
];

/// Case names exercised by one grouped diagnostic test.
const LOOP_CONTROL_ERRORS: &[&str] = &[
    "break_in_helper_called_from_loop",
    "break_in_if_outside_loop",
    "break_outside_loop",
    "continue_in_if_outside_loop",
    "continue_outside_loop",
];

/// Returns the case called `name`, panicking when the table has no such case.
fn case_named(name: &str) -> &'static Case {
    CASES
        .iter()
        .find(|case| case.name == name)
        .unwrap_or_else(|| panic!("no diagnostic case named `{name}`"))
}

/// Expected text rendering of `case` when the source is named `case.rf`.
fn expected_text(case: &Case) -> String {
    format!(
        "case.rf:{}:{}: error[{}]: {}\n  = reason: {}\n  = help: {}\n",
        case.line, case.column, case.code, case.message, case.reason, case.help
    )
}

/// Quotes `text` as a JSON string the way the compact diagnostic format
/// does: only quote, backslash, and control characters are escaped, and
/// non-ASCII text stays as UTF-8.
fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            ch if (ch as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// Expected compact JSON rendering of `case` when the source is named
/// `case.rf`, with fields in the specified order.
fn expected_json(case: &Case) -> String {
    format!(
        "{{\"diagnostics\":[{{\"severity\":\"error\",\"code\":{},\"file\":\"case.rf\",\"line\":{},\"column\":{},\"message\":{},\"reason\":{},\"help\":{}}}]}}\n",
        json_string(case.code),
        case.line,
        case.column,
        json_string(case.message),
        json_string(case.reason),
        json_string(case.help)
    )
}

/// Builds `case` in a fresh directory using the text format (or the compact
/// JSON format when `json` is true) and checks the failed build's status,
/// streams, and leftover files. Returns the directory and the run.
fn run_case(tag: &str, case: &Case, json: bool) -> (TempDir, Run) {
    let dir = TempDir::new(tag);
    let input = write_source(&dir, "case.rf", case.source);
    let run = if json {
        reef(
            &dir,
            &["build", "--error-format=json", &input, "-o", "prog"],
        )
    } else {
        build(&dir, &input, "prog")
    };
    assert_eq!(
        run.status,
        1,
        "case `{}` should fail the build:\n{}",
        case.name,
        run.err()
    );
    assert_eq!(
        run.out(),
        "",
        "case `{}` wrote to standard output",
        case.name
    );
    assert!(
        !dir.join("prog").exists(),
        "case `{}` left an output program behind",
        case.name
    );
    assert_eq!(
        dir.entries(),
        vec!["case.rf".to_string()],
        "case `{}` left unexpected files behind",
        case.name
    );
    (dir, run)
}

/// Checks that `case` reports exactly its expected text diagnostic.
fn assert_text(case: &Case) {
    let (_dir, run) = run_case("diag-text", case, false);
    assert_eq!(
        run.err(),
        expected_text(case),
        "text diagnostic for case `{}`",
        case.name
    );
}

/// Asserts that `names` is non-empty, has no duplicates, and names only
/// cases in `CASES`.
fn check_group(names: &[&str]) {
    assert!(!names.is_empty(), "a diagnostic group must not be empty");
    let mut seen = HashSet::new();
    for name in names {
        assert!(seen.insert(*name), "duplicate case `{name}` in a group");
        let _ = case_named(name);
    }
}

/// Runs the text-format build for every case named in `names`.
fn assert_text_group(names: &[&str]) {
    check_group(names);
    for name in names {
        assert_text(case_named(name));
    }
}

/// Runs one golden fixture with `--error-format=json` when `json` is true
/// (text otherwise) and checks it against its expected rendering.
fn check_golden(fixture: &str, expected: &str, json: bool) {
    let dir = TempDir::new("golden");
    let input = copy_fixture(&dir, fixture);
    let run = if json {
        reef(
            &dir,
            &["build", "--error-format=json", &input, "-o", "prog"],
        )
    } else {
        build(&dir, &input, "prog")
    };
    let format = if json { "JSON" } else { "text" };
    assert_eq!(
        run.status,
        1,
        "{fixture} ({format}) did not fail the build:\n{}",
        run.err()
    );
    assert_eq!(
        run.out(),
        "",
        "{fixture} ({format}) wrote to standard output"
    );
    assert!(
        !dir.join("prog").exists(),
        "{fixture} ({format}) left an output program behind"
    );
    assert_eq!(run.err(), expected, "{fixture} ({format}) diagnostic");
    assert_eq!(
        dir.entries(),
        vec![fixture.to_string()],
        "{fixture} ({format}) left unexpected files"
    );
}

// REQ-001 to REQ-008: lexical errors and scalar-value source locations.

#[test]
fn lexical_errors() {
    assert_text_group(LEXICAL_ERRORS);
}

// REQ-002: diagnostic columns count Unicode scalar values, not bytes, and
// tabs count as one column each. CRLF line endings are handled as well.

#[test]
fn locations_use_columns_in_scalar_values() {
    assert_text_group(LOCATION_CASES);
}

// REQ-007: integer literals outside the signed 64-bit range, and malformed
// integer literals, are rejected by the lexer.

#[test]
fn integer_literal_out_of_range() {
    assert_text_group(INTEGER_LITERAL_CASES);
}

// REQ-010, REQ-012 to REQ-014, REQ-018, REQ-019: syntax errors.

#[test]
fn syntax_errors() {
    assert_text_group(SYNTAX_ERRORS);
}

// REQ-032, REQ-039: declaration checks for functions, parameters, and `print`.

#[test]
fn declaration_errors() {
    assert_text_group(DECLARATION_ERRORS);
}

// REQ-011, REQ-034: `main` must exist, take no parameters, and have no
// return type.

#[test]
fn main_errors() {
    assert_text_group(MAIN_ERRORS);
}

// REQ-025: name resolution errors.

#[test]
fn name_errors() {
    assert_text_group(NAME_ERRORS);
}

// REQ-025, REQ-073: undefined variable; golden text fixture.

#[test]
fn undefined_variable_golden() {
    assert_text_group(UNDEFINED_VARIABLE_CASES);
    check_golden(
        "err_undefined_variable.rf",
        concat!(
            "err_undefined_variable.rf:3:11: error[E1001]: undefined variable `missing`\n",
            "  = reason: no visible `let` binding or parameter has this name at this point in the program.\n",
            "  = help: declare the variable with `let missing = ...;` before this use, or fix the spelling.\n",
        ),
        false,
    );
}

// REQ-074: the same golden undefined-variable case in compact JSON.

#[test]
fn undefined_variable_json_golden() {
    check_golden(
        "err_undefined_variable.rf",
        "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E1001\",\"file\":\"err_undefined_variable.rf\",\"line\":3,\"column\":11,\"message\":\"undefined variable `missing`\",\"reason\":\"no visible `let` binding or parameter has this name at this point in the program.\",\"help\":\"declare the variable with `let missing = ...;` before this use, or fix the spelling.\"}]}\n",
        true,
    );
}

// REQ-023: `let` bindings need an initializer, a matching type, and a value.

#[test]
fn let_errors() {
    assert_text_group(LET_ERRORS);
}

// REQ-026: assignment rules.

#[test]
fn assignment_errors() {
    assert_text_group(ASSIGNMENT_ERRORS);
}

// REQ-021: operators reject operands of the wrong type in either position.

#[test]
fn bad_operator_types() {
    assert_text_group(BAD_OPERATOR_TYPES);
}

// REQ-028, REQ-073: `if` conditions must be `Bool`; golden text fixture.

#[test]
fn non_bool_condition_golden() {
    assert_text_group(NON_BOOL_CONDITION_CASES);
    check_golden(
        "err_non_bool_condition.rf",
        concat!(
            "err_non_bool_condition.rf:3:8: error[E1102]: `if` condition must have type `Bool`, found `Int`\n",
            "  = reason: a condition decides whether a block runs, so it must be a `Bool`.\n",
            "  = help: write a comparison such as `0 < 1`, or use a variable of type `Bool`.\n",
        ),
        false,
    );
}

// REQ-074: the same golden `if` condition case in compact JSON.

#[test]
fn non_bool_condition_json_golden() {
    check_golden(
        "err_non_bool_condition.rf",
        "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E1102\",\"file\":\"err_non_bool_condition.rf\",\"line\":3,\"column\":8,\"message\":\"`if` condition must have type `Bool`, found `Int`\",\"reason\":\"a condition decides whether a block runs, so it must be a `Bool`.\",\"help\":\"write a comparison such as `0 < 1`, or use a variable of type `Bool`.\"}]}\n",
        true,
    );
}

// REQ-029: `while` conditions are checked exactly like `if` conditions.

#[test]
fn while_condition_is_checked() {
    assert_text_group(WHILE_CONDITION_CASES);
}

// REQ-033, REQ-073: call arity errors; golden text fixture.

#[test]
fn wrong_arg_count_golden() {
    assert_text_group(WRONG_ARG_COUNT_CASES);
    check_golden(
        "err_wrong_arg_count.rf",
        concat!(
            "err_wrong_arg_count.rf:7:11: error[E1103]: function `add` takes 2 arguments, found 1\n",
            "  = reason: the number of arguments in a call must equal the number of parameters in the declaration.\n",
            "  = help: pass exactly 2 arguments to `add`.\n",
        ),
        false,
    );
}

// REQ-074: the same golden wrong-argument-count case in compact JSON.

#[test]
fn wrong_arg_count_json_golden() {
    check_golden(
        "err_wrong_arg_count.rf",
        "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E1103\",\"file\":\"err_wrong_arg_count.rf\",\"line\":7,\"column\":11,\"message\":\"function `add` takes 2 arguments, found 1\",\"reason\":\"the number of arguments in a call must equal the number of parameters in the declaration.\",\"help\":\"pass exactly 2 arguments to `add`.\"}]}\n",
        true,
    );
}

// REQ-033: argument type errors in calls.

#[test]
fn call_errors() {
    assert_text_group(CALL_ERRORS);
}

// REQ-031: return and tail-expression rules.

#[test]
fn return_errors() {
    assert_text_group(RETURN_ERRORS);
}

// REQ-060, REQ-066: `print` may only appear in statement or unit-tail
// position, and its arguments must be string literals, `Int`, or `Bool`.

#[test]
fn print_errors() {
    assert_text_group(PRINT_ERRORS);
}

// REQ-018, REQ-066, REQ-073: string literals are not values and may appear
// only directly as `print` arguments; golden text fixture.

#[test]
fn string_outside_print() {
    assert_text_group(STRING_OUTSIDE_PRINT_CASES);
    check_golden(
        "err_string_value.rf",
        concat!(
            "err_string_value.rf:3:13: error[E1109]: string literal used outside a `print` argument\n",
            "  = reason: a string literal is not a value in Reef and may appear only directly as an argument of `print`.\n",
            "  = help: a string is not a value; print the text with `print(\"...\");` as a statement first, then initialize the variable with a value such as `0`.\n",
        ),
        false,
    );
}

// REQ-074: the same golden string-outside-print case in compact JSON.

#[test]
fn string_outside_print_json_golden() {
    check_golden(
        "err_string_value.rf",
        "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E1109\",\"file\":\"err_string_value.rf\",\"line\":3,\"column\":13,\"message\":\"string literal used outside a `print` argument\",\"reason\":\"a string literal is not a value in Reef and may appear only directly as an argument of `print`.\",\"help\":\"a string is not a value; print the text with `print(\\\"...\\\");` as a statement first, then initialize the variable with a value such as `0`.\"}]}\n",
        true,
    );
}

// REQ-035: `break` and `continue` are only allowed inside a loop, and only
// the loops of the enclosing function bodies count.

#[test]
fn loop_control_errors() {
    assert_text_group(LOOP_CONTROL_ERRORS);
}

// REQ-020, REQ-073: a type mismatch in `let x: Bool = 1;` outside `main`;
// golden text fixture.

#[test]
fn type_mismatch_golden() {
    check_golden(
        "err_type_mismatch.rf",
        concat!(
            "err_type_mismatch.rf:3:19: error[E1101]: type mismatch: expected `Bool`, found `Int`\n",
            "  = reason: a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.\n",
            "  = help: change the expression to produce `Bool`, or change the expected type to `Int`.\n",
        ),
        false,
    );
}

// REQ-074: the same golden type-mismatch case in compact JSON.

#[test]
fn type_mismatch_json_golden() {
    check_golden(
        "err_type_mismatch.rf",
        "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E1101\",\"file\":\"err_type_mismatch.rf\",\"line\":3,\"column\":19,\"message\":\"type mismatch: expected `Bool`, found `Int`\",\"reason\":\"a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.\",\"help\":\"change the expression to produce `Bool`, or change the expected type to `Int`.\"}]}\n",
        true,
    );
}

// REQ-072, REQ-078: the nesting limit reports a diagnostic with the full
// three-part text form instead of ending the process.

/// Returns the source of a program nested one level past the parser's limit.
///
/// The deepest accepted value in a `let` initializer is the bound minus the
/// function body block and the initializer itself, so one more parenthesis is
/// the first refused level.
fn nesting_limit_source() -> String {
    let over = reef::parser::MAX_NESTING_DEPTH as usize - 1;
    let mut source = String::from("fn main() {\n    let x = ");
    source.push_str(&"(".repeat(over));
    source.push_str("true");
    source.push_str(&")".repeat(over));
    source.push_str(";\n}\n");
    source
}

#[test]
fn nesting_limit_reports_its_diagnostic() {
    let dir = TempDir::new("diag-nesting-limit");
    let source = nesting_limit_source();
    let input = write_source(&dir, "case.rf", &source);
    let run = reef(&dir, &["build", &input, "-o", "prog"]);
    let stderr = run.err();
    assert_eq!(run.status, 1, "stderr:\n{stderr}");
    assert_eq!(run.out(), "", "a diagnostic wrote to standard output");
    assert_eq!(
        stderr.lines().count(),
        3,
        "expected three lines: {stderr:?}"
    );
    // The diagnostic points at the opening parenthesis that would open the
    // level past the bound. The column is one-based, `    let x = ` is 12
    // characters, and the refused parenthesis is the last of the bound minus
    // one parentheses around the value.
    let column = "    let x = ".chars().count() + reef::parser::MAX_NESTING_DEPTH as usize - 1;
    // REQ-072 fixes the three-line form and REQ-075 keeps the text and JSON
    // renderings in step, so the whole line is checked, not just its prefix.
    assert_eq!(
        stderr,
        format!(
            concat!(
                "case.rf:2:{column}: error[E0204]: expression or block nests too deeply\n",
                "  = reason: the compiler parses at most {bound} nested expressions and blocks, which keeps its own stack bounded.\n",
                "  = help: simplify the expression, or split it into intermediate `let` bindings.\n",
            ),
            column = column,
            bound = reef::parser::MAX_NESTING_DEPTH,
        ),
        "unexpected diagnostic: {stderr:?}"
    );
    assert!(
        !dir.join("prog").exists(),
        "a rejected build wrote an output"
    );

    // The location is the opening parenthesis itself: whitespace after it
    // must not move the diagnostic to the first token inside the group.
    let spaced_source = nesting_limit_source().replacen("true", "\n    true", 1);
    let spaced = write_source(&dir, "spaced.rf", &spaced_source);
    let spaced_run = reef(&dir, &["build", &spaced, "-o", "prog"]);
    assert_eq!(spaced_run.status, 1, "stderr:\n{}", spaced_run.err());
    assert!(
        spaced_run
            .err()
            .starts_with(&format!("spaced.rf:2:{column}: error[E0204]")),
        "the diagnostic did not stay at the opening parenthesis:\n{}",
        spaced_run.err()
    );

    // REQ-075: the JSON form carries the same code, location, and three text
    // parts, so a JSON-only regression is caught too.
    let json_run = reef(
        &dir,
        &["build", "--error-format=json", &input, "-o", "prog"],
    );
    assert_eq!(json_run.status, 1, "stderr:\n{}", json_run.err());
    assert_eq!(json_run.out(), "", "a diagnostic wrote to standard output");
    let message = "expression or block nests too deeply";
    let reason = format!(
        "the compiler parses at most {bound} nested expressions and blocks, which keeps its own stack bounded.",
        bound = reef::parser::MAX_NESTING_DEPTH,
    );
    let help = "simplify the expression, or split it into intermediate `let` bindings.";
    assert_eq!(
        json_run.err(),
        format!(
            concat!(
                "{{\"diagnostics\":[{{\"severity\":\"error\",\"code\":\"E0204\",",
                "\"file\":\"case.rf\",\"line\":2,\"column\":{column},",
                "\"message\":{message},\"reason\":{reason},\"help\":{help}}}]}}\n",
            ),
            column = column,
            message = json_string(message),
            reason = json_string(&reason),
            help = json_string(help),
        ),
        "unexpected JSON diagnostic: {:?}",
        json_run.err()
    );
}

// REQ-041: the specification states the nesting bound and registers the code
// that reports it. The number and the code are frozen interface text, so they
// must match the compiler's constants; this check fails as soon as one side
// changes without the other.

#[test]
fn the_specification_states_the_nesting_bound() {
    let spec = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docs")
        .join("spec");
    let grammar = fs::read_to_string(spec.join("grammar.md")).expect("read grammar.md");
    let diagnostics = fs::read_to_string(spec.join("diagnostics.md")).expect("read diagnostics.md");
    let bound = reef::parser::MAX_NESTING_DEPTH;
    // The specification states the maximum accepted depth, and that the level
    // past it is the one refused. Compare with runs of whitespace collapsed, so
    // the check does not depend on where the paragraph wraps.
    let flat = grammar.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains(&format!(
            "accepts a program that reaches {bound} levels, and reports `E0204` at the first token that would open the {}th",
            bound + 1
        )),
        "grammar.md does not state the nesting bound {bound}"
    );
    assert!(
        grammar.contains("**REQ-041.**"),
        "grammar.md does not define REQ-041"
    );
    assert!(
        diagnostics.contains(&format!("| `{}` |", codes::E0204)),
        "diagnostics.md does not register {}",
        codes::E0204
    );
}

// REQ-042: a function declaration has a parameter-count limit, reported with
// a location at the first parameter past it, in the three-part text form and
// in JSON.

#[test]
fn parameter_limit_reports_its_diagnostic() {
    let dir = TempDir::new("diag-parameter-limit");
    let limit = reef::sema::MAX_FUNCTION_PARAMETERS as usize;
    let params = |n: usize| -> String {
        (0..n)
            .map(|i| format!("p{i}: Int"))
            .collect::<Vec<String>>()
            .join(", ")
    };
    let source = format!("fn f({}) {{ }}\nfn main() {{ }}\n", params(limit + 1));
    let input = write_source(&dir, "case.rf", &source);
    let run = reef(&dir, &["build", &input, "-o", "prog"]);
    let stderr = run.err();
    assert_eq!(run.status, 1, "stderr:\n{stderr}");
    assert_eq!(run.out(), "", "a diagnostic wrote to standard output");
    assert_eq!(
        stderr.lines().count(),
        3,
        "expected three lines: {stderr:?}"
    );

    // The diagnostic points at the first parameter past the limit.
    let needle = format!("p{limit}:");
    let column = source
        .find(&needle)
        .expect("the refused parameter is present")
        + 1;
    let message = format!(
        "function `f` declares {} parameters, more than the limit of {limit}",
        limit + 1
    );
    let reason = format!(
        "a function declaration may have at most {limit} parameters, the most the compiler can compile."
    );
    let help = "split the function into smaller functions, or pass fewer parameters.";
    assert_eq!(
        stderr,
        format!(
            "case.rf:1:{column}: error[E0205]: {message}\n  = reason: {reason}\n  = help: {help}\n"
        ),
        "unexpected diagnostic: {stderr:?}"
    );
    assert!(!dir.join("prog").exists());

    let json_run = reef(
        &dir,
        &["build", "--error-format=json", &input, "-o", "prog"],
    );
    assert_eq!(json_run.status, 1, "stderr:\n{}", json_run.err());
    assert_eq!(
        json_run.err(),
        format!(
            concat!(
                "{{\"diagnostics\":[{{\"severity\":\"error\",\"code\":\"E0205\",",
                "\"file\":\"case.rf\",\"line\":1,\"column\":{column},",
                "\"message\":{message},\"reason\":{reason},\"help\":{help}}}]}}\n",
            ),
            column = column,
            message = json_string(&message),
            reason = json_string(&reason),
            help = json_string(help),
        ),
        "unexpected JSON diagnostic: {:?}",
        json_run.err()
    );
}

// an end-of-file parameter list that reached the
// limit names the removal and keeps the message of the syntax position it
// stopped at.
#[test]
fn parameter_limit_completions_keep_their_position_messages() {
    let dir = TempDir::new("diag-parameter-limit-eof");
    let limit = reef::sema::MAX_FUNCTION_PARAMETERS as usize;
    let params = |n: usize| -> String {
        (0..n)
            .map(|i| format!("p{i}: Int"))
            .collect::<Vec<String>>()
            .join(", ")
    };
    let tail = "then write `)` to close the parameter list and `{ }` for the body at the end of the file; a function declaration may have at most 1024 parameters.";
    let cases = [
        (
            format!("fn f({},", params(limit)),
            "expected a parameter name, found end of file",
            format!("remove the `,` after the last parameter, {tail}"),
        ),
        (
            format!("fn f({}, p", params(limit)),
            "expected `:` after the parameter name, found end of file",
            format!("remove the `,` and the extra parameter past the limit of 1024, {tail}"),
        ),
        (
            format!("fn f({}, p:", params(limit)),
            "expected a type, `Int` or `Bool`, found end of file",
            format!("remove the `,` and the extra parameter past the limit of 1024, {tail}"),
        ),
        (
            format!("fn f({}, p: Int", params(limit)),
            "expected `)` after the parameter list, found end of file",
            format!("remove the extra parameters past the limit of 1024, {tail}"),
        ),
    ];
    let reason = "the grammar of Reef does not allow this token here.";
    let repaired = format!(
        "fn f({}) {{ }}
fn main() {{ }}
",
        params(limit)
    );
    assert!(
        library_diagnostic(&repaired).is_none(),
        "the completed limit-sized declaration checks"
    );
    for (source, message, help) in cases {
        let column = source.chars().count() as u64 + 1;
        let input = write_source(&dir, "limit.rf", &source);
        let run = reef(&dir, &["build", &input, "-o", "prog"]);
        let stderr = run.err();
        assert_eq!(run.status, 1, "stderr: {stderr:?}");
        assert_eq!(
            stderr,
            format!(
                "limit.rf:1:{column}: error[E0201]: {message}
  = reason: {reason}
  = help: {help}
"
            ),
            "text diagnostic for {message:?}"
        );
        let json_run = reef(
            &dir,
            &["build", "--error-format=json", &input, "-o", "prog"],
        );
        assert_eq!(
            json_run.err(),
            format!(
                "{{\"diagnostics\":[{{\"severity\":\"error\",\"code\":\"E0201\",\"file\":\"limit.rf\",\"line\":1,\"column\":{column},\"message\":{},\"reason\":{},\"help\":{}}}]}}\n",
                json_string(message),
                json_string(reason),
                json_string(&help),
            ),
            "JSON diagnostic for {message:?}"
        );
    }
}

// REQ-042: the specification states the parameter limit and registers E0205.

#[test]
fn the_specification_states_the_parameter_limit() {
    let spec = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docs")
        .join("spec");
    let semantics = fs::read_to_string(spec.join("semantics.md")).expect("read semantics.md");
    let diagnostics = fs::read_to_string(spec.join("diagnostics.md")).expect("read diagnostics.md");
    let limit = reef::sema::MAX_FUNCTION_PARAMETERS;
    let flat = semantics.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains(&format!("at most {limit} parameters")),
        "semantics.md does not state the parameter limit {limit}"
    );
    assert!(
        semantics.contains("**REQ-042.**"),
        "semantics.md does not define REQ-042"
    );
    assert!(
        diagnostics.contains(&format!("| `{}` |", codes::E0205)),
        "diagnostics.md does not register {}",
        codes::E0205
    );
}

// REQ-090: a text path escapes backslash, line feed, and carriage return so
// the three-line diagnostic and one-line driver error formats hold for any
// path; JSON keeps the raw path. A file name may contain a line feed only on
// Unix.

#[cfg(unix)]
#[test]
fn text_path_escapes_line_breaks() {
    let dir = TempDir::new("diag-path-escape");
    let name = "line\nbreak.rf";
    let source = "fn main() {\n    let x: Int = true;\n}\n";
    fs::write(dir.join(name), source).expect("write source");
    let run = reef(&dir, &["build", name, "-o", "prog"]);
    let stderr = run.err();
    assert_eq!(run.status, 1, "stderr: {stderr:?}");
    assert_eq!(
        stderr.lines().count(),
        3,
        "expected three lines: {stderr:?}"
    );
    assert!(
        stderr.starts_with("line\\nbreak.rf:2:18: error[E1101]: "),
        "text path was not escaped: {stderr:?}"
    );
    assert!(!dir.join("prog").exists());

    let json_run = reef(&dir, &["build", "--error-format=json", name, "-o", "prog"]);
    assert_eq!(json_run.status, 1, "stderr: {}", json_run.err());
    assert!(
        json_run.err().contains("\"file\":\"line\\nbreak.rf\""),
        "JSON keeps the raw path: {}",
        json_run.err()
    );
    assert_eq!(json_run.err().lines().count(), 1);

    // A driver error about a path with a line feed is still one line.
    let missing = reef(&dir, &["build", "no\nsuch.rf"]);
    assert_eq!(missing.status, 1);
    assert_eq!(missing.err().lines().count(), 1, "{}", missing.err());
    assert!(
        missing
            .err()
            .starts_with("error: cannot read `no\\nsuch.rf`: "),
        "driver error path was not escaped: {:?}",
        missing.err()
    );
}

#[test]
fn text_path_escape_is_reversible_and_plain_paths_are_unchanged() {
    assert_eq!(reef::diag::escape_text("a\\b"), "a\\\\b");
    assert_eq!(reef::diag::escape_text("a\nb"), "a\\nb");
    assert_eq!(reef::diag::escape_text("a\rb"), "a\\rb");
    assert_eq!(reef::diag::escape_text("plain.rf"), "plain.rf");
    assert_eq!(reef::diag::escape_text("sub/bad.rf"), "sub/bad.rf");
}

// REQ-033, REQ-071: a unit-valued call in a value position is E1105 at the
// start of the expression as written, including any parentheses around the
// call; the E1111 of a parenthesised print still points at the print
// keyword. Both text and JSON forms are checked.

#[test]
fn parenthesised_unit_calls_report_the_outer_expression_start() {
    let dir = TempDir::new("diag-paren-unit");
    let cases: &[(&str, &str, &str, usize)] = &[
        (
            "let",
            "fn g() {} fn main() { let x = ((g())); }",
            "E1105",
            31,
        ),
        (
            "argument",
            "fn g() {} fn main() { print((g())); }",
            "E1105",
            29,
        ),
        (
            "call-argument",
            "fn g() {} fn f(x: Int) {} fn main() { f((g())); }",
            "E1105",
            41,
        ),
        (
            "return",
            "fn g() {} fn main() { return ((g())); }",
            "E1105",
            30,
        ),
        (
            "parenthesised-print",
            "fn main() { let x = ((print(1))); }",
            "E1111",
            23,
        ),
    ];
    for (name, source, code, column) in cases {
        let input = write_source(&dir, &format!("{name}.rf"), source);
        let output = format!("{name}.out");
        let text = reef(&dir, &["build", &input, "-o", &output]);
        assert_eq!(text.status, 1, "{name}: stderr:\n{}", text.err());
        let want = format!("{name}.rf:1:{column}: error[{code}]: ");
        assert!(
            text.err().starts_with(&want),
            "{name}: expected prefix {want:?}, got {:?}",
            text.err()
        );
        assert_eq!(text.err().lines().count(), 3, "{name}: {:?}", text.err());

        let json = reef(
            &dir,
            &["build", "--error-format=json", &input, "-o", &output],
        );
        assert_eq!(json.status, 1, "{name}: stderr:\n{}", json.err());
        let json_prefix = format!(
            "{{\"diagnostics\":[{{\"severity\":\"error\",\"code\":\"{code}\",\"file\":\"{name}.rf\",\"line\":1,\"column\":{column},"
        );
        assert!(
            json.err().starts_with(&json_prefix),
            "{name}: unexpected JSON: {:?}",
            json.err()
        );
    }
}

// REQ-070, REQ-071, REQ-077: the first error is chosen by phase before source
// order: lexing runs over the whole file before parsing, parsing over the
// whole file before checking, and the same-file refusal before the source is
// read at all. Each case checks the status, the single error,
// and that an existing output keeps its content and mode.

#[test]
fn phase_order_decides_the_first_error() {
    let dir = TempDir::new("diag-phase-order");
    let sentinel = dir.join("prog");
    fs::write(&sentinel, b"keep\n").expect("write sentinel output");
    #[cfg(unix)]
    let sentinel_mode = {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&sentinel, fs::Permissions::from_mode(0o640))
            .expect("set sentinel mode");
        fs::metadata(&sentinel)
            .expect("sentinel metadata")
            .permissions()
            .mode()
            & 0o777
    };

    // A lexer error at the end of the file beats an earlier parse error. The
    // `@` is the 25th character of line 1.
    let lex_after_parse = "fn main() { let x = ; } @\n";
    write_source(&dir, "lex-after-parse.rf", lex_after_parse);
    for (json, extra) in [(false, None), (true, Some("--error-format=json"))] {
        let mut args = vec!["build", "lex-after-parse.rf", "-o", "prog"];
        if let Some(extra) = extra {
            args.push(extra);
        }
        let run = reef(&dir, &args);
        assert_eq!(run.status, 1, "{args:?}: {:?}", run.err());
        assert_eq!(run.out(), "", "{args:?}");
        if json {
            assert!(
                run.err().starts_with(
                    "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E0101\",\"file\":\"lex-after-parse.rf\",\"line\":1,\"column\":25,"
                ),
                "unexpected JSON: {:?}",
                run.err()
            );
            assert_eq!(run.err().matches('\n').count(), 1, "{:?}", run.err());
        } else {
            assert!(
                run.err().starts_with(
                    "lex-after-parse.rf:1:25: error[E0101]: unexpected character `@`\n"
                ),
                "unexpected text: {:?}",
                run.err()
            );
            assert_eq!(run.err().lines().count(), 3, "{:?}", run.err());
        }
        assert_eq!(
            fs::read(&sentinel).expect("read prog"),
            b"keep\n",
            "a failed build changed the existing output"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&sentinel)
                .expect("sentinel metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(
                mode, sentinel_mode,
                "a failed build changed the output mode"
            );
        }
    }

    // A parse error in a later function beats a type error in an earlier one.
    // The `;` is the 48th character of line 1.
    let parse_before_check = "fn main() { print(missing); } fn f() { let y = ; }\n";
    write_source(&dir, "parse-before-check.rf", parse_before_check);
    for (json, extra) in [(false, None), (true, Some("--error-format=json"))] {
        let mut args = vec!["build", "parse-before-check.rf", "-o", "prog"];
        if let Some(extra) = extra {
            args.push(extra);
        }
        let run = reef(&dir, &args);
        assert_eq!(run.status, 1, "{args:?}: {:?}", run.err());
        assert_eq!(run.out(), "", "{args:?}");
        if json {
            assert!(
                run.err().starts_with(
                    "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E0201\",\"file\":\"parse-before-check.rf\",\"line\":1,\"column\":48,"
                ),
                "unexpected JSON: {:?}",
                run.err()
            );
            assert_eq!(run.err().matches('\n').count(), 1, "{:?}", run.err());
        } else {
            assert!(
                run.err().starts_with(
                    "parse-before-check.rf:1:48: error[E0201]: expected an expression, found `;`\n"
                ),
                "unexpected text: {:?}",
                run.err()
            );
            assert_eq!(run.err().lines().count(), 3, "{:?}", run.err());
        }
        assert_eq!(
            fs::read(&sentinel).expect("read prog"),
            b"keep\n",
            "a failed build changed the existing output"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&sentinel)
                .expect("sentinel metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(
                mode, sentinel_mode,
                "a failed build changed the output mode"
            );
        }
    }

    // The same-file refusal is decided before the source is read, so an
    // output that is a hard link to an invalid UTF-8 source reports the
    // same-file driver error, not the unreadable-input one, in both formats;
    // the source bytes and the link stay as they were.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let invalid = {
            let mut bytes = b"fn main() {\n    // ".to_vec();
            bytes.push(0xFF);
            bytes.extend_from_slice(b"\n}\n");
            bytes
        };
        let source = dir.join("invalid.rf");
        fs::write(&source, &invalid).expect("write invalid UTF-8 source");
        let alias = dir.join("alias.rf");
        fs::hard_link(&source, &alias).expect("hard link the source");
        let before = fs::metadata(&source).expect("source metadata");
        assert_eq!(
            before.nlink(),
            2,
            "the output is not a hard link to the source"
        );
        for extra in [None, Some("--error-format=json")] {
            let mut args = vec!["build", "invalid.rf", "-o", "alias.rf"];
            if let Some(extra) = extra {
                args.push(extra);
            }
            let run = reef(&dir, &args);
            assert_eq!(run.status, 1, "{args:?}: {:?}", run.err());
            assert_eq!(run.out(), "", "{args:?}");
            assert_eq!(
                run.err(),
                "error: output path `alias.rf` is the same file as the input `invalid.rf`\n",
                "{args:?}: the same-file refusal must win over the unreadable source"
            );
            assert_eq!(
                fs::read(&source).expect("read source"),
                invalid,
                "the build changed the source bytes"
            );
            let after = fs::metadata(&alias).expect("alias metadata");
            assert_eq!(
                (after.dev(), after.ino()),
                (before.dev(), before.ino()),
                "the alias no longer names the source"
            );
            assert_eq!(after.nlink(), 2, "the hard link was replaced");
        }
        assert_eq!(
            dir.entries(),
            vec![
                "alias.rf",
                "invalid.rf",
                "lex-after-parse.rf",
                "parse-before-check.rf",
                "prog"
            ],
            "the refused build left unexpected files"
        );
    }
}

// REQ-072, REQ-079: every code in the registry is exercised by at least one
// case, and no case reports a code outside the registry.
//
// `E1108` applies to a `print` argument that is neither a string literal,
// an `Int`, nor a `Bool`. In M1 every expression has one of the three types
// `Int`, `Bool`, or unit, so the only way to reach that check is a unit
// argument, which the type checker reports as `E1105` before `E1108` can
// fire; `E1108` stays unreachable in M1 (recorded in
// `docs/spec/conformance.md`). Under the M2 edition a record value reaches
// it, and the M2 cases below exercise it together with the record
// diagnostics `E1010` to `E1014`, `E1115` to `E1121`, and the closed-sum
// diagnostics `E1015` to `E1021` and `E1122` to `E1129`, plus the
// typed-failure diagnostics `E1130` to `E1136` (RFC 0006 step 08).

fn over_generic_instances_source() -> String {
    let limit = reef::sema::MAX_GENERIC_INSTANCES;
    let mut src = String::from("fn id<T: Copy>(x: T) -> T { x }\n");
    for i in 0..=limit {
        src.push_str(&format!("record R{i} {{ v: Int }}\n"));
    }
    src.push_str("fn main() {\n");
    for i in 0..=limit {
        src.push_str(&format!("    let v{i} = id(R{i}(v: {i}));\n"));
    }
    src.push_str("    print(0);\n}\n");
    src
}

#[test]
fn every_registered_code_is_exercised() {
    let registry: &[&str] = codes::ALL;
    assert_eq!(registry.len(), 72, "the registry has 72 codes");
    let unique: HashSet<&str> = registry.iter().copied().collect();
    assert_eq!(unique.len(), registry.len(), "registry codes are unique");
    // The documented registry table in diagnostics.md must list exactly the
    // codes the compiler defines and the tests cover: adding a code to the
    // document alone, or forgetting to document one, fails here.
    let spec = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("docs/spec/diagnostics.md");
    let text = fs::read_to_string(&spec).expect("read diagnostics.md");
    let mut documented: HashSet<&str> = HashSet::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("| `E") else {
            continue;
        };
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.len() == 4 && rest[digits.len()..].starts_with("` |") {
            let code = &line[2 + 1..2 + 1 + 5];
            documented.insert(code);
        }
    }
    assert_eq!(
        documented.len(),
        72,
        "diagnostics.md should document 72 codes: {documented:?}"
    );
    let documented: HashSet<&str> = documented.into_iter().collect();
    let defined: HashSet<&str> = registry.iter().copied().collect();
    assert_eq!(
        documented, defined,
        "the diagnostics.md registry and the compiler codes differ"
    );
    // `E0204` and `E0205` are exercised by their own diagnostic tests
    // instead of the corpus table: their sources are generated from the
    // compiler's limits, which are not `const` data the table can hold.
    // `E0206`, `E1009`, `E1112`, `E1113` and `E1114` are M2-edition codes
    // that the M1 corpus cannot hold either, as are the record codes
    // `E1010` to `E1014`, `E1115` to `E1121`, the closed-sum codes
    // `E1015` to `E1021` and `E1122` to `E1129`, and the M2 `E1108` case.
    // Build those generated programs with the real binary and record the
    // code each reported, so deleting any test fails this coverage check
    // instead of passing on a hand-inserted constant.
    let mut covered: HashSet<String> = CASES.iter().map(|case| case.code.to_string()).collect();
    let dynamic_dir = TempDir::new("diag-dynamic-codes");
    let limit = reef::sema::MAX_FUNCTION_PARAMETERS as usize;
    let params: Vec<String> = (0..=limit).map(|i| format!("p{i}: Int")).collect();
    let over_params = format!("fn f({}) {{ }}\nfn main() {{ }}\n", params.join(", "));
    let record_limit = reef::sema::MAX_RECORD_FIELDS;
    let record_fields: Vec<String> = (0..=record_limit).map(|i| format!("f{i}: Int")).collect();
    let over_fields = format!(
        "record Big {{ {} }}\nfn main() {{ }}\n",
        record_fields.join(", ")
    );
    for (name, source, args) in [
        (
            "nesting.rf",
            nesting_limit_source(),
            &["build", "nesting.rf", "-o", "prog"][..],
        ),
        (
            "params.rf",
            over_params,
            &["build", "params.rf", "-o", "prog"][..],
        ),
        (
            "chained.rf",
            "fn main() { let x = 1 < 2 < 3; }\n".to_string(),
            &["build", "chained.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "duplicate.rf",
            "fn main() { let x = 1; let x = 2; }\n".to_string(),
            &["build", "duplicate.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "discarded.rf",
            "fn one() -> Int { 1 }\nfn main() { one(); }\n".to_string(),
            &["build", "discarded.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "if_missing_else.rf",
            "fn main() { let x = if true { 1 }; }\n".to_string(),
            &["build", "if_missing_else.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "if_branch_type.rf",
            "fn main() { let x = if true { 1 } else { false }; }\n".to_string(),
            &["build", "if_branch_type.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "record_duplicate.rf",
            "record P { x: Int }\nrecord P { y: Int }\nfn main() { }\n".to_string(),
            &["build", "record_duplicate.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "record_unknown_type.rf",
            "record P { x: Missing }\nfn main() { }\n".to_string(),
            &[
                "build",
                "record_unknown_type.rf",
                "--edition=m2",
                "-o",
                "prog",
            ][..],
        ),
        (
            "record_duplicate_field.rf",
            "record P { x: Int, x: Bool }\nfn main() { }\n".to_string(),
            &[
                "build",
                "record_duplicate_field.rf",
                "--edition=m2",
                "-o",
                "prog",
            ][..],
        ),
        (
            "record_cycle.rf",
            "record P { p: P }\nfn main() { }\n".to_string(),
            &["build", "record_cycle.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "record_limit.rf",
            over_fields,
            &["build", "record_limit.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "record_missing_field.rf",
            "record P { x: Int }\nfn main() { let p = P(); }\n".to_string(),
            &[
                "build",
                "record_missing_field.rf",
                "--edition=m2",
                "-o",
                "prog",
            ][..],
        ),
        (
            "record_field_order.rf",
            "record P { x: Int, y: Int }\nfn main() { let p = P(y: 1, x: 2); }\n".to_string(),
            &[
                "build",
                "record_field_order.rf",
                "--edition=m2",
                "-o",
                "prog",
            ][..],
        ),
        (
            "record_unknown_field.rf",
            "record P { x: Int }\nfn main() { let p = P(x: 1, z: 2); }\n".to_string(),
            &[
                "build",
                "record_unknown_field.rf",
                "--edition=m2",
                "-o",
                "prog",
            ][..],
        ),
        (
            "record_duplicate_init.rf",
            "record P { x: Int }\nfn main() { let p = P(x: 1, x: 2); }\n".to_string(),
            &[
                "build",
                "record_duplicate_init.rf",
                "--edition=m2",
                "-o",
                "prog",
            ][..],
        ),
        (
            "record_non_record_field.rf",
            "fn main() { let n = 1; let x = n.x; }\n".to_string(),
            &[
                "build",
                "record_non_record_field.rf",
                "--edition=m2",
                "-o",
                "prog",
            ][..],
        ),
        (
            "record_positional.rf",
            "record P { x: Int }\nfn main() { let p = P(1); }\n".to_string(),
            &[
                "build",
                "record_positional.rf",
                "--edition=m2",
                "-o",
                "prog",
            ][..],
        ),
        (
            "record_as_value.rf",
            "record P { x: Int }\nfn main() { let p = P; }\n".to_string(),
            &["build", "record_as_value.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "record_print.rf",
            "record P { x: Int }\nfn main() { let p = P(x: 1); print(p); }\n".to_string(),
            &["build", "record_print.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "variant_dup_case.rf",
            "variant V { A, A }\nfn main() { }\n".to_string(),
            &["build", "variant_dup_case.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "variant_option_name.rf",
            "variant Option { A }\nfn main() { }\n".to_string(),
            &["build", "variant_option_name.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "variant_case_shape.rf",
            "variant V { A }\nfn main() { let v = V::A(); }\n".to_string(),
            &["build", "variant_case_shape.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "variant_as_value.rf",
            "variant V { A }\nfn main() { let v = V; }\n".to_string(),
            &["build", "variant_as_value.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "variant_unknown_case.rf",
            "variant V { A }\nfn main() { let v = V::Z; }\n".to_string(),
            &["build", "variant_unknown_case.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "variant_cycle.rf",
            "variant V { A(V) }\nfn main() { }\n".to_string(),
            &["build", "variant_cycle.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "option_unresolved_type.rf",
            "fn main() { let x = Option::None; }\n".to_string(),
            &["build", "option_unresolved_type.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "match_pattern_type.rf",
            "variant V { A }\nfn main() { let v = V::A; match v { 1 => { 1 }, _ => { 2 } } }\n".to_string(),
            &["build", "match_pattern_type.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "match_redundant_arm.rf",
            "variant V { A, B }\nfn main() { let v = V::A; match v { V::A => { 1 }, V::A => { 2 } } }\n".to_string(),
            &["build", "match_redundant_arm.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "match_non_exhaustive.rf",
            "variant V { A, B }\nfn main() { let v = V::A; match v { V::A => { 1 } } }\n".to_string(),
            &["build", "match_non_exhaustive.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "match_wildcard_closed.rf",
            "variant V { A, B }\nfn main() { let v = V::A; match v { _ => { 1 } } }\n".to_string(),
            &["build", "match_wildcard_closed.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "match_unreachable_arm.rf",
            "fn main() { match 1 { _ => { 1 }, 2 => { 2 } } }\n".to_string(),
            &["build", "match_unreachable_arm.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "match_pattern_payload.rf",
            "variant V { A(Int), B }\nfn main() { let v = V::B; match v { V::A => { 1 }, V::B => { 2 } } }\n".to_string(),
            &["build", "match_pattern_payload.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "match_invalid_scrutinee.rf",
            "fn g() { }\nfn main() { match g() { _ => { 1 } } }\n".to_string(),
            &["build", "match_invalid_scrutinee.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "match_branch_type.rf",
            "fn main() { let x: Int = match 1 { 1 => { 1 }, _ => { true } }; print(x); }\n".to_string(),
            &["build", "match_branch_type.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "result_store.rf",
            "variant E { A }\nfn f() -> Result<Int, E> { Result::Ok(1) }\nfn main() { let x = f(); }\n".to_string(),
            &["build", "result_store.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "result_discard.rf",
            "variant E { A }\nfn f() -> Result<Int, E> { Result::Ok(1) }\nfn main() { discard f(); }\n".to_string(),
            &["build", "result_discard.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "result_question_operand.rf",
            "variant E { A }\nfn f() -> Result<Int, E> { let x = 1?; Result::Ok(x) }\nfn main() {}\n".to_string(),
            &["build", "result_question_operand.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "result_question_fn.rf",
            "variant E { A }\nfn p() -> Result<Int, E> { Result::Ok(1) }\nfn f() -> Int { p()? }\nfn main() {}\n".to_string(),
            &["build", "result_question_fn.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "result_error_domain.rf",
            "variant E { A }\nvariant F { B }\nfn p() -> Result<Int, E> { Result::Err(E::A) }\nfn f() -> Result<Int, F> { let x = p()?; Result::Ok(x) }\nfn main() {}\n".to_string(),
            &["build", "result_error_domain.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "result_infer.rf",
            "variant E { A }\nfn f() -> Int { Result::Ok(1) }\nfn main() {}\n".to_string(),
            &["build", "result_infer.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "result_args.rf",
            "fn f() -> Result<Int, Int> { Result::Ok(1) }\nfn main() {}\n".to_string(),
            &["build", "result_args.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "bound_body_op.rf",
            "fn f<T: Copy>(x: T) -> T { x + 1 }\nfn main() { print(f(1)); }\n".to_string(),
            &["build", "bound_body_op.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "bound_cannot_infer.rf",
            "fn f<T: Copy>(x: Int) -> Int { x }\nfn main() { print(f(1)); }\n".to_string(),
            &["build", "bound_cannot_infer.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "bound_mixed_types.rf",
            "fn choose<T: Copy>(a: T, b: T, f: Bool) -> T { if f { a } else { b } }\nfn main() { print(choose(1, true, true)); }\n".to_string(),
            &["build", "bound_mixed_types.rf", "--edition=m2", "-o", "prog"][..],
        ),
        (
            "bound_instance_limit.rf",
            over_generic_instances_source(),
            &["build", "bound_instance_limit.rf", "--edition=m2", "-o", "prog"][..],
        ),
    ] {
        write_source(&dynamic_dir, name, &source);
        let run = reef(&dynamic_dir, args);
        assert_eq!(run.status, 1, "{name} should be rejected:\n{}", run.err());
        let code = reported_code(&run);
        assert!(
            registry.contains(&code.as_str()),
            "{name} reported an unregistered code {code}"
        );
        assert!(
            covered.insert(code.clone()),
            "{name} reported {code}, already covered by a corpus case"
        );
    }
    let expected: HashSet<String> = registry.iter().map(|code| code.to_string()).collect();
    assert_eq!(
        covered, expected,
        "every registered code should be exercised by a corpus or M2 case"
    );
    let mut names = HashSet::new();
    for case in CASES {
        assert!(
            names.insert(case.name),
            "duplicate diagnostic case name `{}`",
            case.name
        );
        assert!(
            registry.contains(&case.code),
            "case `{}` uses unregistered code `{}`",
            case.name,
            case.code
        );
        assert!(
            case.name
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_'),
            "case name `{}` should be lowercase with underscores",
            case.name
        );
    }
    assert_eq!(names.len(), 143, "the diagnostic corpus has 143 cases");
    assert_eq!(CASES.len(), 143, "the case table has 143 rows");
}

/// Returns the diagnostic code shown on the first standard error line, such
/// as `E0204`, from a line shaped `file:line:column: error[CODE]: message`.
fn reported_code(run: &Run) -> String {
    let stderr = run.err();
    let first = stderr.lines().next().unwrap_or("");
    let rest = first
        .split_once("error[")
        .unwrap_or_else(|| panic!("no diagnostic code in {first:?}"))
        .1;
    let (code, _) = rest
        .split_once(']')
        .unwrap_or_else(|| panic!("unclosed diagnostic code in {first:?}"));
    code.to_string()
}

// REQ-072, REQ-078: each reported diagnostic is one header line and two
// indented parts: a reason sentence ending with a period and a help
// sentence ending with a period. The message is non-empty and has no final
// period; no internal compiler wording leaks into a diagnostic.

#[test]
fn every_diagnostic_has_three_parts() {
    for case in CASES {
        assert!(
            !case.message.is_empty(),
            "case `{}` has an empty message",
            case.name
        );
        assert!(
            !case.message.ends_with('.'),
            "message of `{}` should not end with a period",
            case.name
        );
        assert!(
            case.message
                .ends_with(|ch: char| ch.is_alphanumeric() || "`)\"'".contains(ch)),
            "message of `{}` should end with a word or quoted token",
            case.name
        );
        assert!(
            case.reason.ends_with('.'),
            "reason of `{}` should end with a period",
            case.name
        );
        assert!(
            case.help.ends_with('.'),
            "help of `{}` should end with a period",
            case.name
        );
        let (_dir, run) = run_case("diag-parts", case, false);
        let stderr = run.err();
        let lines: Vec<&str> = stderr.lines().collect();
        assert_eq!(
            lines.len(),
            3,
            "case `{}` should report exactly three lines: {stderr:?}",
            case.name
        );
        let header = format!(
            "case.rf:{}:{}: error[{}]: {}",
            case.line, case.column, case.code, case.message
        );
        assert_eq!(lines[0], header, "header line of case `{}`", case.name);
        assert_eq!(
            lines[1],
            format!("  = reason: {}", case.reason),
            "reason line of case `{}`",
            case.name
        );
        assert_eq!(
            lines[2],
            format!("  = help: {}", case.help),
            "help line of case `{}`",
            case.name
        );
        // A help or reason must not show an unsubstituted formatting
        // placeholder such as `{symbol}`: the braces around an identifier
        // are never part of Reef's prose, which writes code in backticks.
        // The scan reads a whole identifier so a leftover such as `{type2}`
        // or `{MAX}` is caught too.
        for (label, field) in [
            ("message", case.message),
            ("reason", case.reason),
            ("help", case.help),
        ] {
            assert!(
                !shows_unsubstituted_placeholder(field),
                "case `{}` {label} shows an unsubstituted placeholder: {field:?}",
                case.name
            );
        }
        let lower = stderr.to_ascii_lowercase();
        for leak in ["panicked", "backtrace", "internal compiler", "rustc"] {
            assert!(
                !lower.contains(leak),
                "case `{}` leaked `{leak}` into its diagnostic: {stderr:?}",
                case.name
            );
        }
    }
}

// REQ-071, REQ-074, REQ-075: every case renders the same diagnostic in text
// and in compact JSON, each exactly as specified, with the JSON fields in
// the fixed order `severity`, `code`, `file`, `line`, `column`, `message`,
// `reason`, `help`.

#[test]
fn text_and_json_agree_for_all_cases() {
    for case in CASES {
        let (_text_dir, text_run) = run_case("diag-agree-text", case, false);
        let text = text_run.err().to_string();
        assert_eq!(
            text,
            expected_text(case),
            "text diagnostic for `{}`",
            case.name
        );
        let (_json_dir, json_run) = run_case("diag-agree-json", case, true);
        let json = json_run.err().to_string();
        assert_eq!(
            json,
            expected_json(case),
            "JSON diagnostic for `{}`",
            case.name
        );
        // Cross-check that both renderings carry the same code, location, and
        // three text parts, independent of the expected-string helpers.
        assert!(
            json.starts_with("{\"diagnostics\":[{\"severity\":\"error\",\"code\":"),
            "JSON envelope for `{}`",
            case.name
        );
        let code_field = format!("\"code\":{}", json_string(case.code));
        let file_field = format!("\"file\":{}", json_string("case.rf"));
        let line_field = format!("\"line\":{},", case.line);
        let column_field = format!("\"column\":{},", case.column);
        let message_field = format!("\"message\":{}", json_string(case.message));
        let reason_field = format!("\"reason\":{}", json_string(case.reason));
        let help_field = format!("\"help\":{}", json_string(case.help));
        let mut at = 0;
        for field in [
            &code_field,
            &file_field,
            &line_field,
            &column_field,
            &message_field,
            &reason_field,
            &help_field,
        ] {
            let found = json[at..].find(field.as_str()).unwrap_or_else(|| {
                panic!(
                    "JSON for `{}` lacks field {field} in order: {json}",
                    case.name
                )
            });
            at += found + field.len();
        }
        let text_header = format!(
            "case.rf:{}:{}: error[{}]: {}\n",
            case.line, case.column, case.code, case.message
        );
        assert!(
            text.starts_with(&text_header),
            "text header for `{}`",
            case.name
        );
        assert!(
            json.ends_with("}]}\n"),
            "JSON terminator for `{}`",
            case.name
        );
        assert_eq!(
            json.matches("\"severity\"").count(),
            1,
            "one diagnostic in JSON for `{}`",
            case.name
        );
    }
}

// REQ-070: a program with two independent type errors reports only the first
// one and stops the build. The second error (`let b: Int = true;` on line 3)
// must never appear in either format.

#[test]
fn single_error_stops_build() {
    let case = Case {
        name: "single_error_stops_build",
        source: "fn main() {\n    let a: Bool = 1;\n    let b: Int = true;\n}\n",
        code: "E1101",
        line: 2,
        column: 19,
        message: "type mismatch: expected `Bool`, found `Int`",
        reason: "a value of type `Int` cannot be used where `Bool` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Bool`, or change the expected type to `Int`.",
    };
    let (_dir, run) = run_case("single-error-text", &case, false);
    let stderr = run.err().to_string();
    assert_eq!(stderr, expected_text(&case));
    assert_eq!(
        stderr.matches("error[").count(),
        1,
        "only the first error is reported: {stderr:?}"
    );
    assert!(
        !stderr.contains("line 3") && !stderr.contains(":3:"),
        "the second error leaked: {stderr:?}"
    );
    assert!(
        !stderr.to_ascii_lowercase().contains("found `Bool`"),
        "the second error leaked: {stderr:?}"
    );

    let (_json_dir, json_run) = run_case("single-error-json", &case, true);
    let json = json_run.err().to_string();
    assert_eq!(json, expected_json(&case));
    assert_eq!(
        json.matches("\"severity\"").count(),
        1,
        "exactly one JSON diagnostic: {json:?}"
    );
    assert!(
        json.contains("\"line\":2,\"column\":19,"),
        "first error location: {json:?}"
    );
    assert!(
        !json.contains("\"line\":3"),
        "the second error leaked into JSON: {json:?}"
    );
}

// The traceability table names the test that verifies each requirement. A
// reference that no longer names a real function is a record that misleads its
// reader, so every `tests/<file>.rs::<name>` and `<module>::tests::<name>`
// reference in conformance.md must resolve.

#[test]
fn the_conformance_table_names_only_existing_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let conformance =
        fs::read_to_string(root.join("docs/spec/conformance.md")).expect("read conformance.md");
    let mut checked = 0usize;
    let mut missing = Vec::new();
    for token in conformance
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != ':' && c != '.' && c != '/')
    {
        if token.contains(".rs::") {
            let (file, name) = token.split_once("::").expect("a token with .rs:: has ::");
            checked += 1;
            let path = root.join("compiler").join(file);
            match fs::read_to_string(&path) {
                Ok(text) if declares_test(&text, name) => {}
                _ => missing.push(token.to_string()),
            }
        } else if token.contains("::tests::") {
            let (module, name) = token
                .split_once("::tests::")
                .expect("a token with ::tests:: has it");
            if module.contains(':') || name.contains(':') {
                continue;
            }
            checked += 1;
            if !module_test_source(&root, module, name) {
                missing.push(token.to_string());
            }
        }
    }
    assert!(
        checked > 100,
        "the check must see the table's references: {checked}"
    );
    assert!(
        missing.is_empty(),
        "conformance.md names tests that do not exist: {missing:?}"
    );
}

// The traceability table and the normative text must agree: every
// \`**REQ-NNN.**\` definition in docs/spec/*.md (other than conformance.md)
// appears as exactly one row in conformance.md, and the table has no row for
// an undefined number. A deleted row or a mistyped number would otherwise
// silently drop a requirement.

#[test]
fn the_conformance_table_matches_the_requirements_in_the_spec() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let spec = root.join("docs/spec");
    let mut defined: HashMap<String, String> = HashMap::new();
    for entry in fs::read_dir(&spec).expect("read docs/spec") {
        let path = entry.expect("read entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name == "conformance.md" {
            continue;
        }
        let text = fs::read_to_string(&path).expect("read spec file");
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("**REQ-") {
                let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if digits.len() == 3 && rest[digits.len()..].starts_with(".**") {
                    let id = format!("REQ-{digits}");
                    if let Some(previous) = defined.insert(id.clone(), name.clone()) {
                        panic!("{id} is defined twice ({previous} and {name})");
                    }
                }
            }
        }
    }
    let conformance = fs::read_to_string(spec.join("conformance.md")).expect("read conformance.md");
    let mut rows: Vec<String> = Vec::new();
    for line in conformance.lines() {
        if let Some(rest) = line.strip_prefix("| `REQ-") {
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.len() == 3 && rest[digits.len()..].starts_with("` |") {
                rows.push(format!("REQ-{digits}"));
            }
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    for row in &rows {
        assert!(
            seen.insert(row.clone()),
            "conformance.md has more than one row for {row}"
        );
    }
    let missing: Vec<&String> = defined.keys().filter(|id| !seen.contains(*id)).collect();
    let extra: Vec<&String> = seen
        .iter()
        .filter(|id| !defined.contains_key(*id))
        .collect();
    assert!(
        missing.is_empty(),
        "requirements defined in the spec but missing from the table: {missing:?}"
    );
    assert!(
        extra.is_empty(),
        "table rows with no definition in the spec: {extra:?}"
    );
    assert!(
        defined.len() >= 70,
        "the check must see the spec's requirements: {}",
        defined.len()
    );

    // Every traceability row must name at least one well-formed test
    // reference in its verified-by cell, and every backticked token with `::`
    // in that cell must be one. A row whose only reference is malformed (such
    // as `bogus::missing`) still satisfies a non-empty check but resolves to
    // nothing; report it with its requirement id.
    let problems = row_reference_problems(&conformance);
    assert!(
        problems.is_empty(),
        "traceability rows with unusable test references: {problems:?}"
    );
}

/// Splits a traceability cell into the text of its backticked tokens.
fn backticked(cell: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut rest = cell;
    while let Some(start) = rest.find('`') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('`') else {
            break;
        };
        tokens.push(&after[..end]);
        rest = &after[end + 1..];
    }
    tokens
}

/// Returns whether `token` is a well-formed test reference: either
/// `tests/<file>.rs::<function>` or `<module>::tests::<function>`.
fn is_test_reference(token: &str) -> bool {
    let identifier = |text: &str| {
        !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let lower = |text: &str| {
        !text.is_empty()
            && text
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    if let Some((module, name)) = token.split_once("::tests::") {
        return lower(module) && identifier(name);
    }
    if let Some((file, name)) = token.split_once("::")
        && let Some(stem) = file
            .strip_prefix("tests/")
            .and_then(|rest| rest.strip_suffix(".rs"))
    {
        return lower(stem) && identifier(name);
    }
    false
}

/// The source file and function name a traceability reference names.
struct TestReference<'a> {
    file: std::path::PathBuf,
    name: &'a str,
}

/// Whether the unit tests of `module` (a `::tests::` conformance reference)
/// declare `name`, checking the single-file module `<module>.rs` and the
/// directory module `<module>/tests.rs` or `<module>/mod.rs`.
fn module_test_source(root: &Path, module: &str, name: &str) -> bool {
    let base = root.join("compiler/src");
    let candidates = [
        base.join(format!("{module}.rs")),
        base.join(module).join("tests.rs"),
        base.join(module).join("mod.rs"),
    ];
    candidates
        .iter()
        .any(|path| fs::read_to_string(path).is_ok_and(|text| declares_test(&text, name)))
}

/// Resolves `tests/<file>.rs::<name>` and `<module>::tests::<name>` against
/// the repository root. A reference in any other form resolves to this file,
/// which then has to declare the name; `is_test_reference` rejects the form
/// before this is reached.
fn test_reference<'a>(root: &Path, token: &'a str) -> TestReference<'a> {
    let name = token.rsplit("::").next().unwrap_or_default();
    if let Some((file, _)) = token.split_once("::")
        && file.starts_with("tests/")
        && file.ends_with(".rs")
    {
        let mut path = root.join("compiler");
        for part in file.split('/') {
            path = path.join(part);
        }
        return TestReference { file: path, name };
    }
    if let Some((module, _)) = token.split_once("::tests::") {
        let base = root.join("compiler/src");
        let candidates = [
            base.join(format!("{module}.rs")),
            base.join(module).join("tests.rs"),
            base.join(module).join("mod.rs"),
        ];
        let mut fallback = candidates[0].clone();
        for candidate in candidates {
            if let Ok(text) = fs::read_to_string(&candidate) {
                if declares_test(&text, name) {
                    return TestReference {
                        file: candidate,
                        name,
                    };
                }
                if fallback == candidates[0] && candidate != candidates[0] {
                    fallback = candidate;
                }
            }
        }
        return TestReference {
            file: fallback,
            name,
        };
    }
    TestReference {
        file: root.join("compiler").join("tests").join("diagnostics.rs"),
        name,
    }
}

/// Checks the verified-by cell of every traceability row. Each row must name
/// at least one well-formed test reference, and every backticked token that
/// contains `::` must be one; returns a description of each problem.
fn row_reference_problems(conformance: &str) -> Vec<String> {
    let mut problems = Vec::new();
    for line in conformance.lines() {
        let Some(rest) = line.strip_prefix("| `REQ-") else {
            continue;
        };
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.len() != 3 || !rest[digits.len()..].starts_with("` |") {
            continue;
        }
        let id = format!("REQ-{digits}");
        let cells: Vec<&str> = line.split('|').collect();
        let verified = cells.get(2).copied().unwrap_or("");
        let mut valid = 0usize;
        for token in backticked(verified) {
            if !token.contains("::") {
                continue;
            }
            if is_test_reference(token) {
                valid += 1;
            } else {
                problems.push(format!("{id} names malformed test reference `{token}`"));
            }
        }
        if valid == 0 {
            problems.push(format!("{id} names no well-formed test reference"));
        }
    }
    problems
}

// The per-row reference check must accept well-formed references, reject a
// row whose only reference is malformed, reject a malformed token even next
// to a valid one, and require at least one test reference (a fixture name
// alone does not resolve to a test).

#[test]
fn row_reference_check_rejects_malformed_entries() {
    let good =
        "| `REQ-003` | `lexer::tests::whitespace_separates_tokens`; `tests/e2e.rs::req_003` |";
    assert!(row_reference_problems(good).is_empty());

    let only_malformed = "| `REQ-003` | `bogus::missing` |";
    let problems = row_reference_problems(only_malformed);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].contains("REQ-003") && problems[0].contains("bogus::missing"));
    assert!(problems[1].contains("REQ-003") && problems[1].contains("no well-formed"));

    let mixed = "| `REQ-003` | `lexer::tests::whitespace_separates_tokens`; `bogus::missing` |";
    let problems = row_reference_problems(mixed);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("bogus::missing"));

    let fixture_only = "| `REQ-003` | `arith.rf` |";
    let problems = row_reference_problems(fixture_only);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("no well-formed"));
}

// Fixture ownership: a traceability cell that names a fixture file (such as
// `arith.rf`) right after a test must name it only beside a test whose body
// actually loads that fixture. A cell attributing a fixture to a test that
// does not read it misleads a reader looking for the coverage.

#[test]
fn the_conformance_table_attributes_fixtures_to_the_loading_test() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let conformance =
        fs::read_to_string(root.join("docs/spec/conformance.md")).expect("read conformance.md");
    let e2e = fs::read_to_string(root.join("compiler/tests/e2e.rs")).expect("read e2e.rs");
    // Record, for every test file, which fixture names each function body
    // passes to a fixture-loading helper. Comments and macro token trees are
    // dropped, so a fixture named only in a comment or inert macro text
    // cannot satisfy the check.
    let mut bodies: HashMap<(String, String), FixtureRecord> = HashMap::new();
    let e2e_key = root
        .join("compiler")
        .join("tests")
        .join("e2e.rs")
        .to_string_lossy()
        .into_owned();
    let e2e_bodies = fixture_mentions(&e2e);
    assert!(
        e2e_bodies.contains_key("req_053_add_sub_mul"),
        "the scan must find req_053_add_sub_mul"
    );
    for (name, body) in e2e_bodies {
        bodies.insert((e2e_key.clone(), name), body);
    }
    for file in ["cli.rs", "diagnostics.rs"] {
        let path = root.join("compiler/tests").join(file);
        let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {file}: {error}"));
        let key = path.to_string_lossy().into_owned();
        for (name, body) in fixture_mentions(&text) {
            bodies.insert((key.clone(), name), body);
        }
    }

    let mut checked_rows = 0;
    for line in conformance.lines() {
        let Some(rest) = line.strip_prefix("| `REQ-") else {
            continue;
        };
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.len() != 3 || !rest[digits.len()..].starts_with("` |") {
            continue;
        }
        let id = format!("REQ-{digits}");
        let cells: Vec<&str> = line.split('|').collect();
        let verified = cells.get(2).copied().unwrap_or("");
        // Walk the backticked tokens of the verified-by cell in order: a test
        // reference sets the current owner, and a fixture that follows it
        // must be loaded by that test's body. The owner is recorded as the
        // file and the name, so a reference to one test file cannot be
        // satisfied by a same-named function in another one.
        let mut last_test: Option<(String, String)> = None;
        for token in backticked(verified) {
            if token.ends_with(".rf") {
                let (file, owner) = last_test
                    .as_ref()
                    .map(|(file, name)| (file.as_str(), name.as_str()))
                    .unwrap_or(("", ""));
                let record = bodies.get(&(file.to_string(), owner.to_string()));
                let record = record.unwrap_or_else(|| {
                    panic!("row {id} attributes `{token}` to `{owner}`, which has no record")
                });
                assert!(
                    !record.unsupported,
                    "row {id} attributes `{token}` to `{owner}`, whose item boundary or name slot is not supported"
                );
                assert!(
                    record.names.contains(token),
                    "row {id} attributes `{token}` to `{owner}`, which does not load it: {record:?}"
                );
                checked_rows += 1;
            } else if token.contains("::") {
                let reference = test_reference(&root, token);
                let file = reference.file.to_string_lossy().into_owned();
                let name = reference.name.to_string();
                last_test = Some((file, name.clone()));
                assert!(
                    reference.file.is_file(),
                    "row {id} names `{token}`, whose source does not exist"
                );
                let text = fs::read_to_string(&reference.file).expect("read the named test source");
                assert!(
                    declares_test(&text, &name),
                    "row {id} names `{token}`, which is not a declared test"
                );
            }
        }
    }
    // The traceability table's own check must fail when a record is missing
    // or carries the unsupported marker, so a partial scan cannot pass.
    let missing = checked_record(
        "| `REQ-003` | `tests/e2e.rs::absent_owner` (`arith.rf`) |",
        &bodies,
        &root,
    );
    assert!(
        missing.contains("has no record"),
        "a missing owner must be reported: {missing:?}"
    );
    let mut unsupported_bodies: HashMap<(String, String), FixtureRecord> = HashMap::new();
    unsupported_bodies.insert(
        (e2e_key, "req_053_add_sub_mul".to_string()),
        FixtureRecord::unsupported(),
    );
    let unsupported = checked_record(
        "| `REQ-003` | `tests/e2e.rs::req_053_add_sub_mul` (`hello.rf`) |",
        &unsupported_bodies,
        &root,
    );
    assert!(
        unsupported.contains("not supported"),
        "an unsupported record must be rejected: {unsupported:?}"
    );
    assert!(
        checked_rows >= 10,
        "the check must see the labeled fixtures: {checked_rows}"
    );
}

/// Applies the traceability fixture check to one row and returns the panic
/// message when it rejects the row, or an empty string when it accepts it.
fn checked_record(
    row: &str,
    bodies: &HashMap<(String, String), FixtureRecord>,
    root: &Path,
) -> String {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let cells: Vec<&str> = row.split('|').collect();
        let verified = cells.get(2).copied().unwrap_or("");
        let mut last_test: Option<(String, String)> = None;
        for token in backticked(verified) {
            if token.ends_with(".rf") {
                let (file, owner) = last_test
                    .as_ref()
                    .map(|(file, name)| (file.as_str(), name.as_str()))
                    .unwrap_or(("", ""));
                let record = bodies
                    .get(&(file.to_string(), owner.to_string()))
                    .unwrap_or_else(|| {
                        panic!("attributes `{token}` to `{owner}`, which has no record")
                    });
                if record.unsupported {
                    panic!("attributes `{token}` to `{owner}`, whose record is not supported");
                }
                if !record.names.contains(token) {
                    panic!("attributes `{token}` to `{owner}`, which does not load it");
                }
            } else if token.contains("::") {
                let reference = test_reference(root, token);
                last_test = Some((
                    reference.file.to_string_lossy().into_owned(),
                    reference.name.to_string(),
                ));
            }
        }
    }));
    match outcome {
        Ok(()) => String::new(),
        Err(payload) => payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default(),
    }
}

/// Unicode XID_Start and XID_Continue ranges, inclusive, read from the
/// shared table `scripts/xid_ranges.txt` (generated from the unicode-ident
/// crate, Unicode 18.0.0). The Python scanner in `scripts/check_repo.py`
/// reads the same file, so both scanners agree on identifier characters
/// regardless of the toolchain's own Unicode version.
type XidRanges = (Vec<(u32, u32)>, Vec<(u32, u32)>);

fn xid_ranges() -> &'static XidRanges {
    static RANGES: std::sync::OnceLock<XidRanges> = std::sync::OnceLock::new();
    RANGES.get_or_init(|| {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("scripts")
            .join("xid_ranges.txt");
        let text = fs::read_to_string(&path).expect("read scripts/xid_ranges.txt");
        let mut start = Vec::new();
        let mut cont = Vec::new();
        let mut section: Option<&mut Vec<(u32, u32)>> = None;
        let mut declared: Option<usize> = None;
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("start ") {
                declared = Some(rest.parse().expect("start range count"));
                section = Some(&mut start);
                continue;
            }
            if let Some(rest) = line.strip_prefix("continue ") {
                assert_eq!(
                    declared,
                    Some(start.len()),
                    "xid_ranges.txt: start range count mismatch"
                );
                declared = Some(rest.parse().expect("continue range count"));
                section = Some(&mut cont);
                continue;
            }
            let (low, high) = line.split_once('-').expect("range pair");
            let entry = (
                u32::from_str_radix(low, 16).expect("range low"),
                u32::from_str_radix(high, 16).expect("range high"),
            );
            section
                .as_deref_mut()
                .expect("range before section")
                .push(entry);
        }
        assert_eq!(
            declared,
            Some(cont.len()),
            "xid_ranges.txt: continue range count mismatch"
        );
        (start, cont)
    })
}

fn in_ranges(ranges: &[(u32, u32)], ch: char) -> bool {
    let code = ch as u32;
    let index = ranges.partition_point(|&(low, _)| low <= code);
    index > 0 && code <= ranges[index - 1].1
}

/// Returns whether `ch` starts a Rust identifier: the shared Unicode
/// XID_Start table plus the underscore.
fn is_identifier_start(ch: char) -> bool {
    ch == '_' || in_ranges(&xid_ranges().0, ch)
}

/// Returns whether `ch` continues a Rust identifier: the shared Unicode
/// XID_Continue table plus the underscore.
fn is_identifier_continue(ch: char) -> bool {
    ch == '_' || in_ranges(&xid_ranges().1, ch)
}

/// One token of a lightly lexed Rust source: an identifier, a string
/// literal's contents, a single punctuation character, or another token
/// (numbers and unrecognized characters).
#[derive(Debug, Clone, PartialEq, Eq)]
enum RustToken {
    Ident(String),
    /// A raw identifier `r#keyword`: its logical name is the part after
    /// `r#`, while the token stays distinct from the keyword so `r#if!` is
    /// a macro name and not the `if` keyword.
    RawIdent(String),
    Str(String),
    /// A raw string `r"..."` / `r#"..."#`: its contents are literal, with
    /// no escape processing, so a raw and a cooked spelling of the same
    /// characters are different tokens.
    RawStr(String),
    Punct(char),
    Other,
}

/// Splits `text` into tokens, skipping Rust comments (line comments and
/// nested block comments) and character literals. An ordinary or byte/C
/// string literal is one `Str` token holding its raw contents (escapes are
/// decoded later, and only the simple set is accepted); a raw string is a
/// separate `RawStr` token whose contents are literal. A raw identifier
/// `r#keyword` is one `Ident` token distinct from the keyword.
///
/// Comments and the contents of literals never produce tokens, so a
/// `#[test]` or a function declaration written inside a comment or a
/// multi-line string cannot be mistaken for code.
fn lex_rust_tokens(text: &str) -> Vec<RustToken> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let ch = chars[index];
        if ch.is_whitespace() {
            index += 1;
            continue;
        }
        // A line comment runs to the end of the line.
        if ch == '/' && chars.get(index + 1) == Some(&'/') {
            while index < chars.len() && chars[index] != '\n' {
                index += 1;
            }
            continue;
        }
        // A block comment nests in Rust.
        if ch == '/' && chars.get(index + 1) == Some(&'*') {
            let mut depth = 1usize;
            index += 2;
            while index < chars.len() && depth > 0 {
                if chars[index] == '/' && chars.get(index + 1) == Some(&'*') {
                    depth += 1;
                    index += 2;
                } else if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
                    depth -= 1;
                    index += 2;
                } else {
                    index += 1;
                }
            }
            continue;
        }
        // A raw identifier `r#keyword` is one identifier token, distinct from
        // the keyword: `r#if!(...)` stays a macro call and does not hit the
        // keyword exclusions. Exactly one `#` opens a raw
        // identifier; `r#"` stays a raw string.
        if ch == 'r'
            && chars.get(index + 1) == Some(&'#')
            && chars.get(index + 2) != Some(&'#')
            && chars
                .get(index + 2)
                .is_some_and(|c| is_identifier_start(*c))
        {
            let start = index + 2;
            index += 2;
            while index < chars.len() && is_identifier_continue(chars[index]) {
                index += 1;
            }
            tokens.push(RustToken::RawIdent(chars[start..index].iter().collect()));
            continue;
        }
        // Raw strings: r"...", r#"..."#, br#"..."#, cr#"..."#.
        let raw_prefix = if ch == 'r' {
            Some(1usize)
        } else if (ch == 'b' || ch == 'c') && chars.get(index + 1) == Some(&'r') {
            Some(2usize)
        } else {
            None
        };
        if let Some(prefix) = raw_prefix {
            let mut hashes = 0usize;
            let mut cursor = index + prefix;
            while chars.get(cursor) == Some(&'#') {
                hashes += 1;
                cursor += 1;
            }
            if chars.get(cursor) == Some(&'"') {
                cursor += 1;
                let content_start = cursor;
                let mut content_end = chars.len();
                loop {
                    if cursor >= chars.len() {
                        break;
                    }
                    if chars[cursor] == '"' {
                        let mut check = cursor + 1;
                        let mut seen = 0usize;
                        while seen < hashes && chars.get(check) == Some(&'#') {
                            seen += 1;
                            check += 1;
                        }
                        if seen == hashes {
                            content_end = cursor;
                            cursor = check;
                            break;
                        }
                    }
                    cursor += 1;
                }
                tokens.push(RustToken::RawStr(
                    chars[content_start..content_end].iter().collect(),
                ));
                index = cursor;
                continue;
            }
        }
        // Ordinary and byte/C string literals, which may span lines and
        // contain escapes.
        if ch == '"' || ((ch == 'b' || ch == 'c') && chars.get(index + 1) == Some(&'"')) {
            let quote = if ch == '"' { index } else { index + 1 };
            let mut cursor = quote + 1;
            let content_start = cursor;
            let mut content_end = chars.len();
            while cursor < chars.len() {
                match chars[cursor] {
                    '\\' => cursor += 2,
                    '"' => {
                        content_end = cursor;
                        cursor += 1;
                        break;
                    }
                    _ => cursor += 1,
                }
            }
            tokens.push(RustToken::Str(
                chars[content_start..content_end].iter().collect(),
            ));
            index = cursor;
            continue;
        }
        // Byte character literals b'x' and b'\n'.
        if ch == 'b' && chars.get(index + 1) == Some(&'\'') {
            let mut cursor = index + 2;
            if chars.get(cursor) == Some(&'\\') {
                cursor += 2;
            } else {
                cursor += 1;
            }
            if chars.get(cursor) == Some(&'\'') {
                cursor += 1;
            }
            tokens.push(RustToken::Other);
            index = cursor;
            continue;
        }
        // Character literals (with escapes) are skipped; a `'` that does not
        // open a character literal is a lifetime or label and is skipped on
        // its own, so the identifier after it is still tokenized.
        if ch == '\'' {
            let mut cursor = index + 1;
            let mut closed = false;
            if chars.get(cursor) == Some(&'\\') {
                cursor += 2;
                let limit = (cursor + 8).min(chars.len());
                while cursor < limit && chars[cursor] != '\'' && chars[cursor] != '\n' {
                    cursor += 1;
                }
                if chars.get(cursor) == Some(&'\'') {
                    cursor += 1;
                    closed = true;
                }
            } else if cursor < chars.len()
                && chars[cursor] != '\''
                && chars.get(cursor + 1) == Some(&'\'')
            {
                cursor += 2;
                closed = true;
            }
            if closed {
                tokens.push(RustToken::Other);
                index = cursor;
            } else {
                // A lifetime or loop label apostrophe is kept as its own
                // token so `break 'outer || {}` can be told apart from
                // `break flag || {}`, a live disjunction.
                tokens.push(RustToken::Punct('\''));
                index += 1;
            }
            continue;
        }
        // A Rust identifier starts with a Unicode XID_Start character. That
        // set includes characters outside the alphabetic property, such as
        // U+2118 (SCRIPT CAPITAL P); missing them would tokenize a nested
        // `fn` name as punctuation and credit its loader to the enclosing
        // function.
        if is_identifier_start(ch) {
            let start = index;
            index += 1;
            while index < chars.len() && is_identifier_continue(chars[index]) {
                index += 1;
            }
            tokens.push(RustToken::Ident(chars[start..index].iter().collect()));
            continue;
        }
        if ch.is_ascii_digit() {
            while index < chars.len() && (chars[index].is_alphanumeric() || chars[index] == '_') {
                index += 1;
            }
            tokens.push(RustToken::Other);
            continue;
        }
        tokens.push(RustToken::Punct(ch));
        index += 1;
    }
    tokens
}

/// The fixture names one test body loads, as a set of complete decoded
/// spellings plus an independent unsupported flag.
///
/// A name is compared by whole-string equality, never as a substring of a
/// joined list: a literal like `other"hello.rf"` must not satisfy a row for
/// `hello.rf`. `unsupported` records an item boundary or a
/// name slot the scan could not resolve, which invalidates the whole record
/// instead of trusting a partial scan.
#[derive(Debug, Clone, Default)]
struct FixtureRecord {
    names: std::collections::HashSet<String>,
    unsupported: bool,
}

impl FixtureRecord {
    fn unsupported() -> Self {
        Self {
            names: std::collections::HashSet::new(),
            unsupported: true,
        }
    }

    fn loads(&self, fixture: &str) -> bool {
        !self.unsupported && self.names.contains(fixture)
    }
}

/// How an item's body starts after its signature.
enum BodyScan {
    Brace(usize),
    Declaration,
    Unsupported,
}

/// Returns whether `text` declares a test function named exactly `name`.
///
/// Only a `fn` item in item scope counts: the walk descends into `mod`
/// blocks and skips function bodies, other item bodies and macro token
/// trees, so a `#[test] fn <name>` written inside a string, a comment, a
/// macro invocation or another function is not a declaration. Attributes such as `#[cfg(unix)]` may
/// come before or after
/// `#[test]`, `pub`, `async` or `unsafe` may sit between the attributes and
/// `fn`, and a test disabled by a `cfg` that is always false does not run
/// and is not declared.
fn declares_test(text: &str, name: &str) -> bool {
    let tokens = lex_rust_tokens(text);
    declares_test_in(&tokens, 0, tokens.len(), name)
}

/// Walks the item scope `tokens[start..end]` for a test declaration.
fn declares_test_in(tokens: &[RustToken], start: usize, end: usize, name: &str) -> bool {
    let mut pending_test = false;
    let mut disabled = false;
    let mut i = start;
    while i < end {
        if tokens[i] == RustToken::Punct('#')
            && tokens.get(i + 1) == Some(&RustToken::Punct('!'))
            && tokens.get(i + 2) == Some(&RustToken::Punct('['))
            && let Some(close) = attribute_end(tokens, i + 1)
        {
            // An inner `#![cfg(...)]` applies to the enclosing module:
            // a cfg that is always false disables the whole scope.
            let attr = &tokens[i + 3..close];
            if cfg_definitely_false(attr) {
                return false;
            }
            i = close + 1;
            continue;
        }
        if tokens[i] == RustToken::Punct('#')
            && tokens.get(i + 1) == Some(&RustToken::Punct('['))
            && let Some(close) = attribute_end(tokens, i)
        {
            let attr = &tokens[i + 2..close];
            if attr == [RustToken::Ident("test".to_string())] {
                pending_test = true;
            }
            if cfg_definitely_false(attr) {
                disabled = true;
            }
            i = close + 1;
            continue;
        }
        // Visibility and function qualifiers sit between an attribute and
        // the `fn`, and must not clear a pending `#[cfg]` that disables the
        // item.
        if let RustToken::Ident(word) = &tokens[i] {
            if word == "pub" {
                i += 1;
                if tokens.get(i) == Some(&RustToken::Punct('('))
                    && let Some(after) = group_end(tokens, i)
                {
                    i = after;
                }
                continue;
            }
            if word == "unsafe" || word == "async" {
                i += 1;
                continue;
            }
        }
        if tokens[i] == RustToken::Ident("fn".to_string()) {
            let is_declaration = pending_test
                && !disabled
                && i + 2 < end
                && matches!(&tokens[i + 1], RustToken::Ident(found) | RustToken::RawIdent(found) if found == name)
                && tokens[i + 2] == RustToken::Punct('(');
            if is_declaration {
                return true;
            }
            pending_test = false;
            disabled = false;
            if matches!(
                tokens.get(i + 1),
                Some(RustToken::Ident(_) | RustToken::RawIdent(_))
            ) {
                match item_body_brace(tokens, i + 2) {
                    BodyScan::Brace(open) => {
                        if let Some(after) = group_end(tokens, open) {
                            i = after;
                            continue;
                        }
                        return false;
                    }
                    BodyScan::Declaration => {
                        i += 1;
                        continue;
                    }
                    BodyScan::Unsupported => return false,
                }
            }
            i += 1;
            continue;
        }
        if tokens[i] == RustToken::Ident("mod".to_string())
            && let Some(RustToken::Ident(_) | RustToken::RawIdent(_)) = tokens.get(i + 1)
            && tokens.get(i + 2) == Some(&RustToken::Punct('{'))
            && let Some(after) = group_end(tokens, i + 2)
        {
            if !disabled && declares_test_in(tokens, i + 3, after - 1, name) {
                return true;
            }
            pending_test = false;
            disabled = false;
            i = after;
            continue;
        }
        if let RustToken::Ident(_) | RustToken::RawIdent(_) = &tokens[i]
            && let Some(after) = macro_token_tree_end(tokens, i)
        {
            pending_test = false;
            disabled = false;
            i = after;
            continue;
        }
        if matches!(
            tokens[i],
            RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{')
        ) && let Some(after) = group_end(tokens, i)
        {
            // An item body or another group between attributes and a
            // `fn` means the attributes did not belong to that `fn`.
            pending_test = false;
            disabled = false;
            i = after;
            continue;
        }
        pending_test = false;
        disabled = false;
        i += 1;
    }
    false
}

/// Returns the index of the `]` closing the attribute that opens at `hash`.
fn attribute_end(tokens: &[RustToken], hash: usize) -> Option<usize> {
    let mut j = hash + 2;
    let mut depth = 1usize;
    while j < tokens.len() && depth > 0 {
        match &tokens[j] {
            RustToken::Punct('[') => depth += 1,
            RustToken::Punct(']') => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// Returns whether an attribute is a `cfg` that is always false, such as
/// `cfg(any())`, `cfg(false)` or `cfg(all(unix, any()))`.
///
/// Predicates that depend on the target or the build configuration are
/// unknown and treated as enabled: a `#[cfg(unix)] #[test]` is a real test
/// even though it does not run on every host.
fn cfg_definitely_false(attr: &[RustToken]) -> bool {
    match attr.first() {
        Some(RustToken::Ident(word)) if word == "cfg" => {
            if attr.get(1) != Some(&RustToken::Punct('(')) {
                return false;
            }
            let Some(close) = group_end(attr, 1) else {
                return false;
            };
            if attr[close..]
                .iter()
                .any(|token| token != &RustToken::Punct(','))
            {
                return false;
            }
            cfg_expr(&attr[2..close - 1]) == Some(false)
        }
        // `#[cfg_attr(cond, cfg(...))]` applies its attribute when `cond` is
        // statically true; an unknown condition is treated as enabled.
        Some(RustToken::Ident(word)) if word == "cfg_attr" => {
            if attr.get(1) != Some(&RustToken::Punct('(')) {
                return false;
            }
            let Some(close) = group_end(attr, 1) else {
                return false;
            };
            if close != attr.len() {
                return false;
            }
            let items = split_cfg_items(&attr[2..close - 1]);
            if items.len() < 2 {
                return false;
            }
            if cfg_expr(items[0]) != Some(true) {
                return false;
            }
            items[1..].iter().any(|item| cfg_definitely_false(item))
        }
        _ => false,
    }
}

/// Evaluates a `cfg` predicate when its truth is known: `all()`, `any()`,
/// `not()`, `true` and `false` are understood; any other predicate is
/// unknown because it depends on the target or the build configuration.
fn cfg_expr(tokens: &[RustToken]) -> Option<bool> {
    // A single optional trailing comma is valid in a cfg pattern and in a
    // bare boolean: `cfg(false,)` is still always false.
    let tokens = match tokens.last() {
        Some(RustToken::Punct(',')) => &tokens[..tokens.len() - 1],
        _ => tokens,
    };
    let (word, rest) = match tokens.split_first() {
        Some((RustToken::Ident(word), rest)) => (word.as_str(), rest),
        _ => return None,
    };
    if rest.is_empty() {
        return match word {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        };
    }
    if rest.first() != Some(&RustToken::Punct('(')) {
        return None;
    }
    let close = group_end(rest, 0)?;
    if rest[close..]
        .iter()
        .any(|token| token != &RustToken::Punct(','))
    {
        return None;
    }
    let inner = &rest[1..close - 1];
    match word {
        "all" => {
            let mut unknown = false;
            for item in split_cfg_items(inner) {
                if item.is_empty() {
                    continue;
                }
                match cfg_expr(item) {
                    Some(false) => return Some(false),
                    Some(true) => {}
                    None => unknown = true,
                }
            }
            if unknown { None } else { Some(true) }
        }
        "any" => {
            let mut unknown = false;
            for item in split_cfg_items(inner) {
                if item.is_empty() {
                    continue;
                }
                match cfg_expr(item) {
                    Some(true) => return Some(true),
                    Some(false) => {}
                    None => unknown = true,
                }
            }
            if unknown { None } else { Some(false) }
        }
        "not" => {
            let mut only: Option<&[RustToken]> = None;
            let mut count = 0usize;
            for item in split_cfg_items(inner) {
                if item.is_empty() {
                    continue;
                }
                count += 1;
                only = Some(item);
            }
            if count != 1 {
                return None;
            }
            cfg_expr(only?).map(|value| !value)
        }
        _ => None,
    }
}

/// Splits the inside of a `cfg` list at its top-level commas.
fn split_cfg_items(tokens: &[RustToken]) -> Vec<&[RustToken]> {
    let mut items = Vec::new();
    let mut start = 0usize;
    let mut index = 0usize;
    while index < tokens.len() {
        match &tokens[index] {
            RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => {
                if let Some(after) = group_end(tokens, index) {
                    index = after;
                    continue;
                }
            }
            RustToken::Punct(',') => {
                items.push(&tokens[start..index]);
                start = index + 1;
            }
            _ => {}
        }
        index += 1;
    }
    if start < tokens.len() || !items.is_empty() {
        items.push(&tokens[start..]);
    }
    items
}

/// Returns the index just past the delimited group that opens at `open`.
///
/// `(`/`)`, `[`/`]` and `{`/`}` are matched separately, so an unbalanced
/// delimiter of another kind inside the group cannot end it early.
fn group_end(tokens: &[RustToken], open: usize) -> Option<usize> {
    let opener = match tokens.get(open) {
        Some(RustToken::Punct(ch)) => *ch,
        _ => return None,
    };
    let closer = match opener {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        _ => return None,
    };
    let mut depth = 0usize;
    let mut index = open;
    while index < tokens.len() {
        match &tokens[index] {
            RustToken::Punct(ch) if *ch == opener => depth += 1,
            RustToken::Punct(ch) if *ch == closer => {
                depth -= 1;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

/// Parses the signature of the `fn` whose name sits at `start - 1` (the `fn`
/// keyword is at `start - 2`) and reports how its body starts.
///
/// The signature is read by groups only: parameters in `( ... )`, generic
/// parameters in `< ... >` and any delimited group in a type are skipped as
/// wholes. Operators inside a type (`<<`, `>>`), a macro call in a return
/// type (`-> unit!{}`) and a const generic argument (`Tag<{ 1 + 1 }>`)
/// therefore cannot open or close the body. A signature
/// that ends without a body brace or a declaration semicolon is reported as
/// unsupported rather than guessed at.
fn item_body_brace(tokens: &[RustToken], start: usize) -> BodyScan {
    let mut index = start;
    while index < tokens.len() {
        match &tokens[index] {
            RustToken::Punct('{') => return BodyScan::Brace(index),
            RustToken::Punct(';') => return BodyScan::Declaration,
            RustToken::Punct('(') | RustToken::Punct('[') => match group_end(tokens, index) {
                Some(after) => index = after,
                None => return BodyScan::Unsupported,
            },
            RustToken::Punct('<') => {
                index += 1;
                let mut angles = 1usize;
                while index < tokens.len() && angles > 0 {
                    match &tokens[index] {
                        RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => {
                            match group_end(tokens, index) {
                                Some(after) => {
                                    index = after;
                                    continue;
                                }
                                None => return BodyScan::Unsupported,
                            }
                        }
                        RustToken::Punct('-')
                            if tokens.get(index + 1) == Some(&RustToken::Punct('>')) =>
                        {
                            index += 2;
                            continue;
                        }
                        RustToken::Punct('<') => angles += 1,
                        RustToken::Punct('>') => angles -= 1,
                        _ => {}
                    }
                    index += 1;
                }
                if angles > 0 {
                    return BodyScan::Unsupported;
                }
            }
            RustToken::Ident(_) | RustToken::RawIdent(_) if index > start => {
                if tokens.get(index + 1) == Some(&RustToken::Punct('!')) {
                    match macro_token_tree_end(tokens, index) {
                        Some(after) => index = after,
                        None => return BodyScan::Unsupported,
                    }
                } else {
                    index += 1;
                }
            }
            _ => index += 1,
        }
    }
    BodyScan::Unsupported
}

/// If `ident` begins a macro invocation (`path ! ...`), returns the index just
/// past its delimited token tree; otherwise `None`.
///
/// A token inside a macro's `( ... )`, `[ ... ]`, or `{ ... }` is text passed
/// to the macro, not code that runs, so a helper named there is not a call
/// and a `#[test] fn` there is not a declaration. `macro_rules! name { ... }` is skipped the same
/// way.
fn macro_token_tree_end(tokens: &[RustToken], ident: usize) -> Option<usize> {
    // A keyword followed by `!` is an operator, not a macro invocation
    // (`if !build_and_run_fixture(n)...`).
    if let Some(RustToken::Ident(word)) = tokens.get(ident)
        && matches!(
            word.as_str(),
            "if" | "while"
                | "match"
                | "return"
                | "let"
                | "else"
                | "loop"
                | "for"
                | "in"
                | "break"
                | "continue"
                | "move"
                | "unsafe"
                | "as"
                | "mut"
                | "ref"
        )
    {
        return None;
    }
    let mut cursor = ident + 1;
    while tokens.get(cursor) == Some(&RustToken::Punct(':'))
        && tokens.get(cursor + 1) == Some(&RustToken::Punct(':'))
    {
        cursor += 2;
        match tokens.get(cursor) {
            Some(RustToken::Ident(_)) => cursor += 1,
            _ => return None,
        }
    }
    if tokens.get(cursor) != Some(&RustToken::Punct('!')) {
        return None;
    }
    cursor += 1;
    if matches!(tokens.get(ident), Some(RustToken::Ident(word)) if word == "macro_rules")
        && matches!(
            tokens.get(cursor),
            Some(RustToken::Ident(_) | RustToken::RawIdent(_))
        )
    {
        cursor += 1;
    }
    group_end(tokens, cursor)
}

/// Index just past an `async { ... }` or `if false { ... }` block whose/// Index just past an
/// `async { ... }` or `if false { ... }` block whose
/// body does not run when the enclosing test runs.
fn deferred_block_end(tokens: &[RustToken], index: usize) -> Option<usize> {
    match tokens.get(index) {
        Some(RustToken::Ident(word)) if word == "async" => {
            let mut cursor = index + 1;
            if tokens.get(cursor) == Some(&RustToken::Ident("move".to_string())) {
                cursor += 1;
            }
            if tokens.get(cursor) == Some(&RustToken::Punct('{')) {
                group_end(tokens, cursor)
            } else {
                None
            }
        }
        Some(RustToken::Ident(word)) if word == "if" => {
            let mut cursor = index + 1;
            // Redundant parentheses around the literal: `if (false) { ... }`.
            while tokens.get(cursor) == Some(&RustToken::Punct('(')) {
                if tokens.get(cursor + 1) == Some(&RustToken::Punct(')')) {
                    return None;
                }
                cursor += 1;
            }
            if tokens.get(cursor) != Some(&RustToken::Ident("false".to_string())) {
                return None;
            }
            cursor += 1;
            while tokens.get(cursor) == Some(&RustToken::Punct(')')) {
                cursor += 1;
            }
            if tokens.get(cursor) == Some(&RustToken::Punct('{')) {
                group_end(tokens, cursor)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Returns whether the `|` at `index` opens a closure rather than standing
/// for the logical OR operator.
///
/// A closure's pipes follow directly on an expression position: the previous
/// token is an operator, an opening delimiter, `=`, `,`, `;` or a keyword
/// such as `move`. `||` after an expression (`a || f()`) is disjunction and
/// its right side runs, so the scan must not skip it.
fn closure_opens(tokens: &[RustToken], index: usize) -> bool {
    match index.checked_sub(1).and_then(|i| tokens.get(i)) {
        None => true,
        Some(RustToken::Punct(ch)) => matches!(
            ch,
            '(' | '['
                | '{'
                | ','
                | '='
                | ';'
                | '!'
                | '&'
                | '+'
                | '-'
                | '*'
                | '/'
                | '%'
                | '<'
                | '>'
                | ':'
        ),
        Some(RustToken::Ident(word)) => {
            if matches!(
                word.as_str(),
                "return" | "let" | "move" | "in" | "async" | "break"
            ) {
                return true;
            }
            // A loop label sits between `break` and the closure as an
            // apostrophe token followed by the label ident. A bare ident after `break` is an
            // operand of `||`.
            index >= 3
                && tokens.get(index - 2) == Some(&RustToken::Punct('\''))
                && matches!(&tokens[index - 3], RustToken::Ident(before) if before == "break")
        }
        _ => false,
    }
}

/// Returns the index just past the closure whose pipes open at `bar`, or
/// `None` when the pipes are not a closure.
///
/// The body runs to the end of its expression: a block body ends at its
/// closing brace, and an expression body ends at the next `,`, `;` or
/// closing delimiter at the closure's own nesting depth.
/// A `match` arm's leading `|` pattern is not a closure: its `=>` is
/// recognised and the arm is scanned as ordinary code.
fn closure_end(tokens: &[RustToken], bar: usize) -> Option<usize> {
    if !closure_opens(tokens, bar) {
        return None;
    }
    let mut index = bar + 1;
    if tokens.get(index) == Some(&RustToken::Punct('|')) {
        index += 1;
    } else {
        let mut depth = 0usize;
        while index < tokens.len() {
            match &tokens[index] {
                RustToken::Punct('(') | RustToken::Punct('[') => depth += 1,
                RustToken::Punct(')') | RustToken::Punct(']') => depth = depth.saturating_sub(1),
                RustToken::Punct('=')
                    if depth == 0 && tokens.get(index + 1) == Some(&RustToken::Punct('>')) =>
                {
                    return None;
                }
                RustToken::Punct('|') if depth == 0 => break,
                _ => {}
            }
            index += 1;
        }
        if tokens.get(index) != Some(&RustToken::Punct('|')) {
            return None;
        }
        index += 1;
    }
    if tokens.get(index) == Some(&RustToken::Punct('-'))
        && tokens.get(index + 1) == Some(&RustToken::Punct('>'))
    {
        index += 2;
        while index < tokens.len()
            && !matches!(tokens[index], RustToken::Punct('{') | RustToken::Punct('|'))
        {
            index += 1;
        }
    }
    match tokens.get(index) {
        Some(RustToken::Punct('{')) => group_end(tokens, index),
        _ => {
            let mut depth = 0usize;
            while index < tokens.len() {
                match &tokens[index] {
                    RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => {
                        depth += 1
                    }
                    RustToken::Punct(')') | RustToken::Punct(']') | RustToken::Punct('}') => {
                        if depth == 0 {
                            return Some(index);
                        }
                        depth -= 1;
                    }
                    RustToken::Punct('=')
                        if depth == 0 && tokens.get(index + 1) == Some(&RustToken::Punct('>')) =>
                    {
                        return None;
                    }
                    RustToken::Punct(',') | RustToken::Punct(';') if depth == 0 => {
                        return Some(index + 1);
                    }
                    _ => {}
                }
                index += 1;
            }
            Some(index)
        }
    }
}

/// Returns the string literal in `slot` of a helper call's argument list.
///
/// `slot` selects the name argument: `0` for `build_and_run_fixture` and
/// `check_golden`, `1` for `copy_fixture`. The argument is used only when
/// the whole argument is one string literal, optionally wrapped in
/// redundant parentheses; a tuple element, a `let` binding inside a block
/// or a macro argument is not the name slot. An argument
/// that is some other expression is reported as unsupported so the record
/// needs manual review instead of being silently accepted.
fn loader_argument(tokens: &[RustToken], call: usize, slot: usize) -> Option<String> {
    let open = call + 1;
    if tokens.get(open) != Some(&RustToken::Punct('(')) {
        return None;
    }
    let mut index = open + 1;
    let mut current = 0usize;
    while index < tokens.len() {
        let argument_start = index;
        let mut depth = 0usize;
        while index < tokens.len() {
            match &tokens[index] {
                RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => depth += 1,
                RustToken::Punct(')') | RustToken::Punct(']') | RustToken::Punct('}') => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                RustToken::Punct(',') if depth == 0 => break,
                _ => {}
            }
            index += 1;
        }
        if current == slot {
            return bare_string(&tokens[argument_start..index]);
        }
        current += 1;
        if index >= tokens.len() || tokens.get(index) != Some(&RustToken::Punct(',')) {
            return None;
        }
        index += 1;
    }
    None
}

/// Returns the decoded value of an argument that evaluates to one string
/// literal, or `None` when the slot is not a whole literal or uses an escape
/// outside the simple set.
///
/// Redundant parentheses around the argument are transparent. A block
/// argument contributes only its tail expression: a `let` statement, a
/// discarded inner block or a nested `fn` item inside the block is not the
/// value the call receives. A raw string keeps its
/// characters as written while an ordinary string decodes the simple escapes,
/// so the two spellings stay distinct.
fn bare_string(argument: &[RustToken]) -> Option<String> {
    if argument.is_empty() {
        return None;
    }
    let mut slice = argument;
    loop {
        if slice.first() == Some(&RustToken::Punct('('))
            && slice.last() == Some(&RustToken::Punct(')'))
            && group_end(slice, 0) == Some(slice.len())
        {
            slice = &slice[1..slice.len() - 1];
            if slice.is_empty() {
                return None;
            }
            continue;
        }
        break;
    }
    if slice.first() == Some(&RustToken::Punct('{'))
        && slice.last() == Some(&RustToken::Punct('}'))
        && group_end(slice, 0) == Some(slice.len())
    {
        return bare_string(block_tail(&slice[1..slice.len() - 1])?);
    }
    match slice {
        [RustToken::Str(value)] => decode_rust_string(value),
        [RustToken::RawStr(value)] => Some(value.clone()),
        _ => None,
    }
}

/// Decodes the simple escapes `\\`, `\"`, `\n`, `\t`, `\r` and `\0` of an
/// ordinary Rust string literal body, or returns `None` for any other
/// escape so the caller records the load as unsupported instead of guessing
/// a spelling.
fn decode_rust_string(value: &str) -> Option<String> {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next()? {
            '\\' => out.push('\\'),
            '"' => out.push('"'),
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '0' => out.push('\0'),
            _ => return None,
        }
    }
    Some(out)
}

/// Returns the tail expression of a block body, or `None` when the body ends
/// in a statement rather than an expression.
///
/// A `let` or expression statement ends at its `;`; a nested `fn` item or a
/// block statement ends at its closing brace without a `;`. Neither is part
/// of the tail expression that follows.
fn block_tail(body: &[RustToken]) -> Option<&[RustToken]> {
    let mut index = 0usize;
    let mut tail_start = 0usize;
    while index < body.len() {
        match &body[index] {
            RustToken::Punct('(') | RustToken::Punct('[') => {
                index = group_end(body, index)?;
                continue;
            }
            RustToken::Punct('{') => {
                let after = group_end(body, index)?;
                if index == tail_start {
                    if after == body.len() {
                        return Some(&body[index..]);
                    }
                    tail_start = after;
                }
                index = after;
                continue;
            }
            RustToken::Ident(word) if word == "fn" => {
                if matches!(
                    body.get(index + 1),
                    Some(RustToken::Ident(_) | RustToken::RawIdent(_))
                ) {
                    match item_body_brace(body, index + 2) {
                        BodyScan::Brace(open) => {
                            let after = group_end(body, open)?;
                            tail_start = after;
                            index = after;
                            continue;
                        }
                        BodyScan::Declaration => {}
                        BodyScan::Unsupported => return None,
                    }
                }
            }
            RustToken::Ident(word)
                if matches!(
                    word.as_str(),
                    "if" | "while" | "loop" | "match" | "for" | "unsafe"
                ) =>
            {
                let after = block_statement_end(body, index)?;
                if index == tail_start {
                    if after == body.len() {
                        return Some(&body[index..]);
                    }
                    tail_start = after;
                }
                index = after;
                continue;
            }
            RustToken::Ident(_) | RustToken::RawIdent(_) => {
                if let Some(after) = macro_token_tree_end(body, index) {
                    let is_definition =
                        matches!(&body[index], RustToken::Ident(word) if word == "macro_rules");
                    if is_definition {
                        tail_start = after;
                        index = after;
                        continue;
                    }
                    if index == tail_start {
                        if after == body.len() {
                            return Some(&body[index..]);
                        }
                        tail_start = after;
                    }
                    index = after;
                    continue;
                }
            }
            RustToken::Punct(';') => tail_start = index + 1,
            _ => {}
        }
        index += 1;
    }
    let tail = &body[tail_start..];
    if tail.is_empty() { None } else { Some(tail) }
}

/// Returns, for every function in item scope of `text`, the quoted fixture
/// names its body passes to a fixture-loading helper.
///
/// Item scope is the file's top level and the inside of `mod` blocks; a
/// function body is skipped whole, and macro token trees are skipped in the
/// file scan too, so a `fn` or a loader written inside a macro invocation
/// or another function is neither a record nor a load.
/// Only the helpers with a name slot count: `build_and_run_fixture`,
/// `copy_fixture` and `check_golden`. The body comes from the item parser's
/// own boundaries, so a signature with operators, arrays, const generics or
/// a macro type cannot drift into the body. Inside the
/// body the scan skips nested `fn` items, closures and inert macro token
/// trees, and only the name slot of an argument list counts. Each record stores the complete
/// decoded names as a set
/// compared by equality, plus an independent unsupported flag, so a quoted
/// decoy or an unsupported escape cannot satisfy a row.
fn fixture_mentions(text: &str) -> HashMap<String, FixtureRecord> {
    let tokens = lex_rust_tokens(text);
    let mut bodies: HashMap<String, FixtureRecord> = HashMap::new();
    collect_fixture_owners(&tokens, 0, tokens.len(), &mut bodies);
    bodies
}

/// Walks the item scope `tokens[start..end]` and records the fixture names
/// each `fn` item loads.
fn collect_fixture_owners(
    tokens: &[RustToken],
    start: usize,
    end: usize,
    bodies: &mut HashMap<String, FixtureRecord>,
) {
    let mut disabled = false;
    let mut i = start;
    while i < end {
        if tokens[i] == RustToken::Punct('#')
            && tokens.get(i + 1) == Some(&RustToken::Punct('!'))
            && tokens.get(i + 2) == Some(&RustToken::Punct('['))
            && let Some(close) = attribute_end(tokens, i + 1)
        {
            // An inner `#![cfg(...)]` that is always false disables the
            // whole scope, so no item in it contributes.
            if cfg_definitely_false(&tokens[i + 3..close]) {
                return;
            }
            i = close + 1;
            continue;
        }
        if tokens[i] == RustToken::Punct('#')
            && tokens.get(i + 1) == Some(&RustToken::Punct('['))
            && let Some(close) = attribute_end(tokens, i)
        {
            // An item under a cfg that is always false does not compile,
            // so it must neither add a record nor overwrite an enabled
            // item's record.
            if cfg_definitely_false(&tokens[i + 2..close]) {
                disabled = true;
            }
            i = close + 1;
            continue;
        }
        if let RustToken::Ident(word) = &tokens[i] {
            if word == "pub" {
                i += 1;
                if tokens.get(i) == Some(&RustToken::Punct('('))
                    && let Some(after) = group_end(tokens, i)
                {
                    i = after;
                }
                continue;
            }
            if word == "unsafe" || word == "async" {
                i += 1;
                continue;
            }
        }
        if tokens[i] == RustToken::Ident("mod".to_string())
            && let Some(RustToken::Ident(_) | RustToken::RawIdent(_)) = tokens.get(i + 1)
            && tokens.get(i + 2) == Some(&RustToken::Punct('{'))
            && let Some(after) = group_end(tokens, i + 2)
        {
            if !disabled {
                collect_fixture_owners(tokens, i + 3, after - 1, bodies);
            }
            disabled = false;
            i = after;
            continue;
        }
        if tokens[i] == RustToken::Ident("fn".to_string()) {
            if let Some(RustToken::Ident(name) | RustToken::RawIdent(name)) = tokens.get(i + 1) {
                let item_disabled = disabled;
                disabled = false;
                match item_body_brace(tokens, i + 2) {
                    BodyScan::Brace(open) => {
                        if let Some(after) = group_end(tokens, open) {
                            if !item_disabled {
                                let record = body_fixture_mentions(tokens, open + 1, after - 1);
                                // Two enabled items with the same short name
                                // are ambiguous; no row can rely on either
                                // until qualified references are supported.
                                if bodies.contains_key(name) {
                                    bodies.insert(name.clone(), FixtureRecord::unsupported());
                                } else {
                                    bodies.insert(name.clone(), record);
                                }
                            }
                            i = after;
                            continue;
                        }
                        if !item_disabled {
                            bodies.insert(name.clone(), FixtureRecord::unsupported());
                        }
                        return;
                    }
                    BodyScan::Declaration => {
                        i += 1;
                        continue;
                    }
                    BodyScan::Unsupported => {
                        if !item_disabled {
                            bodies.insert(name.clone(), FixtureRecord::unsupported());
                        }
                        return;
                    }
                }
            }
            i += 1;
            continue;
        }
        if let RustToken::Ident(_) | RustToken::RawIdent(_) = &tokens[i]
            && let Some(after) = macro_token_tree_end(tokens, i)
        {
            disabled = false;
            i = after;
            continue;
        }
        if matches!(
            tokens[i],
            RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{')
        ) && let Some(after) = group_end(tokens, i)
        {
            disabled = false;
            i = after;
            continue;
        }
        if tokens[i] != RustToken::Punct(';') {
            disabled = false;
        }
        i += 1;
    }
}

/// Index of the body's opening brace after a header expression, or `None`.
///
/// A brace group belongs to the header while the condition, scrutinee or
/// iterator has no completed value yet, or the previous token is an operator
/// that expects a right operand; the body is the first brace group that
/// follows a completed expression.
fn expression_body_brace(tokens: &[RustToken], start: usize) -> Option<usize> {
    /// Skips a turbofish generic list `<...>` starting at `open`.
    fn skip_generic(tokens: &[RustToken], open: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut i = open;
        while i < tokens.len() {
            match tokens[i] {
                RustToken::Punct('<') => depth += 1,
                RustToken::Punct('>') => {
                    // `->` inside a generic argument (`None::<fn() -> bool>`)
                    // is an arrow, not the close of the list.
                    if depth > 0 && i > 0 && tokens[i - 1] == RustToken::Punct('-') {
                        i += 1;
                        continue;
                    }
                    depth -= 1;
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => {
                    i = group_end(tokens, i)?;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// Skips an angle-bracketed generic argument list starting at `open`.
    fn skip_angle(tokens: &[RustToken], open: usize) -> Option<usize> {
        let mut depth = 0usize;
        let mut i = open;
        while i < tokens.len() {
            match tokens[i] {
                RustToken::Punct('<') => depth += 1,
                RustToken::Punct('>') => {
                    if depth > 0 && i > 0 && tokens[i - 1] == RustToken::Punct('-') {
                        i += 1;
                        continue;
                    }
                    depth -= 1;
                    if depth == 0 {
                        return Some(i + 1);
                    }
                }
                RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => {
                    i = group_end(tokens, i)?;
                    continue;
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    /// Consumes one nested control statement inside a header expression.
    fn control(tokens: &[RustToken], index: usize) -> Option<usize> {
        let keyword = match &tokens[index] {
            RustToken::Ident(word) => word.as_str(),
            _ => return None,
        };
        let mut j = index + 1;
        if keyword == "loop" || keyword == "unsafe" {
            return if tokens.get(j) == Some(&RustToken::Punct('{')) {
                group_end(tokens, j)
            } else {
                None
            };
        }
        if keyword == "for" {
            j = for_in_end(tokens, j, tokens.len())?;
        }
        if (keyword == "if" || keyword == "while")
            && matches!(tokens.get(j), Some(RustToken::Ident(word)) if word == "let")
        {
            j += 1;
            let mut depth = 0usize;
            while j < tokens.len() {
                match tokens[j] {
                    RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => {
                        depth += 1
                    }
                    RustToken::Punct(')') | RustToken::Punct(']') | RustToken::Punct('}') => {
                        depth = depth.saturating_sub(1)
                    }
                    RustToken::Punct('=') if depth == 0 => break,
                    _ => {}
                }
                j += 1;
            }
            j += 1;
        }
        let body = expression_body_brace(tokens, j)?;
        let mut after = group_end(tokens, body)?;
        if keyword == "if" || keyword == "while" {
            while matches!(tokens.get(after), Some(RustToken::Ident(word)) if word == "else") {
                let nxt = after + 1;
                if matches!(tokens.get(nxt), Some(RustToken::Ident(word)) if word == "if") {
                    after = control(tokens, nxt)?;
                    continue;
                }
                if tokens.get(nxt) == Some(&RustToken::Punct('{')) {
                    after = group_end(tokens, nxt)?;
                    continue;
                }
                return None;
            }
        }
        Some(after)
    }

    let mut i = start;
    let mut have_value = false;
    while i < tokens.len() {
        match &tokens[i] {
            RustToken::Ident(word) if word == "let" && !have_value => {
                let mut j = i + 1;
                let mut depth = 0usize;
                while j < tokens.len() {
                    match tokens[j] {
                        RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => {
                            depth += 1
                        }
                        RustToken::Punct(')') | RustToken::Punct(']') | RustToken::Punct('}') => {
                            depth = depth.saturating_sub(1)
                        }
                        RustToken::Punct('=') if depth == 0 => break,
                        _ => {}
                    }
                    j += 1;
                }
                i = j + 1;
                have_value = false;
            }
            RustToken::Ident(word)
                if !have_value
                    && matches!(
                        word.as_str(),
                        "if" | "while" | "for" | "match" | "loop" | "unsafe"
                    ) =>
            {
                i = control(tokens, i)?;
                have_value = true;
            }
            RustToken::Ident(word) if !have_value && (word == "const" || word == "async") => {
                // `const { ... }` and `async { ... }` are block values inside
                // the header, not the statement body.
                let mut j = i + 1;
                if word == "async"
                    && matches!(tokens.get(j), Some(RustToken::Ident(next)) if next == "move")
                {
                    j += 1;
                }
                if tokens.get(j) != Some(&RustToken::Punct('{')) {
                    return None;
                }
                i = group_end(tokens, j)?;
                have_value = true;
            }
            RustToken::Punct('{') => {
                if have_value {
                    return Some(i);
                }
                i = group_end(tokens, i)?;
                have_value = true;
            }
            RustToken::Punct('(') | RustToken::Punct('[') => {
                i = group_end(tokens, i)?;
                have_value = true;
            }
            RustToken::Punct(')')
            | RustToken::Punct(']')
            | RustToken::Punct('}')
            | RustToken::Punct(';')
            | RustToken::Punct(',') => return None,
            RustToken::Punct('\'') => {
                // A loop label or labeled block prefix (`'x: { ... }`,
                // `'x: loop { ... }`): the label is not a value; the construct
                // after it supplies the value.
                if matches!(
                    tokens.get(i + 1),
                    Some(RustToken::Ident(_) | RustToken::RawIdent(_))
                ) && tokens.get(i + 2) == Some(&RustToken::Punct(':'))
                {
                    i += 3;
                    have_value = false;
                } else {
                    i += 1;
                }
            }
            RustToken::Punct('<')
                if !have_value
                    && skip_angle(tokens, i).is_some_and(|after| {
                        tokens.get(after) == Some(&RustToken::Punct(':'))
                            && tokens.get(after + 1) == Some(&RustToken::Punct(':'))
                    }) =>
            {
                // `<Ty as Trait>::Item` / `<Option<bool>>::None` starts a
                // qualified path, not a comparison.
                let after = skip_angle(tokens, i)?;
                let mut j = after + 2;
                if matches!(
                    tokens.get(j),
                    Some(RustToken::Ident(_) | RustToken::RawIdent(_))
                ) {
                    j += 1;
                    i = j;
                    have_value = true;
                } else {
                    return None;
                }
            }
            RustToken::Punct('.') if tokens.get(i + 1) == Some(&RustToken::Punct('.')) => {
                // `..` / `..=` is a complete range value, so `for i in 0.. {}`
                // has an iterator expression before the body brace.
                i += 2;
                if tokens.get(i) == Some(&RustToken::Punct('=')) {
                    i += 1;
                }
                have_value = true;
            }
            RustToken::Punct(':') if tokens.get(i + 1) == Some(&RustToken::Punct(':')) => {
                let mut j = i + 2;
                if tokens.get(j) == Some(&RustToken::Punct('<')) {
                    i = skip_generic(tokens, j)?;
                    have_value = true;
                } else {
                    if matches!(
                        tokens.get(j),
                        Some(RustToken::Ident(_) | RustToken::RawIdent(_))
                    ) {
                        j += 1;
                    }
                    i = j;
                    have_value = true;
                }
            }
            RustToken::Punct('=')
            | RustToken::Punct('!')
            | RustToken::Punct('<')
            | RustToken::Punct('>')
            | RustToken::Punct('+')
            | RustToken::Punct('-')
            | RustToken::Punct('*')
            | RustToken::Punct('/')
            | RustToken::Punct('%')
            | RustToken::Punct('^')
            | RustToken::Punct('&')
            | RustToken::Punct('|')
            | RustToken::Punct('.') => {
                have_value = false;
                i += 1;
            }
            RustToken::Ident(word) if word == "in" => {
                have_value = false;
                i += 1;
            }
            RustToken::Ident(word) if word == "else" => return None,
            RustToken::Ident(_)
            | RustToken::RawIdent(_)
            | RustToken::Str(_)
            | RustToken::RawStr(_)
            | RustToken::Other => {
                have_value = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

/// Index just past the top-level `in` of a `for` header, or `None`.
fn for_in_end(tokens: &[RustToken], start: usize, end: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = start;
    while i < end {
        match &tokens[i] {
            RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => depth += 1,
            RustToken::Punct(')') | RustToken::Punct(']') | RustToken::Punct('}') => {
                depth = depth.saturating_sub(1)
            }
            RustToken::Ident(word) if word == "in" && depth == 0 => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }
    None
}

/// Index just past a block-ended statement starting at `cursor`, or `None`.
///
/// A conditional's header may itself contain a block (`if { true } { ... }`,
/// `match { Some(D) } { ... }`): a `{ ... }` group followed directly by
/// another `{ ... }` is part of the header, and the last group is the body.
/// An `else` chain is consumed whole.
fn block_statement_end(tokens: &[RustToken], cursor: usize) -> Option<usize> {
    let keyword = match tokens.get(cursor) {
        Some(RustToken::Ident(word)) => word.as_str(),
        _ => return None,
    };
    if !matches!(
        keyword,
        "if" | "while" | "loop" | "match" | "for" | "unsafe"
    ) {
        return None;
    }
    let mut index = cursor + 1;
    // Optional loop label: `'label: loop { ... }`.
    if tokens.get(index) == Some(&RustToken::Punct('\''))
        && tokens.get(index + 2) == Some(&RustToken::Punct(':'))
    {
        index += 3;
    }
    if keyword == "loop" || keyword == "unsafe" {
        return if tokens.get(index) == Some(&RustToken::Punct('{')) {
            group_end(tokens, index)
        } else {
            None
        };
    }
    if keyword == "for" {
        index = for_in_end(tokens, index, tokens.len())?;
    }
    let body = expression_body_brace(tokens, index)?;
    let mut after_body = group_end(tokens, body)?;
    if keyword == "if" || keyword == "while" {
        while matches!(tokens.get(after_body), Some(RustToken::Ident(word)) if word == "else") {
            let nxt = after_body + 1;
            if matches!(tokens.get(nxt), Some(RustToken::Ident(word)) if word == "if") {
                after_body = block_statement_end(tokens, nxt)?;
                continue;
            }
            if tokens.get(nxt) == Some(&RustToken::Punct('{')) {
                after_body = group_end(tokens, nxt)?;
                continue;
            }
            return None;
        }
    }
    Some(after_body)
}

/// Returns the quoted fixture names a function body `tokens[start..end]`
/// passes to a fixture-loading helper.
/// If a disabled `#[cfg(...)]` attribute starts at `index`, return the
/// index just past the statement or block it applies to; otherwise `None`.
///
/// `#[cfg(any())] { ... }` and `#[cfg(any())] let x = ...;` never compile, so
/// their tokens are not evidence. A run of attributes before
/// one statement is skipped together, and a block-ended statement is consumed
/// whole.
fn disabled_statement_end(tokens: &[RustToken], index: usize) -> Option<usize> {
    if tokens.get(index) != Some(&RustToken::Punct('#')) {
        return None;
    }
    if tokens.get(index + 1) != Some(&RustToken::Punct('[')) {
        return None;
    }
    let close = group_end(tokens, index + 1)?;
    if !cfg_definitely_false(&tokens[index + 2..close - 1]) {
        return None;
    }
    let mut cursor = close;
    // Skip any further attributes attached to the same statement.
    while tokens.get(cursor) == Some(&RustToken::Punct('#'))
        && tokens.get(cursor + 1) == Some(&RustToken::Punct('['))
    {
        cursor = group_end(tokens, cursor + 1)?;
    }
    if tokens.get(cursor) == Some(&RustToken::Punct('{')) {
        return group_end(tokens, cursor);
    }
    if let Some(after) = block_statement_end(tokens, cursor) {
        return Some(after);
    }
    if matches!(tokens.get(cursor), Some(RustToken::Ident(word)) if matches!(word.as_str(), "if" | "while" | "loop" | "match" | "for" | "unsafe"))
    {
        // The boundary could not be resolved: withhold the rest as evidence
        // rather than swallowing a live statement or exposing disabled code.
        return Some(tokens.len());
    }
    let mut depth = 0usize;
    while cursor < tokens.len() {
        match &tokens[cursor] {
            RustToken::Punct('(') | RustToken::Punct('[') | RustToken::Punct('{') => depth += 1,
            RustToken::Punct(')') | RustToken::Punct(']') | RustToken::Punct('}') => {
                if depth == 0 {
                    return Some(cursor);
                }
                depth -= 1;
            }
            RustToken::Punct(';') if depth == 0 => return Some(cursor + 1),
            _ => {}
        }
        cursor += 1;
    }
    Some(cursor)
}

fn body_fixture_mentions(tokens: &[RustToken], start: usize, end: usize) -> FixtureRecord {
    let mut record = FixtureRecord::default();
    let mut k = start;
    while k < end {
        if tokens[k] == RustToken::Ident("fn".to_string())
            && matches!(
                tokens.get(k + 1),
                Some(RustToken::Ident(_) | RustToken::RawIdent(_))
            )
        {
            match item_body_brace(tokens, k + 2) {
                BodyScan::Brace(open) => {
                    if let Some(after) = group_end(tokens, open) {
                        k = after;
                        continue;
                    }
                    return FixtureRecord::unsupported();
                }
                BodyScan::Declaration => {
                    k += 1;
                    continue;
                }
                BodyScan::Unsupported => {
                    return FixtureRecord::unsupported();
                }
            }
        }
        if tokens[k] == RustToken::Punct('#')
            && let Some(after) = disabled_statement_end(tokens, k)
        {
            k = after;
            continue;
        }
        if let RustToken::Ident(_) | RustToken::RawIdent(_) = &tokens[k] {
            // Any macro token tree is text passed to the macro and never
            // evaluated in the test's own scope; an unknown macro may defer
            // its argument, so the whole tree is skipped.
            if let Some(after) = macro_token_tree_end(tokens, k) {
                k = after;
                continue;
            }
            if let Some(after) = deferred_block_end(tokens, k) {
                k = after;
                continue;
            }
        }
        if tokens[k] == RustToken::Punct('|')
            && let Some(after) = closure_end(tokens, k)
        {
            k = after;
            continue;
        }
        if let RustToken::Ident(callee) | RustToken::RawIdent(callee) = &tokens[k] {
            let slot = match callee.as_str() {
                "build_and_run_fixture" | "check_golden" => Some(0usize),
                "copy_fixture" => Some(1usize),
                _ => None,
            };
            if let Some(slot) = slot
                && tokens.get(k + 1) == Some(&RustToken::Punct('('))
            {
                // A macro invocation `name!(...)` is skipped whole by
                // macro_token_tree_end above, so a preceding `!` here is
                // unary negation of an ordinary call, not a macro.
                match loader_argument(tokens, k, slot) {
                    Some(name) => {
                        record.names.insert(name);
                    }
                    None => return FixtureRecord::unsupported(),
                }
            }
        }
        k += 1;
    }
    record
}

// labeled blocks, open-ended
// ranges and qualified paths stay inside a header; a reference pattern in a
// let chain still finds its body; raw identifiers name the same bindings as
// their plain spellings; a combining mark continues an identifier; a block
// tail after a control statement is the literal value.
#[test]
fn scanner_recheck28_headers_raw_identifiers_and_tails() {
    let loads = |source: &str, owner: &str, fixture: &str| {
        let bodies = fixture_mentions(source);
        let record = bodies.get(owner).expect("the owner is recorded");
        record.loads(fixture)
    };
    let disabled_labeled = "#[test]
fn owner() { #[cfg(any())] if let Some(_) = 'x: { Some(1) } { build_and_run_fixture(\"hello.rf\"); } }
";
    assert!(
        !loads(disabled_labeled, "owner", "hello.rf"),
        "a labeled block inside a disabled condition is not the body"
    );
    let range_header = "#[test]
fn owner() { #[cfg(any())] for i in 0.. {} { build_and_run_fixture(\"hello.rf\"); } }
";
    assert!(
        loads(range_header, "owner", "hello.rf"),
        "an open-ended range is the iterator; the block after the disabled for is live"
    );
    let qualified_path = "#[test]
fn owner() { #[cfg(any())] if let Some(_) = <Option<bool>>::None {} { build_and_run_fixture(\"hello.rf\"); } }
";
    assert!(
        loads(qualified_path, "owner", "hello.rf"),
        "a qualified path in a disabled condition leaves the following block live"
    );
    let reference_chain = "#[test]
fn owner() { if true && let &&Some(ref run) = &&Some(build_and_run_fixture(\"div_zero.rf\")) { } }
";
    assert!(
        loads(reference_chain, "owner", "div_zero.rf"),
        "a reference pattern still ends at its equals sign"
    );
    let raw_write = "#[test]
fn owner() { let mut run = build_and_run_fixture(\"hello.rf\"); r#run = build_and_run_fixture(\"div_zero.rf\"); }
";
    let bodies = fixture_mentions(raw_write);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        record.loads("hello.rf") && record.loads("div_zero.rf"),
        "both loader calls are recorded as loads: {record:?}"
    );
    let raw_loader = "#[test]
fn owner() { r#build_and_run_fixture(\"hello.rf\"); }
";
    assert!(
        loads(raw_loader, "owner", "hello.rf"),
        "a raw loader name calls the same helper"
    );
    let raw_nonliteral = "#[test]
fn owner() { let name = 1; r#build_and_run_fixture(name); build_and_run_fixture(\"hello.rf\"); }
";
    let bodies = fixture_mentions(raw_nonliteral);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        record.unsupported && !record.loads("hello.rf"),
        "a raw helper call with a nonliteral slot poisons the body: {record:?}"
    );
    let combining_macro = "macro_rules! demo\u{05b0} { ($e:expr) => {} }
#[test]
fn owner() { demo\u{05b0}!({ build_and_run_fixture(\"hello.rf\"); }); }
";
    assert!(
        !loads(combining_macro, "owner", "hello.rf"),
        "a combining mark continues the macro name, so its argument is inert"
    );
    let control_tail = "#[test]
fn owner() { build_and_run_fixture({ if true {} \"hello.rf\" }); }
";
    assert!(
        loads(control_tail, "owner", "hello.rf"),
        "a block tail after an if statement is the literal argument"
    );
    let control_tail_nested = "#[test]
fn owner() { build_and_run_fixture({ if true {} else {} \"hello.rf\" }); }
";
    assert!(
        loads(control_tail_nested, "owner", "hello.rf"),
        "an else chain before the tail is consumed whole"
    );
}

// the fixture ownership check must not accept a mention in a
// comment, and a `#[test]` inside a string is not a declaration.
#[test]
fn fixture_ownership_ignores_comments_and_strings() {
    // A fixture named only in a comment has not been loaded.
    let commented =
        "#[test]\nfn loads() {\n    // \"arith.rf\"\n    build_ok(&dir, &input, \"prog\");\n}\n";
    let bodies = fixture_mentions(commented);
    let record = bodies.get("loads").expect("the function is recorded");
    assert!(
        !record.loads("arith.rf"),
        "a fixture named only in a comment must not count: {record:?}"
    );
    // A fixture loaded as a string literal has been loaded.
    let loaded = "#[test]\nfn loads() {\n    build_and_run_fixture(\"arith.rf\");\n}\n";
    let bodies = fixture_mentions(loaded);
    let record = bodies.get("loads").expect("the function is recorded");
    assert!(
        record.loads("arith.rf"),
        "a fixture loaded as a string literal must count: {record:?}"
    );
    // A plain string that looks like a test declaration is not a test.
    let sample = "const SAMPLE: &str = \"#[test]\nfn phantom() {}\n\";\n";
    assert!(!declares_test(sample, "phantom"));
    // A commented-out declaration is not a declaration either.
    assert!(!declares_test(
        "// #[test]\n// fn phantom() {}\n",
        "phantom"
    ));
    // a block comment can hold a declaration-like sequence,
    // and so can a multi-line raw or ordinary string literal. Neither is a
    // test declaration.
    let block_comment = "/*\n#[test]\nfn phantom() {}\n*/\n";
    assert!(
        !declares_test(block_comment, "phantom"),
        "a #[test] inside a block comment must not count"
    );
    let nested_block_comment =
        "/* /* #[test] fn phantom() {} */ #[test] fn still_comment() {} */\n";
    assert!(
        !declares_test(nested_block_comment, "phantom"),
        "a nested block comment must be stripped whole"
    );
    assert!(
        !declares_test(nested_block_comment, "still_comment"),
        "a nested block comment must hide every declaration in it"
    );
    let multiline_raw = "const SAMPLE: &str = r#\"\n#[test]\nfn phantom() {}\n\"#;\n";
    assert!(
        !declares_test(multiline_raw, "phantom"),
        "a #[test] inside a multi-line raw string must not count"
    );
    let multiline_string = "const SAMPLE: &str = \"\n#[test]\nfn phantom() {}\n\";\n";
    assert!(
        !declares_test(multiline_string, "phantom"),
        "a #[test] inside a multi-line string must not count"
    );
    // A real test after the string is still found, and the string does not
    // hide it.
    let real_after_string = "const S: &str = r#\"fn hidden() {}\"#;\n#[test]\nfn real_after() {}\n";
    assert!(
        declares_test(real_after_string, "real_after"),
        "a real test after a raw string must still be found"
    );
    assert!(!declares_test(real_after_string, "hidden"));

    // a fixture named in a plain `let` binding or a comment is
    // not loaded by a fixture-loading call, while a call argument is.
    let stored_only = "#[test]\nfn loads() {\n    let label = \"arith.rf\";\n    // copy_fixture(&dir, \"arith.rf\");\n}\n";
    let bodies = fixture_mentions(stored_only);
    let record = bodies.get("loads").expect("the function is recorded");
    assert!(
        !record.loads("arith.rf"),
        "a fixture name in a variable or comment must not count as loaded: {record:?}"
    );
    let copied = "#[test]\nfn loads() {\n    let input = copy_fixture(&dir, \"hello.rf\");\n}\n";
    let bodies = fixture_mentions(copied);
    let record = bodies.get("loads").expect("the function is recorded");
    assert!(
        record.loads("hello.rf"),
        "a fixture passed to copy_fixture must count as loaded: {record:?}"
    );
}

// / #176: a nested `fn` inside a test is its own scope. When the
// inner function is never called, its loader call says nothing about what the
// outer test loads, so it must not be attributed to the outer test (#177).
#[test]
fn fixture_ownership_excludes_uncalled_nested_functions() {
    // The outer test loads nothing itself; only the nested, never-called
    // helper mentions a fixture. The nested function is not a top-level
    // function, so it has no record of its own and cannot lend its fixture to
    // the outer test.
    let uncalled = "#[test]\nfn outer() {\n    fn inner() {\n        build_and_run_fixture(\"arith.rf\");\n    }\n    assert!(true);\n}\n";
    let bodies = fixture_mentions(uncalled);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        !outer.loads("arith.rf"),
        "an uncalled nested function must not lend its fixture to the outer test: {outer:?}"
    );
    assert!(
        !bodies.contains_key("inner"),
        "a nested function is not a top-level record: {bodies:?}"
    );

    // Positive control: a loader call in the outer body itself still counts.
    let direct = "#[test]\nfn outer() {\n    build_and_run_fixture(\"arith.rf\");\n}\n";
    let bodies = fixture_mentions(direct);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        outer.loads("arith.rf"),
        "a direct loader call must still count: {outer:?}"
    );

    // Positive control: an ordinary inner block (not a `fn` item) is part of
    // the outer body's scope and its loader call still counts.
    let ordinary_block = "#[test]\nfn outer() {\n    if true {\n        build_and_run_fixture(\"arith.rf\");\n    }\n}\n";
    let bodies = fixture_mentions(ordinary_block);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        outer.loads("arith.rf"),
        "a loader call in an ordinary inner block must still count: {outer:?}"
    );

    // Mixed control: the outer body loads one fixture and an uncalled nested
    // function loads another; only the outer fixture is credited.
    let mixed = "#[test]\nfn outer() {\n    build_and_run_fixture(\"hello.rf\");\n    fn inner() {\n        build_and_run_fixture(\"arith.rf\");\n        fn innermost() {\n            copy_fixture(&dir, \"loop.rf\");\n        }\n    }\n}\n";
    let bodies = fixture_mentions(mixed);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        outer.loads("hello.rf"),
        "the outer test must keep its own fixture: {outer:?}"
    );
    assert!(
        !outer.loads("arith.rf") && !outer.loads("loop.rf"),
        "a nested function's fixtures must not reach the outer test: {outer:?}"
    );
    assert!(
        !bodies.contains_key("inner") && !bodies.contains_key("innermost"),
        "nested functions have no top-level records: {bodies:?}"
    );

    // #177 item 1: a nested function reusing a top-level function's name
    // must not overwrite that function's record.
    let same_name = "#[test]\nfn outer() {\n    build_and_run_fixture(\"hello.rf\");\n    fn outer() {\n        build_and_run_fixture(\"arith.rf\");\n    }\n}\n";
    let bodies = fixture_mentions(same_name);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        outer.loads("hello.rf"),
        "the outer test keeps its own fixture: {outer:?}"
    );
    assert!(
        !outer.loads("arith.rf"),
        "a same-named nested function must not replace the outer record: {outer:?}"
    );
    let other_top = "#[test]\nfn helper() {\n    build_and_run_fixture(\"order.rf\");\n}\n#[test]\nfn outer() {\n    fn helper() {\n        build_and_run_fixture(\"arith.rf\");\n    }\n}\n";
    let bodies = fixture_mentions(other_top);
    assert!(
        bodies
            .get("helper")
            .expect("the other top-level test is recorded")
            .loads("order.rf"),
        "another top-level test's record must be unchanged: {bodies:?}"
    );
    assert!(
        !bodies
            .get("helper")
            .expect("the other top-level test is recorded")
            .loads("arith.rf"),
        "a nested function named like another test must not alter that record: {bodies:?}"
    );

    // #177 item 2: a `;` inside a nested group of the signature (`[u8; 4]`, a
    // const generic) is not the end of the signature, so the nested item is
    // still skipped.
    let array_signature = "#[test]\nfn outer() {\n    fn inner(_: [u8; 4]) {\n        build_and_run_fixture(\"arith.rf\");\n    }\n}\n";
    let bodies = fixture_mentions(array_signature);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        !outer.loads("arith.rf"),
        "a nested fn with an array type in its signature must be skipped: {outer:?}"
    );
    let const_generic = "#[test]\nfn outer() {\n    fn inner<const N: usize>(_: [u8; N]) -> usize {\n        build_and_run_fixture(\"arith.rf\");\n        N\n    }\n}\n";
    let bodies = fixture_mentions(const_generic);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        !outer.loads("arith.rf"),
        "a nested fn with a const generic signature must be skipped: {outer:?}"
    );

    // #177 item 3: a nested function inside a loader call's argument list is
    // skipped there too, so its loader is not credited to the outer test.
    let nested_in_argument = "#[test]\nfn outer() {\n    build_and_run_fixture({\n        fn hidden() {\n            build_and_run_fixture(\"arith.rf\");\n        }\n        \"hello.rf\"\n    });\n}\n";
    let bodies = fixture_mentions(nested_in_argument);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        outer.loads("hello.rf"),
        "the outer call's own argument is still credited: {outer:?}"
    );
    assert!(
        !outer.loads("arith.rf"),
        "a nested fn inside an argument list must not credit the outer test: {outer:?}"
    );
    // a brace inside a const generic argument of the
    // signature is not the body's opening brace, so the nested item is still
    // skipped and its loader is not credited to the outer test.
    let const_generic_brace = "#[test]\nfn outer() {\n    fn hidden() -> Tag<{ 1 + 1 }> {\n        build_and_run_fixture(\"arith.rf\");\n        1\n    }\n}\n";
    let bodies = fixture_mentions(const_generic_brace);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        !outer.loads("arith.rf"),
        "a brace in a const generic argument must not end the signature scan: {outer:?}"
    );

    // A nested function whose name is a non-ASCII identifier is recognised
    // as an item (Unicode XID_Start), so the nested item is skipped and the
    // outer test is still recorded without its loader.
    let non_ascii_name = "#[test]\nfn outer() {\n    fn \u{03bb}() {\n        build_and_run_fixture(\"arith.rf\");\n    }\n    build_and_run_fixture(\"hello.rf\");\n}\n";
    let bodies = fixture_mentions(non_ascii_name);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        outer.loads("hello.rf"),
        "the outer load survives a nested non-ASCII function: {outer:?}"
    );
    assert!(
        !outer.loads("arith.rf"),
        "a nested function with a non-ASCII name must not credit the outer test: {outer:?}"
    );

    // inert tokens are not evidence. A macro invocation,
    // an uncalled closure, and a string discarded in an argument block must
    // not credit the enclosing test.
    let macro_text =
        "#[test]\nfn outer() {\n    let _ = stringify!(build_and_run_fixture(\"arith.rf\"));\n}\n";
    let bodies = fixture_mentions(macro_text);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        !outer.loads("arith.rf"),
        "a loader named only inside a macro must not count: {outer:?}"
    );
    let closure = "#[test]\nfn outer() {\n    let f = || build_and_run_fixture(\"arith.rf\");\n}\n";
    let bodies = fixture_mentions(closure);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        !outer.loads("arith.rf"),
        "a loader inside an uncalled closure must not count: {outer:?}"
    );
    let discarded = "#[test]\nfn outer() {\n    build_and_run_fixture({ let _ = \"arith.rf\"; \"hello.rf\" });\n}\n";
    let bodies = fixture_mentions(discarded);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        outer.loads("hello.rf"),
        "the block tail expression is the argument: {outer:?}"
    );
    assert!(
        !outer.loads("arith.rf"),
        "a discarded binding is not the argument: {outer:?}"
    );

    let only_nested_in_argument = "#[test]\nfn outer() {\n    build_and_run_fixture({\n        fn hidden() {\n            build_and_run_fixture(\"arith.rf\");\n        }\n        \"\"\n    });\n}\n";
    let bodies = fixture_mentions(only_nested_in_argument);
    let outer = bodies.get("outer").expect("the outer function is recorded");
    assert!(
        !outer.loads("arith.rf"),
        "the only .rf literal inside a nested fn must not be credited: {outer:?}"
    );
}

// the ownership scan must read item
// boundaries by groups, treat a macro token tree as inert, tell a closure
// from the OR operator, and use only the helper's name slot. Each block
// below is one counterexample from the review and its control.
#[test]
fn fixture_ownership_reads_item_boundaries_and_argument_slots() {
    let loads = |source: &str, owner: &str, fixture: &str| {
        let bodies = fixture_mentions(source);
        let record = bodies.get(owner).expect("the owner is recorded");
        record.loads(fixture)
    };

    // operators inside a parameter list's array length, a return
    // type and a macro type do not shift the body's opening brace, so the
    // nested function stays skipped and the outer test keeps its own load.
    let shift_type = "#[test]\nfn owner() {\n    fn hidden(_: [u8; 1 << 1]) {\n        build_and_run_fixture(\"arith.rf\");\n    }\n    build_and_run_fixture(\"hello.rf\");\n}\n";
    assert!(
        loads(shift_type, "owner", "hello.rf"),
        "the outer load survives a nested function with a shifted array length"
    );
    assert!(
        !loads(shift_type, "owner", "arith.rf"),
        "a nested function with a shifted array length is still skipped"
    );
    let shift_in_argument = "#[test]\nfn owner() {\n    build_and_run_fixture({\n        fn hidden(_: [u8; 1 << 1]) {\n            build_and_run_fixture(\"arith.rf\");\n        }\n        \"hello.rf\"\n    });\n}\n";
    assert!(
        loads(shift_in_argument, "owner", "hello.rf"),
        "the argument block's tail is still the fixture"
    );
    assert!(
        !loads(shift_in_argument, "owner", "arith.rf"),
        "a nested function inside an argument with a shift is skipped"
    );
    let shifted_return = "#[test]\nfn owner() {\n    fn hidden() -> Tag<{ 1 < -1 }> {\n        build_and_run_fixture(\"arith.rf\");\n        Tag::<false>\n    }\n    build_and_run_fixture(\"hello.rf\");\n}\n";
    assert!(
        loads(shifted_return, "owner", "hello.rf"),
        "a comparison inside a const generic argument does not end the signature"
    );
    assert!(
        !loads(shifted_return, "owner", "arith.rf"),
        "the nested function with a shifted const generic is skipped"
    );
    let right_shift = "#[test]\nfn owner() {\n    fn hidden() -> Tag<{ (4 >> 1) + { 0 } }> {\n        build_and_run_fixture(\"arith.rf\");\n        Tag::<2>\n    }\n    build_and_run_fixture(\"hello.rf\");\n}\n";
    assert!(
        loads(right_shift, "owner", "hello.rf"),
        "a right shift and a block in a const generic do not end the signature"
    );
    assert!(
        !loads(right_shift, "owner", "arith.rf"),
        "the nested function with a right shift is skipped"
    );
    let macro_type = "#[test]\nfn owner() {\n    fn hidden() -> unit!{} {\n        build_and_run_fixture(\"arith.rf\");\n    }\n    build_and_run_fixture(\"hello.rf\");\n}\n";
    assert!(
        loads(macro_type, "owner", "hello.rf"),
        "a macro type does not stand in for the body brace"
    );
    assert!(
        !loads(macro_type, "owner", "arith.rf"),
        "the nested function with a macro return type is skipped"
    );
    // The U+2118 identifier is not alphabetic but is a valid Rust
    // identifier start, so the nested item must still be recognised.
    let unusual_name = "#[test]\nfn owner() {\n    fn \u{2118}() {\n        build_and_run_fixture(\"arith.rf\");\n    }\n    build_and_run_fixture(\"hello.rf\");\n}\n";
    assert!(
        loads(unusual_name, "owner", "hello.rf"),
        "the outer load survives a nested function named with U+2118"
    );
    assert!(
        !loads(unusual_name, "owner", "arith.rf"),
        "a nested function named with U+2118 is skipped"
    );

    // a macro token tree at file scope is inert. It cannot add a
    // phantom test and cannot replace a real function's record.
    let file_scope_macro = "#[test]\nfn owner() { build_and_run_fixture(\"hello.rf\"); }\nconst _: &str = stringify!(#[test] fn owner() {\n    build_and_run_fixture(\"arith.rf\");\n});\n";
    let bodies = fixture_mentions(file_scope_macro);
    assert_eq!(
        bodies.len(),
        1,
        "a macro token tree adds no record: {bodies:?}"
    );
    assert!(
        bodies
            .get("owner")
            .is_some_and(|record| record.loads("hello.rf")),
        "the real function keeps its own record: {bodies:?}"
    );
    assert!(
        !bodies
            .get("owner")
            .is_some_and(|record| record.loads("arith.rf")),
        "the macro text does not replace the record: {bodies:?}"
    );
    let phantom_only = "#[test]\nfn owner() {}\nconst _: &str = stringify!(#[test] fn phantom() {\n    build_and_run_fixture(\"arith.rf\");\n});\n";
    assert!(
        !fixture_mentions(phantom_only).contains_key("phantom"),
        "a declaration inside a macro tree is not a function"
    );
    assert!(
        !declares_test(phantom_only, "phantom"),
        "a declaration inside a macro tree is not a test"
    );
    assert!(
        declares_test("#[test]\nfn owner() {}\n", "owner"),
        "the control: a real declaration is still found"
    );
    // A `cfg` that is always false removes the test; a target predicate is
    // unknown and keeps it.
    assert!(
        !declares_test("#[cfg(any())]\n#[test]\nfn phantom() {}\n", "phantom"),
        "cfg(any()) disables the test"
    );
    assert!(
        !declares_test("#[test]\n#[cfg(false)]\nfn phantom() {}\n", "phantom"),
        "cfg(false) after #[test] disables the test"
    );
    assert!(
        !declares_test(
            "#[cfg(all(unix, any()))]\n#[test]\nfn phantom() {}\n",
            "phantom"
        ),
        "cfg(all(..., any())) disables the test"
    );
    assert!(
        declares_test("#[cfg(unix)]\n#[test]\nfn real() {}\n", "real"),
        "a target predicate is unknown, not false"
    );
    assert!(
        declares_test(
            "#[test]\n#[cfg(target_os = \"linux\")]\nfn real() {}\n",
            "real"
        ),
        "a target predicate after #[test] keeps the declaration"
    );
    assert!(
        declares_test("#[test]\npub fn real() {}\n", "real"),
        "a pub test is still a test"
    );
    assert!(
        declares_test("#[test]\npub(crate) fn real() {}\n", "real"),
        "a pub(crate) test is still a test"
    );
    assert!(
        declares_test("#[test]\nasync fn real() {}\n", "real"),
        "an async test is still a test"
    );
    assert!(
        declares_test("#[test]\nunsafe fn real() {}\n", "real"),
        "an unsafe test is still a test"
    );
    assert!(
        declares_test("mod tests {\n    #[test]\n    fn inner() {}\n}\n", "inner"),
        "a test inside a module is a real test"
    );
    assert!(
        !declares_test("mod _unused {\n    fn hidden() {}\n}\n", "hidden"),
        "a plain function inside a module is not a test"
    );
    // A parameterised closure is not evaluated, while the right side of
    // `||` is; a match arm's leading `|` is a pattern, not a closure.
    let parameterised =
        "#[test]\nfn owner() {\n    let _f = |_: ()| build_and_run_fixture(\"arith.rf\");\n}\n";
    assert!(
        !loads(parameterised, "owner", "arith.rf"),
        "a loader in a parameterised closure must not count"
    );
    let typed_closure = "#[test]\nfn owner() {\n    const _: fn(i32) = |_| { build_and_run_fixture(\"arith.rf\"); };\n}\n";
    assert!(
        !loads(typed_closure, "owner", "arith.rf"),
        "a loader in a typed closure must not count"
    );
    let or_side = "#[test]\nfn owner() {\n    let _ = false || build_and_run_fixture(\"hello.rf\").status == 0;\n}\n";
    assert!(
        loads(or_side, "owner", "hello.rf"),
        "the right side of || is evaluated and must count"
    );
    let match_arm = "#[test]\nfn owner() {\n    match 1 {\n        | 1 => { build_and_run_fixture(\"hello.rf\"); }\n        | _ => {}\n    }\n}\n";
    assert!(
        loads(match_arm, "owner", "hello.rf"),
        "a match arm's leading pattern bar is not a closure"
    );
    let macro_rules_definition = "macro_rules! unused { () => { build_and_run_fixture(\"arith.rf\") } }\n#[test]\nfn owner() { build_and_run_fixture(\"hello.rf\"); }\n";
    let bodies = fixture_mentions(macro_rules_definition);
    assert!(
        bodies
            .get("owner")
            .is_some_and(|record| record.loads("hello.rf")),
        "the real load is still recorded: {bodies:?}"
    );
    assert!(
        !bodies.values().any(|record| record.loads("arith.rf")),
        "a macro definition never expands: {bodies:?}"
    );

    // only the helper's name slot counts. A tuple element, a
    // discarded inner block, a `let` binding and a temporary directory tag
    // are not the fixture the helper receives.
    let tuple_select = "#[test]\nfn owner() {\n    build_and_run_fixture((\"hello.rf\", stringify!(m!(\"arith.rf\"))).0);\n}\n";
    let bodies = fixture_mentions(tuple_select);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        record.unsupported,
        "a tuple selection is reported as unsupported: {record:?}"
    );
    assert!(
        !record.loads("hello.rf") && !record.loads("arith.rf"),
        "no element of a tuple argument is the name slot: {record:?}"
    );
    let directory_tag = "#[test]\nfn owner() {\n    let _ = copy_fixture(&TempDir::new(\"arith.rf\"), \"hello.rf\");\n}\n";
    assert!(
        loads(directory_tag, "owner", "hello.rf"),
        "copy_fixture's own name slot is the second argument"
    );
    assert!(
        !loads(directory_tag, "owner", "arith.rf"),
        "a temporary directory tag is not a fixture name"
    );
    let inner_block = "#[test]\nfn owner() {\n    build_and_run_fixture({ let _ = { \"arith.rf\" }; \"hello.rf\" });\n}\n";
    assert!(
        loads(inner_block, "owner", "hello.rf"),
        "the block's tail is still the fixture"
    );
    assert!(
        !loads(inner_block, "owner", "arith.rf"),
        "a discarded inner block is not the fixture"
    );
    let parenthesised_tail = "#[test]\nfn owner() {\n    build_and_run_fixture({ let _ = \"arith.rf\"; (\"hello.rf\") });\n}\n";
    assert!(
        loads(parenthesised_tail, "owner", "hello.rf"),
        "redundant parentheses around the tail are transparent"
    );
    let raw_literal = "#[test]\nfn owner() {\n    build_and_run_fixture(r#\"hello.rf\"#);\n}\n";
    assert!(
        loads(raw_literal, "owner", "hello.rf"),
        "a raw string in the name slot is a fixture name"
    );

    // A record that carries the unsupported marker must not be trusted by
    // the conformance check, which requires every attributed fixture to be
    // named by a supported expression.
    let unparsable = "#[test]\nfn owner() {\n    build_and_run_fixture(choose());\n}\n";
    let bodies = fixture_mentions(unparsable);
    assert!(
        bodies.get("owner").is_some_and(|record| record.unsupported),
        "an unparsable name slot must be recorded as unsupported: {bodies:?}"
    );
}

/// Whether `text` shows an unsubstituted formatting placeholder: a brace pair
/// around a Rust identifier, which is never Reef prose (the corpus writes code
/// in backticks).
///
/// A brace pair inside a backtick span is a placeholder only when the span
/// starts with it (`` `{symbol}` `` or `` `{name}(...)` ``): a compact Reef
/// code sample such as `` `fn f(x: Int) -> Int {x}` `` contains braces too
/// and must not be flagged. The identifier follows the Rust
/// identifier rules, so a Unicode name such as `{π}` is caught like `{type2}`
/// and `{MAX}`.
fn shows_unsubstituted_placeholder(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0usize;
    let mut in_backticks = false;
    while index < chars.len() {
        if chars[index] == '`' {
            in_backticks = !in_backticks;
            index += 1;
            continue;
        }
        if chars[index] == '{' && index + 1 < chars.len() {
            let first = chars[index + 1];
            if is_identifier_start(first) {
                let mut end = index + 1;
                while end < chars.len() && is_identifier_continue(chars[end]) {
                    end += 1;
                }
                if end < chars.len()
                    && chars[end] == '}'
                    && (!in_backticks || is_span_start(chars.as_slice(), index))
                {
                    return true;
                }
            }
        }
        index += 1;
    }
    false
}

/// Whether the `{` at index directly follows an opening backtick.
fn is_span_start(chars: &[char], index: usize) -> bool {
    index > 0 && chars[index - 1] == '`'
}

// the corpus scan must read a whole identifier, not stop at
// the first digit or capital, and it must leave Reef code samples alone.
#[test]
fn placeholder_scan_reads_full_identifiers() {
    assert!(shows_unsubstituted_placeholder("{symbol}"));
    assert!(shows_unsubstituted_placeholder("use {type2} here"));
    assert!(shows_unsubstituted_placeholder("cap {MAX} ok"));
    assert!(shows_unsubstituted_placeholder("x {a_b} y"));
    assert!(!shows_unsubstituted_placeholder("fn main() { }"));
    assert!(!shows_unsubstituted_placeholder(
        "give a tail value of type `Int`"
    ));
    assert!(!shows_unsubstituted_placeholder("open brace at the end {"));
    assert!(!shows_unsubstituted_placeholder(
        "empty {} and spaced { } braces"
    ));
    // a compact Reef code sample in backticks is not a
    // placeholder, while a backticked placeholder and a Unicode identifier
    // still are.
    assert!(!shows_unsubstituted_placeholder(
        "call it as `fn f(x: Int) -> Int {x}`"
    ));
    assert!(!shows_unsubstituted_placeholder("`fn main() { }`"));
    assert!(shows_unsubstituted_placeholder("use `{symbol}` here"));
    assert!(shows_unsubstituted_placeholder("call `{name}(...)`"));
    assert!(shows_unsubstituted_placeholder("use {π} here"));
}

// a test declaration and its fixture record come
// from the same enabled item. A disabled same-named item never contributes
// its load or assertion, an always-false module hides its tests however the
// attribute is written, and a visibility word keeps the pending cfg.
#[test]
fn disabled_items_do_not_supply_test_evidence() {
    // an enabled declaration with a disabled same-named item in
    // either order must not borrow the disabled body's fixture.
    let disabled_first = "#[cfg(any())]\n#[test]\nfn owner() {\n    let r = build_and_run_fixture(\"hello.rf\");\n    assert_ran(&r, 0, \"hello\\n\");\n}\n#[test]\nfn owner() { let _ = build_and_run_fixture(\"div_zero.rf\"); }\n";
    assert!(declares_test(disabled_first, "owner"));
    let bodies = fixture_mentions(disabled_first);
    let record = bodies.get("owner").expect("the enabled owner is recorded");
    assert!(
        record.loads("div_zero.rf") && !record.loads("hello.rf"),
        "the enabled item supplies the record, not the disabled one: {record:?}"
    );
    let enabled_first = "#[test]\nfn owner() {\n    let r = build_and_run_fixture(\"hello.rf\");\n    assert_ran(&r, 0, \"hello\\n\");\n}\n#[cfg(any())]\n#[test]\nfn owner() { let _ = build_and_run_fixture(\"div_zero.rf\"); }\n";
    assert!(declares_test(enabled_first, "owner"));
    let bodies = fixture_mentions(enabled_first);
    let record = bodies.get("owner").expect("the enabled owner is recorded");
    assert!(
        record.loads("hello.rf") && !record.loads("div_zero.rf"),
        "the disabled same-named item does not replace the record: {record:?}"
    );
    // Two enabled items with the same short name are ambiguous: no row can
    // rely on either one until qualified references are supported.
    let ambiguous = "#[test]\nfn owner() { build_and_run_fixture(\"hello.rf\"); }\n#[test]\nfn owner() { build_and_run_fixture(\"div_zero.rf\"); }\n";
    let bodies = fixture_mentions(ambiguous);
    assert!(
        bodies.get("owner").is_some_and(|record| record.unsupported),
        "two enabled same-named items must be recorded as unsupported: {bodies:?}"
    );

    // a disabled module hides its tests through `pub`, a trailing
    // comma in the attribute, and an inner `#![cfg(...)]`.
    assert!(
        !declares_test(
            "#[cfg(any())] pub mod cases {\n    #[test]\n    fn owner() { }\n}\n",
            "owner"
        ),
        "a cfg-disabled pub module declares no test"
    );
    assert!(
        !declares_test("#[cfg(any(),)]\n#[test]\nfn phantom() { }\n", "phantom"),
        "a trailing comma in the cfg list is still always false"
    );
    assert!(
        !declares_test(
            "#[test]\nmod cases {\n    #![cfg(any())]\n    #[test]\n    fn owner() { }\n}\n",
            "owner"
        ),
        "an inner always-false cfg hides the module's tests"
    );
    assert!(
        declares_test(
            "#[test]\nmod cases {\n    #![cfg(unix)]\n    #[test]\n    fn owner() { }\n}\n",
            "owner"
        ),
        "an inner target cfg stays enabled"
    );
    let inner_disabled = "#[test]\nmod cases {\n    #![cfg(any())]\n    #[test]\n    fn owner() { build_and_run_fixture(\"hello.rf\"); }\n}\n";
    assert!(
        !fixture_mentions(inner_disabled).contains_key("owner"),
        "a disabled module contributes no fixture record"
    );
    assert!(
        declares_test(
            "#[cfg(unix)] pub fn real() { }\n#[test]\npub(crate) fn owner() { }\n",
            "owner"
        ),
        "the visibility control still declares a pub test"
    );
}

// a deferred body is not evidence, and the two
// scanners agree on the supported source patterns.
fn loads(source: &str, owner: &str, fixture: &str) -> bool {
    let bodies = fixture_mentions(source);
    bodies
        .get(owner)
        .is_some_and(|record| record.loads(fixture))
}

#[test]
fn deferred_bodies_are_not_evidence_and_scans_agree() {
    // an async future that is never polled, an `if false` branch and
    // the argument of an unknown macro do not credit the enclosing test.
    let async_body = "#[test]\nfn owner() {\n    let _never = async { build_and_run_fixture(\"arith.rf\"); };\n    build_and_run_fixture(\"hello.rf\");\n}\n";
    assert!(
        loads(async_body, "owner", "hello.rf"),
        "the real load outside the async body is still recorded"
    );
    assert!(
        !loads(async_body, "owner", "arith.rf"),
        "an async body that is never polled is not evidence"
    );
    let if_false = "#[test]\nfn owner() { if false { build_and_run_fixture(\"arith.rf\"); } build_and_run_fixture(\"hello.rf\"); }\n";
    assert!(loads(if_false, "owner", "hello.rf"));
    assert!(
        !loads(if_false, "owner", "arith.rf"),
        "an `if false` branch does not run"
    );
    let unknown_macro = "#[test]\nfn owner() { discard!(build_and_run_fixture(\"arith.rf\")); build_and_run_fixture(\"hello.rf\"); }\n";
    assert!(loads(unknown_macro, "owner", "hello.rf"));
    assert!(
        !loads(unknown_macro, "owner", "arith.rf"),
        "an unknown macro's argument is not evaluated in the test's scope"
    );
    // a final block is kept as the tail, a macro statement before the
    // tail is a statement, and a match arm's leading bar is a pattern.
    let nested_block = "#[test]\nfn owner() { build_and_run_fixture({ { \"hello.rf\" } }); }\n";
    assert!(
        loads(nested_block, "owner", "hello.rf"),
        "a block at the tail position is the argument"
    );
    let macro_statement =
        "#[test]\nfn owner() { build_and_run_fixture({ noop!{} \"hello.rf\" }); }\n";
    assert!(
        loads(macro_statement, "owner", "hello.rf"),
        "a macro statement before the tail does not hide the literal"
    );
    let match_arm = "#[test]\nfn owner() {\n    match 1 {\n        | 0 | 1 => { build_and_run_fixture(\"hello.rf\"); }\n        _ => {}\n    }\n}\n";
    assert!(
        loads(match_arm, "owner", "hello.rf"),
        "a match arm's leading bar is a pattern, not a closure"
    );
    // An unsupported sibling load makes the whole body untrusted, even with
    // a later literal load.
    let unsupported_sibling = "#[test]\nfn owner() { let n = \"fib.rf\"; build_and_run_fixture(n); build_and_run_fixture(\"hello.rf\"); }\n";
    let bodies = fixture_mentions(unsupported_sibling);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        record.unsupported,
        "a loader with an unsupported name slot must poison the body: {record:?}"
    );
}

// a statically disabled cfg_attr or statement
// block is not evidence, and a closure in a match arm is not executed.
#[test]
fn disabled_statements_and_arm_closures_are_not_evidence() {
    // A cfg_attr whose condition is always true applies its cfg: the test
    // is disabled.
    assert!(
        !declares_test(
            "#[cfg_attr(all(), cfg(any()))]\n#[test]\nfn owner() { }\n",
            "owner"
        ),
        "a true cfg_attr applying cfg(any()) disables the test"
    );
    assert!(
        !declares_test("#[cfg(false,)]\n#[test]\nfn owner() { }\n", "owner"),
        "a trailing comma on a bare false cfg is still always false"
    );
    assert!(
        declares_test(
            "#[cfg_attr(unix, cfg(any()))]\n#[test]\nfn owner() { }\n",
            "owner"
        ),
        "an unknown cfg_attr condition keeps the test"
    );
    // A disabled statement block inside a test supplies no evidence.
    let disabled_block =
        "#[test]\nfn owner() {\n    #[cfg(any())] { build_and_run_fixture(\"hello.rf\"); }\n}\n";
    assert!(
        !loads(disabled_block, "owner", "hello.rf"),
        "a loader inside a disabled block is not a load"
    );
    // A closure in a match arm is built, not called.
    let arm_closure = "#[test]\nfn owner() {\n    let _f = match 1 { _ => || { build_and_run_fixture(\"hello.rf\"); } };\n}\n";
    assert!(
        !loads(arm_closure, "owner", "hello.rf"),
        "a closure returned by a match arm is not executed"
    );
    // `if (false)` is the same deferred branch as `if false`.
    let if_paren_false =
        "#[test]\nfn owner() { if (false) { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(if_paren_false, "owner", "hello.rf"),
        "a parenthesised false condition does not run"
    );
    // A bare function reference beside a real load is not an unsupported
    // slot.
    let fn_reference = "#[test]\nfn owner() { let _h = build_and_run_fixture; build_and_run_fixture(\"hello.rf\"); }\n";
    assert!(
        loads(fn_reference, "owner", "hello.rf"),
        "a function reference is not a call with an unsupported slot"
    );
    // a disabled block with a statement before the loader
    // still hides the loader, and a live loader after a disabled block or a
    // disabled block-ended statement is still seen.
    let disabled_block_two = "#[test]\nfn owner() {\n    #[cfg(any())] { let _ = 0; build_and_run_fixture(\"hello.rf\"); }\n}\n";
    assert!(
        !loads(disabled_block_two, "owner", "hello.rf"),
        "a loader after a statement inside a disabled block is not a load"
    );
    let disabled_then_live = "#[test]\nfn owner() {\n    #[cfg(any())] { let _ = 0; }\n    build_and_run_fixture(\"hello.rf\");\n}\n";
    assert!(
        loads(disabled_then_live, "owner", "hello.rf"),
        "a live loader after a disabled block is a load"
    );
    let disabled_if_then_live = "#[test]\nfn owner() {\n    #[cfg(any())] if true {}\n    build_and_run_fixture(\"hello.rf\");\n}\n";
    assert!(
        loads(disabled_if_then_live, "owner", "hello.rf"),
        "a live loader after a disabled block-ended statement is a load"
    );
    // a closure returned by `break` is not called.
    let break_closure = "#[test]\nfn owner() { drop(loop { break || { build_and_run_fixture(\"hello.rf\"); }; }); }\n";
    assert!(
        !loads(break_closure, "owner", "hello.rf"),
        "a closure returned by break is not executed"
    );
    // `break flag || { ... }` is a live disjunction, not a
    // closure; a labelled closure is still not called.
    let break_disjunction = "#[test]\nfn owner() { let flag = false; let _ = loop { break flag || { build_and_run_fixture(\"hello.rf\"); true }; }; }\n";
    assert!(
        loads(break_disjunction, "owner", "hello.rf"),
        "a disjunction after break is evaluated"
    );
    let break_label_closure = "#[test]\nfn owner() { drop(loop { break 'outer || { build_and_run_fixture(\"hello.rf\"); }; }); }\n";
    assert!(
        !loads(break_label_closure, "owner", "hello.rf"),
        "a labelled closure returned by break is not executed"
    );
    // a disabled conditional whose header is a block hides
    // its body, and an attribute run before a disabled `if` still stops at
    // that statement.
    let disabled_cond_block = "#[test]\nfn owner() { #[cfg(any())] if { true } { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(disabled_cond_block, "owner", "hello.rf"),
        "a loader in the body of a disabled conditional with a block header is not a load"
    );
    let disabled_attrs_live = "#[test]\nfn owner() { #[cfg(any())] #[allow(unused)] if true {} build_and_run_fixture(\"hello.rf\"); }\n";
    assert!(
        loads(disabled_attrs_live, "owner", "hello.rf"),
        "a live loader after a disabled attributed conditional is a load"
    );
    // a disabled conditional whose condition continues with
    // an operator or postfix call hides its body, while a live block after a
    // disabled conditional is still seen.
    let disabled_cond_op = "#[test]\nfn owner() { #[cfg(any())] if { true } && true { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(disabled_cond_op, "owner", "hello.rf"),
        "a loader in a disabled conditional with a continued header is not a load"
    );
    let disabled_cond_postfix = "#[test]\nfn owner() { #[cfg(any())] if { Some(true) }.is_some() { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(disabled_cond_postfix, "owner", "hello.rf"),
        "a loader in a disabled conditional with a postfix header is not a load"
    );
    let disabled_cond_then_block = "#[test]\nfn owner() { #[cfg(any())] if true {} { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        loads(disabled_cond_then_block, "owner", "hello.rf"),
        "a live block after a disabled conditional is a load"
    );
    // a negated loader call is still an ordinary call, so
    // its nonliteral slot poisons the body and its literal slot is a load.
    let negated_unsupported = "#[test]\nfn owner() { let n = \"fib.rf\"; let _ = !build_and_run_fixture(n).stdout.is_empty(); build_and_run_fixture(\"hello.rf\"); }\n";
    let bodies = fixture_mentions(negated_unsupported);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        record.unsupported,
        "a negated call with a nonliteral name slot is unsupported: {record:?}"
    );
    let negated_literal =
        "#[test]\nfn owner() { let _ = !build_and_run_fixture(\"hello.rf\").stdout.is_empty(); }\n";
    assert!(
        loads(negated_literal, "owner", "hello.rf"),
        "a negated literal loader call is a load"
    );
    // A macro invocation with a loader in its token tree is not a load.
    let macro_loader = "#[test]\nfn owner() { stringify!(build_and_run_fixture(\"hello.rf\")); build_and_run_fixture(\"hello.rf\"); }\n";
    assert!(
        loads(macro_loader, "owner", "hello.rf"),
        "a loader inside a macro token tree is not a load"
    );

    // nested control headers and struct patterns
    // stay disabled; a live block after a disabled if-let is seen; a keyword
    // followed by `!` is not a macro; a decimal-letter nested function name is
    // skipped; simple string escapes decode to the same spelling.
    let disabled_nested_if = "#[test]\nfn owner() { #[cfg(any())] if if true { true } else { false } { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(disabled_nested_if, "owner", "hello.rf"),
        "a loader inside a disabled if with an if header is not a load"
    );
    let disabled_match_header = "#[test]\nfn owner() { #[cfg(any())] if match true { _ => true } { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(disabled_match_header, "owner", "hello.rf"),
        "a loader inside a disabled if with a match header is not a load"
    );
    let disabled_xor_header = "#[test]\nfn owner() { #[cfg(any())] if { 1 } ^ { 0 } == 1 { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(disabled_xor_header, "owner", "hello.rf"),
        "a loader inside a disabled if with an xor header is not a load"
    );
    let disabled_struct_pattern = "#[test]\nfn owner() { #[cfg(any())] if let Run { .. } = build_and_run_fixture(\"div_zero.rf\") { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(disabled_struct_pattern, "owner", "hello.rf"),
        "a loader inside a disabled if-let with a struct pattern is not a load"
    );
    let live_after_disabled_if_let = "#[test]\nfn owner() { #[cfg(any())] if let Some(_) = None::<Run> {} { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        loads(live_after_disabled_if_let, "owner", "hello.rf"),
        "a live block after a disabled if-let is a load"
    );
    let keyword_bang_unsupported = "#[test]\nfn owner() { let n = \"fib.rf\"; if !build_and_run_fixture(n).stdout.is_empty() {} build_and_run_fixture(\"hello.rf\"); }\n";
    let bodies = fixture_mentions(keyword_bang_unsupported);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        record.unsupported,
        "a keyword followed by bang is not a macro; the nonliteral slot poisons the body: {record:?}"
    );
    let keyword_bang_literal =
        "#[test]\nfn owner() { if !build_and_run_fixture(\"hello.rf\").stdout.is_empty() {} }\n";
    assert!(
        loads(keyword_bang_literal, "owner", "hello.rf"),
        "a negated literal condition is a load"
    );
    // an escape outside the simple set makes the name slot
    // unsupported instead of guessing a spelling; a quoted decoy name does
    // not satisfy a row for the inner text; raw and cooked spellings stay
    // distinct.
    let escaped_name = "#[test]\nfn owner() { build_and_run_fixture(\"hello\\x2erf\"); build_and_run_fixture(\"hello.rf\"); }\n";
    let bodies = fixture_mentions(escaped_name);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        record.unsupported,
        "a hex escape is not in the simple set and poisons the body: {record:?}"
    );
    assert!(
        !record.loads("hello.rf"),
        "a hex-escaped name is not decoded to hello.rf: {record:?}"
    );
    let hex_only = "#[test]\nfn owner() { build_and_run_fixture(\"hello\\x2erf\"); }\n";
    let bodies = fixture_mentions(hex_only);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        record.unsupported && !record.loads("hello.rf"),
        "a hex-only load must not satisfy hello.rf: {record:?}"
    );
    let decoy = "#[test]\nfn owner() { build_and_run_fixture(\"other\\\"hello.rf\\\"\"); }\n";
    let bodies = fixture_mentions(decoy);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        !record.loads("hello.rf"),
        "a quoted decoy name must not satisfy a row for hello.rf: {record:?}"
    );
    let raw_name = "#[test]\nfn owner() { build_and_run_fixture(r\"hello.rf\"); }\n";
    assert!(
        loads(raw_name, "owner", "hello.rf"),
        "a raw string names the same fixture characters"
    );
    let cooked_newline = "#[test]\nfn owner() { build_and_run_fixture(\"a\\nb\"); }\n";
    let bodies = fixture_mentions(cooked_newline);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        record.loads("a\nb"),
        "a cooked backslash-n is a newline in the decoded name: {record:?}"
    );
    let raw_newline = "#[test]\nfn owner() { build_and_run_fixture(r\"a\\nb\"); }\n";
    let bodies = fixture_mentions(raw_newline);
    let record = bodies.get("owner").expect("the owner is recorded");
    assert!(
        !record.loads("a\nb") && record.loads("a\\nb"),
        "a raw backslash-n stays two characters: {record:?}"
    );
    let nested_roman =
        "#[test]\nfn owner() { fn \u{2160}inner() { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(nested_roman, "owner", "hello.rf"),
        "a nested fn with a decimal-letter name is not the owner's load"
    );
}

// a disabled header whose iterator or condition
// uses a struct pattern, a const block or a generic function type hides its
// body; a raw-keyword macro is a macro invocation and its argument is inert.
#[test]
fn disabled_headers_and_raw_keyword_macros_are_not_evidence() {
    let for_struct = "#[test]\nfn owner() { #[cfg(any())] for Run { .. } in [build_and_run_fixture(\"div_zero.rf\")] { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(for_struct, "owner", "hello.rf"),
        "a loader inside a disabled for over a struct pattern is not a load"
    );
    assert!(
        !loads(for_struct, "owner", "div_zero.rf"),
        "the iterator of a disabled for is disabled too"
    );
    let const_block = "#[test]\nfn owner() { #[cfg(any())] if const { true } { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(const_block, "owner", "hello.rf"),
        "a const block inside a disabled condition is not the body"
    );
    let generic_arrow = "#[test]\nfn owner() { #[cfg(any())] if let Some(_) = None::<fn() -> bool> {} { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        loads(generic_arrow, "owner", "hello.rf"),
        "the arrow inside a generic type does not close the list early: the live block after the disabled if-let is a load"
    );
    let async_header = "#[test]\nfn owner() { #[cfg(any())] if async { true }.await { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(async_header, "owner", "hello.rf"),
        "an async block inside a disabled condition is not the body"
    );
    let amp_let = "#[test]\nfn owner() { #[cfg(any())] if true && let Run { .. } = build_and_run_fixture(\"div_zero.rf\") { build_and_run_fixture(\"hello.rf\"); } }\n";
    assert!(
        !loads(amp_let, "owner", "hello.rf") && !loads(amp_let, "owner", "div_zero.rf"),
        "a let-chain struct pattern inside a disabled if is not evidence"
    );
    let raw_macro = "macro_rules! r#if { ($e:expr) => {} }\n#[test]\nfn owner() { r#if!({ let run = build_and_run_fixture(\"hello.rf\"); assert_ran(&run, 0, \"hello\\n\"); }); }\n";
    assert!(
        !loads(raw_macro, "owner", "hello.rf"),
        "a raw-keyword macro expands to nothing; its argument is not a load"
    );
    let raw_macro_live = "macro_rules! r#if { ($e:expr) => {} }\n#[test]\nfn owner() { r#if!({ build_and_run_fixture(\"hello.rf\"); }); build_and_run_fixture(\"arith.rf\"); }\n";
    assert!(
        loads(raw_macro_live, "owner", "arith.rf") && !loads(raw_macro_live, "owner", "hello.rf"),
        "a live load after a raw-keyword macro is seen and the macro argument is skipped"
    );
}

/// One diagnostic-repair example: the failing program,
/// the exact diagnostic fields it must produce, the edits applied to the
/// failing source that fix it, and a nearby control program that is already
/// legal. Each edit replaces the single occurrence of its `from` text with
/// `to`, so the repaired program is never written out by hand: the test
/// applies the edits, checks the exact fields and both renderings, then
/// re-runs the whole library pipeline on the resulting source.
struct Repair {
    name: &'static str,
    source: &'static str,
    code: &'static str,
    line: u64,
    column: u64,
    message: &'static str,
    reason: &'static str,
    help: &'static str,
    edits: &'static [(&'static str, &'static str)],
    control: &'static str,
}

const REPAIRS: &[Repair] = &[
    Repair {
        name: "unit_return_operand",
        source: "fn u(x: Int) {} fn g() {} fn main() { return u(g()); }",
        code: "E1105",
        line: 1,
        column: 48,
        message: "expression produces no value",
        reason: "the expression has type `()`, so it cannot be used where `Int` is required.",
        help: "call the function as a statement first, then supply an expression of type `Int` here, and call it as a statement first, then write `return;` without a value, because the call returns no value.",
        edits: &[("return u(g());", "g(); u(0); return;")],
        control: "fn u(x: Int) {} fn g() {} fn main() { g(); u(0); }",
    },
    Repair {
        name: "nested_operand_peer",
        source: "fn g() { } fn main() { g() == (missing + 2) }",
        code: "E1001",
        line: 1,
        column: 32,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling and replace the `()` operand with an `Int` expression so both operands of `==` or `!=` have the same type, and print the result in a statement, because the block's value must be `()`.",
        edits: &[(
            "g() == (missing + 2)",
            "let missing: Int = 0; g(); print(0 == (missing + 2));",
        )],
        control: "fn g() { } fn main() { g(); print(0 == 1); }",
    },
    Repair {
        name: "main_signature_local",
        source: "fn main(x: Int) { main(x) }",
        code: "E1006",
        line: 1,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and declare `let x = 0;` inside `main` before its use, and remove the argument from every call to `main`.",
        edits: &[
            ("fn main(x: Int) {", "fn main() { let x = 0;"),
            ("main(x) }", "main(); }"),
        ],
        control: "fn main() { main(); }",
    },
    Repair {
        name: "return_grouped_value",
        source: "fn main() { return (1",
        code: "E0201",
        line: 1,
        column: 22,
        message: "expected `)` to close the parenthesised expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the value and write `return;` at the end of the file, and close the remaining open blocks or parentheses with `}`.",
        edits: &[("return (1", "return; }")],
        control: "fn main() { }",
    },
    Repair {
        name: "nested_argument_closer",
        source: "fn n(x: Int) -> Int { x }\nfn pair(x: Int, y: Int) {}\nfn main() { pair(n(1",
        code: "E0201",
        line: 3,
        column: 21,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, add `, 0` for the remaining parameter and `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("pair(n(1", "pair(n(1), 0); }")],
        control: "fn n(x: Int) -> Int { x }\nfn pair(x: Int, y: Int) {}\nfn main() { pair(1, 2); }",
    },
    Repair {
        name: "equality_group_unchanged",
        source: "fn main() { let ok = 1 == (2",
        code: "E0201",
        line: 1,
        column: 29,
        message: "expected `)` to close the parenthesised expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `)` to close the parenthesised expression at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("1 == (2", "1 == (2); }")],
        control: "fn main() { let ok = 1 == 2; }",
    },
    Repair {
        name: "annotation_use",
        source: "fn main() { let x: Int = true; print(x + 1); }",
        code: "E1101",
        line: 1,
        column: 26,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expression to produce `Int` such as `0`; the binding is used where an `Int` is required.",
        edits: &[("= true", "= 0")],
        control: "fn main() { let x = 0; print(x + 1); }",
    },
    Repair {
        name: "unit_initializer",
        source: "fn g() { } fn main() { let x = g(); }",
        code: "E1105",
        line: 1,
        column: 32,
        message: "expression produces no value",
        reason: "the expression has type `()`, so it cannot initialize a variable.",
        help: "call the function as a statement first, then initialize the variable with a value such as `0`.",
        edits: &[("let x = g(); }", "g(); let x = 0; }")],
        control: "fn g() { } fn main() { let x = 0; }",
    },
    Repair {
        name: "main_call_other_function",
        source: "fn helper() { main(1); } fn main(n: Int) {}",
        code: "E1006",
        line: 1,
        column: 29,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and remove the argument from every call to `main`.",
        edits: &[("main(1)", "main()"), ("main(n: Int)", "main()")],
        control: "fn helper() {} fn main() {}",
    },
    Repair {
        name: "argument_count",
        source: "fn f(a: Int) { } fn main() { f(1, 2); }",
        code: "E1103",
        line: 1,
        column: 30,
        message: "function `f` takes 1 argument, found 2",
        reason: "the number of arguments in a call must equal the number of parameters in the declaration.",
        help: "pass exactly 1 argument to `f`.",
        edits: &[("f(1, 2)", "f(1)")],
        control: "fn f(a: Int) { } fn main() { f(0); }",
    },
    Repair {
        name: "immutable_assignment",
        source: "fn main() { let a = 1; a = 2; }",
        code: "E1106",
        line: 1,
        column: 24,
        message: "cannot assign to immutable variable `a`",
        reason: "the binding was declared without `mut`, and parameters are always immutable.",
        help: "declare the binding as `let mut a = ...;` if it must change.",
        edits: &[("let a = 1", "let mut a = 1")],
        control: "fn main() { let a = 1; }",
    },
    Repair {
        name: "immutable_parameter_assignment",
        source: "fn f(a: Int) { a = 2; } fn main() { }",
        code: "E1106",
        line: 1,
        column: 16,
        message: "cannot assign to immutable variable `a`",
        reason: "the binding was declared without `mut`, and parameters are always immutable.",
        help: "declare a mutable local that shadows the parameter with `let mut a = a;` at the start of the function body if it must change.",
        edits: &[("fn f(a: Int) { ", "fn f(a: Int) { let mut a = a; ")],
        control: "fn f(a: Int) { let mut b = a; b = 2; } fn main() { }",
    },
    Repair {
        name: "bare_return_in_value_function",
        source: "fn f() -> Int { return; } fn main() { }",
        code: "E1107",
        line: 1,
        column: 17,
        message: "`return` without a value in a function returning `Int`",
        reason: "a function that declares a return type must return a value of that type.",
        help: "return a value, as in `return value;`, or remove the return type so the function returns nothing and write `return;` without a value.",
        edits: &[("return;", "return 0;")],
        control: "fn f() -> Int { 0 }\nfn main() { }",
    },
    Repair {
        name: "print_initializer",
        source: "fn main() { let x: Int = print(1); }",
        code: "E1111",
        line: 1,
        column: 26,
        message: "`print` cannot be used where a value is required",
        reason: "`print` writes a line and produces no value, so it cannot be used where `Int` is required.",
        help: "keep the `print(...);` as a statement, then initialize the variable with a value of type `Int` such as `0`.",
        edits: &[("let x: Int = print(1);", "print(1); let x: Int = 0;")],
        control: "fn main() { let x: Int = 0; print(x); }",
    },
    Repair {
        name: "function_as_value",
        source: "fn g() { } fn main() { let x = g; }",
        code: "E1008",
        line: 1,
        column: 32,
        message: "function `g` cannot be used as a value",
        reason: "a function name may appear only as the callee of a call, and Reef has no first-class functions.",
        help: "call the function as a statement `g(...);`, then initialize the variable with a value such as `0`; it returns no value.",
        edits: &[("let x = g; }", "g(); let x = 0; }")],
        control: "fn g() { } fn main() { let x = 0; }",
    },
    Repair {
        name: "parenthesised_statement",
        source: "fn main() { (print(1)); }",
        code: "E0202",
        line: 1,
        column: 13,
        message: "only a call may be used as an expression statement",
        reason: "in Reef an expression statement must be a call to a function or to `print`; other expressions are not statements.",
        help: "remove the parentheses around the call; a call is a statement on its own.",
        edits: &[("(print(1));", "print(1);")],
        control: "fn main() { print(0); }",
    },
    Repair {
        name: "undefined_name",
        source: "fn main() { print(missing); }",
        code: "E1001",
        line: 1,
        column: 19,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing = ...;` before this use, or fix the spelling.",
        edits: &[("print(missing);", "let missing = 1; print(missing);")],
        control: "fn main() { print(1); }",
    },
    Repair {
        name: "main_unit_tail_other_function",
        source: "fn helper() { main() }
fn main(n: Int) {}",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`.",
        edits: &[("fn main(n: Int) {}", "fn main() {}")],
        control: "fn other() { main() }
fn main() {}",
    },
    Repair {
        name: "main_equality_param_sibling",
        source: "fn helper(x: Int) -> Bool { main() == x }
fn main() -> Int { 1 }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace every other call to `main` whose result is used with a value such as `0`.",
        edits: &[
            ("main() == x", "0 == x"),
            ("fn main() -> Int { 1 }", "fn main() { }"),
        ],
        control: "fn helper(x: Int) -> Bool { x == 0 }
fn main() { }",
    },
    Repair {
        name: "parser_enclosing_result_conflict",
        source: "fn accept(i: Int) {}
fn main() { accept(true == (true",
        code: "E0201",
        line: 2,
        column: 33,
        message: "expected `)` to close the parenthesised expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `)` to close the parenthesised expression and replace the expression with a value of type `Int` (such as `0`), add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("accept(true == (true", "accept(0); }")],
        control: "fn accept(i: Int) {}
fn main() { accept(1); }",
    },
    Repair {
        name: "parser_condition_nested_conflict",
        source: "fn main() { if 1 < (2 == (3",
        code: "E0201",
        line: 1,
        column: 28,
        message: "expected `)` to close the parenthesised expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `)` to close the parenthesised expression and replace the expression with a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `)`, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`.",
        edits: &[("if 1 < (2 == (3", "if 1 < (0) { } }")],
        control: "fn main() { if 1 < 0 { } }",
    },
    Repair {
        name: "main_equality_bool_param_sibling",
        source: "fn helper(x: Bool) -> Bool { main() == x }
fn main() -> Int { 1 }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace every other call to `main` whose result is used with a value such as `false`.",
        edits: &[
            ("main() == x", "false == x"),
            ("fn main() -> Int { 1 }", "fn main() { }"),
        ],
        control: "fn helper(x: Bool) -> Bool { x == false }
fn main() { }",
    },
    Repair {
        name: "main_shadowed_binding_use",
        source: "fn helper(x: Bool) -> Bool { let x = main(); print(x + 1); x == x }
fn main() -> Bool { true }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace `main()` in the `let` initializer with a value such as `0`.",
        edits: &[
            ("let x = main();", "let x = 0;"),
            ("fn main() -> Bool { true }", "fn main() { }"),
        ],
        control: "fn helper(x: Bool) -> Bool { let x = 1; print(x + 0); x == x }
fn main() { }",
    },
    Repair {
        name: "main_explicit_return",
        source: "fn helper() -> Bool { return main(); }
fn main() -> Int { 1 }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace every other call to `main` whose result is used with a value such as `false`.",
        edits: &[
            ("return main();", "return false;"),
            ("fn main() -> Int { 1 }", "fn main() { }"),
        ],
        control: "fn helper() -> Bool { return true; }
fn main() { }",
    },
    Repair {
        name: "main_assigned_bool_target",
        source: "fn helper() -> Bool { let mut b = true; b = main(); b }
fn main() -> Int { 1 }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace every other call to `main` whose result is used with a value such as `false`.",
        edits: &[
            ("b = main();", "b = false;"),
            ("fn main() -> Int { 1 }", "fn main() { }"),
        ],
        control: "fn helper() -> Bool { let mut b = false; b = true; b }
fn main() { }",
    },
    Repair {
        name: "main_indirect_assign_bool",
        source: "fn helper() -> Bool { let mut b = true; let x = main(); b = x; b }
fn main() -> Int { 1 }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace `main()` in the `let` initializer with a value such as `false`.",
        edits: &[
            ("let x = main();", "let x = false;"),
            ("fn main() -> Int { 1 }", "fn main() { }"),
        ],
        control: "fn helper() -> Bool { let mut b = false; let x = true; b = x; b == false }
fn main() { }",
    },
    Repair {
        name: "main_inferred_bool_binding",
        source: "fn helper() -> Bool { let x = main(); x == true }
fn main() -> Int { 1 }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace `main()` in the `let` initializer with a value such as `false`.",
        edits: &[
            ("let x = main();", "let x = false;"),
            ("fn main() -> Int { 1 }", "fn main() { }"),
        ],
        control: "fn helper() -> Bool { let x = true; x == true }
fn main() { }",
    },
    Repair {
        name: "main_mixed_bool_int_samples",
        source: "fn helper() -> Int { let mut b = true; b = main(); main() }
fn main() -> Int { 1 }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace every other call to `main` whose result is used with `false` where a `Bool` is required and `0` where an `Int` is required.",
        edits: &[
            ("b = main();", "b = false;"),
            ("b = false; main()", "b = false; 0"),
            ("fn main() -> Int { 1 }", "fn main() { }"),
        ],
        control: "fn helper() -> Int { let mut b = false; b = true; if b { print(1); } 0 }
fn main() { }",
    },
    Repair {
        name: "main_alias_bool_use",
        source: "fn helper() -> Bool { let x = main(); let y = x; y == true }
fn main() -> Int { 1 }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace `main()` in the `let` initializer with a value such as `false`.",
        edits: &[
            ("let x = main();", "let x = false;"),
            ("fn main() -> Int { 1 }", "fn main() { }"),
        ],
        control: "fn helper() -> Bool { let x = true; let y = x; y == true }
fn main() { }",
    },
    Repair {
        name: "review30_assignment_constraint",
        source: "fn main() { let mut x = 0; x = (true",
        code: "E0201",
        line: 1,
        column: 37,
        message: "expected `)` to close the parenthesised expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace the value inside the parentheses with an expression of type `Int` (such as `0`), write `)` to close the parenthesised expression at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("x = (true", "x = (0); }")],
        control: "fn main() { let mut x = 0; x = 2; }",
    },
    Repair {
        name: "review30_return_print_origin",
        source: "fn main() {} fn f() -> Int { return print(1",
        code: "E0201",
        line: 1,
        column: 44,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and return a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `}`.",
        edits: &[("return print(1", "print(1); return 0; }")],
        control: "fn main() {} fn f() -> Int { print(1); return 2; }",
    },
    Repair {
        name: "review30_nested_condition",
        source: "fn n(x: Int) -> Int { x }\nfn pred(x: Int) -> Bool { true }\nfn main() { if pred(n(1",
        code: "E0201",
        line: 3,
        column: 24,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, add `)` to close the argument list at the end of the file, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`.",
        edits: &[("if pred(n(1", "if pred(n(1)) { } }")],
        control: "fn n(x: Int) -> Int { x }\nfn pred(x: Int) -> Bool { true }\nfn main() { if pred(2) { } }",
    },
    Repair {
        name: "review30_nested_trailing_comma",
        source: "fn n(x: Int, y: Int) -> Int { x }\nfn pair(x: Int, y: Bool) {}\nfn main() { pair(n(1,",
        code: "E0201",
        line: 3,
        column: 22,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write an argument after `,` (such as `0`), add `)` to close the argument list, add `, false` for the remaining parameter and `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("pair(n(1,", "pair(n(1, 0), false); }")],
        control: "fn n(x: Int, y: Int) -> Int { x }\nfn pair(x: Int, y: Bool) {}\nfn main() { pair(1, true); }",
    },
    Repair {
        name: "review30_conflicting_assignment_help",
        source: "fn main() { let mut x: Int = true; x = 1; if x {} }",
        code: "E1101",
        line: 1,
        column: 30,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the expected type to `Bool` and change the assigned value to a `Bool` value such as `false`; the binding is used where a `Bool` is required.",
        edits: &[(
            "let mut x: Int = true; x = 1;",
            "let mut x: Bool = true; x = false;",
        )],
        control: "fn main() { let mut y: Bool = true; y = false; if y {} }",
    },
    Repair {
        name: "review30_conflicting_use_help",
        source: "fn main() { let x: Int = true; print(x + 1); if x {} }",
        code: "E1101",
        line: 1,
        column: 26,
        message: "type mismatch: expected `Int`, found `Bool`",
        reason: "a value of type `Bool` cannot be used where `Int` is required; Reef has no implicit conversions.",
        help: "change the binding and its uses to one type: the binding is used where both `Int` and `Bool` are required, so changing only the annotation or the initializer still leaves a use rejected.",
        edits: &[(
            "let x: Int = true; print(x + 1); if x {}",
            "let x: Int = 1; print(x + 1); if x == 1 {}",
        )],
        control: "fn main() { let x: Int = 2; print(x + 2); if x == 2 {} }",
    },
    Repair {
        name: "review31_unannotated_let_print",
        source: "fn main() { let x = print(1",
        code: "E0201",
        line: 1,
        column: 28,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the `print` call, write `;` after it, move the `print` before the `let`, and initialize the variable with a value such as `0` at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let x = print(1", "print(1); let x = 0; }")],
        control: "fn main() { let x = 0; print(x); }",
    },
    Repair {
        name: "review31_return_print_trailing_comma",
        source: "fn main() {} fn f() -> Int { return print(1,",
        code: "E0201",
        line: 1,
        column: 45,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write an argument after `,` (such as `0`), add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and return a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `}`.",
        edits: &[("return print(1,", "print(1, 0); return 0; }")],
        control: "fn main() {} fn f() -> Int { print(1, 2); return 2; }",
    },
    Repair {
        name: "review31_alias_after_shadow_block",
        source: "fn helper() -> Bool { let x = main(); let y = x; { let y = 1; } y }\nfn main() -> Int { 1 }",
        code: "E1006",
        line: 2,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace `main()` in the `let` initializer with a value such as `false`.",
        edits: &[
            ("let x = main();", "let x = false;"),
            ("fn main() -> Int { 1 }", "fn main() { }"),
        ],
        control: "fn helper() -> Bool { let x = false; x }\nfn main() { }",
    },
    Repair {
        name: "review31_group_in_call_order",
        source: "fn n(x: Int) -> Int { x }\nfn pair(x: Int, y: Bool) {}\nfn main() { pair((n(1",
        code: "E0201",
        line: 3,
        column: 22,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, add `)` to close the parenthesised expression, add `, false` for the remaining parameter and `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("pair((n(1", "pair((n(1)), false); }")],
        control: "fn n(x: Int) -> Int { x }\nfn pair(x: Int, y: Bool) {}\nfn main() { pair((0), true); }",
    },
    Repair {
        name: "review31_condition_chain_compare",
        source: "fn n(x: Int) -> Int { x }\nfn main() { if !n(n(1",
        code: "E0201",
        line: 2,
        column: 22,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, add `)` to close the argument list, then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`) at the end of the file, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`.",
        edits: &[("if !n(n(1", "if !(n(n(1)) == 0) { } }")],
        control: "fn n(x: Int) -> Int { x }\nfn main() { if !(n(1) == 0) { } }",
    },
    Repair {
        name: "review31_call_result_matches",
        source: "fn id(x: Int) -> Int { x }\nfn main() { let a: Int = id(missing); }",
        code: "E1001",
        line: 2,
        column: 29,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling.",
        edits: &[(
            "let a: Int = id(missing);",
            "let missing: Int = 0; let a: Int = id(missing);",
        )],
        control: "fn id(x: Int) -> Int { x }\nfn main() { let a: Int = id(1); }",
    },
    Repair {
        name: "review31_operand_step_nested_operator",
        source: "fn g() { }\nfn b(x: Int) -> Bool { x == 0 }\nfn main() { let k = g() == (b(missing) + 1); }",
        code: "E1001",
        line: 3,
        column: 31,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling, and the operator needs an operand of type `Int`, so use an `Int` expression instead, then call the `()` operand as a statement and replace it with an `Int` expression so both operands of `==` or `!=` have the same type.",
        edits: &[(
            "let k = g() == (b(missing) + 1);",
            "g(); let missing: Int = 0; let k = 0 == (missing + 1);",
        )],
        control: "fn g() { }\nfn b(x: Int) -> Bool { x == 0 }\nfn main() { g(); print(b(0)); }",
    },
    Repair {
        name: "review31_terminal_condition_move",
        source: "fn n(x: Int) -> Int { x }\nfn u(x: Int) {}\nfn main() { if !n(u(1",
        code: "E0201",
        line: 3,
        column: 22,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1` at the end of the file, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`.",
        edits: &[("if !n(u(1", "u(1); if 0 < 1 { } }")],
        control: "fn n(x: Int) -> Int { x }\nfn u(x: Int) {}\nfn main() { u(0); if n(1) == 0 { } }",
    },
    Repair {
        name: "review31_matching_equality_outer_step",
        source: "fn id(x: Int) -> Int { x }\nfn main() { let result: Int = id(1) == id(missing); }",
        code: "E1001",
        line: 2,
        column: 43,
        message: "undefined variable `missing`",
        reason: "no visible `let` binding or parameter has this name at this point in the program.",
        help: "declare the variable with `let missing: Int = ...;` before this use, or fix the spelling, and write an `Int` expression instead of the comparison, because a comparison produces a `Bool`.",
        edits: &[(
            "let result: Int = id(1) == id(missing);",
            "let missing: Int = 0; let result: Int = 0;",
        )],
        control: "fn id(x: Int) -> Int { x }\nfn main() { let result: Int = 0; print(id(1) == 0); }",
    },
    Repair {
        name: "review32_bool_call_in_int_slot",
        source: "fn n(x: Int) -> Int { x }\nfn pred(x: Int) -> Bool { true }\nfn main() { if !n(pred(1",
        code: "E0201",
        line: 3,
        column: 25,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, then replace the call with an `Int` value (such as `0`), add `)` to close the argument list, then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`) at the end of the file, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`.",
        edits: &[("if !n(pred(1", "if !(n(0) == 0) { } }")],
        control: "fn n(x: Int) -> Int { x }
fn pred(x: Int) -> Bool { true }
fn main() { if !(n(1) == 0) { } }",
    },
    Repair {
        name: "review32_group_replacement_keeps_enclosing_parameter",
        source: "fn pair(x: Int, y: Bool) {}\nfn main() { pair((true",
        code: "E0201",
        line: 2,
        column: 23,
        message: "expected `)` to close the parenthesised expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace the value inside the parentheses with an expression of type `Int` (such as `0`), write `)` to close the parenthesised expression, add `, false` for the remaining parameter and `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("pair((true", "pair((0), false); }")],
        control: "fn pair(x: Int, y: Bool) {}
fn main() { pair((1), true); }",
    },
    Repair {
        name: "review32_unit_call_initializer",
        source: "fn u(x: Int) {} fn main() { let value = u(1",
        code: "E0201",
        line: 1,
        column: 44,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the call, write `;` after it, move the call before the `let`, and initialize the variable with a value such as `0` at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let value = u(1", "u(1); let value = 0; }")],
        control: "fn u(x: Int) {} fn main() { let value = 0; }",
    },
    Repair {
        name: "review32_unit_call_return",
        source: "fn u(x: Int) {} fn main() {} fn f() -> Int { return u(1",
        code: "E0201",
        line: 1,
        column: 56,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the call, write `;` after it, move the call before the `return`, and return a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `}`.",
        edits: &[("return u(1", "u(1); return 0; }")],
        control: "fn u(x: Int) {} fn main() {} fn f() -> Int { u(0); return 1; }",
    },
    Repair {
        name: "review32_alias_after_redeclaration",
        source: "fn helper() -> Bool {
    let x = main();
    let y = x;
    let x = 1;
    y
}
fn main() -> Int {
    1
}",
        code: "E1006",
        line: 7,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace `main()` in the `let` initializer with a value such as `false`.",
        edits: &[
            ("let x = main();", "let x = false;"),
            (
                "fn main() -> Int {
    1
}",
                "fn main() { }",
            ),
        ],
        control: "fn helper() -> Bool {
    let x = true;
    let x = 1;
    let y = x;
    y == 1
}
fn main() { }",
    },
    Repair {
        name: "review32_let_bool_int_call",
        source: "fn n(x: Int) -> Int { x }\nfn main() { let b: Bool = n(1",
        code: "E0201",
        line: 2,
        column: 30,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, then compare the call's result with an `Int` value (such as `== 0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let b: Bool = n(1", "let b: Bool = n(1) == 0; }")],
        control: "fn n(x: Int) -> Int { x }\nfn main() { let b: Bool = false; }",
    },
    Repair {
        name: "review32_let_int_bool_call",
        source: "fn b(x: Int) -> Bool { true }\nfn main() { let a: Int = b(1",
        code: "E0201",
        line: 2,
        column: 29,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, then replace the call with an `Int` value (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let a: Int = b(1", "let a: Int = 0; }")],
        control: "fn b(x: Int) -> Bool { true }\nfn main() { let a: Int = 1; }",
    },
    Repair {
        name: "review32_operand_bool_int_call",
        source: "fn n(x: Int) -> Int { x }\nfn main() { let z = !n(1",
        code: "E0201",
        line: 2,
        column: 25,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z = !n(1", "let z = !(n(1) == 0); }")],
        control: "fn n(x: Int) -> Int { x }\nfn main() { let z = !(n(2) == 0); }",
    },
    Repair {
        name: "review32_unit_call_argument",
        source: "fn u(x: Int) {} fn take(x: Int) {} fn main() { take(u(1",
        code: "E0201",
        line: 1,
        column: 56,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the call, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead, add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("take(u(1", "u(1); take(0); }")],
        control: "fn u(x: Int) {} fn take(x: Int) {} fn main() { u(0); take(1); }",
    },
    Repair {
        name: "review32_unit_call_operand",
        source: "fn u(x: Int) {} fn main() { let x = 1 + u(1",
        code: "E0201",
        line: 1,
        column: 44,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the call, write `;` after it, move the call before the statement, and write an expression of type `Int` (such as `0`) instead at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let x = 1 + u(1", "u(1); let x = 1 + 0; }")],
        control: "fn u(x: Int) {} fn main() { let x = 1 + 0; }",
    },
    Repair {
        name: "review32_operator_int_in_bool_slot",
        source: "fn n(x: Int) -> Int { x }\nfn main() { let z: Bool = 1 + n(1",
        code: "E0201",
        line: 2,
        column: 34,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Bool = 1 + n(1", "let z: Bool = true; }")],
        control: "fn n(x: Int) -> Int { x }
fn main() { let z: Bool = false; }",
    },
    Repair {
        name: "review32_operator_bool_in_int_slot",
        source: "fn n(x: Int) -> Int { x }\nfn main() { let z: Int = 1 < n(1",
        code: "E0201",
        line: 2,
        column: 33,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, then replace the expression with a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Int = 1 < n(1", "let z: Int = 0; }")],
        control: "fn n(x: Int) -> Int { x }
fn main() { let z: Int = 1; }",
    },
    Repair {
        name: "review32_argument_bool_for_int",
        source: "fn n(x: Int) -> Int { x } fn main() { let z = n(true",
        code: "E0201",
        line: 1,
        column: 53,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace argument 1 with a value of type `Int` (such as `0`), then add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("n(true", "n(0); }")],
        control: "fn n(x: Int) -> Int { x } fn main() { let z = n(1); }",
    },
    Repair {
        name: "review32_argument_unit_callee",
        source: "fn take(x: Int) {} fn main() { take(true",
        code: "E0201",
        line: 1,
        column: 41,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace argument 1 with a value of type `Int` (such as `0`) then add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("take(true", "take(0); }")],
        control: "fn take(x: Int) {} fn main() { take(1); }",
    },
    Repair {
        name: "review32_argument_trailing_comma",
        source: "fn take(x: Int) {} fn main() { take(true,",
        code: "E0201",
        line: 1,
        column: 42,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the `,` after the last argument, then replace argument 1 with a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `)`, `;` and `}`.",
        edits: &[("take(true,", "take(0); }")],
        control: "fn take(x: Int) {} fn main() { take(2); }",
    },
    Repair {
        name: "review32_argument_second_parameter",
        source: "fn n(x: Int, y: Bool) -> Int { x } fn main() { let z = n(1, 2",
        code: "E0201",
        line: 1,
        column: 62,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace argument 2 with a value of type `Bool` (such as `false`), then add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("n(1, 2", "n(1, false); }")],
        control: "fn n(x: Int, y: Bool) -> Int { x } fn main() { let z = n(0, true); }",
    },
    Repair {
        name: "review32_argument_int_for_bool",
        source: "fn n(x: Bool) -> Bool { x } fn main() { let z = n(1",
        code: "E0201",
        line: 1,
        column: 52,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace argument 1 with a value of type `Bool` (such as `false`), then add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("n(1", "n(false); }")],
        control: "fn n(x: Bool) -> Bool { x } fn main() { let z = n(true); }",
    },
    Repair {
        name: "review32_excess_argument_trailing_comma",
        source: "fn n(x: Int) -> Int { x } fn main() { let z = n(1, true,",
        code: "E0201",
        line: 1,
        column: 57,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the `,` after the last argument, then remove the extra argument at the end of the file, and close the remaining open blocks or parentheses with `)`, `;` and `}`.",
        edits: &[("n(1, true,", "n(1); }")],
        control: "fn n(x: Int) -> Int { x } fn main() { let z = n(2); }",
    },
    Repair {
        name: "review32_argument_operand_int",
        source: "fn n(x: Int) -> Int { x } fn main() { let z = n(1 + true",
        code: "E0201",
        line: 1,
        column: 57,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace argument 1 with a value of type `Int` (such as `0`), then add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("n(1 + true", "n(1 + 0); }")],
        control: "fn n(x: Int) -> Int { x } fn main() { let z = n(1 + 1); }",
    },
    Repair {
        name: "review32_argument_operand_bool",
        source: "fn n(x: Bool) -> Bool { x } fn main() { let z = n(true && 1",
        code: "E0201",
        line: 1,
        column: 60,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace argument 1 with a value of type `Bool` (such as `false`), then add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("n(true && 1", "n(true && false); }")],
        control: "fn n(x: Bool) -> Bool { x } fn main() { let z = n(true && true); }",
    },
    Repair {
        name: "review32_argument_operand_unary",
        source: "fn n(x: Int) -> Int { x } fn main() { let z = n(-true",
        code: "E0201",
        line: 1,
        column: 54,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace argument 1 with a value of type `Int` (such as `0`), then add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("n(-true", "n(-0); }")],
        control: "fn n(x: Int) -> Int { x } fn main() { let z = n(-1); }",
    },
    Repair {
        name: "review32_argument_operand_trailing_comma",
        source: "fn n(x: Int) -> Int { x } fn main() { let z = n(1 + true,",
        code: "E0201",
        line: 1,
        column: 58,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the `,` after the last argument, then replace argument 1 with a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `)`, `;` and `}`.",
        edits: &[("n(1 + true,", "n(1 + 0); }")],
        control: "fn n(x: Int) -> Int { x } fn main() { let z = n(2 + 1); }",
    },
    Repair {
        name: "review32_grouped_operator_conflict",
        source: "fn n(x: Int) -> Int { x } fn main() { let z: Bool = 1 + (n(1",
        code: "E0201",
        line: 1,
        column: 61,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Bool = 1 + (n(1", "let z: Bool = true; }")],
        control: "fn n(x: Int) -> Int { x }
fn main() { let z: Bool = false; }",
    },
    Repair {
        name: "review32_trailing_comma_operator_conflict",
        source: "fn n(x: Int) -> Int { x } fn main() { let z: Bool = 1 + n(1,",
        code: "E0201",
        line: 1,
        column: 61,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the `,` after the last argument, add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Bool = 1 + n(1,", "let z: Bool = true; }")],
        control: "fn n(x: Int) -> Int { x } fn main() { let z: Bool = false; }",
    },
    Repair {
        name: "review33_trailing_comma_value_step",
        source: "fn n(x: Int) -> Int { x } fn main() { let b: Bool = n(1,",
        code: "E0201",
        line: 1,
        column: 57,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the `,` after the last argument, add `)` to close the argument list, then compare the call's result with an `Int` value (such as `== 0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let b: Bool = n(1,", "let b: Bool = n(1) == 0; }")],
        control: "fn n(x: Int) -> Int { x } fn main() { let b: Bool = false; }",
    },
    Repair {
        name: "review33_zero_parameter_call_open",
        source: "fn zero() {} fn main() { zero(",
        code: "E0201",
        line: 1,
        column: 31,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, because the call takes no arguments at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("main() { zero(", "main() { zero(); }")],
        control: "fn zero() {} fn other() { zero(); } fn main() { }",
    },
    Repair {
        name: "review33_parameter_call_open",
        source: "fn pair(x: Int, y: Bool) {} fn main() { pair(",
        code: "E0201",
        line: 1,
        column: 46,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `0, false` for the parameters and `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("main() { pair(", "main() { pair(0, false); }")],
        control: "fn pair(x: Int, y: Bool) {} fn main() { pair(1, true); }",
    },
    Repair {
        name: "review33_earlier_argument_operand",
        source: "fn take(a: Int, b: Int) {} fn main() { take(1 + true, 0",
        code: "E0201",
        line: 1,
        column: 56,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace argument 1 with a value of type `Int` (such as `0`) then add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("take(1 + true, 0", "take(1 + 0, 0); }")],
        control: "fn take(a: Int, b: Int) {} fn main() { take(1 + 1, 1); }",
    },
    Repair {
        name: "review33_chained_unary_operand",
        source: "fn take(x: Bool) {} fn main() { take(!-true",
        code: "E0201",
        line: 1,
        column: 44,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "replace argument 1 with a value of type `Bool` (such as `false`) then add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("take(!-true", "take(false); }")],
        control: "fn take(x: Bool) {} fn main() { take(true); }",
    },
    Repair {
        name: "review33_replaced_expression_argument",
        source: "fn pair(x: Int, y: Bool) {} fn main() { pair(1 < (2",
        code: "E0201",
        line: 1,
        column: 52,
        message: "expected `)` to close the parenthesised expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `)` to close the parenthesised expression and replace the expression with a value of type `Int` (such as `0`), add `, false` for the remaining parameter and `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("pair(1 < (2", "pair(0, false); }")],
        control: "fn pair(x: Int, y: Bool) {} fn main() { pair(1, true); }",
    },
    Repair {
        name: "review33_unit_call_nested_initializer",
        source: "fn n(x: Int) -> Int { x } fn u(x: Int) {} fn main() { let value = u(n(1",
        code: "E0201",
        line: 1,
        column: 72,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, add `)` to close the argument list, write `;` after it, move the call before the `let`, and initialize the variable with a value such as `0` at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let value = u(n(1", "u(n(1)); let value = 0; }")],
        control: "fn n(x: Int) -> Int { x } fn u(x: Int) {} fn main() { u(n(2)); let value = 1; }",
    },
    Repair {
        name: "review33_unit_return_print",
        source: "fn main() { return print(1",
        code: "E0201",
        line: 1,
        column: 27,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and write `return;` without a value at the end of the file, and close the remaining open blocks or parentheses with `}`.",
        edits: &[("return print(1", "print(1); return; }")],
        control: "fn main() { print(2); return; }",
    },
    Repair {
        name: "review33_unit_return_call",
        source: "fn u(x: Int) {} fn main() { return u(1",
        code: "E0201",
        line: 1,
        column: 39,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the call, write `;` after it, move the call before the `return`, and write `return;` without a value at the end of the file, and close the remaining open blocks or parentheses with `}`.",
        edits: &[("return u(1", "u(1); return; }")],
        control: "fn u(x: Int) {} fn main() { u(2); return; }",
    },
    Repair {
        name: "review33_unit_return_value_function",
        source: "fn u() {} fn f() -> Int { return u(1",
        code: "E0201",
        line: 1,
        column: 37,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the extra argument and add `)` to close the argument list, write `;` after it, move the call before the `return`, and return a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `}`.",
        edits: &[(
            "return u(1",
            "u(); return 0; }
fn main() { }",
        )],
        control: "fn u() {} fn f() -> Int { u(); return 1; }\nfn main() { }",
    },
    Repair {
        name: "review33_alias_assignment",
        source: "fn helper() -> Bool {
    let x = main();
    let mut y = x;
    let x = 1;
    y = true;
    y
}
fn main() -> Int {
    1
}",
        code: "E1006",
        line: 8,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and print or remove the returned value in the body because `main` returns no value, and replace `main()` in the `let` initializer with a value such as `false`.",
        edits: &[
            ("let x = main();", "let x = false;"),
            (
                "fn main() -> Int {
    1
}",
                "fn main() { }",
            ),
        ],
        control: "fn helper() -> Bool {
    let x = true;
    let mut y = x;
    let x = 1;
    y = false;
    y
}
fn main() { }",
    },
    Repair {
        name: "review34_operator_call_conflict",
        source: "fn b(x: Int) -> Bool { true } fn main() { let z: Bool = 1 + b(1",
        code: "E0201",
        line: 1,
        column: 64,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Bool = 1 + b(1", "let z: Bool = true; }")],
        control: "fn b(x: Int) -> Bool { true }\nfn main() { let z: Bool = true; }",
    },
    Repair {
        name: "review34_operator_unit_call_outer_type",
        source: "fn u(x: Int) {} fn main() { let z: Bool = 1 + u(1",
        code: "E0201",
        line: 1,
        column: 50,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the call, write `;` after it, move the call before the statement, and replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Bool = 1 + u(1", "u(1); let z: Bool = true; }")],
        control: "fn u(x: Int) {} fn main() { u(0); let z: Bool = true; }",
    },
    Repair {
        name: "review34_tail_operator_conflict",
        source: "fn n(x: Int) -> Int { x } fn f() -> Bool { 1 + n(1",
        code: "E0201",
        line: 1,
        column: 51,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, then replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `}`.",
        edits: &[("1 + n(1", "true }\nfn main() { }")],
        control: "fn n(x: Int) -> Int { x }\nfn f() -> Bool { true }\nfn main() { }",
    },
    Repair {
        name: "review35_replaced_call_drops_inner_argument",
        source: "fn b(x: Int) -> Bool { true } fn main() { let z: Int = b(b(true,",
        code: "E0201",
        line: 1,
        column: 65,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the `,` after the last argument, add `)` to close the argument list, add `)` to close the argument list, then replace the call with an `Int` value (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Int = b(b(true,", "let z: Int = 0; }")],
        control: "fn b(x: Int) -> Bool { true }\nfn main() { let z: Int = 0; }",
    },
    Repair {
        name: "review35_replaced_call_keeps_outer_compare",
        source: "fn n(x: Int) -> Int { x } fn b(x: Int) -> Bool { true } fn main() { let z: Bool = n(b(b(1",
        code: "E0201",
        line: 1,
        column: 90,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, add `)` to close the argument list, then replace the call with an `Int` value (such as `0`), add `)` to close the argument list, then compare the call's result with an `Int` value (such as `== 0`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Bool = n(b(b(1", "let z: Bool = n(0) == 0; }")],
        control: "fn n(x: Int) -> Int { x }\nfn b(x: Int) -> Bool { true }\nfn main() { let z: Bool = n(0) == 0; }",
    },
    Repair {
        name: "review36_trailing_condition_move",
        source: "fn u(x: Int) {} fn main() { if 1 + u(1,",
        code: "E0201",
        line: 1,
        column: 40,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the `,` after the last argument, add `)` to close the argument list, write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1` at the end of the file, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`.",
        edits: &[("if 1 + u(1,", "u(1); if 0 < 1 { } }")],
        control: "fn u(x: Int) {} fn main() { u(2); if 0 < 1 { } }",
    },
    Repair {
        name: "review36_trailing_condition_nested_print",
        source: "fn u(x: Int) {} fn main() { if 1 + u(print(1,",
        code: "E0201",
        line: 1,
        column: 46,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write an argument after `,` (such as `0`), add `)` to close the `print` call, move the `print(...)` statement before the condition, and pass a value such as `0` instead, add `)` to close the argument list, write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1` at the end of the file, then write `{ }` for the block after the condition, then close the remaining open blocks or parentheses with `}`.",
        edits: &[("if 1 + u(print(1,", "print(1, 0); u(0); if 0 < 1 { } }")],
        control: "fn u(x: Int) {} fn main() { print(2, 0); u(0); if 0 < 1 { } }",
    },
    Repair {
        name: "review36_trailing_nested_unit_call",
        source: "fn u(x: Int) {} fn main() { let z: Bool = u(u(1,",
        code: "E0201",
        line: 1,
        column: 49,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the `,` after the last argument, then add `)` to close the call, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead, add `)` to close the argument list, write `;` after it, move the call before the `let`, and initialize the variable with a value of type `Bool` (such as `false`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Bool = u(u(1,", "u(1); u(0); let z: Bool = false; }")],
        control: "fn u(x: Int) {} fn main() { u(3); u(0); let z: Bool = false; }",
    },
    Repair {
        name: "review36_extra_argument_unit_call",
        source: "fn u(x: Int) {} fn main() { let z: Bool = u(1, true",
        code: "E0201",
        line: 1,
        column: 52,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the extra argument and add `)` to close the argument list, write `;` after it, move the call before the `let`, and initialize the variable with a value of type `Bool` (such as `false`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z: Bool = u(1, true", "u(1); let z: Bool = false; }")],
        control: "fn u(x: Int) {} fn main() { u(4); let z: Bool = false; }",
    },
    Repair {
        name: "review36_operand_print_conflict",
        source: "fn u(x: Int) {} fn main() { let z: Bool = 1 + print(1",
        code: "E0201",
        line: 1,
        column: 54,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the `print` call, write `;` after it, move the `print` before the statement, and replace the expression with a value of type `Bool` (such as `true`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[(
            "let z: Bool = 1 + print(1",
            "print(1); let z: Bool = true; }",
        )],
        control: "fn u(x: Int) {} fn main() { print(5); let z: Bool = true; }",
    },
    Repair {
        name: "review36_trailing_nested_argument",
        source: "fn u(x: Int) {} fn main() { print(u(true,",
        code: "E0201",
        line: 1,
        column: 42,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "remove the `,` after the last argument, then replace argument 1 with a value of type `Int` (such as `0`), then add `)` to close the call, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead at the end of the file, and close the remaining open blocks or parentheses with `)`, `;` and `}`.",
        edits: &[("print(u(true,", "u(0); print(0); }")],
        control: "fn u(x: Int) {} fn main() { u(6); print(0); }",
    },
    Repair {
        name: "review37_trailing_argument_replacement_once",
        source: "fn pair(x: Int, y: Bool) {} fn main() { pair(1 != true, ",
        code: "E0201",
        line: 1,
        column: 57,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write an argument after `,` (such as `false`), then replace argument 1 with a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `)`, `;` and `}`.",
        edits: &[("pair(1 != true, ", "pair(0, false); }")],
        control: "fn pair(x: Int, y: Bool) {} fn main() { pair(2, true); }",
    },
    Repair {
        name: "review39_argument_replacement_uses_parameter_type",
        source: "fn pair(x: Int, y: Bool) {} fn main() { pair(true != 1, ",
        code: "E0201",
        line: 1,
        column: 57,
        message: "expected an expression, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write an argument after `,` (such as `false`), then replace argument 1 with a value of type `Int` (such as `0`) at the end of the file, and close the remaining open blocks or parentheses with `)`, `;` and `}`.",
        edits: &[("pair(true != 1, ", "pair(0, false); }")],
        control: "fn pair(x: Int, y: Bool) {} fn main() { pair(3, true); }",
    },
    Repair {
        name: "review38_overfull_enclosing_frame",
        source: "fn n(x: Int) -> Int { x } fn n2(x: Int, y: Int) -> Int { x } fn main() { let z = n2(1, 2, n(1",
        code: "E0201",
        line: 1,
        column: 94,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, remove the extra argument and add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let z = n2(1, 2, n(1", "let z = n2(1, 2); }")],
        control: "fn n(x: Int) -> Int { x } fn n2(x: Int, y: Int) -> Int { x } fn main() { let z = n2(3, 4); }",
    },
    Repair {
        name: "review38_unit_enclosing_frame",
        source: "fn n(x: Int) -> Int { x } fn u(x: Int) {} fn take(x: Bool) {} fn main() { take(u(n(1",
        code: "E0201",
        line: 1,
        column: 85,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the argument list, add `)` to close the argument list, write `;` after it, move the call before the enclosing call, and pass a value of type `Bool` such as `false` instead, add `)` to close the argument list at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("take(u(n(1", "u(0); take(false); }")],
        control: "fn n(x: Int) -> Int { x } fn u(x: Int) {} fn take(x: Bool) {} fn main() { u(5); take(true); }",
    },
    Repair {
        name: "review38_triple_unit_call",
        source: "fn u(x: Int) {} fn main() { let z: Bool = u(u(u(1",
        code: "E0201",
        line: 1,
        column: 50,
        message: "expected `,` or `)` after an argument, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "add `)` to close the call, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead, add `)` to close the argument list, write `;` after it, move the call before the enclosing call, and pass a value such as `0` instead, add `)` to close the argument list, write `;` after it, move the call before the `let`, and initialize the variable with a value of type `Bool` (such as `false`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[(
            "let z: Bool = u(u(u(1",
            "u(1); u(0); u(0); let z: Bool = false; }",
        )],
        control: "fn u(x: Int) {} fn main() { u(7); u(0); u(0); let z: Bool = true; }",
    },
    Repair {
        name: "review40_truncated_print_initializer",
        source: "fn main() { let x: Bool = print",
        code: "E0201",
        line: 1,
        column: 32,
        message: "expected `(` after `print`, found end of file",
        reason: "the grammar of Reef does not allow this token here.",
        help: "write `()` after `print`, write `;` after it, move the `print` before the `let`, and initialize the variable with a value of type `Bool` (such as `false`) at the end of the file, and close the remaining open blocks or parentheses with `;` and `}`.",
        edits: &[("let x: Bool = print", "print(); let x: Bool = false; }")],
        control: "fn main() { print(0); let x: Bool = true; }",
    },
    Repair {
        name: "review41_main_param_shadow_uses",
        source: "fn main(x: Int) { let mut x = x; x = 2; }",
        code: "E1006",
        line: 1,
        column: 4,
        message: "`main` must take no parameters and declare no return type",
        reason: "the entry point is called by the operating system with no arguments, so it takes no parameters and returns unit.",
        help: "declare `main` as `fn main() { ... }`, and declare `let x = 0;` inside `main` before its use.",
        edits: &[("fn main(x: Int) {", "fn main() { let x = 0;")],
        control: "fn main() { let x = 1; let mut x = x; x = 3; }",
    },
];

/// Applies a row's edits in order. Each `from` must occur exactly once in the
/// current text, so an edit that silently stops matching cannot pass.
fn apply_repair_edits(source: &str, edits: &[(&str, &str)]) -> String {
    let mut text = source.to_string();
    for (from, to) in edits {
        assert_eq!(
            text.matches(from).count(),
            1,
            "edit source {from:?} should occur once in {text:?}"
        );
        text = text.replacen(from, to, 1);
    }
    text
}

/// Compiles `source` through the library pipeline and returns the first
/// diagnostic, or `None` when the source parses and checks.
fn library_diagnostic(source: &str) -> Option<reef::diag::Diagnostic> {
    let tokens = match reef::lexer::lex(source) {
        Ok(tokens) => tokens,
        Err(diagnostic) => return Some(diagnostic),
    };
    let program = match reef::parser::parse(&tokens) {
        Ok(program) => program,
        Err(diagnostic) => return Some(diagnostic),
    };
    reef::sema::check(&program).err()
}

/// Each repair row names the exact diagnostic fields, applies its edits to the
/// failing source to produce the repaired program, checks that the rendered
/// text and JSON forms carry the same fields, and re-runs the whole library
/// pipeline on the repaired source and on a legal nearby control.
#[test]
fn repair_rows_recheck_and_text_json_agree() {
    assert_eq!(REPAIRS.len(), 97, "the repair table has 97 rows");
    let mut names = HashSet::new();
    for repair in REPAIRS {
        assert!(
            names.insert(repair.name),
            "duplicate repair `{}`",
            repair.name
        );
        let diagnostic = library_diagnostic(repair.source)
            .unwrap_or_else(|| panic!("repair source `{}` should be rejected", repair.name));
        assert_eq!(
            diagnostic.code, repair.code,
            "repair `{}` reported the wrong code: {}",
            repair.name, diagnostic.help
        );
        assert_eq!(
            diagnostic.location.line, repair.line,
            "repair `{}` reported the wrong line: {}",
            repair.name, diagnostic.help
        );
        assert_eq!(
            diagnostic.location.column, repair.column,
            "repair `{}` reported the wrong column: {}",
            repair.name, diagnostic.help
        );
        assert_eq!(
            diagnostic.message, repair.message,
            "repair `{}` reported the wrong message: {}",
            repair.name, diagnostic.help
        );
        assert_eq!(
            diagnostic.reason, repair.reason,
            "repair `{}` reported the wrong reason: {}",
            repair.name, diagnostic.help
        );
        assert_eq!(
            diagnostic.help, repair.help,
            "repair `{}` reported the wrong help: {}",
            repair.name, diagnostic.help
        );
        let text = diagnostic.render_text("repair.rf");
        let expected_text = format!(
            "repair.rf:{}:{}: error[{}]: {}\n  = reason: {}\n  = help: {}\n",
            repair.line, repair.column, repair.code, repair.message, repair.reason, repair.help
        );
        assert_eq!(
            text, expected_text,
            "repair `{}` text rendering does not match its fields",
            repair.name
        );
        let json = diagnostic.render_json("repair.rf");
        let expected_json = format!(
            "{{\"diagnostics\":[{{\"severity\":\"error\",\"code\":{},\"file\":{},\"line\":{},\"column\":{},\"message\":{},\"reason\":{},\"help\":{}}}]}}\n",
            json_string(repair.code),
            json_string("repair.rf"),
            repair.line,
            repair.column,
            json_string(repair.message),
            json_string(repair.reason),
            json_string(repair.help),
        );
        assert_eq!(
            json, expected_json,
            "repair `{}` JSON rendering does not match its fields",
            repair.name
        );
        let repaired = apply_repair_edits(repair.source, repair.edits);
        assert_ne!(
            repaired, repair.source,
            "repair `{}` edits changed nothing",
            repair.name
        );
        assert!(
            library_diagnostic(&repaired).is_none(),
            "repair `{}` did not pass the checker after its edits: {repaired}",
            repair.name
        );
        assert_ne!(
            repaired, repair.control,
            "repair `{}` control should be a nearby legal program, not the repaired program itself",
            repair.name
        );
        assert!(
            library_diagnostic(repair.control).is_none(),
            "control `{}` should be legal: {}",
            repair.name,
            repair.control
        );
    }
}
