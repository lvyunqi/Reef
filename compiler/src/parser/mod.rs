//! Recursive-descent parser: tokens to the abstract syntax tree.
//!
//! The grammar is specified in `docs/spec/grammar.md`. Parsing stops at the
//! first syntax error and reports it as a [`Diagnostic`]. The parser does not
//! resolve names or types; it only checks the shape of the program.

use crate::ast::{
    BinOp, Block, Expr, ExprKind, FieldInit, Function, MAX_FUNCTION_PARAMETERS, MatchArm, Param,
    Pattern, PatternKind, Program, Record, RecordField, Stmt, Type, TypeParam, UnOp, Variant,
    VariantCase,
};
use crate::diag::{Diagnostic, Location, codes};
use crate::edition::Edition;
use crate::hir::HType;
use crate::intern;
use crate::lexer::{Token, TokenKind, describe};

pub(super) type PatternBindingShape = (bool, Option<(String, Location)>, Option<Location>);

mod argument_help;
mod arguments;
mod eof;
mod expressions;
mod statements;

/// Parses a token stream that ends with [`TokenKind::Eof`].
///
/// The terminating [`TokenKind::Eof`] is required, and only the final token
/// may be `Eof`: the parser reads the current token through `peek`, so an
/// empty slice would index past its end, and an `Eof` in the middle would
/// end the program early. A caller that violates either condition gets an
/// `E0201` diagnostic at the start of the file instead of a panic or a
/// silently truncated program, because this function is public and a library
/// caller need not come through the lexer.
pub fn parse(tokens: &[Token]) -> Result<Program, Diagnostic> {
    parse_with_edition(tokens, Edition::M1)
}

/// Parses a token stream under one explicit language edition.
///
/// The M1 edition is [`parse`]. The M2 edition accepts one trailing comma in
/// a nonempty parameter list or call argument list (`fn f(a: Int,) {}`,
/// `f(1,)`), requires the semicolon on `return`, `break` and `continue`
/// directly before `}` (`return 1 }` is `E0201`), rejects a comparison
/// operator directly inside another comparison without parentheses
/// (`a == b == c` is `E0206`), and parses `if` as an expression in every
/// value position (`let x = if b { 1 } else { 2 };`, `if b { 1 } else { 2 }`
/// as a block tail) and parses a block `{ ... tail }` as an expression
/// there (`let x = { 1 };`), and, as a reserved word there, parses the explicit
/// `discard expr;` statement (`discard` cannot name a function, parameter,
/// binding or assignment target; a non-name use is `E0201`), and keeps
/// parentheses grouping only (a parenthesised `print` or call is an
/// expression statement, and a block-like `if` or block keeps its statement
/// rule through outer parentheses), and parses top-level `record Name {
/// field: Type, ... }` declarations, `Name(field: value, ...)` record
/// constructions and `base.field` field projections (`record` is a reserved
/// word under M2 and `.` a token only when lexed with the M2 edition); every
/// other M1 rule is unchanged, and the M1 edition keeps its M1 diagnostics.
pub fn parse_with_edition(tokens: &[Token], edition: Edition) -> Result<Program, Diagnostic> {
    if tokens.is_empty()
        || tokens.last().map(|token| &token.kind) != Some(&TokenKind::Eof)
        || tokens[..tokens.len() - 1]
            .iter()
            .any(|token| token.kind == TokenKind::Eof)
    {
        return Err(Diagnostic::new(
            codes::E0201,
            Location::start(),
            "expected a function definition starting with `fn`, found end of file",
            "the grammar of Reef does not allow this token here.",
            "pass a token stream whose only end-of-file token is its last token.".to_string(),
        ));
    }
    let scanned = scan_function_signatures(tokens, edition);
    let mut parser = Parser {
        tokens,
        edition,
        position: 0,
        open_closers: Vec::new(),
        depth: 0,
        block_depth: 0,
        function_is_main: false,
        function_returns_value: false,
        function_return_type: None,
        function_block_depth: 0,
        function_main_has_parameters: false,
        function_main_has_return_type: false,
        declared: scanned.declared,
        records: scanned.records,
        variants: scanned.variants,
        main_declarations: scanned.main_declarations,
        declarations_ok: scanned.declarations_ok,
        enclosing_results: Vec::new(),
        calls: Vec::new(),
        locals: Locals::default(),
        constraints: Vec::new(),
    };
    parser.program()
}

/// The nesting depth at which parsing reports `E0204` instead of descending
/// further.
///
/// Every recursive level of the grammar uses a bounded amount of Rust stack, so
/// the limit keeps the compiler well inside the 64 MiB stack the driver gives
/// the pipeline. It is far above anything a source file normally contains: a
/// hand-written program rarely goes beyond a few dozen levels.
pub const MAX_NESTING_DEPTH: u32 = 512;

/// One still-open delimiter or pending completion recorded while parsing.
///
/// The end-of-file help reads this stack to name every closer that is still
/// owed, and the markers record
/// the enclosing construct so a value-returning function's completion still
/// writes a tail value before its own closing brace.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Closer {
    /// A block's closing `}`.
    Brace,
    /// An argument list's closing `)`.
    Paren,
    /// A parenthesised expression group's closing `)`.
    GroupParen,
    /// A `let` or assignment statement's closing `;`.
    Semicolon,
    /// An expression that started as a call or `print`, so it is a statement
    /// candidate while it stays a bare call; a binary operator turns it into
    /// a tail value at block level.
    Stmt,
    /// A block that still has to be opened and closed (`{ }`), such as the
    /// body after an `if` or `while` condition.
    Block,
    /// A function body that still has to be opened and closed (`{ }`).
    Body,
    /// Inside the value expression of a `return`: a completion there does
    /// not add a function tail.
    ReturnValue,
    /// Inside a block-level expression that is the block's tail value: a
    /// completion there does not add a separate tail value.
    TailExpr,
}

impl Closer {
    /// The closer kind this open delimiter names in an expected-token
    /// message, so a completion knows which owed closer the message itself
    /// already supplies.
    fn named(self) -> Option<NamedCloser> {
        match self {
            Closer::Brace => Some(NamedCloser::Brace),
            Closer::Paren | Closer::GroupParen => Some(NamedCloser::Paren),
            Closer::Semicolon | Closer::Stmt => Some(NamedCloser::Semicolon),
            Closer::Block | Closer::Body | Closer::ReturnValue | Closer::TailExpr => None,
        }
    }
}

/// The kind of closer an expected-token message names itself, so the
/// end-of-file help drops exactly that owed closer from its list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum NamedCloser {
    Brace,
    Paren,
    Semicolon,
}

/// What the parser expected at the current token: the phrase printed in the
/// message and the facts the completion reads, so the end-of-file help does
/// not have to scan the sentence.
#[derive(Clone, Copy)]
struct Expected {
    phrase: &'static str,
    /// The closer the message names itself, if any.
    names: Option<NamedCloser>,
    /// Whether the message offers two alternatives ("`;` after the statement
    /// or `}` to close the block"), which does not say which one completes.
    alternative: bool,
    /// Literal text an append begins with when the message asks for more than
    /// one closing delimiter, such as the `()` the `print` keyword is
    /// missing; `None` when the message names one of `names` or nothing.
    lead: Option<&'static str>,
}

impl Expected {
    /// A message that names no closer and offers one alternative.
    fn plain(phrase: &'static str) -> Self {
        Self {
            phrase,
            names: None,
            alternative: false,
            lead: None,
        }
    }

    /// A message that names no closer but offers two alternatives.
    fn alternative(phrase: &'static str) -> Self {
        Self {
            phrase,
            names: None,
            alternative: true,
            lead: None,
        }
    }

    /// A message that names the given closer itself.
    fn naming(phrase: &'static str, names: NamedCloser) -> Self {
        Self {
            phrase,
            names: Some(names),
            alternative: false,
            lead: None,
        }
    }

