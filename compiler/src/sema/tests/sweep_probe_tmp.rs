//! TEMPORARY exploration probe round 10b (closed unmerged after CI log capture).
//! Part N10: non-T bodies -> byte-aligned exact diagnostic parity with plain fn.
//! Part S10: shadow/immutable cases with T in body -> exact diagnostic parity with T=subst for E1009/E1106.
//! Part T10: broad T-name/case/field/call mixes -> 3-way code-set parity with copy-contract whitelist.

use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;
use std::collections::HashMap;

const PRE: &str = "record Point { x: Int, y: Int }\nvariant Color { Red, Green(Int), Blue(Bool) }\nvariant ParseError { InvalidDigit, EmptyInput }\nfn u() {}\nfn one() -> Int { 1 }\nfn helper() -> Int { 7 }\nfn PointFn() -> Int { 3 }\nfn take_int(x: Int) -> Int { x }\nfn take_bool(b: Bool) -> Bool { b }\nfn id_g<U: Copy>(u: U) -> U { u }\n";

static N_CASES: &[(&str, &str, &str)] = &[
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let helper = 1; { let helper = 2; print(helper); } helper",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let helper = 1; helper()",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let one = 2; { let one = 3; print(one); } one()",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let Point = 1; Point = 2; Point",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "Point(x: 1, y: 2) = 3; 0",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "Color = 1; 0",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "helper = 1; 0",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "one = 1; 0",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "Point = 1; 0",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { { let helper = 2; print(helper); } helper }, Option::None => { 0 } }",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { { let x = 1; print(x); } x }, Option::None => { x } }",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { let y = x; { let x = y; print(x); } x }, Option::None => { 0 } }",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let mut i = 0; while q { let i2 = i; { let i = i2; print(i); } i = i + 1; if i > 2 { break; } } i",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let x2 = 1; if q { let y = x2; { let x2 = 2; print(x2); } print(y); } x2",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let x = x; print(x);",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let x1 = 1; { let x1 = x1 + 1; print(x1); } x1",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let v: Int = u(); v",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let v = u(); v",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "take_int(u())",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "take_bool(u())",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "Point(x: u(), y: 0).x",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "Color::Green(u())",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "print(u());",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "discard u();",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "u();",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "(u());",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "return u();",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "let v: Bool = if q { 1 } else { true }; if v { print(1); } v",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(v) => { v }, Option::None => { p } }",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "match c { Color::Red => { 1 }, Color::Green(v) => { v }, Color::Blue(v) => { 0 } }",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        " -> Int",
        "one",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        " -> Int",
        "u",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        " -> Int",
        "Point",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        " -> Int",
        "Color",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        " -> Int",
        "helper",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "one",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        "",
        "Point",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        " -> Int",
        "(one)",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        " -> Int",
        "return one; 0",
    ),
    (
        "p: Int, q: Bool, x: Int, o: Option<Int>, c: Color",
        " -> Int",
        "return u; 0",
    ),
];
static S_CASES: &[(&str, &str, &str)] = &[
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { let x = 1; x }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { let x = 1; x }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(x) => { let x = 1; x }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { { x = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { { x = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(x) => { { x = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { let y = x; { let x = y; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { let y = x; { let x = y; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(x) => { let y = x; { let x = y; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { if q { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(x) => { if q { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(x) => { if q { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { let b = 1; b }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { let b = 1; b }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(b) => { let b = 1; b }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { { b = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { { b = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(b) => { { b = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { let y = b; { let b = y; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { let y = b; { let b = y; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(b) => { let y = b; { let b = y; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { if q { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(b) => { if q { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(b) => { if q { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { { let helper = 1; print(helper); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { { let helper = 1; print(helper); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(helper) => { { let helper = 1; print(helper); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { let helper = 1; helper }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { let helper = 1; helper }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(helper) => { let helper = 1; helper }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { helper = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { helper = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(helper) => { helper = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { { helper = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { { helper = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(helper) => { { helper = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { let y = helper; { let helper = y; print(helper); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { let y = helper; { let helper = y; print(helper); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(helper) => { let y = helper; { let helper = y; print(helper); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { if q { let helper = 1; print(helper); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(helper) => { if q { let helper = 1; print(helper); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(helper) => { if q { let helper = 1; print(helper); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { { let Point = 1; print(Point); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { { let Point = 1; print(Point); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Point) => { { let Point = 1; print(Point); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { let Point = 1; Point }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { let Point = 1; Point }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Point) => { let Point = 1; Point }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { Point = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { Point = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Point) => { Point = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { { Point = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { { Point = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Point) => { { Point = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { let y = Point; { let Point = y; print(Point); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { let y = Point; { let Point = y; print(Point); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Point) => { let y = Point; { let Point = y; print(Point); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { if q { let Point = 1; print(Point); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Point) => { if q { let Point = 1; print(Point); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Point) => { if q { let Point = 1; print(Point); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { { let one = 1; print(one); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { { let one = 1; print(one); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(one) => { { let one = 1; print(one); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { let one = 1; one }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { let one = 1; one }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(one) => { let one = 1; one }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { one = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { one = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(one) => { one = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { { one = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { { one = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(one) => { { one = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { let y = one; { let one = y; print(one); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { let y = one; { let one = y; print(one); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(one) => { let y = one; { let one = y; print(one); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { if q { let one = 1; print(one); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(one) => { if q { let one = 1; print(one); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(one) => { if q { let one = 1; print(one); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { { let Color = 1; print(Color); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { { let Color = 1; print(Color); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Color) => { { let Color = 1; print(Color); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { let Color = 1; Color }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { let Color = 1; Color }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Color) => { let Color = 1; Color }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { Color = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { Color = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Color) => { Color = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { { Color = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { { Color = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Color) => { { Color = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { let y = Color; { let Color = y; print(Color); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { let y = Color; { let Color = y; print(Color); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Color) => { let y = Color; { let Color = y; print(Color); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { if q { let Color = 1; print(Color); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(Color) => { if q { let Color = 1; print(Color); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(Color) => { if q { let Color = 1; print(Color); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { { let z_new = 1; print(z_new); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { { let z_new = 1; print(z_new); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(z_new) => { { let z_new = 1; print(z_new); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { let z_new = 1; z_new }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { let z_new = 1; z_new }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(z_new) => { let z_new = 1; z_new }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { z_new = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { z_new = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(z_new) => { z_new = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { { z_new = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { { z_new = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(z_new) => { { z_new = 1; } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { let y = z_new; { let z_new = y; print(z_new); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { let y = z_new; { let z_new = y; print(z_new); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(z_new) => { let y = z_new; { let z_new = y; print(z_new); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { if q { let z_new = 1; print(z_new); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match o { Option::Some(z_new) => { if q { let z_new = 1; print(z_new); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match o { Option::Some(z_new) => { if q { let z_new = 1; print(z_new); } 1 }, Option::None => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "{ let x = 1; { let x = 2; print(x); } print(x); } t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "{ let x = 1; { let x = 2; print(x); } print(x); } t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "{ let x = 1; { let x = 2; print(x); } print(x); } t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "{ let y = 1; { let x = y; print(x); } 1 } t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "{ let y = 1; { let x = y; print(x); } 1 } t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "{ let y = 1; { let x = y; print(x); } 1 } t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "t = 1; t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "t = 1; t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "t = 1; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "x = t; x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "x = p; x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "{ t = t; } t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "{ t = t; } t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "{ t = t; } t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "{ x = x; } x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let x2 = 1; x2 = t; x2",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let x2 = 1; x2 = t; x2",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "let x2 = 1; x2 = t; x2",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let mut m = 0; m = t; m",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let mut m = 0; m = t; m",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "let mut m = 0; m = t; m",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let m = 0; { m = t; } m",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let m = 0; { m = t; } m",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "let m = 0; { m = t; } m",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let m = 0; m = x; m",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let m = 0; m = x; m",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "let m = 0; m = x; m",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match c { Color::Green(x) => { { let x = 1; print(x); } x }, _ => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match c { Color::Green(x) => { { let x = 1; print(x); } x }, _ => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match c { Color::Green(x) => { { let x = 1; print(x); } x }, _ => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match c { Color::Green(x) => { let x = 1; x }, _ => { 0 } }",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match c { Color::Green(x) => { let x = 1; x }, _ => { 0 } }",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "match c { Color::Green(x) => { let x = 1; x }, _ => { 0 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "helper = t; t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "helper = t; t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "helper = t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Point = t; t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Point = t; t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "Point = t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Color = t; t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Color = t; t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "Color = t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "unknown_n = t; t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "unknown_n = t; t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "unknown_n = t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let z: Int = 1; let z = 2; z",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let z: Int = 1; let z = 2; z",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "let z: Int = 1; let z = 2; z",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "{ let x2 = 1; let x2 = 2; print(x2); } x2",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "{ let x2 = 1; let x2 = 2; print(x2); } x2",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "{ let x2 = 1; let x2 = 2; print(x2); } x2",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if q { let x = 1; { let x = 2; print(x); } print(x); } t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if q { let x = 1; { let x = 2; print(x); } print(x); } t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "if q { let x = 1; { let x = 2; print(x); } print(x); } t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let mut i = 0; while q { { let x = i; print(x); } i = i + 1; if i > 3 { break; } } t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let mut i = 0; while q { { let x = i; print(x); } i = i + 1; if i > 3 { break; } } t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "let mut i = 0; while q { { let x = i; print(x); } i = i + 1; if i > 3 { break; } } t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "loop { { let x = 1; print(x); } break; } t",
    ),
    (
        "t: T, b: Bool, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "loop { { let x = 1; print(x); } break; } t",
    ),
    (
        "t: T, helper: Int, Point: Int, Color: Int, one: Int, z: Int",
        "",
        "loop { { let x = 1; print(x); } break; } t",
    ),
];
static T_CASES: &[(&str, &str, &str)] = &[
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "p",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "q",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "o",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "c",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "helper",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Point",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Color",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "one",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "id_g",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "missing1",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "t.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "x.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "o.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Point.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Color.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "helper.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "missing1.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "t(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "x(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "helper(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Point(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Color(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "id_g(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "missing_callee(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "u",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Option::Some(t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Option::Some(x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Option::None",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Option::None()",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Color::Green(t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Color::Green(x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Color::Red(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Color::Bad",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Point(x: t, y: 1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Point(x: 1, y: t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "Point(x: 1, y: 2)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "t + 1",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "x + t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "t == x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "t == t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if t { 1 } else { 2 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if q { t } else { x }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "match t { _ => { 1 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "t?",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "x?",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "id_g(t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "id_g(x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "id_g(t.x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "p",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "q",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "o",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "c",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "helper",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Point",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Color",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "one",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "id_g",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "missing1",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "t.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "x.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "o.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Point.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Color.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "helper.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "missing1.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "t(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "x(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "helper(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Point(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Color(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "id_g(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "missing_callee(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "u",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Option::Some(t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Option::Some(x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Option::None",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Option::None()",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Color::Green(t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Color::Green(x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Color::Red(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Color::Bad",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Point(x: t, y: 1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Point(x: 1, y: t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "Point(x: 1, y: 2)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "t + 1",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "x + t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "t == x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "t == t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "if t { 1 } else { 2 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "if q { t } else { x }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "match t { _ => { 1 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "t?",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "x?",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "id_g(t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "id_g(x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> T",
        "id_g(t.x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "p",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "q",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "o",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "c",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "helper",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Point",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Color",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "one",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "id_g",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "missing1",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "t.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "x.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "o.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Point.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Color.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "helper.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "missing1.x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "t(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "x(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "helper(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Point(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Color(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "id_g(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "missing_callee(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "u",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Option::Some(t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Option::Some(x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Option::None",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Option::None()",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Color::Green(t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Color::Green(x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Color::Red(1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Color::Bad",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Point(x: t, y: 1)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Point(x: 1, y: t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "Point(x: 1, y: 2)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "t + 1",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "x + t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "t == x",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "t == t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "if t { 1 } else { 2 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "if q { t } else { x }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "match t { _ => { 1 } }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "t?",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "x?",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "id_g(t)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "id_g(x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "id_g(t.x)",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = p; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = q; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = o; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = c; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = helper; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Point; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Color; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = one; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = id_g; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = missing1; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = t.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = x.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = o.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Point.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Color.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = helper.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = missing1.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = t(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = x(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = helper(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Point(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Color(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = id_g(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = missing_callee(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = u; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Option::Some(t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Option::Some(x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Option::None; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Option::None(); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Color::Green(t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Color::Green(x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Color::Red(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Color::Bad; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Point(x: t, y: 1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Point(x: 1, y: t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = Point(x: 1, y: 2); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = t + 1; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = x + t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = t == x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = t == t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = if t { 1 } else { 2 }; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = if q { t } else { x }; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = match t { _ => { 1 } }; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = t?; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = x?; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = id_g(t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = id_g(x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v = id_g(t.x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = p; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = q; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = o; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = c; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = helper; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Point; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Color; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = one; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = id_g; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = missing1; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = t.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = x.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = o.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Point.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Color.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = helper.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = missing1.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = t(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = x(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = helper(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Point(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Color(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = id_g(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = missing_callee(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = u; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Option::Some(t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Option::Some(x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Option::None; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Option::None(); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Color::Green(t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Color::Green(x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Color::Red(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Color::Bad; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Point(x: t, y: 1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Point(x: 1, y: t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = Point(x: 1, y: 2); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = t + 1; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = x + t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = t == x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = t == t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = if t { 1 } else { 2 }; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = if q { t } else { x }; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = match t { _ => { 1 } }; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = t?; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = x?; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = id_g(t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = id_g(x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "let v: Int = id_g(t.x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return t;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return x;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return p;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return q;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return o;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return c;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return helper;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Point;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Color;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return one;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return id_g;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return missing1;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return t.x;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return x.x;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return o.x;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Point.x;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Color.x;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return helper.x;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return missing1.x;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return t(1);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return x(1);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return helper(1);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Point(1);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Color(1);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return id_g(1);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return missing_callee(1);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return u;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Option::Some(t);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Option::Some(x);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Option::None;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Option::None();",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Color::Green(t);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Color::Green(x);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Color::Red(1);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Color::Bad;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Point(x: t, y: 1);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Point(x: 1, y: t);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return Point(x: 1, y: 2);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return t + 1;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return x + t;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return t == x;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return t == t;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return if t { 1 } else { 2 };",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return if q { t } else { x };",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return match t { _ => { 1 } };",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return t?;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return x?;",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return id_g(t);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return id_g(x);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        " -> Int",
        "return id_g(t.x);",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard p; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard q; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard o; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard c; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard helper; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Point; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Color; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard one; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard id_g; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard missing1; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard t.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard x.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard o.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Point.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Color.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard helper.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard missing1.x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard t(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard x(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard helper(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Point(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Color(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard id_g(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard missing_callee(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard u; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Option::Some(t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Option::Some(x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Option::None; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Option::None(); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Color::Green(t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Color::Green(x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Color::Red(1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Color::Bad; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Point(x: t, y: 1); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Point(x: 1, y: t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard Point(x: 1, y: 2); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard t + 1; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard x + t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard t == x; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard t == t; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard if t { 1 } else { 2 }; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard if q { t } else { x }; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard match t { _ => { 1 } }; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard t?; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard x?; t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard id_g(t); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard id_g(x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "discard id_g(t.x); t",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if t { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if x { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if p { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if q { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if o { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if c { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if helper { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Point { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Color { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if one { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if id_g { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if missing1 { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if t.x { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if x.x { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if o.x { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Point.x { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Color.x { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if helper.x { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if missing1.x { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if t(1) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if x(1) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if helper(1) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Point(1) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Color(1) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if id_g(1) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if missing_callee(1) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if u { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Option::Some(t) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Option::Some(x) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Option::None { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Option::None() { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Color::Green(t) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Color::Green(x) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Color::Red(1) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Color::Bad { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Point(x: t, y: 1) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Point(x: 1, y: t) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if Point(x: 1, y: 2) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if t + 1 { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if x + t { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if t == x { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if t == t { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if if t { 1 } else { 2 } { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if if q { t } else { x } { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if match t { _ => { 1 } } { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if t? { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if x? { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if id_g(t) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if id_g(x) { t } else { 1 }",
    ),
    (
        "t: T, x: Int, p: Int, q: Bool, o: Option<Int>, c: Color",
        "",
        "if id_g(t.x) { t } else { 1 }",
    ),
];

fn subst_t_word(src: &str, repl: &str) -> String {
    let bytes = src.as_bytes();
    let rb = repl.as_bytes();
    let mut out = Vec::with_capacity(src.len() + 16);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'T'
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
            && (i + 1 == bytes.len()
                || !(bytes[i + 1].is_ascii_alphanumeric() || bytes[i + 1] == b'_'))
        {
            out.extend_from_slice(rb);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).expect("utf8 preserved")
}

fn subst_in_params(params: &str, repl: &str) -> String {
    params
        .split(',')
        .map(|p| {
            let mut it = p.trim().splitn(2, ':');
            let n = it.next().unwrap_or("").trim();
            let ty = it.next().unwrap_or("").trim();
            format!("{n}: {}", subst_t_word(ty, repl))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn subst_in_rt(rt: &str, repl: &str) -> String {
    if rt.is_empty() {
        return String::new();
    }
    let stripped = rt.strip_prefix(" -> ").unwrap_or(rt);
    format!(" -> {}", subst_t_word(stripped, repl))
}

fn is_copy_contract(code: &str) -> bool {
    matches!(code, "E1137" | "E1138" | "E1139")
}

fn arg_for_type(ty: &str, sub: &str) -> &'static str {
    let t = subst_t_word(ty, sub);
    match t.as_str() {
        "Int" => "1",
        "Bool" => "true",
        "Point" => "Point(x: 1, y: 2)",
        "Color" => "Color::Green(1)",
        "Option<Int>" => "Option::Some(1)",
        "Option<Point>" => "Option::Some(Point(x: 1, y: 2))",
        "Option<Bool>" => "Option::Some(true)",
        "Option<Color>" => "Option::Some(Color::Green(1))",
        _ => "1",
    }
}

fn call_args_for_params(params: &str, sub: &str) -> String {
    let mut out = Vec::new();
    for p in params.split(',') {
        let ty = p
            .trim()
            .split_once(':')
            .map(|(_, t)| t.trim())
            .unwrap_or("Int");
        out.push(arg_for_type(ty, sub));
    }
    out.join(", ")
}

fn consume_for(rt: &str, args: &str) -> String {
    if rt.contains("Result") {
        format!(
            "match gen({args}) {{ Result::Ok(v) => {{ discard v; }}, Result::Err(ev) => {{ discard ev; }} }}"
        )
    } else if rt.is_empty() {
        format!("gen({args});")
    } else {
        format!("discard gen({args});")
    }
}

struct Sweep {
    buckets: Vec<(String, usize, Vec<String>)>,
    cache: HashMap<String, Result<(), String>>,
    parse_fails: usize,
    n_total: usize,
    n_ok: usize,
    s_total: usize,
    s_ok: usize,
    t_total: usize,
}

impl Sweep {
    fn new() -> Self {
        Self {
            buckets: Vec::new(),
            cache: HashMap::new(),
            parse_fails: 0,
            n_total: 0,
            n_ok: 0,
            s_total: 0,
            s_ok: 0,
            t_total: 0,
        }
    }

    fn push(&mut self, bkey: impl Into<String>, sample: String) {
        let bkey = bkey.into();
        if let Some(b) = self.buckets.iter_mut().find(|(k, _, _)| *k == bkey) {
            b.1 += 1;
            if b.2.len() < 3 {
                b.2.push(sample);
            }
        } else {
            self.buckets.push((bkey.clone(), 1, vec![sample]));
        }
    }

    fn cached(&mut self, src: &str) -> Result<(), String> {
        if let Some(r) = self.cache.get(src) {
            return r.clone();
        }
        let r = match lex_with_edition(src, Edition::M2) {
            Err(d) => Err(format!(
                "PARSE|{}|{}:{}|{}",
                d.code, d.location.line, d.location.column, d.message
            )),
            Ok(tokens) => match parse_with_edition(&tokens, Edition::M2) {
                Err(d) => Err(format!(
                    "PARSE|{}|{}:{}|{}",
                    d.code, d.location.line, d.location.column, d.message
                )),
                Ok(program) => match super::check::check_with_edition(&program, Edition::M2) {
                    Ok(_) => Ok(()),
                    Err(d) => Err(format!(
                        "{}|{}:{}|{}|{}|{}|{:?}",
                        d.code,
                        d.location.line,
                        d.location.column,
                        d.message,
                        d.reason,
                        d.help,
                        d.repairs()
                    )),
                },
            },
        };
        self.cache.insert(src.to_string(), r.clone());
        r
    }

    fn run_n(&mut self, params: &str, rt: &str, body: &str) {
        self.n_total += 1;
        let retsig = if rt.is_empty() {
            String::new()
        } else {
            format!(" -> {rt}")
        };
        let plain_head = format!("fn probe         ({params})");
        let gen_head = format!("fn probe<T: Copy>({params})");
        let p = self.cached(&format!(
            "{PRE}{plain_head}{retsig} {{\n{body}\n}}\nfn main() {{}}\n"
        ));
        let g = self.cached(&format!(
            "{PRE}{gen_head}{retsig} {{\n{body}\n}}\nfn main() {{}}\n"
        ));
        if matches!(&p, Err(s) if s.starts_with("PARSE|"))
            || matches!(&g, Err(s) if s.starts_with("PARSE|"))
        {
            self.parse_fails += 1;
            self.push(
                "N10_PARSE".to_string(),
                format!("body={body} p={p:?} g={g:?}"),
            );
            return;
        }
        if p == g {
            self.n_ok += 1;
        } else {
            self.push(
                "N10_EXACT_MISMATCH".to_string(),
                format!("body={body}\n      p={p:?}\n      g={g:?}"),
            );
        }
    }

    fn run_s(&mut self, params: &str, rt: &str, body: &str) {
        self.s_total += 1;
        let def_sig = format!("fn gen<T: Copy>({params}){rt}");
        let def_r = self.cached(&format!("{PRE}{def_sig} {{\n{body}\n}}\nfn main() {{}}\n"));
        if matches!(&def_r, Err(s) if s.starts_with("PARSE|")) {
            self.parse_fails += 1;
            self.push(
                "S10_PARSE".to_string(),
                format!("params={params} body={body} def={def_r:?}"),
            );
            return;
        }
        let def_is_scope_err =
            matches!(&def_r, Err(s) if s.starts_with("E1009|") || s.starts_with("E1106|"));
        let mut all_match = true;
        let mut mismatches = Vec::new();
        for sub in ["Int", "Bool", "Point", "Color", "Option<Int>"] {
            let pparams = subst_in_params(params, sub);
            let prt = subst_in_rt(rt, sub);
            let pbody = subst_t_word(body, sub);
            let p = self.cached(&format!(
                "{PRE}fn gen({pparams}){prt} {{\n{pbody}\n}}\nfn main() {{}}\n"
            ));
            if matches!(&p, Err(s) if s.starts_with("PARSE|")) {
                self.parse_fails += 1;
                all_match = false;
                mismatches.push(format!("sub={sub} PARSE p={p:?}"));
                continue;
            }
            if def_is_scope_err && p != def_r {
                all_match = false;
                mismatches.push(format!("sub={sub}\n        p={p:?}"));
            }
        }
        if all_match {
            self.s_ok += 1;
        } else {
            let dcode = def_r
                .as_ref()
                .err()
                .map(|s| s.split('|').next().unwrap_or(s))
                .unwrap_or("OK");
            self.push(
                format!("S10_SCOPE_MISMATCH def={dcode}"),
                format!(
                    "params={params} body={body}\n      def={def_r:?}\n      {}",
                    mismatches.join("\n      ")
                ),
            );
        }
        self.three_way("S10", params, rt, body, &def_r);
    }

    fn three_way(
        &mut self,
        prefix: &str,
        params: &str,
        rt: &str,
        body: &str,
        def_r: &Result<(), String>,
    ) {
        let def_sig = format!("fn gen<T: Copy>({params}){rt}");
        let mut pcodes = Vec::new();
        for sub in ["Int", "Bool", "Point", "Color", "Option<Int>"] {
            let pparams = subst_in_params(params, sub);
            let prt = subst_in_rt(rt, sub);
            let pbody = subst_t_word(body, sub);
            match self.cached(&format!(
                "{PRE}fn gen({pparams}){prt} {{\n{pbody}\n}}\nfn main() {{}}\n"
            )) {
                Ok(()) => pcodes.push(None),
                Err(s) => pcodes.push(Some(s.split('|').next().unwrap_or(&s).to_string())),
            }
        }
        let mut rcodes = Vec::new();
        for sub in ["Int", "Bool", "Point", "Color", "Option<Int>"] {
            let args = call_args_for_params(params, sub);
            let consume = consume_for(rt, &args);
            match self.cached(&format!(
                "{PRE}{def_sig} {{\n{body}\n}}\nfn main() {{ {consume} }}\n"
            )) {
                Ok(()) => rcodes.push(None),
                Err(s) => rcodes.push(Some(s.split('|').next().unwrap_or(&s).to_string())),
            }
        }
        match def_r {
            Ok(()) => {
                let p_all_same_fail = pcodes
                    .iter()
                    .all(|c| c.as_deref().is_some_and(|cd| !is_copy_contract(cd)));
                if p_all_same_fail && pcodes.iter().all(|c| c == &pcodes[0]) {
                    self.push(
                        format!(
                            "{prefix}_A1_PLAIN_ALL_FAIL_{}",
                            pcodes[0].clone().unwrap_or_default()
                        ),
                        format!("params={params} rt={rt} body={body} real={rcodes:?}"),
                    );
                }
                let r_all_same_fail = rcodes
                    .iter()
                    .all(|c| c.as_deref().is_some_and(|cd| !is_copy_contract(cd)));
                if r_all_same_fail && rcodes.iter().all(|c| c == &rcodes[0]) {
                    self.push(
                        format!(
                            "{prefix}_A2_REAL_ALL_FAIL_{}",
                            rcodes[0].clone().unwrap_or_default()
                        ),
                        format!("params={params} rt={rt} body={body} plain={pcodes:?}"),
                    );
                }
            }
            Err(s) => {
                let dcode = s.split('|').next().unwrap_or(s);
                if pcodes.iter().all(|c| c.is_none()) {
                    self.push(
                        format!("{prefix}_B1_DEF_REJECT_PLAIN_ALL_OK_{dcode}"),
                        format!("params={params} rt={rt} body={body} def={s}"),
                    );
                }
                if rcodes.iter().all(|c| c.is_none()) {
                    self.push(
                        format!("{prefix}_B2_DEF_REJECT_REAL_ALL_OK_{dcode}"),
                        format!("params={params} rt={rt} body={body} def={s}"),
                    );
                }
                if rcodes
                    .iter()
                    .all(|c| c.as_deref().is_some_and(|cd| !is_copy_contract(cd)))
                    && rcodes.iter().all(|c| c == &rcodes[0])
                {
                    let rc = rcodes[0].clone().unwrap_or_default();
                    if rc != dcode {
                        self.push(
                            format!("{prefix}_C1_DIFF_CODE_real={rc}_def={dcode}"),
                            format!("params={params} rt={rt} body={body} plain={pcodes:?}"),
                        );
                    }
                }
            }
        }
    }

    fn summary(&self) -> String {
        let mut lines = vec![format!(
            "SWEEP10_SUMMARY n={} n_ok={} s={} s_ok={} t={} parse_fails={} unique_checked={} buckets={}",
            self.n_total,
            self.n_ok,
            self.s_total,
            self.s_ok,
            self.t_total,
            self.parse_fails,
            self.cache.len(),
            self.buckets.len()
        )];
        let mut bs: Vec<_> = self.buckets.iter().collect();
        bs.sort_by_key(|(k, _, _)| k.clone());
        for (k, count, samples) in bs {
            lines.push(format!("=== BUCKET {k} count={count} ==="));
            for s in samples {
                lines.push(s.clone());
            }
        }
        lines.join("\n")
    }
}

#[test]
fn soundness_sweep_round10_tmp() {
    let mut sw = Sweep::new();
    for &(params, rt, body) in N_CASES {
        sw.run_n(params, rt, body);
    }
    for &(params, rt, body) in S_CASES {
        sw.run_s(params, rt, body);
    }
    for &(params, rt, body) in T_CASES {
        sw.t_total += 1;
        let def_sig = format!("fn gen<T: Copy>({params}){rt}");
        let def_r = sw.cached(&format!("{PRE}{def_sig} {{\n{body}\n}}\nfn main() {{}}\n"));
        if matches!(&def_r, Err(s) if s.starts_with("PARSE|")) {
            sw.parse_fails += 1;
            sw.push(
                "T10_PARSE".to_string(),
                format!("body={body} def={def_r:?}"),
            );
            continue;
        }
        sw.three_way("T10", params, rt, body, &def_r);
    }
    let out = sw.summary();
    panic!("SWEEP10_RESULTS_BEGIN\n{out}\nSWEEP10_RESULTS_END");
}
