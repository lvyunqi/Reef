use crate::edition::Edition;
use crate::lexer::lex_with_edition;
use crate::parser::parse_with_edition;

#[test]
fn syntax_diag_probe_tmp() {
    let cases: &[(&str, &str)] = &[
        (
            "simple_ret",
            "fn f(p: Int, oo: Option<Option<Int>>) -> Int { 1 }\nfn main() {}\n",
        ),
        (
            "simple_ret_short",
            "fn f(p: Int) -> Int { 1 }\nfn main() {}\n",
        ),
        (
            "simple_no_ret",
            "fn f(p: Int, oo: Option<Option<Int>>) { let v: Int = 1; print(v); }\nfn main() {}\n",
        ),
        (
            "tmpl_ret_t",
            "fn gen<T: Copy>(t: T, o: Option<T>, b: Bool) -> T { take_int(t) }\nfn main() {}\n",
        ),
        (
            "tmpl_ret_int",
            "fn gen<T: Copy>(t: T, o: Option<T>, b: Bool) -> Int { take_int(t) }\nfn main() {}\n",
        ),
        (
            "tmpl_multiline",
            "fn gen<T: Copy>(t: T, o: Option<T>, b: Bool) -> Int {\n    let x: Int = 1;\n    t\n}\nfn main() {}\n",
        ),
        (
            "full_head_ret_int",
            "record Point { x: Int, y: Int }\nrecord Nest { inner: Point, flag: Bool }\nvariant Color { Red, Green(Int), Blue(Bool) }\nvariant ParseError { InvalidDigit, EmptyInput }\nfn u() {}\nfn one() -> Int { 1 }\nfn truth() -> Bool { true }\nfn take_int(x: Int) -> Int { x }\nfn take_bool(b: Bool) -> Bool { b }\nfn take_point(p: Point) -> Int { p.x }\nfn take_opt(o: Option<Int>) -> Int { match o { Option::Some(v) => { v }, Option::None => { 0 } } }\nfn take_optp(o: Option<Point>) -> Int { match o { Option::Some(v) => { v.x }, Option::None => { 0 } } }\nfn take_oo(o: Option<Option<Int>>) -> Int { match o { Option::Some(v) => { match v { Option::Some(x) => { x }, Option::None => { 0 } } }, Option::None => { 0 } } }\nfn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) } }\nfn parse_bool(b: Bool) -> Result<Bool, ParseError> { if b { Result::Ok(true) } else { Result::Err(ParseError::EmptyInput) } }\nfn consume_r(b: Bool) -> Int { parse_res(b)? + 1 }\nfn id_g<U: Copy>(u: U) -> U { u }\nfn unopt_g<U: Copy>(ou: Option<U>, du: U) -> U { match ou { Option::Some(v) => { v }, Option::None => { du } } }\nfn pair_g<U: Copy>(a: U, b: U) -> U { a }\nfn two_opt_g<U: Copy>(a: Option<U>, b: Option<U>) -> Option<U> { a }\nfn nest_opt_g<U: Copy>(a: Option<Option<U>>, b: U) -> Option<U> { b }\nfn opt_pair_g<U: Copy>(a: U, b: Option<U>) -> Option<U> { b }\nfn probe         (p: Int, q: Bool, n: Point, c: Color, o: Option<Int>, ob: Option<Bool>, oo: Option<Option<Int>>) -> Int { 1 }\nfn main() {}\n",
        ),
        (
            "full_head_no_ret",
            "record Point { x: Int, y: Int }\nrecord Nest { inner: Point, flag: Bool }\nvariant Color { Red, Green(Int), Blue(Bool) }\nvariant ParseError { InvalidDigit, EmptyInput }\nfn u() {}\nfn one() -> Int { 1 }\nfn truth() -> Bool { true }\nfn take_int(x: Int) -> Int { x }\nfn take_bool(b: Bool) -> Bool { b }\nfn take_point(p: Point) -> Int { p.x }\nfn take_opt(o: Option<Int>) -> Int { match o { Option::Some(v) => { v }, Option::None => { 0 } } }\nfn take_optp(o: Option<Point>) -> Int { match o { Option::Some(v) => { v.x }, Option::None => { 0 } } }\nfn take_oo(o: Option<Option<Int>>) -> Int { match o { Option::Some(v) => { match v { Option::Some(x) => { x }, Option::None => { 0 } } }, Option::None => { 0 } } }\nfn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) } }\nfn parse_bool(b: Bool) -> Result<Bool, ParseError> { if b { Result::Ok(true) } else { Result::Err(ParseError::EmptyInput) } }\nfn consume_r(b: Bool) -> Int { parse_res(b)? + 1 }\nfn id_g<U: Copy>(u: U) -> U { u }\nfn unopt_g<U: Copy>(ou: Option<U>, du: U) -> U { match ou { Option::Some(v) => { v }, Option::None => { du } } }\nfn pair_g<U: Copy>(a: U, b: U) -> U { a }\nfn two_opt_g<U: Copy>(a: Option<U>, b: Option<U>) -> Option<U> { a }\nfn nest_opt_g<U: Copy>(a: Option<Option<U>>, b: U) -> Option<U> { b }\nfn opt_pair_g<U: Copy>(a: U, b: Option<U>) -> Option<U> { b }\nfn probe         (p: Int, q: Bool, n: Point, c: Color, o: Option<Int>, ob: Option<Bool>, oo: Option<Option<Int>>) { let v: Int = 1; print(v); }\nfn main() {}\n",
        ),
        (
            "tmpl_in_pre",
            "record Point { x: Int, y: Int }\nrecord Nest { inner: Point, flag: Bool }\nvariant Color { Red, Green(Int), Blue(Bool) }\nvariant ParseError { InvalidDigit, EmptyInput }\nfn u() {}\nfn one() -> Int { 1 }\nfn truth() -> Bool { true }\nfn take_int(x: Int) -> Int { x }\nfn take_bool(b: Bool) -> Bool { b }\nfn take_point(p: Point) -> Int { p.x }\nfn take_opt(o: Option<Int>) -> Int { match o { Option::Some(v) => { v }, Option::None => { 0 } } }\nfn take_optp(o: Option<Point>) -> Int { match o { Option::Some(v) => { v.x }, Option::None => { 0 } } }\nfn take_oo(o: Option<Option<Int>>) -> Int { match o { Option::Some(v) => { match v { Option::Some(x) => { x }, Option::None => { 0 } } }, Option::None => { 0 } } }\nfn parse_res(b: Bool) -> Result<Int, ParseError> { if b { Result::Ok(5) } else { Result::Err(ParseError::InvalidDigit) } }\nfn parse_bool(b: Bool) -> Result<Bool, ParseError> { if b { Result::Ok(true) } else { Result::Err(ParseError::EmptyInput) } }\nfn consume_r(b: Bool) -> Int { parse_res(b)? + 1 }\nfn id_g<U: Copy>(u: U) -> U { u }\nfn unopt_g<U: Copy>(ou: Option<U>, du: U) -> U { match ou { Option::Some(v) => { v }, Option::None => { du } } }\nfn pair_g<U: Copy>(a: U, b: U) -> U { a }\nfn two_opt_g<U: Copy>(a: Option<U>, b: Option<U>) -> Option<U> { a }\nfn nest_opt_g<U: Copy>(a: Option<Option<U>>, b: U) -> Option<U> { b }\nfn opt_pair_g<U: Copy>(a: U, b: Option<U>) -> Option<U> { b }\nfn gen<T: Copy>(t: T, o: Option<T>, b: Bool) -> Int {\n    take_int(t)\n}\nfn main() {}\n",
        ),
    ];
    let mut out = String::new();
    for &(k, src) in cases {
        let r = lex_with_edition(src, Edition::M2)
            .map_err(|d| format!("LEX {} {:?} {}", d.code, d.location, d.message))
            .and_then(|t| {
                parse_with_edition(&t, Edition::M2)
                    .map_err(|d| format!("PARSE {} {:?} {}", d.code, d.location, d.message))
            });
        out.push_str(&format!(
            "CASE {k}: {r:?}
"
        ));
    }
    panic!(
        "DIAG_OUT_BEGIN
{out}
DIAG_OUT_END"
    );
}