    /// A message whose missing text is a literal lead followed by the owed
    /// closers, such as the `()` after a `print` keyword cut off before its
    /// argument list.
    fn opening(phrase: &'static str, lead: &'static str) -> Self {
        Self {
            phrase,
            names: None,
            alternative: false,
            lead: Some(lead),
        }
    }
}

/// The parameter types and return type of a top-level declaration, as the
/// pre-scan reads them before any body is parsed.
#[derive(Debug, Clone)]
struct FunctionSig {
    params: Vec<Type>,
    returns: Option<Type>,
}

/// What the pre-scan reads from the top-level `fn` declarations: every
/// declaration's signature, how many of them declare `main`, and whether
/// the declaration checks the checker runs before any body would pass.
struct ProgramScan {
    declared: std::collections::HashMap<String, FunctionSig>,
    /// Field names and types of every top-level record declaration, for the
    /// record-type samples of end-of-file completions.
    records: std::collections::HashMap<String, RecordSig>,
    /// Case names and payload types of every top-level variant declaration,
    /// read by the pre-scan for variant value samples in completions.
    variants: std::collections::HashMap<String, VariantSig>,
    /// How many top-level declarations are named `main`.
    main_declarations: usize,
    /// Whether the scanned declarations pass the checker's declaration
    /// phase: no `print` declaration (E1003), no repeated function name
    /// (E1003), no parameter list over the limit (E0205) and no repeated
    /// parameter name (E1004).
    declarations_ok: bool,
}

/// Reads the top-level `fn` declarations of `tokens` into their signatures.
///
/// Only the shape the grammar accepts at top level is read: `fn NAME (
/// [param {, param}] ) [-> type] block`. A declaration that does not fit is
/// skipped rather than trusted, so a malformed prefix can never supply a
/// wrong arity to a completion.
fn scan_function_signatures(tokens: &[Token], edition: Edition) -> ProgramScan {
    let mut declared = std::collections::HashMap::new();
    let mut records = std::collections::HashMap::new();
    let mut variants = std::collections::HashMap::new();
    let mut main_declarations = 0usize;
    let mut declarations_ok = true;
    let mut i = 0usize;
    while i < tokens.len() {
        if edition == Edition::M2
            && matches!(&tokens[i].kind, TokenKind::Ident(name) if name == "record")
            && let Some((name, sig, next)) = scan_record(tokens, i)
        {
            records.entry(name).or_insert(sig);
            i = next;
            continue;
        }
        if edition == Edition::M2
            && matches!(&tokens[i].kind, TokenKind::Ident(name) if name == "variant")
        {
            if let Some((name, sig, next)) = scan_variant(tokens, i) {
                variants.entry(name).or_insert(sig);
                i = next;
                continue;
            }
            // Malformed variant declaration: skip past its `{` body when
            // present so identifiers inside it are never read as `fn`.
            let open = (i + 2..tokens.len().min(i + 8))
                .find(|&index| tokens[index].kind == TokenKind::LBrace);
            i = match open {
                Some(open_index) => skip_block_body(tokens, open_index),
                None => i + 1,
            };
            continue;
        }
        if tokens[i].kind != TokenKind::Fn {
            i += 1;
            continue;
        }
        if let Some(scanned) = scan_signature(tokens, i, edition) {
            if scanned.name == "main" {
                main_declarations += 1;
            }
            if scanned.name == "print"
                || declared.contains_key(&scanned.name)
                || scanned.sig.params.len() > MAX_FUNCTION_PARAMETERS as usize
                || scanned.duplicate_param
            {
                declarations_ok = false;
            }
            declared.insert(scanned.name, scanned.sig);
            // Skip the body so a `fn` inside it is never read as top level.
            i = scanned.next;
            continue;
        }
        i += 1;
    }
    ProgramScan {
        declared,
        records,
        variants,
        main_declarations,
        declarations_ok,
    }
}

/// One pre-scanned record declaration: field names and types in declaration
/// order. The parser uses it only for the samples of end-of-file
/// completions; the checker builds the authoritative record table.
#[derive(Debug, Clone)]
struct RecordSig {
    fields: Vec<(String, Type)>,
}

/// One pre-scanned top-level variant declaration: case names and optional
/// payload types in declaration order, used only for completion samples.
#[derive(Debug, Clone)]
struct VariantSig {
    cases: Vec<(String, Option<Type>)>,
}

/// Reads one top-level `variant Name { Case[(type)], ... }` shape starting
/// at the `variant` identifier at `start`, returning its name, cases and
/// the index just past its closing `}`. Returns `None` when the shape is
/// malformed so the main parser reports the syntax error.
fn scan_variant(tokens: &[Token], start: usize) -> Option<(String, VariantSig, usize)> {
    let name = match &tokens.get(start + 1).map(|token| &token.kind) {
        Some(TokenKind::Ident(name)) if !is_m2_reserved_name(name) && name != "Option" => {
            name.clone()
        }
        _ => return None,
    };
    if tokens.get(start + 2).map(|t| &t.kind) != Some(&TokenKind::LBrace) {
        return None;
    }
    let mut j = start + 3;
    let mut cases = Vec::new();
    loop {
        let case_name = match &tokens.get(j).map(|token| &token.kind) {
            Some(TokenKind::Ident(name)) if !is_m2_reserved_name(name) => name.clone(),
            _ => return None,
        };
        j += 1;
        let payload = if tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::LParen) {
            j += 1;
            let token = tokens.get(j)?;
            let ty = match &token.kind {
                TokenKind::IntType => Type::Int,
                TokenKind::BoolType => Type::Bool,
                TokenKind::Ident(ty_name)
                    if !is_m2_reserved_name(ty_name) && ty_name != "Option" =>
                {
                    Type::Record(intern::intern(ty_name), token.location)
                }
                _ => return None,
            };
            j += 1;
            if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::RParen) {
                return None;
            }
            j += 1;
            Some(ty)
        } else {
            None
        };
        cases.push((case_name, payload));
        match tokens.get(j).map(|t| &t.kind) {
            Some(TokenKind::Comma) => {
                j += 1;
                if tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::RBrace) {
                    break;
                }
            }
            Some(TokenKind::RBrace) => break,
            _ => return None,
        }
    }
    if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::RBrace) {
        return None;
    }
    Some((name, VariantSig { cases }, j + 1))
}

/// Reads one top-level record declaration starting at the `record`
/// identifier at `start`: returns its name, fields and the token index after
/// its closing `}` when the whole shape matches the grammar.
fn scan_record(tokens: &[Token], start: usize) -> Option<(String, RecordSig, usize)> {
    let name = match &tokens.get(start + 1).map(|token| &token.kind) {
        Some(TokenKind::Ident(name)) if !is_m2_reserved_name(name) && name != "Option" => {
            name.clone()
        }
        _ => return None,
    };
    if tokens.get(start + 2).map(|t| &t.kind) != Some(&TokenKind::LBrace) {
        return None;
    }
    let mut j = start + 3;
    let mut fields = Vec::new();
    loop {
        let field = match &tokens.get(j).map(|token| &token.kind) {
            Some(TokenKind::Ident(name)) if name != "record" && name != "discard" => name.clone(),
            _ => return None,
        };
        if tokens.get(j + 1).map(|t| &t.kind) != Some(&TokenKind::Colon) {
            return None;
        }
        let type_token = tokens.get(j + 2)?;
        let ty = match &type_token.kind {
            TokenKind::IntType => Type::Int,
            TokenKind::BoolType => Type::Bool,
            TokenKind::Ident(name) if name != "record" && name != "discard" => {
                Type::Record(intern::intern(name), type_token.location)
            }
            _ => return None,
        };
        fields.push((field, ty));
        j += 3;
        match tokens.get(j).map(|t| &t.kind) {
            Some(TokenKind::Comma) => {
                j += 1;
                if tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::RBrace) {
                    break;
                }
            }
            Some(TokenKind::RBrace) => break,
            _ => return None,
        }
    }
    if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::RBrace) {
        return None;
    }
    Some((name, RecordSig { fields }, j + 1))
}

