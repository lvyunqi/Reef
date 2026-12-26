//! Recursive-descent parser: tokens to the abstract syntax tree.
//!
//! The grammar is specified in `docs/spec/grammar.md`. Parsing stops at the
//! first syntax error and reports it as a [`Diagnostic`]. The parser does not
//! resolve names or types; it only checks the shape of the program.

use crate::ast::{BinOp, Block, Expr, ExprKind, Function, Param, Program, Stmt, Type, UnOp};
use crate::diag::{Diagnostic, Location, codes};
use crate::lexer::{Token, TokenKind, describe};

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
    let mut parser = Parser {
        tokens,
        position: 0,
        open_closers: Vec::new(),
        depth: 0,
        block_depth: 0,
        function_is_main: false,
        function_returns_value: false,
        function_return_type: None,
        current_call: None,
        function_block_depth: 0,
        function_main_has_parameters: false,
        function_main_has_return_type: false,
        declared: scan_function_signatures(tokens),
        enclosing_results: Vec::new(),
        call_stack: Vec::new(),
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
/// owed (recheck9 item 2, recheck10, recheck11 A4), and the markers record
/// the enclosing construct so a value-returning function's completion still
/// writes a tail value before its own closing brace (recheck25 P2-07).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Closer {
    /// A block's closing `}`.
    Brace,
    /// A parenthesised group's or argument list's closing `)`.
    Paren,
    /// A `let` or assignment statement's closing `;`.
    Semicolon,
    /// An expression that started as a call or `print`, so it is a statement
    /// candidate while it stays a bare call; a binary operator turns it into
    /// a tail value at block level (recheck26 P2-05).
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
    /// The text a `what` message must contain to name this closer itself.
    fn text(self) -> Option<&'static str> {
        match self {
            Closer::Brace => Some("`}`"),
            Closer::Paren => Some("`)`"),
            Closer::Semicolon | Closer::Stmt => Some("`;`"),
            Closer::Block | Closer::Body | Closer::ReturnValue | Closer::TailExpr => None,
        }
    }
}

/// The type a syntactic form will have when it checks, read without asking
/// the type checker: enough to pick the right completion wording
/// (recheck27 P2-06, P2-08).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StaticType {
    Int,
    Bool,
    Unit,
}

impl StaticType {
    fn from_declared(returns: Option<Type>) -> Self {
        match returns {
            Some(Type::Int) => StaticType::Int,
            Some(Type::Bool) => StaticType::Bool,
            None => StaticType::Unit,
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

/// Reads the top-level `fn` declarations of `tokens` into their signatures.
///
/// Only the shape the grammar accepts at top level is read: `fn NAME (
/// [param {, param}] ) [-> type] block`. A declaration that does not fit is
/// skipped rather than trusted, so a malformed prefix can never supply a
/// wrong arity to a completion (recheck27 P2-09).
fn scan_function_signatures(tokens: &[Token]) -> std::collections::HashMap<String, FunctionSig> {
    let mut map = std::collections::HashMap::new();
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i].kind != TokenKind::Fn {
            i += 1;
            continue;
        }
        let name = match &tokens.get(i + 1).map(|token| &token.kind) {
            Some(TokenKind::Ident(name)) => Some(name.clone()),
            Some(TokenKind::Print) => Some("print".to_string()),
            _ => None,
        };
        let mut j = i + 2;
        let mut params = Vec::new();
        let mut ok = name.is_some() && tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::LParen);
        if ok {
            j += 1;
            if tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::RParen) {
                j += 1;
            } else {
                loop {
                    if !matches!(tokens.get(j).map(|t| &t.kind), Some(TokenKind::Ident(_)))
                        || tokens.get(j + 1).map(|t| &t.kind) != Some(&TokenKind::Colon)
                    {
                        ok = false;
                        break;
                    }
                    let ty = match tokens.get(j + 2).map(|t| &t.kind) {
                        Some(TokenKind::IntType) => Some(Type::Int),
                        Some(TokenKind::BoolType) => Some(Type::Bool),
                        _ => None,
                    };
                    match ty {
                        Some(ty) => params.push(ty),
                        None => {
                            ok = false;
                            break;
                        }
                    }
                    j += 3;
                    match tokens.get(j).map(|t| &t.kind) {
                        Some(TokenKind::Comma) => j += 1,
                        Some(TokenKind::RParen) => {
                            j += 1;
                            break;
                        }
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
            }
        }
        let mut returns = None;
        if ok && tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::Arrow) {
            returns = match tokens.get(j + 1).map(|t| &t.kind) {
                Some(TokenKind::IntType) => Some(Some(Type::Int)),
                Some(TokenKind::BoolType) => Some(Some(Type::Bool)),
                _ => None,
            };
            if returns.is_none() {
                ok = false;
            } else {
                j += 2;
            }
        }
        if ok && tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::LBrace) {
            if let Some(name) = name {
                map.insert(
                    name,
                    FunctionSig {
                        params,
                        returns: returns.flatten(),
                    },
                );
            }
            // Skip the body so a `fn` inside it is never read as top level.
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
            i = j;
            continue;
        }
        i += 1;
    }
    map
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

