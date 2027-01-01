//! TEMPORARY exploration probe round 11b (closed unmerged after CI log capture).

use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;
use std::collections::HashMap;

const PRE: &str = "record Point { x: Int, y: Int }\nvariant Color { Red, Green(Int), Blue(Bool) }\nfn u() {}\nfn opt_id(b: Bool, x: Int) -> Option<Int> { if b { Option::Some(x) } else { Option::None } }\nfn id_g<U: Copy>(v: U) -> U { v }\nfn first_g<U: Copy>(a: U, b: Int) -> U { a }\nfn wrap_g<U: Copy>(x: U) -> Option<U> { Option::Some(x) }\n";
static CASES: &[(&str, &str, &str, &str)] = &[
    (
        "scr_var_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_var_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match o { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_paren_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match (o) { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_1_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { o } else { Option::None } { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_2_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { o } { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_if_3_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match if b { Option::None } else { Option::Some(1) } { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_block_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match { let q = 1; print(q); o } { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_match_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match match b { true => { o }, false => { Option::None } } { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_plain_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match opt_id(b, 3) { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_id_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match id_g(o) { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(x) { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(x) => { let x = 1; print(x); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(x) => { { let x = 1; print(x); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(x) => { x = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(x) => { print(x + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bx",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(x) => { { let q = x; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(b) => { let b = 1; print(b); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(b) => { { let b = 1; print(b); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(b) => { b = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(b) => { print(b + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bb",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(b) => { { let q = b; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(t) => { let t = 1; print(t); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(t) => { { let t = 1; print(t); } 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(t) => { t = t; 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(t) => { print(t + 1); 1 }, Option::None => { 0 } }",
    ),
    (
        "scr_call_wrap_t_bt",
        "t: T, b: Bool, x: Int, o: Option<Int>",
        "",
        "match wrap_g(t) { Option::Some(t) => { { let q = t; print(q); } 1 }, Option::None => { 0 } }",
    ),
    (
        "optT_oo",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match oo { Option::Some(v) => { let v = t; v }, Option::None => { t } }",
    ),
    (
        "optT_oo",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match oo { Option::Some(v) => { { let v = 1; print(v); } 1 }, Option::None => { 0 } }",
    ),
    (
        "optT_oo",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match oo { Option::Some(v) => { let w = v; w }, Option::None => { t } }",
    ),
    (
        "optT_(oo)",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match (oo) { Option::Some(v) => { let v = t; v }, Option::None => { t } }",
    ),
    (
        "optT_(oo)",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match (oo) { Option::Some(v) => { { let v = 1; print(v); } 1 }, Option::None => { 0 } }",
    ),
    (
        "optT_(oo)",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match (oo) { Option::Some(v) => { let w = v; w }, Option::None => { t } }",
    ),
    (
        "optT_if b { oo } else { Option::None }",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match if b { oo } else { Option::None } { Option::Some(v) => { let v = t; v }, Option::None => { t } }",
    ),
    (
        "optT_if b { oo } else { Option::None }",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match if b { oo } else { Option::None } { Option::Some(v) => { { let v = 1; print(v); } 1 }, Option::None => { 0 } }",
    ),
    (
        "optT_if b { oo } else { Option::None }",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match if b { oo } else { Option::None } { Option::Some(v) => { let w = v; w }, Option::None => { t } }",
    ),
    (
        "optT_{ oo }",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match { oo } { Option::Some(v) => { let v = t; v }, Option::None => { t } }",
    ),
    (
        "optT_{ oo }",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match { oo } { Option::Some(v) => { { let v = 1; print(v); } 1 }, Option::None => { 0 } }",
    ),
    (
        "optT_{ oo }",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match { oo } { Option::Some(v) => { let w = v; w }, Option::None => { t } }",
    ),
    (
        "optT_id_g(oo)",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match id_g(oo) { Option::Some(v) => { let v = t; v }, Option::None => { t } }",
    ),
    (
        "optT_id_g(oo)",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match id_g(oo) { Option::Some(v) => { { let v = 1; print(v); } 1 }, Option::None => { 0 } }",
    ),
    (
        "optT_id_g(oo)",
        "t: T, b: Bool, oo: Option<Option<T>>",
        "T",
        "match id_g(oo) { Option::Some(v) => { let w = v; w }, Option::None => { t } }",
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
    String::from_utf8(out).expect("utf8")
}

fn subst_params(params: &str, sub: &str) -> String {
    params
        .split(',')
        .map(|p| {
            let (n, ty) = p.trim().split_once(':').unwrap_or(("", "Int"));
            format!("{}: {}", n.trim(), subst_t_word(ty.trim(), sub))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn arg_for(ty: &str, sub: &str) -> &'static str {
    match subst_t_word(ty, sub).as_str() {
        "Int" => "1",
        "Bool" => "true",
        "Option<Int>" => "Option::Some(1)",
        "Option<Bool>" => "Option::Some(true)",
        "Option<Option<Int>>" => "Option::Some(Option::Some(1))",
        "Option<Option<Bool>>" => "Option::Some(Option::Some(true))",
        _ => "1",
    }
}

fn args_for(params: &str, sub: &str) -> String {
    params
        .split(',')
        .map(|p| {
            let (_, ty) = p.trim().split_once(':').unwrap_or(("", "Int"));
            arg_for(ty.trim(), sub)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn consume(rt: &str, args: &str) -> String {
    if rt.is_empty() {
        format!("gen({args});")
    } else {
        format!("discard gen({args});")
    }
}

struct Sw {
    buckets: Vec<(String, usize, Vec<String>)>,
    cache: HashMap<String, Result<(), String>>,
    parse_fails: usize,
    exact_scope_ok: usize,
    exact_scope_total: usize,
}
impl Sw {
    fn push(&mut self, k: String, s: String) {
        if let Some(b) = self.buckets.iter_mut().find(|(bk, _, _)| bk == &k) {
            b.1 += 1;
            if b.2.len() < 3 {
                b.2.push(s);
            }
        } else {
            self.buckets.push((k, 1, vec![s]));
        }
    }
    fn run(&mut self, src: &str) -> Result<(), String> {
        if let Some(r) = self.cache.get(src) {
            return r.clone();
        }
        let r = match lex_with_edition(src, Edition::M2) {
            Err(d) => Err(format!(
                "PARSE|{}|{}:{}|{}",
                d.code, d.location.line, d.location.column, d.message
            )),
            Ok(toks) => match parse_with_edition(&toks, Edition::M2) {
                Err(d) => Err(format!(
                    "PARSE|{}|{}:{}|{}",
                    d.code, d.location.line, d.location.column, d.message
                )),
                Ok(p) => match super::check::check_with_edition(&p, Edition::M2) {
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
    fn run_case(&mut self, tag: &str, params: &str, rt: &str, body: &str) {
        let retsig = if rt.is_empty() {
            String::new()
        } else {
            format!(" -> {rt}")
        };
        let def_sig = format!("fn gen<T: Copy>({params}){retsig}");
        let def_r = self.run(&format!("{PRE}{def_sig} {{\n{body}\n}}\nfn main() {{}}\n"));
        if matches!(&def_r, Err(s) if s.starts_with("PARSE|")) {
            self.parse_fails += 1;
            self.push("R11_PARSE".into(), format!("body={body} def={def_r:?}"));
            return;
        }
        let def_scope =
            matches!(&def_r, Err(s) if s.starts_with("E1009|") || s.starts_with("E1106|"));
        if def_scope {
            self.exact_scope_total += 1;
        }
        let mut exact_ok = true;
        let mut pcodes = Vec::new();
        let mut mism = Vec::new();
        for sub in ["Int", "Bool", "Point"] {
            let pp = subst_params(params, sub);
            let prt = if rt.is_empty() {
                String::new()
            } else {
                format!(" -> {}", subst_t_word(rt, sub))
            };
            let pb = subst_t_word(body, sub);
            let p = self.run(&format!(
                "{PRE}fn gen({pp}){prt} {{\n{pb}\n}}\nfn main() {{}}\n"
            ));
            pcodes.push(
                p.as_ref()
                    .err()
                    .map(|s| s.split('|').next().unwrap_or(s).to_string()),
            );
            if def_scope && p.as_ref().err() != def_r.as_ref().err() {
                exact_ok = false;
                mism.push(format!("sub={sub} p={p:?}"));
            }
        }
        if def_scope {
            if exact_ok {
                self.exact_scope_ok += 1;
            } else {
                self.push(
                    format!(
                        "R11_SCOPE_MISMATCH tag={tag} def={}",
                        def_r.as_ref().err().unwrap()
                    ),
                    format!(
                        "body={body}\n      def={def_r:?}\n      {}",
                        mism.join("\n      ")
                    ),
                );
            }
        }
        let mut rcodes = Vec::new();
        for sub in ["Int", "Bool", "Point"] {
            let args = args_for(params, sub);
            let c = consume(rt, &args);
            let r = self.run(&format!(
                "{PRE}{def_sig} {{\n{body}\n}}\nfn main() {{ {c} }}\n"
            ));
            rcodes.push(
                r.as_ref()
                    .err()
                    .map(|s| s.split('|').next().unwrap_or(s).to_string()),
            );
        }
        let is_cc = |cd: &str| matches!(cd, "E1137" | "E1138" | "E1139");
        if def_r.is_ok() {
            if pcodes
                .iter()
                .all(|c| c.as_deref().is_some_and(|cd| !is_cc(cd)))
                && pcodes.iter().all(|c| c == &pcodes[0])
            {
                self.push(
                    format!(
                        "R11_A1_PLAIN_FAIL({}) tag={tag}",
                        pcodes[0].clone().unwrap_or_default()
                    ),
                    format!("params={params} rt={rt} body={body} real={rcodes:?}"),
                );
            }
            if rcodes
                .iter()
                .all(|c| c.as_deref().is_some_and(|cd| !is_cc(cd)))
                && rcodes.iter().all(|c| c == &rcodes[0])
            {
                self.push(
                    format!(
                        "R11_A2_REAL_FAIL({}) tag={tag}",
                        rcodes[0].clone().unwrap_or_default()
                    ),
                    format!("params={params} rt={rt} body={body} plain={pcodes:?}"),
                );
            }
        } else {
            if pcodes.iter().all(|c| c.is_none()) {
                self.push(
                    format!(
                        "R11_B1_PLAIN_OK({}) tag={tag}",
                        def_r
                            .as_ref()
                            .err()
                            .unwrap()
                            .split('|')
                            .next()
                            .unwrap_or("")
                    ),
                    format!("params={params} rt={rt} body={body}"),
                );
            }
            if rcodes.iter().all(|c| c.is_none()) {
                self.push(
                    format!(
                        "R11_B2_REAL_OK({}) tag={tag}",
                        def_r
                            .as_ref()
                            .err()
                            .unwrap()
                            .split('|')
                            .next()
                            .unwrap_or("")
                    ),
                    format!("params={params} rt={rt} body={body}"),
                );
            }
        }
    }
}

#[test]
fn sweep_round11_tmp() {
    let mut sw = Sw {
        buckets: Vec::new(),
        cache: HashMap::new(),
        parse_fails: 0,
        exact_scope_ok: 0,
        exact_scope_total: 0,
    };
    for &(tag, params, rt, body) in CASES {
        sw.run_case(tag, params, rt, body);
    }
    let mut out = vec![format!(
        "SWEEP11_SUMMARY total={} exact_scope_ok={}/{} parse_fails={} unique_checked={} buckets={}",
        CASES.len(),
        sw.exact_scope_ok,
        sw.exact_scope_total,
        sw.parse_fails,
        sw.cache.len(),
        sw.buckets.len()
    )];
    sw.buckets.sort_by_key(|(k, _, _)| k.clone());
    for (k, n, ss) in &sw.buckets {
        out.push(format!("=== BUCKET {k} count={n} ==="));
        for s in ss {
            out.push(s.clone());
        }
    }
    panic!(
        "SWEEP11_RESULTS_BEGIN\n{}\nSWEEP11_RESULTS_END",
        out.join("\n")
    );
}