/// One pre-scanned top-level declaration: its name, signature, whether its
/// parameter list repeats a parameter name, and the token index after its
/// body.
struct ScannedSignature {
    name: String,
    sig: FunctionSig,
    duplicate_param: bool,
    next: usize,
}

/// Reads one `fn` declaration starting at the `fn` token at `start`:
/// returns its name, signature, repeated-parameter flag and the token index
/// after its body when the whole shape matches the grammar.
fn scan_signature(tokens: &[Token], start: usize, edition: Edition) -> Option<ScannedSignature> {
    let name = match &tokens.get(start + 1).map(|token| &token.kind) {
        Some(TokenKind::Ident(name)) => Some(name.clone()),
        Some(TokenKind::Print) => Some("print".to_string()),
        _ => None,
    }?;
    let mut j = start + 2;
    if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::LParen) {
        return None;
    }
    j += 1;
    let (params, duplicate_param) = scan_parameters(tokens, &mut j, edition)?;
    let returns = scan_return_type(tokens, &mut j, edition)?;
    if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::LBrace) {
        return None;
    }
    let next = skip_block_body(tokens, j);
    Some(ScannedSignature {
        name,
        sig: FunctionSig { params, returns },
        duplicate_param,
        next,
    })
}

/// Reads the parameter list after its opening `(` into the parameter types,
/// leaving `j` after the closing `)`; `None` when a parameter does not fit.
/// The flag reports whether two parameters share a name (E1004).
fn scan_parameters(tokens: &[Token], j: &mut usize, edition: Edition) -> Option<(Vec<Type>, bool)> {
    let mut params = Vec::new();
    let mut duplicate_param = false;
    if tokens.get(*j).map(|t| &t.kind) == Some(&TokenKind::RParen) {
        *j += 1;
        return Some((params, duplicate_param));
    }
    let mut seen = std::collections::HashSet::new();
    loop {
        let name = match tokens.get(*j).map(|t| &t.kind) {
            Some(TokenKind::Ident(name))
                if tokens.get(*j + 1).map(|t| &t.kind) == Some(&TokenKind::Colon) =>
            {
                name.as_str()
            }
            _ => return None,
        };
        if !seen.insert(name.to_string()) {
            duplicate_param = true;
        }
        let (ty, next) = scan_written_type(tokens, *j + 2, edition)?;
        params.push(ty);
        *j = next;
        match tokens.get(*j).map(|t| &t.kind) {
            Some(TokenKind::Comma) => {
                *j += 1;
                // The M2 edition accepts one trailing comma before `)`.
                if edition == Edition::M2
                    && tokens.get(*j).map(|t| &t.kind) == Some(&TokenKind::RParen)
                {
                    *j += 1;
                    break;
                }
            }
            Some(TokenKind::RParen) => {
                *j += 1;
                break;
            }
            _ => return None,
        }
    }
    Some((params, duplicate_param))
}

/// Reads an optional `-> type` return type, leaving `j` after it. The outer
/// `Option` is `None` when an arrow is not followed by a type name (the
/// declaration is not trusted), `Some(None)` when no arrow follows and
/// `Some(Some(ty))` when one does.
fn scan_return_type(tokens: &[Token], j: &mut usize, edition: Edition) -> Option<Option<Type>> {
    if tokens.get(*j).map(|t| &t.kind) != Some(&TokenKind::Arrow) {
        return Some(None);
    }
    let (returns, next) = scan_written_type(tokens, *j + 1, edition)?;
    *j = next;
    Some(Some(returns))
}

/// Reads one written type (`Int`, `Bool`, a declared name, or `Option<...>`)
/// at token index i, returning the type and next index.
fn scan_written_type(tokens: &[Token], i: usize, edition: Edition) -> Option<(Type, usize)> {
    let token = tokens.get(i)?;
    match &token.kind {
        TokenKind::IntType => Some((Type::Int, i + 1)),
        TokenKind::BoolType => Some((Type::Bool, i + 1)),
        TokenKind::Ident(name) if edition == Edition::M2 && !is_m2_reserved_name(name) => {
            if name == "Option" && tokens.get(i + 1).map(|t| &t.kind) == Some(&TokenKind::Lt) {
                let (inner, after_inner) = scan_written_type(tokens, i + 2, edition)?;
                if tokens.get(after_inner).map(|t| &t.kind) != Some(&TokenKind::Gt) {
                    return None;
                }
                let leaked: &'static Type = intern::intern_ast_type(inner);
                Some((Type::Option(leaked, token.location), after_inner + 1))
            } else if name == "Result" && tokens.get(i + 1).map(|t| &t.kind) == Some(&TokenKind::Lt)
            {
                let (ok_ty, after_ok) = scan_written_type(tokens, i + 2, edition)?;
                if tokens.get(after_ok).map(|t| &t.kind) != Some(&TokenKind::Comma) {
                    return None;
                }
                let (err_ty, after_err) = scan_written_type(tokens, after_ok + 1, edition)?;
                if tokens.get(after_err).map(|t| &t.kind) != Some(&TokenKind::Gt) {
                    return None;
                }
                let ok_static = intern::intern_ast_type(ok_ty);
                let err_static = intern::intern_ast_type(err_ty);
                Some((
                    Type::Result(ok_static, err_static, token.location),
                    after_err + 1,
                ))
            } else {
                Some((Type::Record(intern::intern(name), token.location), i + 1))
            }
        }
        _ => None,
    }
}

/// Skips a function body starting at its opening `{` at `open`, returning
/// the index after the matching `}` (or at the end-of-file token).
fn skip_block_body(tokens: &[Token], open: usize) -> usize {
    let mut j = open;
    let mut depth = 0usize;
    while j < tokens.len() {
        match tokens[j].kind {
            TokenKind::LBrace => depth += 1,
            TokenKind::RBrace => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    j += 1;
                    break;
                }
            }
            TokenKind::Eof => break,
            _ => {}
        }
        j += 1;
    }
    j
}

/// Joins a list of closer texts as "`}`, `)` and `;`".
fn join_closers(closers: &[&str]) -> String {
    if closers.len() == 1 {
        closers[0].to_string()
    } else {
        format!(
            "{} and {}",
            closers[..closers.len() - 1].join(", "),
            closers[closers.len() - 1]
        )
    }
}

/// The text for `count` closing braces, such as "`}` and `}`".
fn close_braces(count: usize) -> String {
    if count == 0 {
        String::new()
    } else {
        let parts = vec!["`}`"; count];
        join_closers(&parts)
    }
}

/// One enclosing operator expression while its right operand is parsed: what
/// the operator produces, what the position around it requires, where the
/// open construct started and how many calls enclosed it when it started.
#[derive(Clone, Copy)]
struct EnclosingResult {
    result: HType,
    outer: Option<HType>,
    open_len: usize,
    call_depth: usize,
}

/// One call whose argument list is being parsed: the callee name, and the
/// index of the argument being parsed while one is open. The stack of frames
/// replaces the three parallel stacks (callee, argument index, current call)
/// that had to be kept in step by hand.
struct CallFrame {
    callee: String,
    /// Index of the argument being parsed while one is open, used by the
    /// nested completion to name each enclosing call's remaining parameters.
    argument_index: Option<usize>,
    /// The type the call produces, when its callee is declared, so a group
    /// cut off inside an argument knows the call's result type.
    result: Option<HType>,
    /// The position requirement around the call expression, when it was
    /// parsed, so a completion inside its argument can tell whether the
    /// call's own result still needs a position step (`!n(n(1`).
    outer: Option<HType>,
    /// Whether that requirement is an operator operand (true) or a call
    /// argument slot (false), so the comparison can be parenthesised only
    /// where an operator keeps the call as its operand.
    outer_is_operand: bool,
    /// Index of this call's `)` in `open_closers`, so a completion inside its
    /// argument can count the parenthesised groups wrapping it.
    paren_index: usize,
    /// The syntactic type of each argument already parsed, so a completion
    /// at end of file can name an argument whose literal type differs from
    /// its declared parameter type.
    arg_types: Vec<Option<HType>>,
    /// For each parsed argument, the first operator operand inside it whose
    /// type differs from the operator's operand type, with the required
    /// type, so a completion can name that replacement even after a later
    /// argument was parsed.
    arg_operand_mismatches: Vec<Option<(HType, HType)>>,
    /// The first operand mismatch of the argument currently being parsed.
    arg_operand_mismatch: Option<(HType, HType)>,
}