struct Parser<'a> {
    tokens: &'a [Token],
    position: usize,
    /// The closing tokens still owed at the current point, innermost last,
    /// together with markers for the enclosing constructs. Used to make the
    /// end-of-file help name what still has to be closed and to put a
    /// required tail value before the function's last brace (recheck25
    /// P2-07).
    open_closers: Vec<Closer>,
    /// Current nesting depth of expressions and blocks.
    depth: u32,
    /// How many of the open levels are blocks. Used to choose the E0204
    /// help when the block depth alone has exhausted the bound and the next
    /// level is a leaf that cannot be simplified (recheck7 A6).
    block_depth: u32,
    /// The signature of the function whose body is being parsed, so an
    /// end-of-file help knows whether a completion it suggests would pass
    /// the checker (recheck22 P2-04): a `main` that already declared
    /// parameters or a return type cannot be fixed by appending a body, and
    /// a bare `return;` in a value-returning function leaves E1107.
    function_is_main: bool,
    function_returns_value: bool,
    /// Name of the call whose argument list is being parsed, for the EOF
    /// hint that an argument may be removed when the callee takes none
    /// (recheck26 P2-06).
    current_call: Option<String>,
    /// Whether the enclosing function's declared return type is `Int` or
    /// `Bool`, so a value-tail completion in a value-returning function can
    /// name that type instead of a generic tail (recheck23 P2-06).
    function_return_type: Option<Type>,
    /// How many blocks are open inside the current function body: 1 is the
    /// body itself, 2 or more is a nested block whose tail is discarded by
    /// the enclosing statement, so a value there cannot become the
    /// function's tail (recheck23 P2-06).
    function_block_depth: u32,
    /// Whether the current function body belongs to `main` and `main` was
    /// declared with parameters, so an EOF inside its body still has to name
    /// the removal (recheck23 P2-06).
    function_main_has_parameters: bool,
    /// Whether the current function body belongs to `main` and `main`
    /// declared a return type, so an EOF inside its body names the removal
    /// too (recheck24 P2-07).
    function_main_has_return_type: bool,
    /// Every function signature in the file, pre-scanned from the top-level
    /// `fn` declarations before parsing, so an end-of-file call completion
    /// can name the declared arity and parameter types even when the callee
    /// is declared later (recheck27 P2-09).
    declared: std::collections::HashMap<String, FunctionSig>,
    /// Result types of the enclosing operators whose right operand or
    /// operand is being parsed, outermost first, so a group cut off at end
    /// of file knows what the whole expression produces instead of guessing
    /// from the inner literal (recheck27 P2-06).
    enclosing_results: Vec<StaticType>,
    /// Callees of the argument lists currently being parsed, innermost
    /// last, so an inner `print` argument list can tell it sits inside
    /// another call (recheck27 P2-09).
    call_stack: Vec<String>,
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

    /// The help for a missing piece of syntax at the end of the file.
    ///
    /// At the end of the file there is no token to remove, so the help asks
    /// for the missing text and names the open blocks or parentheses that
    /// still need their closing tokens (recheck9 item 2). The innermost
    /// closer that `what` itself names is not repeated in the owed list, but
    /// every other open closer is listed, including several of the same kind
    /// (recheck11 A4): `print((1` owes two `)` and a `}`, and only the
    /// group's `)` is the one `what` asks for.
    ///
    /// The completion is centralized over the outstanding token stack, the
    /// illegal `main` signature flags and the enclosing function's return
    /// type (recheck25 P2-07): inside a value-returning function a
    /// completion that ends a statement still writes a tail value before
    /// the function body's own `}`, a pending block after a condition is
    /// written as `{ }`, and a started `main` parameter list or return type
    /// names the removal.
    fn eof_help(&self, what: &str, ordinary_suffix: &str, extra_owed: &[Closer]) -> String {
        self.eof_help_for(&self.open_closers, what, ordinary_suffix, extra_owed)
    }

    /// `eof_help` over an explicit slice of open closers, so a completion that
    /// replaces a whole construct (a condition, a group chain) can exclude the
    /// closers that construct itself opened (recheck27 P2-06, P2-08).
    fn eof_help_for(
        &self,
        open: &[Closer],
        what: &str,
        ordinary_suffix: &str,
        extra_owed: &[Closer],
    ) -> String {
        // A message that names a closer itself (`what` contains it, such as
        // "`}` to close the block") accounts for exactly the innermost open
        // closer of that kind; every other open closer is still owed. A
        // message that offers two alternatives ("`;` after the statement or
        // `}` to close the block") does not say which one the reader picks,
        // so the closer it names stays in the owed list (recheck12 A6).
        let mut named: Option<usize> = None;
        if !what.contains(" or ") {
            for (index, closer) in open.iter().enumerate().rev() {
                if let Some(text) = closer.text() {
                    if what.contains(text) {
                        named = Some(index);
                        break;
                    }
                }
            }
        }
        let illegal_main = self.function_main_has_parameters || self.function_main_has_return_type;
        let has_return = open.contains(&Closer::ReturnValue);
        // A block-level tail expression at the function body's own level
        // supplies the function's value; one in a nested block is discarded
        // with that block, and a `return` inside a conditional branch does
        // not end every path (recheck26 P2-05, P2-06).
        let top_level = self.function_block_depth <= 1;
        let has_tail_expr = top_level && open.contains(&Closer::TailExpr);
        let has_return = has_return && top_level;
        let mut owed: Vec<Closer> = extra_owed.to_vec();
        owed.extend(
            open.iter()
                .enumerate()
                .filter(|(index, _)| Some(*index) != named)
                .map(|(_, closer)| *closer)
                .rev(),
        );
        // Inside a value-returning function body the last owed brace is the
        // function body's own `}`: a completion that ends a statement still
        // needs a tail value before it, so that brace is supplied by the
        // tail clause instead. A `return` expression and a block-level tail
        // expression already supply the function's value and keep the plain
        // closer (recheck25 P2-07).
        let mut tail = false;
        if self.function_returns_value
            && self.function_block_depth >= 1
            && !illegal_main
            && !has_return
            && !has_tail_expr
            && owed.last() == Some(&Closer::Brace)
            && open.first() == Some(&Closer::Brace)
        {
            owed.pop();
            tail = true;
        }
        let mut parts: Vec<String> = Vec::new();
        let mut closers: Vec<&'static str> = Vec::new();
        for entry in owed {
            match entry {
                Closer::Brace => closers.push("`}`"),
                Closer::Paren => closers.push("`)`"),
                Closer::Semicolon | Closer::Stmt => closers.push("`;`"),
                Closer::Block => {
                    if !closers.is_empty() {
                        parts.push(format!(
                            "close the remaining open blocks or parentheses with {}",
                            join_closers(&closers)
                        ));
                        closers.clear();
                    }
                    parts.push("write `{ }` for the block after the condition".to_string());
                }
                Closer::Body => {
                    if !closers.is_empty() {
                        parts.push(format!(
                            "close the remaining open blocks or parentheses with {}",
                            join_closers(&closers)
                        ));
                        closers.clear();
                    }
                    parts.push("write `{ }` for the body".to_string());
                }
                Closer::ReturnValue | Closer::TailExpr => {}
            }
        }
        if !closers.is_empty() {
            parts.push(format!(
                "close the remaining open blocks or parentheses with {}",
                join_closers(&closers)
            ));
        }
        if tail {
            let (declared, sample) = self.declared_tail_names();
            parts.push(format!(
                "write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`"
            ));
        }
        if illegal_main {
            parts.push(format!(
                "{} and write `fn main() {{ }}`; `main` takes no parameters and declares no return type",
                self.main_signature_removal()
            ));
        }
        let mut help = format!("{ordinary_suffix} at the end of the file");
        for (index, part) in parts.iter().enumerate() {
            if index == 0 && part.starts_with("close the remaining") {
                help.push_str(", and ");
            } else {
                help.push_str(", then ");
            }
            help.push_str(part);
        }
        help.push('.');
        help
    }

    /// The declared return type's name and a sample value of that type, for
    /// a completion that has to write a tail value (recheck25 P2-07).
    fn declared_tail_names(&self) -> (&'static str, &'static str) {
        let declared = self
            .function_return_type
            .map(|ty| match ty {
                Type::Int => "Int",
                Type::Bool => "Bool",
            })
            .unwrap_or("declared");
        let sample = match self.function_return_type {
            Some(Type::Bool) => "true",
            _ => "0",
        };
        (declared, sample)
    }

    /// Whether a block-level value tail is already the current expression
    /// (an unfinished group inside a tail expression, recheck26 P2-05).
    fn in_top_level_tail(&self) -> bool {
        self.function_block_depth <= 1 && self.open_closers.contains(&Closer::TailExpr)
    }

    /// The index of the `Closer::Block` marker of the condition currently
    /// being parsed, if the parser is inside one (recheck27 P2-08).
    fn condition_base(&self) -> Option<usize> {
        self.open_closers
            .iter()
            .rposition(|closer| *closer == Closer::Block)
    }

    /// The help for a condition cut off at end of file while a group inside
    /// it is still open: replace the whole condition with a `Bool` comparison
    /// and write the block, counting only the closers outside the condition.
    fn eof_condition_in_group_help(&self, block: usize) -> String {
        self.eof_help_for(
            &self.open_closers[..block],
            "`{` to start a block",
            "replace the condition with a `Bool` comparison such as `0 < 1`",
            &[Closer::Block],
        )
    }

    /// The phrase that closes the parenthesised groups still open at end of
    /// file, counting every open `(` including the one being reported.
    fn close_parens_phrase(&self) -> String {
        let parens = self
            .open_closers
            .iter()
            .filter(|closer| **closer == Closer::Paren)
            .count()
            .max(1);
        if parens <= 1 {
            "write `)` to close the parenthesised expression".to_string()
        } else {
            format!(
                "write `{}` to close the {parens} parenthesised expressions",
                ")".repeat(parens)
            )
        }
    }

    /// The type a syntactic form will have when it checks, read from the
    /// syntax and the pre-scanned declarations without reporting anything.
    fn static_type(&self, expr: &Expr) -> Option<StaticType> {
        match &expr.kind {
            ExprKind::Int(_) => Some(StaticType::Int),
            ExprKind::Bool(_) => Some(StaticType::Bool),
            ExprKind::Str(_) => None,
            ExprKind::Var { name, .. } => self
                .declared
                .get(name)
                .map(|sig| StaticType::from_declared(sig.returns)),
            ExprKind::Call { name, .. } => self
                .declared
                .get(name)
                .map(|sig| StaticType::from_declared(sig.returns)),
            ExprKind::Print { .. } => Some(StaticType::Unit),
            ExprKind::Paren(inner) => self.static_type(inner),
            ExprKind::Unary { op, .. } => Some(match op {
                UnOp::Neg => StaticType::Int,
                UnOp::Not => StaticType::Bool,
            }),
            ExprKind::Binary { op, .. } => Some(binary_result_type(*op)),
        }
    }

    /// The phrase that names an illegal `main` signature removal.
    fn illegal_main_phrase(&self) -> String {
        format!(
            "{} and write `fn main() {{ }}`",
            self.main_signature_removal()
        )
    }

    /// Help for an unfinished parenthesised expression at end of file when it
    /// is the block's own value (recheck26 P2-05, recheck27 P2-06).
    fn eof_grouped_value_help(&self, inner: &Expr) -> String {
        let (declared, sample) = self.declared_tail_names();
        let close = self.close_parens_phrase();
        let inner_type = self.static_type(inner);
        let inner_is_str = matches!(inner_kind(inner), ExprKind::Str(_));
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return format!(
                "replace the unfinished parenthesised expression with `print(...);`, {}, and close the block with `}}`; `main` takes no parameters and declares no return type.",
                self.illegal_main_phrase()
            );
        }
        // An enclosing operator decides the whole expression's type; closing
        // the group is the right completion there, not rewriting the literal
        // inside it (recheck27 P2-06).
        if let Some(overall) = self.enclosing_results.first().copied() {
            if self.function_is_main || !self.function_returns_value {
                let tail = if self.function_is_main {
                    "`main` has no return type"
                } else {
                    "this function returns no value"
                };
                return format!(
                    "{close}, print the expression with `print(...);` in a statement, and close the block with `}}`; {tail}."
                );
            }
            let matches = match (overall, self.function_return_type) {
                (StaticType::Int, Some(Type::Int)) => Some(true),
                (StaticType::Bool, Some(Type::Bool)) => Some(true),
                (StaticType::Int, Some(Type::Bool)) | (StaticType::Bool, Some(Type::Int)) => {
                    Some(false)
                }
                _ => None,
            };
            return match matches {
                Some(true) => format!(
                    "{close} and close the block with `}}` to use the value as the function's tail."
                ),
                Some(false) => format!(
                    "{close} and replace the expression with a value of type `{declared}` (such as `{sample}`), then close the block with `}}`."
                ),
                None => format!(
                    "{close} and close the block with `}}` only if the expression has type `{declared}`, or replace it with an expression of type `{declared}` (such as `{sample}`) and close the block with `}}`."
                ),
            };
        }
        if self.function_is_main || !self.function_returns_value {
            let tail = if self.function_is_main {
                "`main` has no return type"
            } else {
                "this function returns no value"
            };
            if matches!(inner_type, Some(StaticType::Unit)) {
                return format!("{close} and close the block with `}}`; {tail}.");
            }
            if inner_is_str {
                return format!(
                    "replace the unfinished parenthesised expression with `print(\"...\");` and close the block with `}}`; {tail}."
                );
            }
            return format!(
                "replace the unfinished parenthesised expression with `print(...);` and close the block with `}}`; {tail}."
            );
        }
        if inner_is_str {
            return format!(
                "replace the unfinished parenthesised expression with `print(\"...\");`, then write a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`."
            );
        }
        if matches!(inner_type, Some(StaticType::Unit)) {
            return format!(
                "replace the unfinished parenthesised expression with `print(...);`, then write a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`."
            );
        }
        let matches = match (inner_type, self.function_return_type) {
            (Some(StaticType::Int), Some(Type::Int)) => Some(true),
            (Some(StaticType::Bool), Some(Type::Bool)) => Some(true),
            (Some(StaticType::Int), Some(Type::Bool))
            | (Some(StaticType::Bool), Some(Type::Int)) => Some(false),
            _ => None,
        };
        match matches {
            Some(true) => format!(
                "{close} and close the block with `}}` to use the value as the function's tail."
            ),
            Some(false) => format!(
                "replace the value inside the parentheses with an expression of type `{declared}` (such as `{sample}`), {close}, and close the block with `}}`."
            ),
            None => format!("{close} and close the block with `}}`."),
        }
    }

    /// Help for an unfinished parenthesised expression at end of file inside a
    /// nested block (recheck26 P2-05, recheck27 P2-06).
    fn eof_grouped_nested_help(&self, inner: &Expr) -> String {
        let (declared, sample) = self.declared_tail_names();
        let close = self.close_parens_phrase();
        let inner_blocks = self.function_block_depth.saturating_sub(1) as usize;
        let inner_text = if inner_blocks <= 1 {
            "close the inner block with `}`".to_string()
        } else {
            format!(
                "close {inner_blocks} inner blocks with {}",
                close_braces(inner_blocks)
            )
        };
        let inner_is_str = matches!(inner_kind(inner), ExprKind::Str(_));
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return format!(
                "{close}, {inner_text}, {}, and close the function body with `}}`; `main` takes no parameters and declares no return type.",
                self.illegal_main_phrase()
            );
        }
        if self.function_returns_value {
            if inner_is_str {
                return format!(
                    "replace the unfinished parenthesised expression with `print(\"...\");`, then {inner_text}, then give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                );
            }
            return format!(
                "{close}, then {inner_text}, then give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
            );
        }
        if inner_is_str {
            return format!(
                "replace the unfinished parenthesised expression with `print(\"...\");`, then close the inner block{} and the function body with {}; the nested block discards its value.",
                if inner_blocks > 1 { "s" } else { "" },
                close_braces(inner_blocks + 1)
            );
        }
        format!(
            "{close}, then close the inner block{} and the function body with {}; the nested block discards its value.",
            if inner_blocks > 1 { "s" } else { "" },
            close_braces(inner_blocks + 1)
        )
    }

    /// Chooses the end-of-file help for an unfinished group by the position
    /// it sits in (recheck27 P2-06, P2-08).
    fn eof_group_end_help(&self, inner: &Expr) -> String {
        if let Some(block) = self.condition_base() {
            if matches!(self.static_type(inner), Some(StaticType::Int)) {
                return self.eof_condition_in_group_help(block);
            }
            return String::new();
        }
        if self.in_top_level_tail() {
            self.eof_grouped_value_help(inner)
        } else if self.function_block_depth > 1 && self.open_closers.contains(&Closer::TailExpr) {
            self.eof_grouped_nested_help(inner)
        } else {
            String::new()
        }
    }

    /// The removal edit for an illegal `main` signature at end of file.
    fn main_signature_removal(&self) -> &'static str {
        if self.function_main_has_parameters && self.function_main_has_return_type {
            "remove the parameter list and the `->` return type"
        } else if self.function_main_has_parameters {
            "remove the parameter list"
        } else {
            "remove the `->` return type"
        }
    }

    /// Help for `return` with its value followed by end of file: the value's
    /// type must fit the declared return type, and a unit or `main` return
    /// cannot carry a value at all (recheck26 P2-06, recheck27 P2-07).
    fn after_return_value_eof(&self, value: &Expr) -> String {
        let declared = self
            .function_return_type
            .map(|ty| ty.name())
            .unwrap_or("declared");
        let sample = match self.function_return_type {
            Some(Type::Bool) => "true",
            _ => "0",
        };
        // The closers inside the function body, excluding the body's own
        // `}` (the first brace in the stack) and the ReturnValue marker.
        let mut inner: Vec<&'static str> = Vec::new();
        for closer in self.open_closers.iter().skip(1).rev() {
            match closer {
                Closer::Brace => inner.push("`}`"),
                Closer::Paren => inner.push("`)`"),
                Closer::Semicolon | Closer::Stmt => inner.push("`;`"),
                Closer::Block | Closer::Body | Closer::ReturnValue | Closer::TailExpr => {}
            }
        }
        let nested = self.function_block_depth > 1;
        let inner_closers = if inner.is_empty() {
            "the inner open blocks".to_string()
        } else {
            join_closers(&inner)
        };
        let inner_noun = if inner.len() <= 1 { "block" } else { "blocks" };
        let inner_clause = if nested {
            format!("close the inner open {inner_noun} with {inner_closers}, then ")
        } else {
            String::new()
        };
        let illegal = self.function_main_has_parameters || self.function_main_has_return_type;
        if illegal {
            return format!(
                "remove the value and write `return;`, {}, and close the remaining open blocks with {}; `main` takes no parameters and declares no return type.",
                self.illegal_main_phrase(),
                self.eof_help_closers()
            );
        }
        if self.function_is_main || !self.function_returns_value {
            // A unit or `main` return cannot carry a value at all: retaining
            // it would fail with E1101 for a literal or E1111 for `print`,
            // so only the removal is valid (recheck27 P2-07).
            return format!(
                "remove the value and write `return;`, and close the remaining open blocks with {closers}.",
                closers = self.eof_help_closers(),
            );
        }
        let fits = match (self.static_type(value), self.function_return_type) {
            (Some(StaticType::Int), Some(Type::Int)) => true,
            (Some(StaticType::Bool), Some(Type::Bool)) => true,
            (Some(StaticType::Int) | Some(StaticType::Bool) | Some(StaticType::Unit), _) => false,
            _ => true,
        };
        if !fits {
            if nested {
                return format!(
                    "replace the returned value with a value of type `{declared}` (such as `{sample}`), write `;` after `return`, {inner_clause}give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                );
            }
            return format!(
                "replace the returned value with a value of type `{declared}` (such as `{sample}`), write `;` after `return`, and close the remaining open blocks with {closers}.",
                closers = self.eof_help_closers()
            );
        }
        if nested {
            // A `return` inside a conditional or loop branch does not end
            // every path: the function still owes a tail value before its
            // own closing brace (recheck26 P2-06, recheck27 P2-07).
            return format!(
                "write `;` at the end of the file after `return`, {inner_clause}give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
            );
        }
        format!(
            "write `;` at the end of the file after `return`, and close the remaining open blocks with {closers}.",
            closers = self.eof_help_closers()
        )
    }

    /// The closing tokens still owed in a plain list, for a bespoke help.
    fn eof_help_closers(&self) -> String {
        let mut closers: Vec<&'static str> = Vec::new();
        for closer in self.open_closers.iter().rev() {
            match closer {
                Closer::Brace => closers.push("`}`"),
                Closer::Paren => closers.push("`)`"),
                Closer::Semicolon | Closer::Stmt => closers.push("`;`"),
                Closer::Block | Closer::Body | Closer::ReturnValue | Closer::TailExpr => {}
            }
        }
        if closers.is_empty() {
            "the remaining open blocks".to_string()
        } else {
            join_closers(&closers)
        }
    }

    /// At end of file after a condition whose type is `Int`, name the
    /// `Bool` condition and the owed block, with the tail and illegal `main`
    /// completion the shared helper adds (recheck26 P2-06, recheck27 P2-08).
    fn eof_condition_help(&self, cond: &Expr) -> Option<Diagnostic> {
        if !matches!(self.static_type(cond), Some(StaticType::Int)) {
            return None;
        }
        let help = self.eof_help(
            "`{` to start a block",
            "replace the condition with a `Bool` comparison such as `0 < 1`",
            &[Closer::Block],
        );
        Some(Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `{` to start a block, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        ))
    }

    /// The help for a value tail at end of file in a function body.
    ///
    /// The edit is complete: the required value goes before the function's
    /// last closing brace, and every closer is counted per alternative. The
    /// expression is inspected through parentheses so a grouped `print` or
    /// call is classified like the ungrouped form, and a grouped expression
    /// that is terminated as a statement says to remove the parentheses
    /// first (recheck25 P2-06, P2-07).
    fn eof_value_tail_help(&self, expr: &Expr) -> String {
        let (declared, sample) = self.declared_tail_names();
        // A `main` that declared parameters or a return type cannot be
        // completed into a legal program at all: name the removal
        // (recheck24 P2-07, recheck25 P2-07).
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return "remove the illegal parts of the `main` signature at the end of the file and write `fn main() { }`; `main` takes no parameters and declares no return type."
                .to_string();
        }
        // Strip any parentheses to classify the expression itself, and
        // remember whether a group stands between it and the block tail.
        let mut inner = expr;
        let mut grouped = false;
        while let ExprKind::Paren(next) = &inner.kind {
            grouped = true;
            inner = next;
        }
        let is_print = matches!(inner.kind, ExprKind::Print { .. });
        let is_call = matches!(inner.kind, ExprKind::Call { .. });
        // A block nested inside the function body discards its own tail, so
        // the value here cannot become the function's tail; every inner
        // closer, the tail value and the function body's `}` are named
        // explicitly (recheck25 P2-07).
        if self.function_block_depth > 1 {
            let inner_blocks = self.function_block_depth as usize - 1;
            if self.function_returns_value {
                let inner_text = if inner_blocks == 1 {
                    "close the inner block with `}`, then ".to_string()
                } else {
                    format!(
                        "close {inner_blocks} inner blocks with {}, then ",
                        close_braces(inner_blocks)
                    )
                };
                if matches!(inner.kind, ExprKind::Str(_)) {
                    return format!(
                        "print the text with `print(\"...\");` inside the nested block, then {inner_text}give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                    );
                }
                return format!(
                    "{inner_text}give the function a tail value of type `{declared}` (such as `{sample}`), then close the function body with `}}`."
                );
            }
            if matches!(inner.kind, ExprKind::Str(_)) {
                return format!(
                    "print the text with `print(\"...\");` inside the nested block, then close the inner block{} and the function body with {}.",
                    if inner_blocks > 1 { "s" } else { "" },
                    close_braces(inner_blocks + 1)
                );
            }
            return format!(
                "close the inner block{} and the function body with {}; the nested block discards its value.",
                if inner_blocks > 1 { "s" } else { "" },
                close_braces(inner_blocks + 1)
            );
        }
        if self.function_is_main {
            // A grouped `print` or call is a valid unit tail, but terminating
            // it as a statement means removing the parentheses first: a
            // parenthesised call is not a statement (recheck25 P2-06).
            if grouped {
                if is_print {
                    return "remove the parentheses around the `print(...)`, write `;` after the `print(...)` and close the block with `}`; `main` has no return type."
                        .to_string();
                }
                if is_call {
                    return "remove the parentheses around the call, write `;` after the call and close the block with `}`; `main` has no return type."
                        .to_string();
                }
                return "remove the parentheses, write `print(...);` for the value and close the block with `}`; `main` has no return type."
                    .to_string();
            }
            if is_print {
                return "write `;` after the `print(...)` and close the block with `}`; `main` has no return type."
                    .to_string();
            }
            if is_call {
                return "write `;` after the call and close the block with `}`; `main` has no return type."
                    .to_string();
            }
            return "write `print(...);` for the value and close the block with `}`; `main` has no return type."
                .to_string();
        }
        if self.function_returns_value {
            // The value is the function's tail when its type matches; a
            // mismatched literal needs a replacement of that type, and a call
            // needs either its value as the tail or a statement plus a tail
            // value (recheck24 P2-07, recheck25 P2-06).
            if is_call {
                if grouped {
                    return format!(
                        "write `}}` to use the call's value as the function's tail only if it has type `{declared}`, or remove the parentheses around the call, write `;` after the call and add a tail value of type `{declared}` (such as `{sample}`) before the closing `}}`."
                    );
                }
                return format!(
                    "write `}}` to use the call's value as the function's tail only if it has type `{declared}`, or write `;` after the call and add a tail value of type `{declared}` (such as `{sample}`) before the closing `}}`."
                );
            }
            if is_print {
                if grouped {
                    return format!(
                        "remove the parentheses around the `print(...)`, write `;` after the `print(...)`, then add a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`."
                    );
                }
                return format!(
                    "write `;` after the `print(...)`, then add a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`."
                );
            }
            let literal_matches = match (&inner.kind, self.function_return_type) {
                (ExprKind::Int(_), Some(Type::Int)) => Some(true),
                (ExprKind::Bool(_), Some(Type::Bool)) => Some(true),
                (ExprKind::Int(_), Some(Type::Bool)) | (ExprKind::Bool(_), Some(Type::Int)) => {
                    Some(false)
                }
                _ => None,
            };
            if literal_matches == Some(true) {
                return "write `}` to use the value as the function's tail.".to_string();
            }
            if literal_matches == Some(false) {
                return format!(
                    "replace the value with an expression of type `{declared}` (such as `{sample}`) and close the block with `}}`."
                );
            }
            return format!(
                "use the value as the function's tail only if it has type `{declared}`, or replace it with an expression of type `{declared}` (such as `{sample}`) and close the block with `}}`."
            );
        }
        // A unit function tail with a value: discard the value and close the
        // block, or write `;` after a call.
        if grouped {
            if is_call {
                return "remove the parentheses around the call, write `;` after the call and close the block with `}`; this function returns no value."
                    .to_string();
            }
            if is_print {
                return "remove the parentheses around the `print(...)`, write `;` after the `print(...)` and close the block with `}`; this function returns no value."
                    .to_string();
            }
            return "remove the parentheses, replace the value with `print(...);`, and close the block with `}`; this function returns no value."
                .to_string();
        }
        if is_call {
            "write `;` after the call and close the block with `}`; this function returns no value."
                .to_string()
        } else if is_print {
            "write `;` after the `print(...)` and close the block with `}`; this function returns no value."
                .to_string()
        } else {
            "replace the value with `print(...);` and close the block with `}`; this function returns no value."
                .to_string()
        }
    }

    /// Reports `expected <what>` at the current token.
    ///
    /// At the end of the file there is no unexpected token to remove, so the
    /// help asks for the missing text (and any still-open closers) — except
    /// for a prefix that cannot be completed into a legal program by
    /// appending text, such as a started `main` parameter list, where it
    /// names the removal instead (recheck21 P3-05). A real token gets the
    /// ordinary write-or-remove help (review-9a99154 3, recheck9 item 2).
    fn unexpected(&self, what: &str) -> Diagnostic {
        self.unexpected_with(what, &[])
    }

    /// `unexpected` with closers that the missing text itself would open.
    fn unexpected_with(&self, what: &str, extra_owed: &[Closer]) -> Diagnostic {
        let token = self.peek();
        let help = if token.kind == TokenKind::Eof {
            self.eof_help(what, &format!("write {what}"), extra_owed)
        } else {
            format!("write {what} at this position, or remove the unexpected token.")
        };
        Diagnostic::new(
            codes::E0201,
            token.location,
            format!("expected {what}, found {}", describe(&token.kind)),
            "the grammar of Reef does not allow this token here.",
            help,
        )
    }

    /// Consumes a token of `kind`, or reports `expected <what>` at the current
    /// token.
    fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<Location, Diagnostic> {
        if &self.peek().kind == kind {
            let location = self.peek().location;
            self.bump();
            Ok(location)
        } else {
            Err(self.unexpected(what))
        }
    }

    fn program(&mut self) -> Result<Program, Diagnostic> {
        let mut functions = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            if self.peek().kind != TokenKind::Fn {
                return Err(self.unexpected("a function definition starting with `fn`"));
            }
            functions.push(self.function()?);
        }
        Ok(Program { functions })
    }

    fn function(&mut self) -> Result<Function, Diagnostic> {
        self.expect(&TokenKind::Fn, "`fn`")?;
        // `print` is a keyword, but declaring `fn print` is a semantic error
        // (E1003 at the name), not a syntax error, so accept it here.
        if self.peek().kind == TokenKind::Eof {
            let sample = self.fresh_function_name();
            return Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected a function name, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "write a function name such as `{sample}`, then `() {{ }}` for its parameter list and body at the end of the file."
                ),
            ));
        }
        let (name, name_loc) = match self.identifier("a function name") {
            Ok(named) => named,
            Err(_) if self.peek().kind == TokenKind::Print => {
                let location = self.peek().location;
                self.bump();
                ("print".to_string(), location)
            }
            Err(diagnostic) => return Err(diagnostic),
        };
        if self.peek().kind == TokenKind::Eof {
            return Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `(` after the function name, found end of file",
                "the grammar of Reef does not allow this token here.",
                if name == "print" {
                    "rename the function away from the reserved builtin `print` and write `() { }` after the new name at the end of the file."
                        .to_string()
                } else {
                    format!(
                        "write `() {{ }}` after the function name at the end of the file; `{name}` still needs a parameter list and a body."
                    )
                },
            ));
        }
        self.expect(&TokenKind::LParen, "`(` after the function name")?;
        // The parameter list's closing parenthesis is owed from here until
        // the matching `)` is consumed, so an end-of-file error inside the
        // list (for example `fn main(x` missing its `:`) still names the
        // `)` the fix must add (recheck10).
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
                let what = if has_parameters {
                    "remove the parameter list and the `->` return type"
                } else {
                    "remove the `->` return type"
                };
                return Err(Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected a type, `Int` or `Bool`, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "{what} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type."
                    ),
                ));
            }
            Some(self.return_type_name()?)
        } else {
            None
        };
        // At end of file a `main` that already declared parameters or a
        // return type cannot be completed into a legal program by appending
        // a body: the checker would reject it with E1006, so the help names
        // the removal instead (recheck22 P2-04).
        if is_main
            && self.peek().kind == TokenKind::Eof
            && (has_parameters || return_type.is_some())
        {
            let what = if has_parameters && return_type.is_some() {
                "remove the parameter list and the `->` return type"
            } else if has_parameters {
                "remove the parameter list"
            } else {
                "remove the `->` return type"
            };
            return Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `{` to start a block, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "{what} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type."
                ),
            ));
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
        let body = self.block();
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
            params,
            return_type,
            body,
        })
    }

    /// Parses a parameter list after its opening `(` and consumes the
    /// closing `)`.
    ///
    /// Split from `function` so the caller can record the owed `)` in
    /// `open_closers` across every early return from the list (recheck10).
    fn parameter_list(&mut self, function_name: &str) -> Result<Vec<Param>, Diagnostic> {
        let is_main = function_name == "main";
        let mut params = Vec::new();
        if self.peek().kind == TokenKind::Eof {
            let location = self.peek().location;
            let help = if is_main {
                "write `)` to close the parameter list at the end of the file, then `{}` for the body; `main` takes no parameters."
                    .to_string()
            } else if function_name == "print" {
                "rename the function away from the reserved builtin `print`, then write `)` to close the empty parameter list at the end of the file and `{}` for the body."
                    .to_string()
            } else {
                "write `)` to close the empty parameter list at the end of the file, then `{}` for the body."
                    .to_string()
            };
            return Err(Diagnostic::new(
                codes::E0201,
                location,
                "expected a parameter name, found end of file",
                "the grammar of Reef does not allow this token here.",
                help,
            ));
        }
        if self.peek().kind != TokenKind::RParen {
            loop {
                if is_main && self.peek().kind == TokenKind::Eof {
                    return Err(self.main_parameter_at_eof("a parameter name"));
                }
                if !is_main && self.peek().kind == TokenKind::Eof {
                    let help = if function_name == "print" {
                        format!(
                            "rename the function away from the reserved builtin `print`, then write a parameter name with a type such as `{}`, `)` and `{{ }}` for the body at the end of the file.",
                            self.fresh_parameter_sample(&params)
                        )
                    } else {
                        format!(
                            "write a parameter name with a type such as `{}`, then `)` and `{{ }}` for the body at the end of the file.",
                            self.fresh_parameter_sample(&params)
                        )
                    };
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected a parameter name, found end of file",
                        "the grammar of Reef does not allow this token here.",
                        help,
                    ));
                }
                let (param_name, param_loc) = self.identifier("a parameter name")?;
                // `main` takes no parameters, so a list that has already
                // started a parameter cannot be completed into a legal
                // program: at end of file the help names the removal, which
                // is valid at the failure point and passes the checker
                // (REQ-072, recheck18 item 3).
                if is_main && self.peek().kind == TokenKind::Eof {
                    return Err(self.main_parameter_at_eof("`:` after the parameter name"));
                }
                if !is_main && self.peek().kind == TokenKind::Eof {
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `:` after the parameter name, found end of file",
                        "the grammar of Reef does not allow this token here.",
                        "write `:` after the parameter name at the end of the file with a type such as `Int`, then `)` to close the parameter list and write `{ }` for the body."
                            .to_string(),
                    ));
                }
                self.expect(&TokenKind::Colon, "`:` after the parameter name")?;
                if is_main && self.peek().kind == TokenKind::Eof {
                    return Err(self.main_parameter_at_eof("a type, `Int` or `Bool`"));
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
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)` after the parameter list")?;
        Ok(params)
    }

    /// Reports an end-of-file error inside a `main` parameter list once a
    /// parameter has started.
    ///
    /// Completing `fn main(x` into `fn main(x: Int) { }` leaves a program
    /// the checker rejects with `E1006`, so the help names the removal
    /// instead (REQ-072, recheck18 item 3).
    fn main_parameter_at_eof(&self, what: &str) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            format!("expected {what}, found {}", describe(&self.peek().kind)),
            "the grammar of Reef does not allow this token here.",
            "remove the parameter list at the end of the file and write `fn main() { }`; `main` takes no parameters."
                .to_string(),
        )
    }

    fn type_name(&mut self) -> Result<Type, Diagnostic> {
        match self.peek().kind {
            TokenKind::IntType => {
                self.bump();
                Ok(Type::Int)
            }
            TokenKind::BoolType => {
                self.bump();
                Ok(Type::Bool)
            }
            _ => Err(self.unexpected("a type, `Int` or `Bool`")),
        }
    }

    fn identifier(&mut self, what: &str) -> Result<(String, Location), Diagnostic> {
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

    /// Parses a block. The opening brace is checked before the level is
    /// charged: at the nesting bound a token that is not a brace is an
    /// ordinary syntax error (E0201), because it does not open a level.
    fn block(&mut self) -> Result<Block, Diagnostic> {
        let location = if self.peek().kind == TokenKind::LBrace {
            let location = self.peek().location;
            self.bump();
            location
        } else if self.peek().kind == TokenKind::Eof {
            // A value-returning function needs a tail value in the block;
            // a main that declared parameters or a return type still needs
            // the removal (recheck25 P2-07).
            if self.function_main_has_parameters || self.function_main_has_return_type {
                return Err(Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `{` to start a block, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "{} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type.",
                        self.main_signature_removal()
                    ),
                ));
            }
            if self.function_returns_value {
                let (declared, sample) = self.declared_tail_names();
                if self.function_block_depth == 0 {
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `{` to start a block, found end of file",
                        "the grammar of Reef does not allow this token here.",
                        format!(
                            "write `{{ {sample} }}` to start the block and give the function a tail value of type `{declared}`."
                        ),
                    ));
                }
                // A block nested in a value-returning body (the body of an
                // `if`, `while`, `loop` or `else`) still owes its own
                // `{ }`, every inner block's closer, the function's tail
                // value and the function body's `}` (recheck25 P2-07).
                let inner = self.function_block_depth as usize - 1;
                let inner_text = if inner == 0 {
                    String::new()
                } else if inner == 1 {
                    ", close the inner block with `}`".to_string()
                } else {
                    format!(", close {inner} inner blocks with {}", close_braces(inner))
                };
                return Err(Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `{` to start a block, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "write `{{ }}` for the block{inner_text}, then write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                    ),
                ));
            }
            return Err(self.unexpected_with("`{` to start a block", &[Closer::Brace]));
        } else {
            return Err(self.unexpected("`{` to start a block"));
        };
        if self.depth >= MAX_NESTING_DEPTH {
            // The blocks already open fill the bound, so the help counts
            // how many of them must be removed: `block_depth` blocks are
            // open and the refused one would be the next (recheck11 A6).
            return Err(too_deep_block(location, self.block_depth));
        }
        self.enter_nesting_at(location)?;
        self.block_depth += 1;
        self.function_block_depth += 1;
        self.open_closers.push(Closer::Brace);
        let block = self.block_inner(location);
        self.open_closers.pop();
        self.function_block_depth -= 1;
        self.block_depth -= 1;
        self.depth -= 1;
        block
    }

    /// Parses a block body after its opening brace and nesting level.
    fn block_inner(&mut self, location: Location) -> Result<Block, Diagnostic> {
        let mut statements = Vec::new();
        let mut tail = None;
        loop {
            match &self.peek().kind {
                TokenKind::RBrace => {
                    self.bump();
                    break;
                }
                TokenKind::Eof => {
                    // A `main` that already declared parameters or a return
                    // type cannot be completed into a legal program by
                    // closing its body: the checker reports E1006. Name the
                    // removal instead (recheck23 P2-06, recheck24 P2-07).
                    if self.function_main_has_parameters || self.function_main_has_return_type {
                        return Err(Diagnostic::new(
                            codes::E0201,
                            self.peek().location,
                            "expected `}` to close the block, found end of file",
                            "the grammar of Reef does not allow this token here.",
                            format!(
                                "{} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type.",
                                self.main_signature_removal()
                            ),
                        ));
                    }
                    // A value-returning function body with no tail value at
                    // all would force E1107 if closed as is: name the tail
                    // value and the closer. A nested block also needs its
                    // own closer before the function's tail (recheck24 P2-07,
                    // recheck25 P2-07).
                    if self.function_returns_value {
                        let (declared, sample) = self.declared_tail_names();
                        let inner = self.function_block_depth.saturating_sub(1) as usize;
                        if inner > 0 {
                            return Err(Diagnostic::new(
                                codes::E0201,
                                self.peek().location,
                                "expected `}` to close the block, found end of file",
                                "the grammar of Reef does not allow this token here.",
                                format!(
                                    "close the inner block{} with {}, then write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`.",
                                    if inner == 1 { "" } else { "s" },
                                    close_braces(inner)
                                ),
                            ));
                        }
                        return Err(Diagnostic::new(
                            codes::E0201,
                            self.peek().location,
                            "expected `}` to close the block, found end of file",
                            "the grammar of Reef does not allow this token here.",
                            format!(
                                "write a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`, or write `return {sample};` and close the block with `}}`."
                            ),
                        ));
                    }
                    return Err(self.unexpected("`}` to close the block"));
                }
                TokenKind::Fn => {
                    let token = self.peek();
                    return Err(Diagnostic::new(
                        codes::E0203,
                        token.location,
                        "function definitions are not allowed inside a block",
                        "a `fn` declaration may appear only at the top level of a program, never inside another function.",
                        "move this function to the top level, outside every block.",
                    ));
                }
                TokenKind::Let => statements.push(self.let_statement()?),
                TokenKind::If => statements.push(self.if_statement()?),
                TokenKind::While => statements.push(self.while_statement()?),
                TokenKind::Loop => statements.push(self.loop_statement()?),
                TokenKind::Return => statements.push(self.return_statement()?),
                TokenKind::Break => statements.push(self.break_statement()?),
                TokenKind::Continue => statements.push(self.continue_statement()?),
                TokenKind::LBrace => {
                    let nested = self.block()?;
                    statements.push(Stmt::Block(nested));
                }
                TokenKind::Ident(_) if self.peek_at(1).kind == TokenKind::Eq => {
                    statements.push(self.assignment_statement()?);
                }
                _ => {
                    // A block-level expression that starts as a `print` or a
                    // call is a statement candidate; one that starts any
                    // other way is the block's tail value. Recording which
                    // one is being parsed lets an end-of-file error inside
                    // it still name the statement's `;` and the function's
                    // tail value where they are owed (recheck25 P2-07).
                    let statement_like = matches!(self.peek().kind, TokenKind::Print)
                        || (matches!(self.peek().kind, TokenKind::Ident(_))
                            && self.peek_at(1).kind == TokenKind::LParen);
                    self.open_closers.push(if statement_like {
                        Closer::Stmt
                    } else {
                        Closer::TailExpr
                    });
                    let expr = self.expression();
                    self.open_closers.pop();
                    let expr = expr?;
                    if self.peek().kind == TokenKind::Semicolon {
                        self.bump();
                        match &expr.kind {
                            ExprKind::Call { .. } | ExprKind::Print { .. } => {
                                statements.push(Stmt::Expr { expr });
                            }
                            _ => return Err(expression_statement(&expr)),
                        }
                    } else if self.peek().kind == TokenKind::RBrace {
                        tail = Some(expr);
                        self.bump();
                        break;
                    } else if self.peek().kind == TokenKind::Eof {
                        // The block is a function body ending at EOF. A value
                        // tail is legal only in a function that declares a
                        // return type; otherwise appending `}` leaves a
                        // value in a unit function (E1101) and appending `;`
                        // to a call is only valid for a call (recheck22
                        // P2-04). The help is a complete edit that passes the
                        // checker and never repeats a closer (recheck23 P2-06).
                        let what = "`;` after the statement or `}` to close the block";
                        let help = self.eof_value_tail_help(&expr);
                        return Err(Diagnostic::new(
                            codes::E0201,
                            self.peek().location,
                            format!("expected {what}, found end of file"),
                            "the grammar of Reef does not allow this token here.",
                            help,
                        ));
                    } else {
                        return Err(
                            self.unexpected("`;` after the statement or `}` to close the block")
                        );
                    }
                }
            }
        }
        Ok(Block {
            location,
            statements,
            tail,
        })
    }

    fn let_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let location = self.expect(&TokenKind::Let, "`let`")?;
        let mutable = if self.peek().kind == TokenKind::Mut {
            self.bump();
            true
        } else {
            false
        };
        if self.peek().kind == TokenKind::Eof {
            return Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected a variable name after `let`, found end of file",
                "the grammar of Reef does not allow this token here.",
                self.eof_help(
                    "",
                    "write a variable name, `=`, an initializer and `;` for this `let`",
                    &[],
                ),
            ));
        }
        let (name, name_loc) = self.identifier("a variable name after `let`")?;
        let ty = if self.peek().kind == TokenKind::Colon {
            self.bump();
            if self.peek().kind == TokenKind::Eof {
                return Err(Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected a type, `Int` or `Bool`, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    self.eof_help(
                        "",
                        "write a type, `=`, an initializer and `;` for this `let`",
                        &[],
                    ),
                ));
            }
            Some(self.type_name()?)
        } else {
            None
        };
        if self.peek().kind != TokenKind::Eq {
            return Err(self.let_equals_expected());
        }
        self.bump();
        // While the initializer is parsed, its closing `;` is owed, so an
        // end-of-file error inside it lists `;` before the enclosing `}`
        // (recheck12 A6: `fn main() { let n = (1` needs `);}`).
        self.open_closers.push(Closer::Semicolon);
        let init = self.expression();
        self.open_closers.pop();
        let init = init?;
        if self.peek().kind == TokenKind::Eof {
            if let Some(annotation) = ty {
                let mismatch = matches!(
                    (self.static_type(&init), annotation),
                    (Some(StaticType::Int), Type::Bool) | (Some(StaticType::Bool), Type::Int)
                );
                if mismatch {
                    let declared = match annotation {
                        Type::Int => "Int",
                        Type::Bool => "Bool",
                    };
                    let sample = match annotation {
                        Type::Int => "0",
                        Type::Bool => "false",
                    };
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `;` after the `let` initializer, found end of file",
                        "the grammar of Reef does not allow this token here.",
                        self.eof_help(
                            "",
                            &format!(
                                "replace the initializer with a value of type `{declared}` (such as `{sample}`) and write `;` after the `let` initializer"
                            ),
                            &[],
                        ),
                    ));
                }
            }
        }
        self.expect(&TokenKind::Semicolon, "`;` after the `let` initializer")?;
        Ok(Stmt::Let {
            location,
            name,
            name_loc,
            mutable,
            ty,
            init,
        })
    }

    /// E0201 for a `let` whose name (and optional type) is followed by
    /// something other than `=`: M1 requires an initializer, so adding only
    /// `=` would leave an empty initializer (recheck12 A6). At the end of the
    /// file the help also names the `;` and every still-open block closer
    /// (REQ-072, recheck17 R17-P2-01).
    fn let_equals_expected(&mut self) -> Diagnostic {
        let token = self.peek().clone();
        let help = if token.kind == TokenKind::Eof {
            // At the end of the file the missing `=` is not the only thing the
            // reader has to add: the initializer and its `;` are still owed,
            // and every block opened before this `let` still needs its `}`.
            // Leaving those out sends the reader back for another E0201
            // (REQ-072, recheck17 R17-P2-01).
            // The `;` is asked for in the sentence itself, so the owed list
            // carries only the blocks still open around this `let`.
            self.eof_help(
                "",
                "write `=` and an initializer, then `;` for this `let`",
                &[],
            )
        } else {
            "write `=` and an initializer here; a `let` binding must have a value, or remove the declaration."
                .to_string()
        };
        Diagnostic::new(
            codes::E0201,
            token.location,
            format!(
                "expected `=` after the variable name, found {}",
                describe(&token.kind)
            ),
            "the grammar of Reef does not allow this token here.",
            help,
        )
    }

    /// Parses the return type after `->`, reporting an invalid type with a
    /// help that fixes or removes the whole return type (recheck12 A6).
    fn return_type_name(&mut self) -> Result<Type, Diagnostic> {
        match self.peek().kind {
            TokenKind::IntType => {
                self.bump();
                Ok(Type::Int)
            }
            TokenKind::BoolType => {
                self.bump();
                Ok(Type::Bool)
            }
            TokenKind::Eof if !self.function_is_main => Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected a type, `Int` or `Bool`, found end of file",
                "the grammar of Reef does not allow this token here.",
                "write `Int { 0 }` or `Bool { true }` after `->` at the end of the file to name the declared return type with a matching body, or remove the whole `->` return type and write `{ }` for the body."
                    .to_string(),
            )),
            _ => {
                let token = self.peek().clone();
                Err(Diagnostic::new(
                    codes::E0201,
                    token.location,
                    format!(
                        "expected a type, `Int` or `Bool`, found {}",
                        describe(&token.kind)
                    ),
                    "the grammar of Reef does not allow this token here.",
                    "write `Int` or `Bool` after `->`, or remove the whole `->` return type; `()` is written by omitting it.",
                ))
            }
        }
    }

    fn assignment_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let (name, name_loc) = self.identifier("an assignment target")?;
        self.expect(&TokenKind::Eq, "`=` after the assignment target")?;
        // While the value expression is parsed, its closing `;` is owed, so
        // an end-of-file error inside it lists `;` before the enclosing `}`
        // (recheck13 R13-01: `x = (1` needs `);}`).
        self.open_closers.push(Closer::Semicolon);
        let value = self.expression();
        self.open_closers.pop();
        let value = value?;
        self.expect(&TokenKind::Semicolon, "`;` after the assignment")?;
        Ok(Stmt::Assign {
            name,
            name_loc,
            value,
        })
    }

    /// Parses the condition of an `if` or `while`. The block that follows
    /// is still owed while the condition is parsed, so an end-of-file error
    /// inside the condition names it (recheck25 P2-07).
    fn condition_expression(&mut self) -> Result<Expr, Diagnostic> {
        self.open_closers.push(Closer::Block);
        let cond = self.expression();
        self.open_closers.pop();
        cond
    }

    fn if_statement(&mut self) -> Result<Stmt, Diagnostic> {
        self.expect(&TokenKind::If, "`if`")?;
        let mut branches = Vec::new();
        let cond = self.condition_expression()?;
        if self.peek().kind == TokenKind::Eof {
            if let Some(diagnostic) = self.eof_condition_help(&cond) {
                return Err(diagnostic);
            }
        }
        let body = self.block()?;
        branches.push((cond, body));
        let mut else_block = None;
        loop {
            if self.peek().kind != TokenKind::Else {
                break;
            }
            self.bump();
            if self.peek().kind == TokenKind::If {
                self.bump();
                let cond = self.condition_expression()?;
                if self.peek().kind == TokenKind::Eof {
                    if let Some(diagnostic) = self.eof_condition_help(&cond) {
                        return Err(diagnostic);
                    }
                }
                let body = self.block()?;
                branches.push((cond, body));
            } else {
                else_block = Some(self.block()?);
                break;
            }
        }
        Ok(Stmt::If {
            branches,
            else_block,
        })
    }

    fn while_statement(&mut self) -> Result<Stmt, Diagnostic> {
        self.expect(&TokenKind::While, "`while`")?;
        let cond = self.condition_expression()?;
        if self.peek().kind == TokenKind::Eof {
            if let Some(diagnostic) = self.eof_condition_help(&cond) {
                return Err(diagnostic);
            }
        }
        let body = self.block()?;
        Ok(Stmt::While { cond, body })
    }

    fn loop_statement(&mut self) -> Result<Stmt, Diagnostic> {
        self.expect(&TokenKind::Loop, "`loop`")?;
        let body = self.block()?;
        Ok(Stmt::Loop { body })
    }

    fn return_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Return, "`return`")?;
        if self.peek().kind == TokenKind::Semicolon {
            self.bump();
            return Ok(Stmt::Return {
                kw_loc,
                value: None,
            });
        }
        if self.peek().kind == TokenKind::RBrace {
            // Semicolon omitted directly before the closing brace.
            return Ok(Stmt::Return {
                kw_loc,
                value: None,
            });
        }
        // The value of a `return` supplies the function's result itself, so
        // an end-of-file completion inside it closes the body without adding
        // a separate tail value (recheck25 P2-07).
        self.open_closers.push(Closer::ReturnValue);
        if self.peek().kind == TokenKind::Eof {
            let location = self.peek().location;
            let ordinary = if self.function_returns_value {
                // A bare `return;` in a function that declares a return type
                // leaves E1107; the help must name a value of the declared
                // type instead (recheck22 P2-04).
                "write a value followed by `;` after `return`, because this function declares a return type"
            } else {
                "write `;` after `return` for a bare return, or a value followed by `;` only in a function that declares a return type"
            };
            let help = self.eof_help("", ordinary, &[]);
            self.open_closers.pop();
            return Err(Diagnostic::new(
                codes::E0201,
                location,
                "expected an expression, found end of file",
                "the grammar of Reef does not allow this token here.",
                help,
            ));
        }
        let value = match self.expression() {
            Ok(value) => value,
            Err(diagnostic) => {
                self.open_closers.pop();
                return Err(diagnostic);
            }
        };
        if self.peek().kind == TokenKind::Eof {
            let tail = self.after_return_value_eof(&value);
            self.open_closers.pop();
            return Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `;`, found end of file",
                "the grammar of Reef does not allow this token here.",
                tail,
            ));
        }
        let end = self.end_simple_statement();
        self.open_closers.pop();
        end?;
        Ok(Stmt::Return {
            kw_loc,
            value: Some(value),
        })
    }

    fn break_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Break, "`break`")?;
        self.end_simple_statement()?;
        Ok(Stmt::Break { kw_loc })
    }

    fn continue_statement(&mut self) -> Result<Stmt, Diagnostic> {
        let kw_loc = self.expect(&TokenKind::Continue, "`continue`")?;
        self.end_simple_statement()?;
        Ok(Stmt::Continue { kw_loc })
    }

    /// Accepts the `;` that ends `return`, `break`, or `continue`, or the
    /// omitted semicolon directly before `}`.
    fn end_simple_statement(&mut self) -> Result<(), Diagnostic> {
        match self.peek().kind {
            TokenKind::Semicolon => {
                self.bump();
                Ok(())
            }
            TokenKind::RBrace => Ok(()),
            _ => Err(self.unexpected("`;`")),
        }
    }

    fn expression(&mut self) -> Result<Expr, Diagnostic> {
        self.expression_height().map(|(expr, _)| expr)
    }

    /// Parses one expression and returns it with the number of levels it
    /// needs below its own entry level.
    ///
    /// A literal or variable needs none (`0`); each prefix operator, each
    /// binary fold, and each wrapping group or argument adds one above its
    /// tall operand. The deepest level the expression reaches is therefore
    /// `depth + 1 + height`, where `depth` is the depth before the call.
    fn expression_height(&mut self) -> Result<(Expr, u32), Diagnostic> {
        let location = self.peek().location;
        self.expression_at(location, false)
    }

    /// Parses one expression, charging its entry level and reporting a level
    /// past the bound at `location`.
    ///
    /// A parenthesised group passes the location of its opening parenthesis
    /// and `from_group = true`, so the group that would open the level past
    /// the bound is reported at that parenthesis rather than at the first
    /// token inside it, and is told to simplify the expression rather than
    /// to remove blocks (recheck12 A7).
    fn expression_at(
        &mut self,
        location: Location,
        from_group: bool,
    ) -> Result<(Expr, u32), Diagnostic> {
        // The token must be able to begin an expression before the level is
        // charged: at the nesting bound an illegal token such as `=` or `;`
        // is a syntax error (E0201) at that token, not E0204, because it
        // would not open a level (REQ-041).
        if !starts_expression(&self.peek().kind) {
            return Err(self.unexpected("an expression"));
        }
        if self.depth >= MAX_NESTING_DEPTH {
            // When the open levels are only blocks plus this expression
            // position, a leaf expression (a literal or a call argument
            // that has nothing to simplify) can only be brought under the
            // bound by removing an enclosing block; splitting `let`
            // bindings moves the leaf without reducing the count (recheck7
            // A6, recheck8 A9). If expression levels of their own (groups,
            // operators) are already open, the refused level is one of
            // those instead, so the expression help is the one that
            // applies; judging by the next token alone told a group's `(`
            // to remove blocks (recheck11 A6).
            let expression_levels = self.depth - self.block_depth;
            if !from_group
                && (self.block_depth >= MAX_NESTING_DEPTH
                    || (self.block_depth > 0
                        && expression_levels <= 1
                        && !starts_shallow_operand(&self.peek().kind)))
            {
                return Err(too_deep_block(location, self.block_depth));
            }
            return Err(too_deep(location));
        }
        self.enter_nesting_at(location)?;
        let result = self.binary(1);
        self.depth -= 1;
        result
    }

    /// Counts one more level of nesting, reported at `location`.
    ///
    /// Every construct that adds a level to the syntax tree charges through
    /// this one function, so the bound is the same for blocks, parenthesised
    /// groups, prefix operators, and binary folds.
    fn enter_nesting_at(&mut self, location: Location) -> Result<(), Diagnostic> {
        if self.depth >= MAX_NESTING_DEPTH {
            return Err(too_deep(location));
        }
        self.depth += 1;
        Ok(())
    }

    /// Precedence climbing over the binary operators. `min_precedence` is 1
    /// for `||` through 5 for the multiplicative operators.
    ///
    /// Returns the expression and the levels it needs below the current
    /// depth. Folding an operator wraps its operands, so the result is one
    /// level taller than the taller operand; a fold whose left operand is
    /// already too tall to fit is reported at the operator token, before its
    /// right operand is parsed. While the right operand is parsed the fold
    /// stays charged as one open level, so the operand's own checks see it,
    /// and then it is removed so a later fold of the same chain counts only
    /// the operand on its own side of the tree.
    fn binary(&mut self, min_precedence: u8) -> Result<(Expr, u32), Diagnostic> {
        let (mut lhs, mut lhs_height) = self.unary()?;
        while let Some((op, precedence)) = binary_operator(&self.peek().kind) {
            if precedence < min_precedence {
                break;
            }
            let op_loc = self.peek().location;
            // The fold adds one level above the taller operand. The left
            // operand is complete, so its height counts toward the budget
            // here; the right operand is parsed one level deeper, where its
            // own checks see the pending fold as an enclosing level.
            if self.depth + lhs_height + 1 > MAX_NESTING_DEPTH {
                return Err(too_deep(op_loc));
            }
            if self.open_closers.last() == Some(&Closer::Stmt) {
                if let Some(last) = self.open_closers.last_mut() {
                    *last = Closer::TailExpr;
                }
            }
            self.depth += 1;
            self.bump();
            self.enclosing_results.push(binary_result_type(op));
            let rhs = self.binary(precedence + 1);
            self.enclosing_results.pop();
            self.depth -= 1;
            let (rhs, rhs_height) = rhs?;
            let location = lhs.location;
            lhs = Expr {
                location,
                kind: ExprKind::Binary {
                    op,
                    op_loc,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
            };
            lhs_height = 1 + lhs_height.max(rhs_height);
        }
        Ok((lhs, lhs_height))
    }

    /// Parses a run of prefix operators and its operand.
    ///
    /// The operators are collected in a loop instead of recursing, so parsing
    /// them costs no parser stack per operator. The resulting tree is the same
    /// one a recursive descent would build: each operator adds one level and
    /// charges the nesting budget at its own token, and the charge stays in
    /// place while the operand is parsed, so `!!(...)` cannot spend the same
    /// levels twice.
    ///
    /// Returns the expression and the levels it needs below the current
    /// depth: one per operator above the levels of its operand.
    fn unary(&mut self) -> Result<(Expr, u32), Diagnostic> {
        let mut operators = Vec::new();
        loop {
            let (op, op_loc) = match self.peek().kind {
                TokenKind::Minus => (UnOp::Neg, self.peek().location),
                TokenKind::Bang => (UnOp::Not, self.peek().location),
                _ => break,
            };
            if let Err(diagnostic) = self.enter_nesting_at(op_loc) {
                self.depth -= operators.len() as u32;
                return Err(diagnostic);
            }
            self.bump();
            operators.push((op, op_loc));
        }
        let count = operators.len() as u32;
        if let Some((op, _)) = operators.first() {
            let result = match op {
                UnOp::Neg => StaticType::Int,
                UnOp::Not => StaticType::Bool,
            };
            self.enclosing_results.push(result);
        }
        let result = self.primary();
        if !operators.is_empty() {
            self.enclosing_results.pop();
        }
        self.depth -= count;
        let (mut expr, operand_height) = result?;
        for (op, op_loc) in operators.into_iter().rev() {
            expr = Expr {
                location: op_loc,
                kind: ExprKind::Unary {
                    op,
                    op_loc,
                    operand: Box::new(expr),
                },
            };
        }
        Ok((expr, count + operand_height))
    }

    fn primary(&mut self) -> Result<(Expr, u32), Diagnostic> {
        let token = self.peek().clone();
        let location = token.location;
        match token.kind {
            TokenKind::IntLit(value) => {
                self.bump();
                Ok((
                    Expr {
                        kind: ExprKind::Int(value),
                        location,
                    },
                    0,
                ))
            }
            TokenKind::True => {
                self.bump();
                Ok((
                    Expr {
                        kind: ExprKind::Bool(true),
                        location,
                    },
                    0,
                ))
            }
            TokenKind::False => {
                self.bump();
                Ok((
                    Expr {
                        kind: ExprKind::Bool(false),
                        location,
                    },
                    0,
                ))
            }
            TokenKind::StrLit(bytes) => {
                self.bump();
                Ok((
                    Expr {
                        kind: ExprKind::Str(bytes),
                        location,
                    },
                    0,
                ))
            }
            TokenKind::Print => {
                self.bump();
                if self.peek().kind == TokenKind::Eof {
                    let help = if let Some(block) = self.condition_base() {
                        self.eof_help_for(
                            &self.open_closers[..block],
                            "`{` to start a block",
                            "write `()` after `print`, write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`",
                            &[Closer::Block],
                        )
                    } else {
                        self.eof_help(
                            "(` after `print`",
                            "write `()` after `print` to give an empty argument list",
                            &[],
                        )
                    };
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `(` after `print`, found end of file",
                        "the grammar of Reef does not allow this token here.",
                        help,
                    ));
                }
                self.expect(&TokenKind::LParen, "`(` after `print`")?;
                let previous_call = self.current_call.replace("print".to_string());
                let result = self.arguments();
                self.current_call = previous_call;
                let (args, height) = result?;
                Ok((
                    Expr {
                        kind: ExprKind::Print {
                            kw_loc: location,
                            args,
                        },
                        location,
                    },
                    height,
                ))
            }
            TokenKind::Ident(name) => {
                self.bump();
                if self.peek().kind == TokenKind::LParen {
                    self.bump();
                    let previous_call = self.current_call.replace(name.clone());
                    let result = self.arguments();
                    self.current_call = previous_call;
                    let (args, height) = result?;
                    Ok((
                        Expr {
                            location,
                            kind: ExprKind::Call {
                                name,
                                callee_loc: location,
                                args,
                            },
                        },
                        height,
                    ))
                } else {
                    Ok((
                        Expr {
                            location,
                            kind: ExprKind::Var {
                                name,
                                name_loc: location,
                            },
                        },
                        0,
                    ))
                }
            }
            TokenKind::LParen => {
                self.bump();
                self.open_closers.push(Closer::Paren);
                let parsed = self.expression_at(location, true);
                let closed = match parsed {
                    Ok((inner, inner_height)) => {
                        if self.peek().kind == TokenKind::Eof {
                            let help = self.eof_group_end_help(&inner);
                            if !help.is_empty() {
                                self.open_closers.pop();
                                return Err(Diagnostic::new(
                                    codes::E0201,
                                    self.peek().location,
                                    "expected `)` to close the parenthesised expression, found end of file",
                                    "the grammar of Reef does not allow this token here.",
                                    help,
                                ));
                            }
                        }
                        match self.expect(
                            &TokenKind::RParen,
                            "`)` to close the parenthesised expression",
                        ) {
                            Ok(_) => Ok((inner, inner_height)),
                            Err(diagnostic) => Err(diagnostic),
                        }
                    }
                    Err(diagnostic) => Err(diagnostic),
                };
                self.open_closers.pop();
                let (inner, inner_height) = closed?;
                Ok((
                    Expr {
                        location,
                        kind: ExprKind::Paren(Box::new(inner)),
                    },
                    1 + inner_height,
                ))
            }
            _ => Err(self.unexpected("an expression")),
        }
    }

    /// Parses the argument list of a call after its opening `(` and consumes
    /// the closing `)`.
    ///
    /// Returns the arguments and the number of levels the call adds below the
    /// level it is parsed at: a call with no arguments adds none, and a call
    /// with arguments adds one above its tallest argument.
    /// The name of the call whose argument list is being parsed.
    /// The parameter-type sample for the next argument of a declared
    /// callee, or `0` when the callee or its next parameter is unknown.
    /// A function name for a completion sample that no declaration already
    /// uses, so the suggested prefix is not a duplicate definition
    /// (recheck28 P2-11).
    fn fresh_function_name(&self) -> String {
        for candidate in ["f", "g", "h", "i"] {
            if !self.declared.contains_key(candidate) {
                return candidate.to_string();
            }
        }
        "f2".to_string()
    }

    /// A parameter name for a completion sample that the function does not
    /// already declare, so the suggested prefix is not a duplicate name
    /// (recheck28 P2-11).
    fn fresh_parameter_sample(&self, params: &[Param]) -> &'static str {
        for candidate in ["y: Int", "z: Int", "w: Int"] {
            let name = candidate.split(':').next().unwrap_or(candidate);
            if !params.iter().any(|param| param.name == name) {
                return candidate;
            }
        }
        "y: Int"
    }

    /// The typed samples for every argument still owed by a declared
    /// callee after `given` arguments, joined for one suggestion. Unknown
    /// callees and satisfied arities fall back to the next single sample
    /// (recheck28 P2-09).
    fn remaining_argument_samples(&self, given: usize) -> String {
        let single = self.next_argument_sample(given);
        let Some(callee) = self.current_call.as_deref() else {
            return single.to_string();
        };
        let Some(sig) = self.declared.get(callee) else {
            return single.to_string();
        };
        if given >= sig.params.len() {
            return single.to_string();
        }
        let samples: Vec<&str> = sig.params[given..]
            .iter()
            .map(|ty| match ty {
                Type::Int => "0",
                Type::Bool => "false",
            })
            .collect();
        samples.join(", ")
    }

    fn next_argument_sample(&self, given: usize) -> &'static str {
        let Some(callee) = self.current_call.as_deref() else {
            return "0";
        };
        match self
            .declared
            .get(callee)
            .and_then(|sig| sig.params.get(given))
        {
            Some(Type::Bool) => "false",
            _ => "0",
        }
    }

    /// The end-of-file help for an argument list cut off after an argument:
    /// arity-aware for a declared callee, condition-aware for `print` inside
    /// a condition, and a single sentence (recheck27 P2-09).
    fn eof_argument_list_help(&self, given: usize) -> String {
        let callee = self.current_call.clone();
        if let Some(block) = self.condition_base() {
            if callee.as_deref() == Some("print") {
                return self.eof_help_for(
                    &self.open_closers[..block],
                    "`{` to start a block",
                    "add `)` to close the argument list, write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`",
                    &[Closer::Block],
                );
            }
        }
        match callee.as_deref() {
            Some("print") => {
                // `print` takes a variadic list; a finished list closes with
                // `)`. When it sits inside another call's argument list, the
                // `print(...)` itself must move to a statement (E1111).
                if self.call_stack.len() >= 2 {
                    return self.eof_help(
                        "`)`",
                        "add `)` to close the `print` call, move the `print(...)` statement before the enclosing call, and pass a value such as `0` instead",
                        &[],
                    );
                }
                self.eof_help("`)`", "add `)` to close the argument list", &[])
            }
            Some(name) => match self.declared.get(name).cloned() {
                Some(sig) if given > sig.params.len() => self.eof_help(
                    "`)`",
                    "remove the extra argument and add `)` to close the argument list",
                    &[],
                ),
                Some(sig) if given < sig.params.len() => {
                    let mut missing = Vec::new();
                    for ty in &sig.params[given..] {
                        missing.push(match ty {
                            Type::Int => "0",
                            Type::Bool => "false",
                        });
                    }
                    self.eof_help(
                        "`)`",
                        &format!(
                            "add `, {}` for the remaining parameter{} and `)` to close the argument list",
                            missing.join(", "),
                            if missing.len() > 1 { "s" } else { "" }
                        ),
                        &[],
                    )
                }
                _ => self.eof_help("`)`", "add `)` to close the argument list", &[]),
            },
            None => self.eof_help("`)`", "add `)` to close the argument list", &[]),
        }
    }

    fn arguments(&mut self) -> Result<(Vec<Expr>, u32), Diagnostic> {
        let mut args = Vec::new();
        self.open_closers.push(Closer::Paren);
        self.call_stack
            .push(self.current_call.clone().unwrap_or_default());
        if self.peek().kind == TokenKind::RParen {
            self.bump();
            self.call_stack.pop();
            self.open_closers.pop();
            return Ok((args, 0));
        }
        let mut tallest = 0u32;
        loop {
            let (arg, height) = match self.expression_height() {
                Ok(found) => found,
                Err(diagnostic) => {
                    self.call_stack.pop();
                    self.open_closers.pop();
                    return Err(diagnostic);
                }
            };
            tallest = tallest.max(height);
            args.push(arg);
            match self.peek().kind {
                TokenKind::Comma => {
                    self.bump();
                    if self.peek().kind == TokenKind::Eof {
                        // A trailing comma still owes an argument: closing the
                        // list now would leave `f(1,)`, which the grammar
                        // rejects, so name the missing argument and the
                        // closers of what is still open (recheck27 P2-09).
                        // A trailing comma still owes an argument, unless
                        // the declared arity is already satisfied: then the
                        // comma itself is what must go. The condition and
                        // result type decide the rest of the edit, and the
                        // closer list keeps naming every delimiter still
                        // owed (recheck27 P2-09, recheck28 P2-09).
                        let callee = self.current_call.clone();
                        let is_print = callee.as_deref() == Some("print");
                        let sig = callee
                            .as_deref()
                            .and_then(|name| self.declared.get(name).cloned());
                        let owes_argument =
                            is_print || sig.as_ref().map_or(true, |s| args.len() < s.params.len());
                        let result = if is_print {
                            Some(StaticType::Unit)
                        } else {
                            sig.as_ref().map(|s| StaticType::from_declared(s.returns))
                        };
                        let remaining = self.remaining_argument_samples(args.len());
                        let mut suffix = if owes_argument {
                            format!("write an argument after `,` (such as `{remaining}`)")
                        } else {
                            "remove the `,` after the last argument".to_string()
                        };
                        if self.condition_base().is_some() {
                            match (is_print, result) {
                                (true, _) => suffix.push_str(
                                    ", write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`",
                                ),
                                (false, Some(StaticType::Unit)) => suffix.push_str(
                                    ", write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`",
                                ),
                                (false, Some(StaticType::Int)) => suffix.push_str(
                                    ", then compare the call's result with an `Int` value (such as `== 0`)",
                                ),
                                (false, Some(StaticType::Bool)) => {}
                                (false, None) => {}
                            }
                        }
                        let base = self.eof_help("an expression", &suffix, &[]);
                        self.call_stack.pop();
                        self.open_closers.pop();
                        return Err(Diagnostic::new(
                            codes::E0201,
                            self.peek().location,
                            "expected an expression, found end of file",
                            "the grammar of Reef does not allow this token here.",
                            base,
                        ));
                    }
                }
                TokenKind::RParen => {
                    self.bump();
                    break;
                }
                _ => {
                    let token = self.peek().clone();
                    let help = if token.kind == TokenKind::Eof {
                        self.eof_argument_list_help(args.len())
                    } else {
                        "add `)` to close the argument list, or add `,` and another argument."
                            .to_string()
                    };
                    self.call_stack.pop();
                    self.open_closers.pop();
                    return Err(Diagnostic::new(
                        codes::E0201,
                        token.location,
                        format!(
                            "expected `,` or `)` after an argument, found {}",
                            describe(&token.kind)
                        ),
                        "the grammar of Reef does not allow this token here.",
                        help,
                    ));
                }
            }
        }
        self.call_stack.pop();
        self.open_closers.pop();
        Ok((args, 1 + tallest))
    }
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
/// (recheck6 A4, recheck7 A6). `open_blocks` is the number of blocks open
/// before the refused one, so `open_blocks - MAX + 1` is the least number
/// of them to remove (recheck11 A6).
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
fn starts_shallow_operand(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::LParen | TokenKind::Print | TokenKind::Minus | TokenKind::Bang
    )
}