/// One entry in the parser's ordered constraint stack: the type a construct
/// requires of the expression being parsed, and which construct placed it so
/// end-of-file help can name the right repair.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Constraint {
    required: Option<HType>,
    origin: ConstraintOrigin,
}

/// The construct that placed a constraint. A `print` inside an `Int` position
/// must move before that construct, which is not a `let` when the position is
/// a `return` value or an assignment.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ConstraintOrigin {
    /// The initializer of an annotated `let`.
    LetInit,
    /// An assignment's value (its visible target type).
    Assignment,
    /// The value of a `return`.
    ReturnValue,
    /// An operator's operand.
    Operand,
    /// A call argument slot.
    Argument,
}

struct Parser<'a> {
    tokens: &'a [Token],
    /// The language edition the source is parsed under; it decides whether
    /// the M2 trailing-comma rule applies.
    edition: Edition,
    position: usize,
    /// The closing tokens still owed at the current point, innermost last,
    /// together with markers for the enclosing constructs. Used to make the
    /// end-of-file help name what still has to be closed and to put a
    /// required tail value before the function's last brace.
    open_closers: Vec<Closer>,
    /// Current nesting depth of expressions and blocks.
    depth: u32,
    /// How many of the open levels are blocks. Used to choose the E0204
    /// help when the block depth alone has exhausted the bound and the next
    /// level is a leaf that cannot be simplified.
    block_depth: u32,
    /// The signature of the function whose body is being parsed, so an
    /// end-of-file help knows whether a completion it suggests would pass
    /// the checker: a `main` that already declared
    /// parameters or a return type cannot be fixed by appending a body, and
    /// a bare `return;` in a value-returning function leaves E1107.
    function_is_main: bool,
    function_returns_value: bool,
    /// Whether the enclosing function's declared return type is `Int` or
    /// `Bool`, so a value-tail completion in a value-returning function can
    /// name that type instead of a generic tail.
    function_return_type: Option<Type>,
    /// How many blocks are open inside the current function body: 1 is the
    /// body itself, 2 or more is a nested block whose tail is discarded by
    /// the enclosing statement, so a value there cannot become the
    /// function's tail.
    function_block_depth: u32,
    /// Whether the current function body belongs to `main` and `main` was
    /// declared with parameters, so an EOF inside its body still has to name
    /// the removal.
    function_main_has_parameters: bool,
    /// Whether the current function body belongs to `main` and `main`
    /// declared a return type, so an EOF inside its body names the removal
    /// too.
    function_main_has_return_type: bool,
    /// Every function signature in the file, pre-scanned from the top-level
    /// `fn` declarations before parsing, so an end-of-file call completion
    /// can name the declared arity and parameter types even when the callee
    /// is declared later.
    declared: std::collections::HashMap<String, FunctionSig>,
    /// Field names and types of every top-level record declaration, read by
    /// the same pre-scan, so a completion can name a constructor sample for
    /// a record type.
    records: std::collections::HashMap<String, RecordSig>,
    /// Cases of every pre-scanned top-level `variant` declaration, so
    /// end-of-file completions can name a sample value of a variant type.
    variants: std::collections::HashMap<String, VariantSig>,
    /// How many top-level declarations are named `main`, counted by the
    /// same pre-scan. A program with no `main`, two of them (E1003), or one
    /// with parameters or a return type (E1006) cannot be completed into a
    /// program the checker accepts by appending closing delimiters, so an
    /// end-of-file append is only offered when exactly one legal one exists.
    main_declarations: usize,
    /// Whether the pre-scanned declarations pass the checker's declaration
    /// phase: no `print` declaration, no repeated function name, no
    /// parameter list past the limit and no repeated parameter name. Those
    /// checks run before any body, so a failure there keeps every end-of-file
    /// append prose-only.
    declarations_ok: bool,
    /// Result type, outer requirement, the length of `open_closers` and the
    /// call depth when each enclosing operator started its right operand,
    /// outermost first, so a group cut off at end of file knows what the
    /// whole expression produces instead of guessing from the inner literal
    /// and can tell whether that result fits the position
    /// around the operator. The call depth lets a
    /// condition tell an operator that produces its own value from one inside
    /// a call argument.
    enclosing_results: Vec<EnclosingResult>,
    /// Calls whose argument lists are being parsed, innermost last. Each
    /// frame names its callee and, while an argument is being parsed, that
    /// argument's index, so a nested argument cut off at end of file can
    /// complete the enclosing calls.
    calls: Vec<CallFrame>,
    /// Visible local bindings in the function body being parsed, with a
    /// hash index by name so a variable's type is one lookup instead of a
    /// backward scan, and a block exit restores the outer binding.
    locals: Locals,
    /// Type requirements of enclosing constructs in source order: operator
    /// operands, call argument slots, `let` annotations and return types,
    /// innermost last. `None` records a position that places no type
    /// requirement (a `print` argument or an equality operand whose sibling
    /// type is unknown), which hides any outer requirement from a group
    /// inside it.
    constraints: Vec<Constraint>,
}

/// Visible local bindings while a function body is parsed. A binding name
/// can be shadowed by a later `let` in the same or an inner block, so the
/// stack keeps every binding in order while a hash index by name gives the
/// innermost type in one lookup instead of a backward scan; truncating to
/// an earlier length restores the outer binding exactly.
#[derive(Default)]
struct Locals {
    names: Vec<String>,
    types: std::collections::HashMap<String, Vec<HType>>,
}

impl Locals {
    fn len(&self) -> usize {
        self.names.len()
    }

    fn push(&mut self, name: String, ty: HType) {
        self.types.entry(name.clone()).or_default().push(ty);
        self.names.push(name);
    }

    /// The innermost visible type of `name`.
    fn get(&self, name: &str) -> Option<HType> {
        self.types.get(name).and_then(|types| types.last().copied())
    }

    /// Drops every binding pushed after `len`, restoring the outer binding
    /// of each shadowed name.
    fn truncate(&mut self, len: usize) {
        while self.names.len() > len {
            if let Some(name) = self.names.pop()
                && let Some(types) = self.types.get_mut(&name)
            {
                types.pop();
                if types.is_empty() {
                    self.types.remove(&name);
                }
            }
        }
    }
}