/// Returns whether `kind` can begin an expression: the tokens that may
/// start `primary`, plus the prefix operators.
fn starts_expression(kind: &TokenKind) -> bool {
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
    )
}

/// The type an operator produces from its operands, where the context is
/// known without checking them.
fn binary_result_type(op: BinOp) -> StaticType {
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => StaticType::Int,
        BinOp::Eq
        | BinOp::Ne
        | BinOp::Lt
        | BinOp::Le
        | BinOp::Gt
        | BinOp::Ge
        | BinOp::And
        | BinOp::Or => StaticType::Bool,
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn parse_ok(source: &str) -> Program {
        let tokens = lex(source).expect("source should lex");
        parse(&tokens).expect("source should parse")
    }

    fn parse_err(source: &str) -> Diagnostic {
        let tokens = lex(source).expect("source should lex");
        parse(&tokens).expect_err("source should fail to parse")
    }

    /// Whether a completed source parses and passes the checker, so a test
    /// can show that a suggested end-of-file edit is legal end to end
    /// (recheck25 P2-07).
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
        }
    }

    fn tail(source: &str) -> String {
        let program = parse_ok(source);
        let body = &program.functions[0].body;
        show(body.tail.as_ref().expect("function should have a tail"))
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
        let program =
            parse_ok("fn f(a: Int, b: Bool) -> Int { a }\nfn main() { f(1, true); f(); }");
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

    // review-9a99154 3: E0201 help is actionable at the reported token. At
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

    // recheck9 item 2, recheck10: at end of file the help for a missing piece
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
        // closing parenthesis, so the help for the missing `:` names it too
        // (recheck10).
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
        // recheck11 A4: every open closer is counted, and only the innermost
        // one the message names is dropped. `print((1` owes two `)`, the
        // statement's `;` and a `}`, and the help lists the other `)`,
        // the `;` and the `}` (recheck25 P2-07).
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
        // recheck12 A6: an end-of-file error offers a completion that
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
            d.help.contains("then `{}` for the body")
                && d.help.contains("`main` takes no parameters"),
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
        // recheck13 R13-01: an assignment whose value expression ends the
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

    // recheck17 R17-P2-01: a `let` cut off at end of file owes more than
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

    // recheck18 item 3: a `main` parameter list cut off at end of file is
    // rejected by the grammar and, once completed, by the entry-point rule.
    // The help must name the removal, not only the closers, so following it
    // leaves a program the checker accepts.
    #[test]
    fn main_parameter_list_at_eof_names_the_removal() {
        // Each prefix reports the end-of-file position and keeps the
        // removal advice (recheck21 P3-05).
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
    // reading the current token or silently ending the program early
    // (recheck18 API boundary, recheck21 P3-04).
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
        tokens.insert(
            1,
            Token {
                kind: TokenKind::Eof,
                location,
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

    // recheck22 P2-04: an end-of-file prefix that cannot be completed into a
    // legal program by appending text names the removal, and a tail or
    // return at end of file names the completion that passes the checker.
    #[test]
    fn end_of_file_main_signature_and_tail_help_are_legal() {
        // A closed `main` parameter list cannot be completed by appending a
        // body: the removal of the list is named.
        let d = parse_err("fn main(x: Int)");
        assert_eq!(d.code, codes::E0201);
        assert!(
            d.help.contains("remove the parameter list")
                && d.help.contains("write `fn main() { }`"),
            "{}",
            d.help
        );
        assert!(parse(&lex("fn main() { }").unwrap()).is_ok());
        // A `main` return type is removed too.
        let d = parse_err("fn main() -> Int");
        assert_eq!(d.code, codes::E0201);
        assert!(
            d.help.contains("remove the `->` return type")
                && d.help.contains("write `fn main() { }`"),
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
        // recheck25 P2-06: a mismatched literal names the replacement, a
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
        // recheck25 P2-06: a grouped unit expression is a valid unit tail,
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
        // recheck25 P2-07: a statement cut off at end of file in a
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
            d.help.contains("remove the `->` return type")
                && d.help.contains("write `fn main() { }`"),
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
        // recheck25 P2-07: three nested blocks, a missing body block and an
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
        assert!(
            parse(&lex("fn main() {} fn f() -> Int { { { let _x = 1; } } 0 }").unwrap()).is_ok()
        );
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
            d.help.contains("remove the parameter list")
                && d.help.contains("write `fn main() { }`"),
            "{}",
            d.help
        );
        let d = parse_err("fn main(x: Int) { let y = 1");
        assert!(
            d.help.contains("remove the parameter list")
                && d.help.contains("write `fn main() { }`"),
            "{}",
            d.help
        );
        // recheck23 P2-06: a value tail in a `main` body names printing the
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
        // recheck24 P2-07: a `print` or call tail in `main` only needs its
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
            d.help.contains("write `;` after the call")
                && d.help.contains("close the block with `}`"),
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
            d.help.contains("remove the parameter list")
                && d.help.contains("write `fn main() { }`"),
            "{}",
            d.help
        );
        let d = parse_err("fn main() -> Int {");
        assert_eq!(d.code, codes::E0201);
        assert!(
            d.help.contains("remove the `->` return type")
                && d.help.contains("write `fn main() { }`"),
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
            d.help.contains("remove the `->` return type")
                && d.help.contains("write `fn main() { }`"),
            "{}",
            d.help
        );
    }

    // recheck26 P2-05 through P2-07: end-of-file help tracks the expression
    // form, the enclosing position/branch, and the tokens the completion opens.
    #[test]
    fn end_of_file_expression_position_and_condition_help_are_legal() {
        // P2-05: a statement candidate turned into a binary tail is not a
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
            d.help.contains("write `)` to close the parenthesised expression, then close the inner block with `}`")
                && d.help.contains("tail value of type `Int`"),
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
            d.help.contains(
                "replace the value inside the parentheses with an expression of type `Int`"
            ),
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

        // P2-06: a return in a branch still owes the function tail; `main`,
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
            d.help.contains("remove the value and write `return;`")
                && !d.help.contains("write `;`"),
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

        // P2-07: early EOF completions open the missing constructs.
        let d = parse_err("fn main");
        assert!(
            d.help.contains("write `() { }` after the function name"),
            "{}",
            d.help
        );
        assert!(checks("fn main() { }"));
        let d = parse_err("fn main() {} fn f(x");
        assert!(
            d.help.contains("write `:` after the parameter name at the end of the file with a type such as `Int`")
                && d.help.contains("write `{ }` for the body"),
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

    // recheck27 P2-06 through P2-09: an unfinished group counts every open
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
            d.help.contains("remove the parameter list")
                && d.help.contains("write `fn main() { }`"),
            "{}",
            d.help
        );
        assert!(checks("fn main() { }"));
        let d = parse_err("fn main() -> Int { (1");
        assert!(
            d.help.contains("remove the `->` return type")
                && d.help.contains("write `fn main() { }`"),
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
            d.help.contains("add `)` to close the argument list")
                && !d.help.contains("the function"),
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
    // recheck28 P2-09 and P2-11: a trailing comma completes the argument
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
}