impl Parser<'_> {
    fn peek(&self) -> &Token {
        &self.tokens[self.position.min(self.tokens.len() - 1)]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        &self.tokens[(self.position + offset).min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> &Token {
        let index = self.position.min(self.tokens.len() - 1);
        if self.position < self.tokens.len() - 1 {
            self.position += 1;
        }
        &self.tokens[index]
    }

    /// The end byte of the last consumed token, which is where the expression
    /// just parsed ends: input truncated after that token is not included.
    fn last_end(&self) -> usize {
        if self.position == 0 {
            0
        } else {
            self.tokens[self.position - 1].span.end
        }
    }

    /// Reports `expected <what>` at the current token.
    ///
    /// At the end of the file there is no unexpected token to remove, so the
    /// help asks for the missing text (and any still-open closers) — except
    /// for a prefix that cannot be completed into a legal program by
    /// appending text, such as a started `main` parameter list, where it
    /// names the removal instead. A real token gets the
    /// ordinary write-or-remove help.
    fn unexpected(&self, what: Expected) -> Diagnostic {
        self.unexpected_with(what, &[])
    }

    /// `unexpected` with closers that the missing text itself would open.
    fn unexpected_with(&self, what: Expected, extra_owed: &[Closer]) -> Diagnostic {
        let token = self.peek();
        let phrase = what.phrase;
        let (help, repair) = if token.kind == TokenKind::Eof {
            self.eof_help_with_repair(what, &format!("write {phrase}"), extra_owed)
        } else {
            (
                format!("write {phrase} at this position, or remove the unexpected token."),
                None,
            )
        };
        let diagnostic = Diagnostic::new(
            codes::E0201,
            token.location,
            format!("expected {phrase}, found {}", describe(&token.kind)),
            "the grammar of Reef does not allow this token here.",
            help,
        );
        match repair {
            Some(action) => diagnostic.with_repair(action),
            None => diagnostic,
        }
    }

    /// E0201 for a name that is a reserved word of the M2 edition (RFC 0007
    /// REQ-002): `discard` names a statement keyword there, so it cannot be
    /// used as a function, parameter, binding or assignment target name.
    fn reserved_word(&self, what: Expected, word: &str) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            format!("expected {}, found reserved word `{word}`", what.phrase),
            format!("`{word}` is a reserved word in the M2 edition and cannot be used as a name."),
            format!("rename the identifier to a name other than `{word}`."),
        )
    }

    /// Consumes a token of `kind`, or reports `expected <what>` at the current
    /// token.
    fn expect(&mut self, kind: &TokenKind, what: Expected) -> Result<Location, Diagnostic> {
        if &self.peek().kind == kind {
            let location = self.peek().location;
            self.bump();
            Ok(location)
        } else {
            Err(self.unexpected(what))
        }
    }

    fn program(&mut self) -> Result<Program, Diagnostic> {
        let mut records = Vec::new();
        let mut variants = Vec::new();
        let mut functions = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            if self.edition == Edition::M2
                && matches!(&self.peek().kind, TokenKind::Ident(name) if name == "record")
            {
                records.push(self.record_declaration()?);
                continue;
            }
            if self.edition == Edition::M2
                && matches!(&self.peek().kind, TokenKind::Ident(name) if name == "variant")
            {
                variants.push(self.variant_declaration()?);
                continue;
            }
            if self.peek().kind != TokenKind::Fn {
                return Err(
                    self.unexpected(Expected::plain(if self.edition == Edition::M2 {
                        "a declaration starting with `record`, `variant` or `fn`"
                    } else {
                        "a function definition starting with `fn`"
                    })),
                );
            }
            functions.push(self.function()?);
        }
        Ok(Program {
            records,
            variants,
            functions,
        })
    }

    /// Parses a top-level variant declaration (M2 edition):
    /// `variant Name { Case, Other(Type), ... }`, with one optional trailing
    /// comma in the nonempty case list (RFC 0007 REQ-006).
    fn variant_declaration(&mut self) -> Result<Variant, Diagnostic> {
        // The caller matched `variant` as an identifier in the M2 edition.
        self.bump();
        let (name, name_loc) = self.identifier(Expected::plain("a variant name"))?;
        self.expect(
            &TokenKind::LBrace,
            Expected::plain("`{` after the variant name"),
        )?;
        self.open_closers.push(Closer::Brace);
        let cases = self.variant_cases();
        self.open_closers.pop();
        let cases = cases?;
        self.expect(
            &TokenKind::RBrace,
            Expected::naming("`}` to close the variant", NamedCloser::Brace),
        )?;
        Ok(Variant {
            name,
            name_loc,
            cases,
        })
    }

    /// Parses the nonempty case list of a variant declaration, stopping
    /// before the closing `}`.
    fn variant_cases(&mut self) -> Result<Vec<VariantCase>, Diagnostic> {
        let mut cases = Vec::new();
        loop {
            let (name, name_loc) = self.identifier(Expected::plain("a case name"))?;
            let payload = if self.peek().kind == TokenKind::LParen {
                self.bump();
                let ty_loc = self.peek().location;
                let ty = self.type_name()?;
                self.expect(
                    &TokenKind::RParen,
                    Expected::plain("`)` after the case payload type"),
                )?;
                Some((ty, ty_loc))
            } else {
                None
            };
            cases.push(VariantCase {
                name,
                name_loc,
                payload,
            });
            match self.peek().kind {
                TokenKind::Comma => {
                    self.bump();
                    if self.peek().kind == TokenKind::RBrace {
                        break;
                    }
                    if self.peek().kind == TokenKind::Eof {
                        return Err(self.unexpected(Expected::alternative(
                            "a case name or `}` to close the variant",
                        )));
                    }
                }
                TokenKind::RBrace => break,
                _ => {
                    return Err(self.unexpected(Expected::alternative("`,` or `}` after the case")));
                }
            }
        }
        Ok(cases)
    }

    /// Parses a top-level record declaration (M2 edition):
    /// `record Name { field: type, ... }`, with one optional trailing comma in
    /// the nonempty field list (RFC 0007 REQ-006).
    fn record_declaration(&mut self) -> Result<Record, Diagnostic> {
        // The caller matched `record` as an identifier in the M2 edition.
        self.bump();
        let (name, name_loc) = self.identifier(Expected::plain("a record name"))?;
        self.expect(
            &TokenKind::LBrace,
            Expected::plain("`{` after the record name"),
        )?;
        self.open_closers.push(Closer::Brace);
        let fields = self.record_fields();
        self.open_closers.pop();
        let fields = fields?;
        self.expect(
            &TokenKind::RBrace,
            Expected::naming("`}` to close the record", NamedCloser::Brace),
        )?;
        Ok(Record {
            name,
            name_loc,
            fields,
        })
    }

    /// Parses the nonempty field list of a record declaration, stopping at
    /// the closing `}` without consuming it.
    fn record_fields(&mut self) -> Result<Vec<RecordField>, Diagnostic> {
        let mut fields = Vec::new();
        loop {
            let (name, name_loc) = self.identifier(Expected::plain("a field name"))?;
            self.expect(
                &TokenKind::Colon,
                Expected::plain("`:` after the field name"),
            )?;
            let ty = self.type_name()?;
            fields.push(RecordField { name, name_loc, ty });
            match self.peek().kind {
                TokenKind::Comma => {
                    self.bump();
                    if self.peek().kind == TokenKind::RBrace {
                        break;
                    }
                }
                TokenKind::RBrace => break,
                _ => {
                    return Err(
                        self.unexpected(Expected::alternative("`,` or `}` after the field"))
                    );
                }
            }
        }
        Ok(fields)
    }

    fn function(&mut self) -> Result<Function, Diagnostic> {
        self.expect(&TokenKind::Fn, Expected::plain("`fn`"))?;
        // `print` is a keyword, but declaring `fn print` is a semantic error
        // (E1003 at the name), not a syntax error, so accept it here.
        if self.peek().kind == TokenKind::Eof {
            return Err(self.function_name_eof());
        }
        let (name, name_loc) = match self.identifier(Expected::plain("a function name")) {
            Ok(named) => named,
            Err(_) if self.peek().kind == TokenKind::Print => {
                let location = self.peek().location;
                self.bump();
                ("print".to_string(), location)
            }
            Err(diagnostic) => return Err(diagnostic),
        };
        if self.peek().kind == TokenKind::Eof {
            return Err(self.function_signature_open_eof(&name));
        }
        let type_param = if self.edition == Edition::M2 && self.peek().kind == TokenKind::Lt {
            Some(self.copy_type_param()?)
        } else {
            None
        };
        self.expect(
            &TokenKind::LParen,
            Expected::plain("`(` after the function name"),
        )?;
        // The parameter list's closing parenthesis is owed from here until
        // the matching `)` is consumed, so an end-of-file error inside the
        // list (for example `fn main(x` missing its `:`) still names the
        // `)` the fix must add.
        self.open_closers.push(Closer::Body);
        self.open_closers.push(Closer::Paren);
        let parameters = self.parameter_list(&name);
        self.open_closers.pop();
        let params = parameters?;
        let is_main = name == "main";
        let has_parameters = !params.is_empty();
        let return_type = if self.peek().kind == TokenKind::Arrow {
            self.bump();
            if is_main && self.peek().kind == TokenKind::Eof {
                return Err(self.main_return_type_eof(has_parameters));
            }
            Some(self.return_type_name()?)
        } else {
            None
        };
        // At end of file a `main` that already declared parameters or a
        // return type cannot be completed into a legal program by appending
        // a body: the checker would reject it with E1006, so the help names
        // the removal instead.
        if is_main
            && self.peek().kind == TokenKind::Eof
            && (has_parameters || return_type.is_some())
        {
            return Err(self.main_body_open_eof(has_parameters, return_type.is_some()));
        }
        // The body sentinel is only owed until the body block starts; the
        // block itself records its own closing brace.
        self.open_closers.pop();
        let previous_main = self.function_is_main;
        let previous_returns = self.function_returns_value;
        let previous_return_type = self.function_return_type;
        let previous_block_depth = self.function_block_depth;
        let previous_main_params = self.function_main_has_parameters;
        let previous_main_return = self.function_main_has_return_type;
        self.function_is_main = is_main;
        self.function_returns_value = return_type.is_some();
        self.function_return_type = return_type;
        self.function_block_depth = 0;
        self.function_main_has_parameters = is_main && has_parameters;
        self.function_main_has_return_type = is_main && return_type.is_some();
        let saved_locals = std::mem::take(&mut self.locals);
        for param in &params {
            if let Some(hint) = self.hint_type(param.ty) {
                self.locals.push(param.name.clone(), hint);
            }
        }
        let body = self.block();
        self.locals = saved_locals;
        self.function_is_main = previous_main;
        self.function_returns_value = previous_returns;
        self.function_return_type = previous_return_type;
        self.function_block_depth = previous_block_depth;
        self.function_main_has_parameters = previous_main_params;
        self.function_main_has_return_type = previous_main_return;
        let body = body?;
        Ok(Function {
            name,
            name_loc,
            type_param,
            params,
            return_type,
            body,
        })
    }

    /// Parses `<T: Copy>` after a generic function's name (M2 edition).
    fn copy_type_param(&mut self) -> Result<TypeParam, Diagnostic> {
        self.expect(
            &TokenKind::Lt,
            Expected::plain("`<` after the function name"),
        )?;
        let (name, name_loc) =
            self.identifier(Expected::plain("a type parameter name after `<`"))?;
        self.expect(
            &TokenKind::Colon,
            Expected::plain("`:` and the `Copy` bound after the type parameter name"),
        )?;
        if !matches!(&self.peek().kind, TokenKind::Ident(bound) if bound == "Copy") {
            return Err(self.unexpected(Expected::plain(
                "the `Copy` bound (the only supported bound)",
            )));
        }
        let bound_loc = self.peek().location;
        self.bump(); // `Copy`
        if self.peek().kind != TokenKind::Gt {
            return Err(self.unexpected(Expected::plain(
                "`>` after `Copy` (only one `T: Copy` parameter is allowed)",
            )));
        }
        self.bump(); // `>`
        Ok(TypeParam {
            name,
            name_loc,
            bound_loc,
        })
    }

    /// Parses a parameter list after its opening `(` and consumes the
    /// closing `)`.
    ///
    /// Split from `function` so the caller can record the owed `)` in
    /// `open_closers` across every early return from the list.
    fn parameter_list(&mut self, function_name: &str) -> Result<Vec<Param>, Diagnostic> {
        let is_main = function_name == "main";
        let mut params = Vec::new();
        if self.peek().kind == TokenKind::Eof {
            return Err(self.empty_parameter_list_eof(function_name));
        }
        if self.peek().kind != TokenKind::RParen {
            loop {
                self.parameter_head_eof(function_name, is_main, &params)?;
                let (param_name, param_loc) =
                    self.identifier(Expected::plain("a parameter name"))?;
                // `main` takes no parameters, so a list that has already
                // started a parameter cannot be completed into a legal
                // program: at end of file the help names the removal, which
                // is valid at the failure point and passes the checker
                // (REQ-072).
                if is_main && self.peek().kind == TokenKind::Eof {
                    return Err(self.main_parameter_at_eof("`:` after the parameter name"));
                }
                if !is_main && self.peek().kind == TokenKind::Eof {
                    if params.len() >= MAX_FUNCTION_PARAMETERS as usize {
                        return Err(self.parameter_limit_at_eof(
                            function_name,
                            params.len(),
                            true,
                            "`:` after the parameter name",
                        ));
                    }
                    return Err(self.parameter_colon_eof());
                }
                self.expect(
                    &TokenKind::Colon,
                    Expected::plain("`:` after the parameter name"),
                )?;
                if is_main && self.peek().kind == TokenKind::Eof {
                    return Err(self.main_parameter_at_eof("a type, `Int` or `Bool`"));
                }
                if !is_main
                    && self.peek().kind == TokenKind::Eof
                    && params.len() >= MAX_FUNCTION_PARAMETERS as usize
                {
                    return Err(self.parameter_limit_at_eof(
                        function_name,
                        params.len(),
                        true,
                        "a type, `Int` or `Bool`",
                    ));
                }
                let ty = self.type_name()?;
                params.push(Param {
                    name: param_name,
                    name_loc: param_loc,
                    ty,
                });
                if is_main && self.peek().kind == TokenKind::Eof {
                    return Err(self.main_parameter_at_eof("`)` after the parameter list"));
                }
                if !is_main
                    && self.peek().kind == TokenKind::Eof
                    && params.len() > MAX_FUNCTION_PARAMETERS as usize
                {
                    return Err(self.parameter_limit_at_eof(
                        function_name,
                        params.len(),
                        true,
                        "`)` after the parameter list",
                    ));
                }
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                    // The M2 edition accepts one trailing comma before `)`;
                    // the M1 edition keeps falling through to the parameter
                    // name request at the `)`.
                    if self.edition == Edition::M2 && self.peek().kind == TokenKind::RParen {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect(
            &TokenKind::RParen,
            Expected::naming("`)` after the parameter list", NamedCloser::Paren),
        )?;
        Ok(params)
    }

    /// Reports the end-of-file diagnostic owed before the next parameter
    /// name starts: `main` names the removal of the list, and any other
    /// function names a fresh parameter name unless the list has reached the
    /// limit. Returns `Ok(())` when the next token can start a parameter.
    fn parameter_head_eof(
        &self,
        function_name: &str,
        is_main: bool,
        params: &[Param],
    ) -> Result<(), Diagnostic> {
        if self.peek().kind != TokenKind::Eof {
            return Ok(());
        }
        if is_main {
            return Err(self.main_parameter_at_eof("a parameter name"));
        }
        if params.len() >= MAX_FUNCTION_PARAMETERS as usize {
            return Err(self.parameter_limit_at_eof(
                function_name,
                params.len(),
                false,
                "a parameter name",
            ));
        }
        Err(self.parameter_name_eof(function_name, params))
    }

    pub(super) fn type_name(&mut self) -> Result<Type, Diagnostic> {
        match self.peek().kind {
            TokenKind::IntType => {
                self.bump();
                Ok(Type::Int)
            }
            TokenKind::BoolType => {
                self.bump();
                Ok(Type::Bool)
            }
            TokenKind::Ident(_) if self.edition == Edition::M2 => {
                self.record_type_name(Expected::plain("a type"))
            }
            _ => Err(
                self.unexpected(Expected::alternative(if self.edition == Edition::M2 {
                    "a type such as `Int`, `Bool`, a declared type name or `Option<...>`"
                } else {
                    "a type, `Int` or `Bool`"
                })),
            ),
        }
    }

    /// Parses a declared type name or `Option<T>` (M2 edition) at an
    /// identifier token. A reserved word is rejected as a name; whether a
    /// declared type name is a record or a variant is decided by the checker.
    fn record_type_name(&mut self, what: Expected) -> Result<Type, Diagnostic> {
        if let TokenKind::Ident(name) = &self.peek().kind
            && is_m2_reserved_name(name)
        {
            let word = name.clone();
            return Err(self.reserved_word(what, &word));
        }
        match &self.peek().kind {
            TokenKind::Ident(name) if name == "Option" => {
                let location = self.peek().location;
                self.bump();
                self.expect(
                    &TokenKind::Lt,
                    Expected::plain("`<` after `Option` (an optional type is written `Option<T>`)"),
                )?;
                let inner = self.type_name()?;
                if self.peek().kind == TokenKind::Ge {
                    // `Option<Int>=x` lexes `>=`; ask for a separating space
                    // rather than misreading `>` with an assignment `=`.
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `>` after the `Option` element type, found `>=`",
                        "the closing `>` of a type argument list must not be merged with `=` into `>=`.",
                        "put a space before `=` so `>` closes `Option<...>` and `=` assigns the value.",
                    ));
                }
                self.expect(
                    &TokenKind::Gt,
                    Expected::plain("`>` to close `Option<...>`"),
                )?;
                let inner_static: &'static Type = intern::intern_ast_type(inner);
                Ok(Type::Option(inner_static, location))
            }
            TokenKind::Ident(name) if name == "Result" && self.peek_at(1).kind == TokenKind::Lt => {
                let location = self.peek().location;
                self.bump(); // `Result`
                self.bump(); // `<`
                let ok_ty = self.type_name()?;
                if self.peek().kind != TokenKind::Comma {
                    // Wrong arity `Result<T>`: consume through the matching `>`
                    // so the surrounding declaration still parses and the
                    // checker reports E0201 for `Result`'s fixed arity.
                    self.consume_through_type_gt();
                    return Ok(Type::Record(intern::intern("Result"), location));
                }
                self.bump(); // `,`
                if self.peek().kind == TokenKind::Gt {
                    // Trailing comma `Result<T,>`: consume `>` and let sema
                    // report the arity error at `Result`.
                    self.bump();
                    return Ok(Type::Record(intern::intern("Result"), location));
                }
                let err_ty = self.type_name()?;
                if self.peek().kind == TokenKind::Ge {
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `>` after the `Result` type arguments, found `>=`",
                        "the closing `>` of a type argument list must not be merged with `=` into `>=`.",
                        "put a space before `=` so `>` closes `Result<T, E>` and `=` assigns the value.",
                    ));
                }
                self.expect(
                    &TokenKind::Gt,
                    Expected::plain("`>` to close `Result<T, E>`"),
                )?;
                let ok_static = intern::intern_ast_type(ok_ty);
                let err_static = intern::intern_ast_type(err_ty);
                Ok(Type::Result(ok_static, err_static, location))
            }
            TokenKind::Ident(name) => {
                let name = intern::intern(name);
                let location = self.peek().location;
                self.bump();
                Ok(Type::Record(name, location))
            }
            _ => Err(self.unexpected(what)),
        }
    }

    /// Consumes tokens until one `>` closes a malformed type argument list
    /// (bounded so an unterminated list cannot consume past `;` or `}`).
    fn consume_through_type_gt(&mut self) {
        let mut depth = 0usize;
        while self.peek().kind != TokenKind::Eof {
            match self.peek().kind {
                TokenKind::Lt => {
                    depth += 1;
                    self.bump();
                }
                TokenKind::Gt => {
                    self.bump();
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                }
                TokenKind::Semicolon | TokenKind::RBrace if depth == 0 => return,
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn identifier(&mut self, what: Expected) -> Result<(String, Location), Diagnostic> {
        // `discard` is a reserved word of the M2 edition (RFC 0007 REQ-002)
        // and `record` starts a record declaration there, so neither can
        // name a function, a parameter, a binding or an assignment target;
        // the M1 edition keeps both ordinary names.
        if self.edition == Edition::M2
            && let TokenKind::Ident(name) = &self.peek().kind
            && is_m2_reserved_name(name)
        {
            let word = name.clone();
            return Err(self.reserved_word(what, &word));
        }
        match &self.peek().kind {
            TokenKind::Ident(name) => {
                let name = name.clone();
                let location = self.peek().location;
                self.bump();
                Ok((name, location))
            }
            _ => Err(self.unexpected(what)),
        }
    }

    /// A function name for a completion sample that no declaration already
    /// uses, so the suggested prefix is not a duplicate definition.
    fn fresh_function_name(&self) -> String {
        // Try the short names first, then a numbered suffix; every
        // candidate is checked against the declarations, so the sample never
        // repeats an existing function name or the builtin `print`.
        for candidate in ["f", "g", "h", "i"] {
            if !self.declared.contains_key(candidate) {
                return candidate.to_string();
            }
        }
        for number in 2usize.. {
            let candidate = format!("f{number}");
            if !self.declared.contains_key(&candidate) {
                return candidate;
            }
        }
        unreachable!("an unused function name always exists")
    }

    /// A parameter name for a completion sample that the function does not
    /// already declare, so the suggested prefix is not a duplicate name.
    fn fresh_parameter_sample(&self, params: &[Param]) -> String {
        // Try the short names first, then numbered ones, checking every
        // candidate against the parameters the list already declares.
        for candidate in ["y", "z", "w"] {
            if !params.iter().any(|param| param.name == candidate) {
                return format!("{candidate}: Int");
            }
        }
        for number in 2usize.. {
            let candidate = format!("y{number}");
            if !params.iter().any(|param| param.name == candidate) {
                return format!("{candidate}: Int");
            }
        }
        unreachable!("an unused parameter name always exists")
    }
}

/// The kind of an expression with any enclosing parentheses stripped.
/// Returns whether `name` is a reserved word of the M2 edition among
/// those lexed as `Ident` tokens (`record`, `variant`, `match`, `discard`).
/// The M1 lexer never treats them as keywords.
pub(super) fn is_m2_reserved_name(name: &str) -> bool {
    matches!(name, "record" | "variant" | "match" | "discard")
}

fn value_kind(expr: &Expr) -> &ExprKind {
    let mut inner = expr;
    while let ExprKind::Paren(next) = &inner.kind {
        inner = next;
    }
    &inner.kind
}

/// E0202 for an expression used as a statement that is not a call.
///
/// The help is chosen from the expression's shape (after stripping any
/// parentheses) so every suggested edit parses and checks (REQ-072): a
/// string literal is told to move into `print(...);`, a parenthesised call
/// to drop its parentheses, and any other expression to bind its value or
/// print it, rather than a tail expression that may not match the block's
/// expected type. The reason names the grammar rule; it does not claim the
/// expression has no effect, because a nested call may print or trap.
fn expression_statement(expr: &Expr) -> Diagnostic {
    let reason = "in Reef an expression statement must be a call to a function or to `print`; other expressions are not statements.";
    let help = match inner_kind(expr) {
        ExprKind::Str(_) => {
            "print the string with `print(...);`, or remove the statement.".to_string()
        }
        ExprKind::Call { .. } | ExprKind::Print { .. }
            if matches!(expr.kind, ExprKind::Paren(_)) =>
        {
            "remove the parentheses around the call; a call is a statement on its own.".to_string()
        }
        _ => "bind the value with `let`, print it with `print(...)`, or remove the statement."
            .to_string(),
    };
    Diagnostic::new(
        codes::E0202,
        expr.location,
        "only a call may be used as an expression statement",
        reason,
        help,
    )
}

/// Returns the expression kind left after stripping any outer parentheses.
fn inner_kind(expr: &Expr) -> &ExprKind {
    match &expr.kind {
        ExprKind::Paren(inner) => inner_kind(inner),
        kind => kind,
    }
}

/// Whether an expression (through grouping parentheses) is an `if` whose
/// chain ends without an `else` branch.
pub(in crate::parser) fn missing_else_in_value_if(expr: &Expr) -> bool {
    matches!(
        inner_kind(expr),
        ExprKind::If {
            else_block: None,
            ..
        }
    )
}

/// The diagnostic reported when a construct would add the level past
/// `MAX_NESTING_DEPTH`, located at `location`.
fn too_deep(location: Location) -> Diagnostic {
    Diagnostic::new(
        codes::E0204,
        location,
        "expression or block nests too deeply",
        format!(
            "the compiler parses at most {MAX_NESTING_DEPTH} nested expressions and blocks, which keeps its own stack bounded."
        ),
        "simplify the expression, or split it into intermediate `let` bindings.".to_string(),
    )
}

/// E0204 for a block that would nest past the bound, or for an expression
/// whose open blocks alone already use every level. A run of nested blocks
/// has no expression to split, so its help names fewer nested blocks
/// `open_blocks` is the number of blocks open
/// before the refused one, so `open_blocks - MAX + 1` is the least number
/// of them to remove.
fn too_deep_block(location: Location, open_blocks: u32) -> Diagnostic {
    let opened = open_blocks.saturating_sub(MAX_NESTING_DEPTH) + 1;
    Diagnostic::new(
        codes::E0204,
        location,
        "expression or block nests too deeply",
        format!(
            "the compiler parses at most {MAX_NESTING_DEPTH} nested expressions and blocks, which keeps its own stack bounded."
        ),
        format!(
            "reduce the number of nested blocks by at least {opened}, or move part of the body into a separate function."
        ),
    )
}

/// Returns whether `kind` starts an expression that has levels of its own
/// to give up: a parenthesised group, a `print` call, or a prefix operator.
/// A literal, a `true`/`false`, or a name is a leaf (a name may still begin
/// a call, but the call adds its levels only for its arguments), so its
/// depth is fixed by the levels around it and the help names fewer blocks.
fn starts_shallow_operand(kind: &TokenKind, edition: Edition) -> bool {
    matches!(
        kind,
        TokenKind::LParen | TokenKind::Print | TokenKind::Minus | TokenKind::Bang
    ) || (edition == Edition::M2 && matches!(kind, TokenKind::If | TokenKind::LBrace))
}

/// Returns whether `kind` can begin an expression: the tokens that may
/// start `primary`, plus the prefix operators.
fn starts_expression(kind: &TokenKind, edition: Edition) -> bool {
    matches!(
        kind,
        TokenKind::IntLit(_)
            | TokenKind::True
            | TokenKind::False
            | TokenKind::StrLit(_)
            | TokenKind::Print
            | TokenKind::Ident(_)
            | TokenKind::LParen
            | TokenKind::Minus
            | TokenKind::Bang
    ) || (edition == Edition::M2 && matches!(kind, TokenKind::If | TokenKind::LBrace))
}

/// Returns the binary operator for a token and its precedence level, where a
/// higher number binds tighter.
fn binary_operator(kind: &TokenKind) -> Option<(BinOp, u8)> {
    let (op, precedence) = match kind {
        TokenKind::OrOr => (BinOp::Or, 1),
        TokenKind::AndAnd => (BinOp::And, 2),
        TokenKind::EqEq => (BinOp::Eq, 3),
        TokenKind::NotEq => (BinOp::Ne, 3),
        TokenKind::Lt => (BinOp::Lt, 3),
        TokenKind::Le => (BinOp::Le, 3),
        TokenKind::Gt => (BinOp::Gt, 3),
        TokenKind::Ge => (BinOp::Ge, 3),
        TokenKind::Plus => (BinOp::Add, 4),
        TokenKind::Minus => (BinOp::Sub, 4),
        TokenKind::Star => (BinOp::Mul, 5),
        TokenKind::Slash => (BinOp::Div, 5),
        TokenKind::Percent => (BinOp::Rem, 5),
        _ => return None,
    };
    Some((op, precedence))
}

/// Whether `op` is one of the comparison operators `==`, `!=`, `<`,
/// `<=`, `>` or `>=`: the operators the M2 edition forbids as the direct
/// operand of another comparison (RFC 0007 REQ-004).
fn is_comparison_operator(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
    )
}

impl Parser<'_> {
    /// The M2 diagnostic for a comparison operator that is the direct
    /// operand of another comparison operator without parentheses. The
    /// message is reported at the second operator, and the help names the
    /// parenthesised grouping rather than duplicating an operand.
    fn chained_comparison(&self, location: Location) -> Diagnostic {
        Diagnostic::new(
            codes::E0206,
            location,
            "comparison operators cannot be chained without parentheses",
            "a comparison operator cannot be the direct operand of another comparison operator in the M2 edition; add parentheses to choose which comparison happens first.",
            "group the inner comparison in parentheses, such as `(a < b) == flag`, or write two `&&` comparisons, and do not duplicate an operand that has a call.",
        )
    }

    /// Name of the call whose argument list is being parsed, if any.
    fn current_callee(&self) -> Option<&str> {
        self.calls.last().map(|frame| frame.callee.as_str())
    }

    /// The result type a call to `name` produces: unit for `print`, the
    /// declared return type for a declared callee, unknown otherwise.
    fn call_result_type(&self, name: &str) -> Option<HType> {
        if name == "print" {
            return Some(HType::Unit);
        }
        self.declared
            .get(name)
            .and_then(|sig| self.hint_return_type(sig.returns))
    }

    /// The syntactic type of a written type for end-of-file hints. Record
    /// types are not resolved by the parser's hint view, so they yield
    /// `None`.
    fn hint_type(&self, ty: Type) -> Option<HType> {
        match ty {
            Type::Int => Some(HType::Int),
            Type::Bool => Some(HType::Bool),
            Type::Record(_, _) | Type::Option(_, _) | Type::Result(..) => None,
        }
    }

    /// The syntactic type a declared return type denotes, with no declared
    /// type meaning `()`. An unresolved record type yields `None`.
    fn hint_return_type(&self, returns: Option<Type>) -> Option<HType> {
        match returns {
            Some(ty) => self.hint_type(ty),
            None => Some(HType::Unit),
        }
    }

    /// A sample value of `ty` for a completion sentence: `0`, `false`, or a
    /// constructor for a declared record such as `Point(x: 0, y: 0)`. An
    /// unknown or recursive record name falls back to the name itself.
    pub(super) fn type_sample(&self, ty: Type) -> &'static str {
        match ty {
            Type::Int => "0",
            Type::Bool => "false",
            Type::Option(_, _) => "Option::None",
            Type::Result(..) => "Result::Err(0)",
            Type::Record(name, _) => {
                if let Some(sig) = self.variants.get(name)
                    && let Some((first_case, payload)) = sig.cases.first()
                {
                    return match payload {
                        Some(payload_ty) => intern::intern(&format!(
                            "{name}::{first_case}({})",
                            self.type_sample(*payload_ty)
                        )),
                        None => intern::intern(&format!("{name}::{first_case}")),
                    };
                }
                let mut visiting = Vec::new();
                let mut budget = 64usize;
                match self.record_sample(name, &mut visiting, &mut budget) {
                    Some(sample) => intern::intern(&sample),
                    None => name,
                }
            }
        }
    }

    /// Builds the constructor sample of the declared record `name`, or
    /// `None` when the name is unknown, recursive or past the sample budget.
    fn record_sample(
        &self,
        name: &'static str,
        visiting: &mut Vec<&'static str>,
        budget: &mut usize,
    ) -> Option<String> {
        if visiting.contains(&name) || *budget == 0 {
            return None;
        }
        let sig = self.records.get(name)?;
        *budget -= 1;
        visiting.push(name);
        let mut parts = Vec::with_capacity(sig.fields.len());
        for (field, ty) in &sig.fields {
            let value = match ty {
                Type::Int => "0".to_string(),
                Type::Bool => "false".to_string(),
                Type::Option(..) => "Option::None".to_string(),
                Type::Result(..) => "Result::Err(0)".to_string(),
                Type::Record(field_record, _) if self.variants.contains_key(*field_record) => {
                    self.type_sample(*ty).to_string()
                }
                Type::Record(field_record, _) => {
                    match self.record_sample(field_record, visiting, budget) {
                        Some(value) => value,
                        None => {
                            visiting.pop();
                            return None;
                        }
                    }
                }
            };
            parts.push(format!("{field}: {value}"));
        }
        visiting.pop();
        Some(format!("{name}({})", parts.join(", ")))
    }
}

#[cfg(test)]
mod tests;
