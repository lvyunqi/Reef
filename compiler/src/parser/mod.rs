//! Recursive-descent parser: tokens to the abstract syntax tree.
//!
//! The grammar is specified in `docs/spec/grammar.md`. Parsing stops at the
//! first syntax error and reports it as a [`Diagnostic`]. The parser does not
//! resolve names or types; it only checks the shape of the program.

use crate::ast::{
    BinOp, Block, Expr, ExprKind, Function, MAX_FUNCTION_PARAMETERS, Param, Program, Stmt, Type,
    UnOp,
};
use crate::diag::{Diagnostic, Location, codes};
use crate::hir::HType;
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
        arg_indices: Vec::new(),
        locals: Vec::new(),
        constraints: Vec::new(),
        enclosing_call_results: Vec::new(),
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

/// One enclosing operator expression while its right operand is parsed: what
/// the operator produces, what the position around it requires, where the
/// open construct started and how many calls enclosed it when it started
/// (review29 P2-02, review30 P2-01).
#[derive(Clone, Copy)]
struct EnclosingResult {
    result: HType,
    outer: Option<HType>,
    open_len: usize,
    call_depth: usize,
}

/// One entry in the parser's ordered constraint stack: the type a construct
/// requires of the expression being parsed, and which construct placed it so
/// end-of-file help can name the right repair (review30 P2-05).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Constraint {
    required: Option<HType>,
    origin: ConstraintOrigin,
}

/// The construct that placed a constraint. A `print` inside an `Int` position
/// must move before that construct, which is not a `let` when the position is
/// a `return` value or an assignment (review30 P2-05).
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
    /// Result type, outer requirement, the length of `open_closers` and the
    /// call depth when each enclosing operator started its right operand,
    /// outermost first, so a group cut off at end of file knows what the
    /// whole expression produces instead of guessing from the inner literal
    /// (recheck27 P2-06) and can tell whether that result fits the position
    /// around the operator (review29 P2-02, reopened). The call depth lets a
    /// condition tell an operator that produces its own value from one inside
    /// a call argument (review30 P2-01).
    enclosing_results: Vec<EnclosingResult>,
    /// Callees of the argument lists currently being parsed, innermost
    /// last, so an inner `print` argument list can tell it sits inside
    /// another call (recheck27 P2-09).
    call_stack: Vec<String>,
    /// Visible local bindings in the function body being parsed, innermost
    /// last, so an unfinished group around a variable knows its type instead
    /// of reading it as an unknown (recheck28 P2-07).
    locals: Vec<(String, HType)>,
    /// Type requirements of enclosing constructs in source order: operator
    /// operands, call argument slots, `let` annotations and return types,
    /// innermost last. `None` records a position that places no type
    /// requirement (a `print` argument or an equality operand whose sibling
    /// type is unknown), which hides any outer requirement from a group
    /// inside it (review29 P2-02, P2-03).
    constraints: Vec<Constraint>,
    /// Return types of the enclosing calls whose argument lists are being
    /// parsed, innermost last: the type the whole call produces, so a group
    /// inside an argument is not compared with the function's return type
    /// directly (recheck28 P2-07).
    enclosing_call_results: Vec<HType>,
    /// The argument index currently being parsed in each call frame that is
    /// enclosing the innermost one, outermost first: a nested argument cut
    /// off at end of file completes the enclosing calls with the remaining
    /// parameters (recheck28 P2-10).
    arg_indices: Vec<usize>,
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
        self.eof_help_for_accounted(open, what, ordinary_suffix, extra_owed, 0)
    }

    /// `eof_help_for` with `accounted_parens` argument-list closers already
    /// named by the suffix text: each such `)` is dropped from the owed list
    /// so a nested completion never counts it twice (review29 P2-01).
    fn eof_help_for_accounted(
        &self,
        open: &[Closer],
        what: &str,
        ordinary_suffix: &str,
        extra_owed: &[Closer],
        accounted_parens: usize,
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
        let mut accounted: Vec<usize> = Vec::new();
        let mut remaining = accounted_parens;
        for (index, closer) in open.iter().enumerate().rev() {
            if remaining == 0 {
                break;
            }
            if *closer == Closer::Paren && Some(index) != named {
                accounted.push(index);
                remaining -= 1;
            }
        }
        let mut owed: Vec<Closer> = extra_owed.to_vec();
        owed.extend(
            open.iter()
                .enumerate()
                .filter(|(index, _)| Some(*index) != named && !accounted.contains(index))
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

    /// The type the innermost enclosing construct requires of the
    /// expression being parsed, from the ordered constraint stack: an inner
    /// operator's operand requirement is nearer than the outer call slot
    /// that contains it (recheck28 P2-07, review29 P2-03).
    fn enclosing_requirement(&self) -> Option<HType> {
        self.enclosing_constraint()
            .and_then(|constraint| constraint.required)
    }

    /// The innermost constraint entry with its origin, for a completion that
    /// must name the construct holding the requirement (review30 P2-05).
    fn enclosing_constraint(&self) -> Option<Constraint> {
        self.constraints.last().copied()
    }

    /// The requirement of the operand to the right of `op` given the parsed
    /// left operand: arithmetic and ordering need `Int`, `&&`/`||` need
    /// `Bool`, and `==`/`!=` take the left operand's own type, leaving the
    /// choice open when that type is not known from syntax (review29 P2-02).
    fn binary_rhs_constraint(&self, op: BinOp, lhs: &Expr) -> Option<HType> {
        // The operand rule comes from `HType::binary_operand`; `Eq`/`Ne`
        // report `Unit` there because either value type fits, so those two
        // take the left operand's own syntactic type (review29 P2-02, task 9).
        match HType::binary_operand(op) {
            HType::Unit => match self.static_type(lhs) {
                Some(HType::Int) => Some(HType::Int),
                Some(HType::Bool) => Some(HType::Bool),
                _ => None,
            },
            required => Some(required),
        }
    }

    /// The phrase that replaces the outermost enclosing operator expression
    /// whose result type cannot satisfy the position around it, such as a
    /// comparison in an `Int` call slot (`accept(true == (true`), together
    /// with the number of open `(` that expression contains. `None` when
    /// every operator result fits its outer position (review29 P2-02,
    /// reopened).
    fn enclosing_result_replacement(&self) -> Option<(String, usize)> {
        for enclosing in &self.enclosing_results {
            let Some(required) = enclosing.outer else {
                continue;
            };
            if enclosing.result == required {
                continue;
            }
            let (name, sample) = match required {
                HType::Int => ("Int", "0"),
                HType::Bool => ("Bool", "true"),
                HType::Unit => continue,
            };
            let parens = self
                .open_closers
                .iter()
                .skip(enclosing.open_len)
                .filter(|closer| **closer == Closer::Paren)
                .count();
            return Some((
                format!(
                    "replace the expression with a value of type `{name}` (such as `{sample}`)"
                ),
                parens,
            ));
        }
        None
    }

    /// Help for replacing the enclosing operator expression with a value of
    /// the required type: the replacement removes the open `(` inside that
    /// expression, so they are dropped from the owed closer list and only
    /// the closers around the expression remain (review29 P2-02, reopened).
    fn eof_replace_expression_help(&self, replacement: &str, parens: usize) -> String {
        self.eof_help_for_accounted(
            &self.open_closers,
            "",
            &format!("write `)` to close the parenthesised expression and {replacement}"),
            &[],
            parens.max(1),
        )
    }

    /// When the expression inside an unfinished group has a type different
    /// from the slot or operand type around the group, the phrase that
    /// replaces it with a value of the required type. `None` when the types
    /// match or the inner type is unknown (recheck28 P2-07).
    fn group_inner_replacement(&self, inner: &Expr) -> Option<String> {
        let required = self.enclosing_requirement()?;
        let inner_type = self.static_type(inner)?;
        if inner_type == required {
            return None;
        }
        let (name, sample) = match required {
            HType::Int => ("Int", "0"),
            HType::Bool => ("Bool", "true"),
            HType::Unit => return None,
        };
        Some(format!(
            "replace the value inside the parentheses with an expression of type `{name}` (such as `{sample}`), "
        ))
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
    fn static_type(&self, expr: &Expr) -> Option<HType> {
        match &expr.kind {
            ExprKind::Int(_) => Some(HType::Int),
            ExprKind::Bool(_) => Some(HType::Bool),
            ExprKind::Str(_) => None,
            ExprKind::Var { name, .. } => self
                .locals
                .iter()
                .rev()
                .find(|(local, _)| local == name)
                .map(|(_, ty)| *ty)
                .or_else(|| {
                    self.declared
                        .get(name)
                        .map(|sig| HType::from_declared(sig.returns))
                }),
            ExprKind::Call { name, .. } => self
                .declared
                .get(name)
                .map(|sig| HType::from_declared(sig.returns)),
            ExprKind::Print { .. } => Some(HType::Unit),
            ExprKind::Paren(inner) => self.static_type(inner),
            ExprKind::Unary { op, .. } => Some(HType::unary_result(*op)),
            ExprKind::Binary { op, .. } => Some(HType::binary_result(*op)),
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
    ///
    /// An enclosing operator or call slot decides whether the value inside
    /// the parentheses fits before the group closes, so the replacement of
    /// a mismatched literal is named first (recheck28 P2-07).
    fn eof_grouped_value_help(&self, inner: &Expr) -> String {
        let tail = self.eof_grouped_value_tail(inner);
        match self.group_inner_replacement(inner) {
            Some(prefix) => {
                let mut chars = tail.chars();
                let first: String = chars
                    .by_ref()
                    .take(1)
                    .flat_map(|c| c.to_lowercase())
                    .collect();
                format!("{prefix}{first}{}", chars.as_str())
            }
            None => tail,
        }
    }

    fn eof_grouped_value_tail(&self, inner: &Expr) -> String {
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
        // inside it (recheck27 P2-06). Without one, a group that is a call
        // argument produces the callee's return type (recheck28 P2-07).
        let overall_result = self
            .enclosing_results
            .first()
            .map(|enclosing| enclosing.result)
            .or_else(|| self.enclosing_call_results.last().copied());
        if let Some(overall) = overall_result {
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
                (HType::Int, Some(Type::Int)) => Some(true),
                (HType::Bool, Some(Type::Bool)) => Some(true),
                (HType::Int, Some(Type::Bool)) | (HType::Bool, Some(Type::Int)) => Some(false),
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
            if matches!(inner_type, Some(HType::Unit)) {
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
        if matches!(inner_type, Some(HType::Unit)) {
            return format!(
                "replace the unfinished parenthesised expression with `print(...);`, then write a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`."
            );
        }
        let matches = match (inner_type, self.function_return_type) {
            (Some(HType::Int), Some(Type::Int)) => Some(true),
            (Some(HType::Bool), Some(Type::Bool)) => Some(true),
            (Some(HType::Int), Some(Type::Bool)) | (Some(HType::Bool), Some(Type::Int)) => {
                Some(false)
            }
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
    /// nested block (recheck26 P2-05, recheck27 P2-06); a mismatched inner
    /// value under an enclosing operator or call slot is replaced first
    /// (recheck28 P2-07).
    fn eof_grouped_nested_help(&self, inner: &Expr) -> String {
        let tail = self.eof_grouped_nested_tail(inner);
        match self.group_inner_replacement(inner) {
            Some(prefix) => {
                let mut chars = tail.chars();
                let first: String = chars
                    .by_ref()
                    .take(1)
                    .flat_map(|c| c.to_lowercase())
                    .collect();
                format!("{prefix}{first}{}", chars.as_str())
            }
            None => tail,
        }
    }

    fn eof_grouped_nested_tail(&self, inner: &Expr) -> String {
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
            // The condition's own result type decides whether the condition
            // must be replaced; when that result is already `Bool`, a
            // mismatched literal inside the group is replaced instead of
            // rewriting the whole condition (review29 P2-02, reopened).
            let condition_type = self
                .enclosing_results
                .first()
                .map(|enclosing| enclosing.result)
                .or_else(|| self.static_type(inner));
            if !matches!(condition_type, Some(HType::Bool)) {
                return self.eof_condition_in_group_help(block);
            }
            // A condition that is already `Bool` can still hold a nested
            // operator whose result does not fit its operand position, such
            // as the equality in `if 1 < (2 == (3` (review29 reopened).
            if let Some((replacement, parens)) = self.enclosing_result_replacement() {
                return self.eof_replace_expression_help(&replacement, parens);
            }
            if let Some(prefix) = self.group_inner_replacement(inner) {
                let base = self.eof_help(
                    "`)` to close the parenthesised expression",
                    "write `)` to close the parenthesised expression",
                    &[],
                );
                let mut chars = base.chars();
                let first: String = chars
                    .by_ref()
                    .take(1)
                    .flat_map(|c| c.to_lowercase())
                    .collect();
                return format!("{prefix}{first}{}", chars.as_str());
            }
            return String::new();
        }
        // A group that is the value of `return` names what the declared
        // return type still needs; a unit or `main` return cannot carry a
        // value at all, so only removing it is offered (recheck28 P2-08).
        if let Some(return_index) = self
            .open_closers
            .iter()
            .rposition(|closer| *closer == Closer::ReturnValue)
        {
            if !self.function_returns_value || self.function_is_main {
                // Removing the whole value also drops the parentheses it
                // opened: the completion only adds `return;` and the block
                // closers outside the value (review29 P2-05).
                let outside = &self.open_closers[..return_index];
                return self.eof_help_for(outside, "", "remove the value and write `return;`", &[]);
            }
            if let Some((replacement, parens)) = self.enclosing_result_replacement() {
                return self.eof_replace_expression_help(&replacement, parens);
            }
            if let Some(prefix) = self.group_inner_replacement(inner) {
                let base = self.eof_help(
                    "`)` to close the parenthesised expression",
                    "write `)` to close the parenthesised expression",
                    &[],
                );
                let mut chars = base.chars();
                let first: String = chars
                    .by_ref()
                    .take(1)
                    .flat_map(|c| c.to_lowercase())
                    .collect();
                return format!("{prefix}{first}{}", chars.as_str());
            }
            return String::new();
        }
        if self.in_top_level_tail() {
            return self.eof_grouped_value_help(inner);
        }
        if self.function_block_depth > 1 && self.open_closers.contains(&Closer::TailExpr) {
            return self.eof_grouped_nested_help(inner);
        }
        // A group inside a call argument or a statement candidate is not a
        // value tail, but its inner literal may still fail the enclosing
        // slot or operand, so the replacement is named before closing
        // (recheck28 P2-07). When an enclosing operator's result itself
        // conflicts with the position around it, the whole expression is
        // replaced instead (review29 P2-02, reopened).
        if let Some((replacement, parens)) = self.enclosing_result_replacement() {
            return self.eof_replace_expression_help(&replacement, parens);
        }
        if let Some(prefix) = self.group_inner_replacement(inner) {
            let base = self.eof_help(
                "`)` to close the parenthesised expression",
                "write `)` to close the parenthesised expression",
                &[],
            );
            let mut chars = base.chars();
            let first: String = chars
                .by_ref()
                .take(1)
                .flat_map(|c| c.to_lowercase())
                .collect();
            return format!("{prefix}{first}{}", chars.as_str());
        }
        String::new()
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
            (Some(HType::Int), Some(Type::Int)) => true,
            (Some(HType::Bool), Some(Type::Bool)) => true,
            (Some(HType::Int) | Some(HType::Bool) | Some(HType::Unit), _) => false,
            // A string literal is not a value: the return operand must be a
            // value of the declared type, so it calls for a replacement
            // (recheck28 P2-08).
            (None, _) if matches!(value_kind(value), ExprKind::Str(_)) => false,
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
        let suffix = match self.static_type(cond) {
            Some(HType::Int) => {
                "replace the condition with a `Bool` comparison such as `0 < 1`".to_string()
            }
            Some(HType::Unit) => match inner_kind(cond) {
                ExprKind::Print { .. } => {
                    "write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`"
                        .to_string()
                }
                ExprKind::Call { .. } => {
                    "write `;` and move the call before the condition as a statement, then replace the condition with a `Bool` comparison such as `0 < 1`"
                        .to_string()
                }
                _ => return None,
            },
            _ => return None,
        };
        let help = self.eof_help("`{` to start a block", &suffix, &[Closer::Block]);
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
        let saved_locals = std::mem::take(&mut self.locals);
        for param in &params {
            self.locals.push((
                param.name.clone(),
                match param.ty {
                    Type::Int => HType::Int,
                    Type::Bool => HType::Bool,
                },
            ));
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
                    if params.len() >= MAX_FUNCTION_PARAMETERS as usize {
                        return Err(self.parameter_limit_at_eof(
                            function_name,
                            params.len(),
                            false,
                            "a parameter name",
                        ));
                    }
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
                    if params.len() >= MAX_FUNCTION_PARAMETERS as usize {
                        return Err(self.parameter_limit_at_eof(
                            function_name,
                            params.len(),
                            true,
                            "`:` after the parameter name",
                        ));
                    }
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
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RParen, "`)` after the parameter list")?;
        Ok(params)
    }

    /// Reports an end-of-file completion inside a non-`main` parameter list
    /// that already reached the limit of REQ-042: adding another parameter
    /// would fail `E0205`, so the help names the removal that leaves a legal
    /// declaration (review30 P3-01).
    ///
    /// `extra_started` is whether the next parameter has begun (its name or
    /// `: type` is already written); removing only the comma would then leave
    /// that parameter in the list. `given` is how many parameters are already
    /// complete, so an already-oversized list names removing the excess ones.
    fn parameter_limit_at_eof(
        &self,
        function_name: &str,
        given: usize,
        extra_started: bool,
        what: &str,
    ) -> Diagnostic {
        let rename = if function_name == "print" {
            "rename the function away from the reserved builtin `print`, and "
        } else {
            ""
        };
        let removal = if given > MAX_FUNCTION_PARAMETERS as usize {
            format!("remove the extra parameters past the limit of {MAX_FUNCTION_PARAMETERS}")
        } else if extra_started {
            format!(
                "remove the `,` and the extra parameter past the limit of {MAX_FUNCTION_PARAMETERS}"
            )
        } else {
            "remove the `,` after the last parameter".to_string()
        };
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            format!("expected {what}, found end of file"),
            "the grammar of Reef does not allow this token here.",
            format!(
                "{rename}{removal}, then write `)` to close the parameter list and `{{ }}` for the body at the end of the file; a function declaration may have at most {MAX_FUNCTION_PARAMETERS} parameters."
            ),
        )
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
        let saved_locals = self.locals.len();
        let block = self.block_inner(location);
        self.locals.truncate(saved_locals);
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
        let initializer_requirement = ty.map(|annotation| match annotation {
            Type::Int => HType::Int,
            Type::Bool => HType::Bool,
        });
        if let Some(required) = initializer_requirement {
            self.constraints.push(Constraint {
                required: Some(required),
                origin: ConstraintOrigin::LetInit,
            });
        }
        let init = self.expression();
        if initializer_requirement.is_some() {
            self.constraints.pop();
        }
        self.open_closers.pop();
        let init = init?;
        if self.peek().kind == TokenKind::Eof {
            if let Some(annotation) = ty {
                let mismatch = matches!(
                    (self.static_type(&init), annotation),
                    (Some(HType::Int), Type::Bool) | (Some(HType::Bool), Type::Int)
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
            // A unit initializer (a `print` or a call that returns nothing)
            // cannot initialize a binding: move it to a statement and give
            // the binding a value (recheck28 P2-08).
            if matches!(self.static_type(&init), Some(HType::Unit)) {
                let (declared, sample) = match ty {
                    Some(Type::Int) => ("Int", "0"),
                    Some(Type::Bool) => ("Bool", "false"),
                    _ => ("Int", "0"),
                };
                let suffix = match value_kind(&init) {
                    ExprKind::Print { .. } => format!(
                        "write `;` after the `print` statement, move the `print` before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                    ),
                    ExprKind::Call { .. } => format!(
                        "write `;` after the call, move the call before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                    ),
                    _ => format!(
                        "replace the initializer with a value of type `{declared}` (such as `{sample}`)"
                    ),
                };
                return Err(Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `;` after the `let` initializer, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    self.eof_help("", &suffix, &[]),
                ));
            }
        }
        self.expect(&TokenKind::Semicolon, "`;` after the `let` initializer")?;
        // The initializer is parsed before the new name exists (REQ-023), so
        // register the binding now; the enclosing block restores the
        // previous scope when it ends (review29 P2-04).
        if let Some(binding_type) = ty
            .map(|annotation| match annotation {
                Type::Int => HType::Int,
                Type::Bool => HType::Bool,
            })
            .or_else(|| self.static_type(&init))
        {
            self.locals.push((name.clone(), binding_type));
        }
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
        // The value must fit the visible target binding's type, so an
        // unfinished group in it checks against that type (`x = (true` with
        // `x: Int` names the `Int` replacement instead of closing the group
        // into a type error; review30 P2-04).
        let target_type = self
            .locals
            .iter()
            .rev()
            .find(|(local, _)| local == &name)
            .map(|(_, ty)| *ty);
        if let Some(required) = target_type {
            self.constraints.push(Constraint {
                required: Some(required),
                origin: ConstraintOrigin::Assignment,
            });
        }
        let value = self.expression();
        if target_type.is_some() {
            self.constraints.pop();
        }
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
        let return_requirement = match self.function_return_type {
            Some(Type::Int) if self.function_returns_value => Some(HType::Int),
            Some(Type::Bool) if self.function_returns_value => Some(HType::Bool),
            _ => None,
        };
        if let Some(required) = return_requirement {
            self.constraints.push(Constraint {
                required: Some(required),
                origin: ConstraintOrigin::ReturnValue,
            });
        }
        let value = match self.expression() {
            Ok(value) => value,
            Err(diagnostic) => {
                if return_requirement.is_some() {
                    self.constraints.pop();
                }
                self.open_closers.pop();
                return Err(diagnostic);
            }
        };
        if return_requirement.is_some() {
            self.constraints.pop();
        }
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
            let outer = self.enclosing_requirement();
            let open_len = self.open_closers.len();
            self.enclosing_results.push(EnclosingResult {
                result: HType::binary_result(op),
                outer,
                open_len,
                call_depth: self.call_stack.len(),
            });
            let rhs_constraint = self.binary_rhs_constraint(op, &lhs);
            self.constraints.push(Constraint {
                required: rhs_constraint,
                origin: ConstraintOrigin::Operand,
            });
            let rhs = self.binary(precedence + 1);
            self.constraints.pop();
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
                UnOp::Neg => HType::Int,
                UnOp::Not => HType::Bool,
            };
            let outer = self.enclosing_requirement();
            let open_len = self.open_closers.len();
            self.enclosing_results.push(EnclosingResult {
                result,
                outer,
                open_len,
                call_depth: self.call_stack.len(),
            });
            self.constraints.push(Constraint {
                required: Some(result),
                origin: ConstraintOrigin::Operand,
            });
        }
        let result = self.primary();
        if !operators.is_empty() {
            self.constraints.pop();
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
        // Try the short names first, then a numbered suffix; every
        // candidate is checked against the declarations, so the sample never
        // repeats an existing function name or the builtin `print`
        // (recheck28 P2-11, review29 P3-01).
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
    /// already declare, so the suggested prefix is not a duplicate name
    /// (recheck28 P2-11).
    fn fresh_parameter_sample(&self, params: &[Param]) -> String {
        // Try the short names first, then numbered ones, checking every
        // candidate against the parameters the list already declares
        // (recheck28 P2-11, review29 P3-01).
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

    /// The result type a call to `name` produces: unit for `print`, the
    /// declared return type for a declared callee, unknown otherwise.
    fn call_result_type(&self, name: &str) -> Option<HType> {
        if name == "print" {
            return Some(HType::Unit);
        }
        self.declared
            .get(name)
            .map(|sig| HType::from_declared(sig.returns))
    }

    /// Describes what the calls enclosing the innermost argument list still
    /// need once that list closes: the remaining parameters of each enclosing
    /// call and its closing `)`, innermost first (recheck28 P2-10). Returns
    /// the text and how many `)` closers it already names (review29 P2-01).
    fn enclosing_argument_tail(&self) -> (String, usize) {
        let frames = self.call_stack.len();
        if frames < 2 {
            return (String::new(), 0);
        }
        let mut out = String::new();
        let mut named_parens = 0usize;
        for k in (0..frames - 1).rev() {
            let Some(name) = self.call_stack.get(k) else {
                break;
            };
            let Some(&index) = self.arg_indices.get(k) else {
                break;
            };
            let Some(sig) = self.declared.get(name) else {
                break;
            };
            let mut missing = Vec::new();
            for ty in sig.params.iter().skip(index + 1) {
                missing.push(match ty {
                    Type::Int => "0",
                    Type::Bool => "false",
                });
            }
            if !missing.is_empty() {
                out.push_str(&format!(
                    ", add `, {}` for the remaining parameter{} and `)` to close the argument list",
                    missing.join(", "),
                    if missing.len() > 1 { "s" } else { "" }
                ));
            } else {
                out.push_str(", add `)` to close the argument list");
            }
            named_parens += 1;
        }
        (out, named_parens)
    }

    /// The sample value for a required slot type, or `0` when unknown.
    fn slot_sample(ty: Option<HType>) -> &'static str {
        match ty {
            Some(HType::Bool) => "false",
            _ => "0",
        }
    }

    /// The end-of-file help for an argument list cut off after an argument:
    /// arity-aware for a declared callee, condition-aware for `print` inside
    /// a condition, and a single sentence (recheck27 P2-09).
    fn eof_argument_list_help(&self, given: usize) -> String {
        let callee = self.current_call.clone();
        if let Some(block) = self.condition_base() {
            if callee.as_deref() == Some("print") && self.call_stack.len() == 1 {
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
                // `print(...)` itself must move to a statement (E1111) and
                // the enclosing slot takes a value of its parameter type
                // (recheck28 P2-10).
                if self.call_stack.len() >= 2 {
                    let destination = if self.condition_base().is_some() {
                        "condition"
                    } else {
                        "enclosing call"
                    };
                    let suffix = format!(
                        "add `)` to close the `print` call, move the `print(...)` statement before the {destination}, and {}",
                        self.enclosing_slot_value()
                    );
                    return self.eof_help_with_outer("`)`", &suffix);
                }
                // A `print` in a value position cannot be a value: name the
                // value the position still needs after the statement moves,
                // choosing the wording from the constraint's origin so a
                // `return` value or assignment is not called a `let`
                // (recheck28 P2-08, review30 P2-05).
                if let Some(constraint) = self.enclosing_constraint()
                    && let Some(required) = constraint.required
                {
                    let (declared, sample) = match required {
                        HType::Int => ("Int", "0"),
                        HType::Bool => ("Bool", "false"),
                        HType::Unit => ("", ""),
                    };
                    if !declared.is_empty() {
                        let suffix = match constraint.origin {
                            ConstraintOrigin::ReturnValue => format!(
                                "add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and return a value of type `{declared}` (such as `{sample}`)"
                            ),
                            ConstraintOrigin::Assignment => format!(
                                "add `)` to close the `print` call, write `;` after it, move the `print` before the assignment, and assign a value of type `{declared}` (such as `{sample}`)"
                            ),
                            ConstraintOrigin::LetInit => format!(
                                "add `)` to close the `print` call, write `;` after it, move the `print` before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                            ),
                            ConstraintOrigin::Operand => format!(
                                "add `)` to close the `print` call, write `;` after it, move the `print` before the statement, and write an expression of type `{declared}` (such as `{sample}`) instead"
                            ),
                            ConstraintOrigin::Argument => format!(
                                "add `)` to close the `print` call, write `;` after it, move the `print` before the call, and pass a value of type `{declared}` (such as `{sample}`) instead"
                            ),
                        };
                        return self.eof_help("`)`", &suffix, &[]);
                    }
                }
                self.eof_help("`)`", "add `)` to close the argument list", &[])
            }
            Some(name) => match self.declared.get(name).cloned() {
                Some(sig) if given > sig.params.len() => self.eof_help_with_outer(
                    "`)`",
                    "remove the extra argument and add `)` to close the argument list",
                ),
                Some(sig) if given < sig.params.len() => {
                    let mut missing = Vec::new();
                    for ty in &sig.params[given..] {
                        missing.push(match ty {
                            Type::Int => "0",
                            Type::Bool => "false",
                        });
                    }
                    let base = format!(
                        "add `, {}` for the remaining parameter{} and `)` to close the argument list",
                        missing.join(", "),
                        if missing.len() > 1 { "s" } else { "" }
                    );
                    self.eof_help_with_outer("`)`", &base)
                }
                _ => self.eof_help_with_outer("`)`", "add `)` to close the argument list"),
            },
            None => self.eof_help_with_outer("`)`", "add `)` to close the argument list"),
        }
    }

    /// The completion steps a call whose argument list is cut off at end of
    /// file still needs inside a condition (recheck28 P2-10). Returns the
    /// step for the call's own position first, which must precede the
    /// enclosing calls' remaining parameters, and the step for the whole
    /// condition second, after every enclosing call closes (review30 P2-01).
    ///
    /// The call's own position is its innermost constraint. A call whose
    /// `Int` result fills a `Bool` operand or parameter is compared with an
    /// `Int` value (in parentheses for an operand so `!` and `==` keep the
    /// call as their operand), and a unit call moves to a statement; a call
    /// that already fits its position is left alone. The condition's own
    /// type decides the second step: a top-level operator inside the
    /// condition, or the outermost call when no operator sits there, is
    /// compared when it produces an `Int` and moved when it produces unit.
    /// An inner call feeding an outer `Bool` parameter slot therefore never
    /// compares its own result, and an operator that already produces the
    /// condition's `Bool` adds nothing (review30 P2-01).
    fn condition_steps(&self) -> (Option<&'static str>, Option<&'static str>) {
        const COMPARE_CALL: &str =
            "then compare the call's result with an `Int` value (such as `== 0`)";
        // A comparison in an operand position needs its own parentheses so
        // `!` and `==` keep the call as their operand: `!(n(...) == 0)`.
        const COMPARE_OPERAND: &str = "then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`)";
        const COMPARE_CONDITION: &str =
            "then compare the condition with an `Int` value (such as `== 0`)";
        const MOVE_CALL: &str = "write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`";
        const MOVE_PRINT: &str = "write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`";

        let Some(block) = self.condition_base() else {
            return (None, None);
        };
        // A `print` gets its own move instruction from its caller.
        if self.current_call.as_deref() == Some("print") {
            return (None, None);
        }
        let call_result = self
            .current_call
            .as_deref()
            .and_then(|name| self.call_result_type(name));
        let mut local = None;
        if let Some(required) = self.enclosing_requirement() {
            match (required, call_result) {
                (HType::Bool, Some(HType::Int)) => {
                    let operand = self
                        .enclosing_constraint()
                        .is_some_and(|constraint| constraint.origin != ConstraintOrigin::Argument);
                    local = Some(if operand {
                        COMPARE_OPERAND
                    } else {
                        COMPARE_CALL
                    });
                }
                // Once the call moves to a statement the condition itself is
                // replaced, so no further comparison applies.
                (_, Some(HType::Unit)) => return (Some(MOVE_CALL), None),
                _ => {
                    if call_result != Some(required) {
                        return (None, None);
                    }
                }
            }
        }
        let top_operator = self
            .enclosing_results
            .iter()
            .find(|enclosing| enclosing.call_depth == 0 && enclosing.open_len > block)
            .map(|enclosing| enclosing.result);
        let nested = self.call_stack.len() > 1;
        let (condition_result, compare) = match top_operator {
            Some(result) => (Some(result), COMPARE_CONDITION),
            None => (
                self.call_stack
                    .first()
                    .and_then(|name| self.call_result_type(name)),
                if nested {
                    COMPARE_CONDITION
                } else {
                    COMPARE_CALL
                },
            ),
        };
        let condition = match condition_result {
            Some(HType::Int) => Some(compare),
            Some(HType::Unit) if self.call_stack.first().is_some_and(|name| name == "print") => {
                Some(MOVE_PRINT)
            }
            Some(HType::Unit) => Some(MOVE_CALL),
            _ => None,
        };
        (local, condition)
    }

    /// The value the enclosing call's parameter slot needs when the inner
    /// `print` moves to a statement, naming the type when it is declared.
    fn enclosing_slot_value(&self) -> String {
        let frames = self.call_stack.len();
        let index = self.arg_indices.get(frames.saturating_sub(2)).copied();
        let name = self
            .call_stack
            .get(frames.saturating_sub(2))
            .map(String::as_str);
        let slot = match (name, index) {
            (Some(name), Some(index)) => self
                .declared
                .get(name)
                .and_then(|sig| sig.params.get(index))
                .map(|ty| match ty {
                    Type::Int => HType::Int,
                    Type::Bool => HType::Bool,
                }),
            _ => None,
        };
        match slot {
            Some(HType::Bool) => "pass a value of type `Bool` such as `false` instead".to_string(),
            _ => format!("pass a value such as `{}` instead", Self::slot_sample(slot)),
        }
    }

    /// `eof_help` plus the parameters the enclosing calls still owe once the
    /// innermost argument list closes (recheck28 P2-10), and any condition
    /// result step after them (review30 P2-01). The `)` each named enclosing
    /// call will close is dropped from the owed list (review29 P2-01).
    fn eof_help_with_outer(&self, what: &str, suffix: &str) -> String {
        let (tail, named_parens) = self.enclosing_argument_tail();
        let (local_step, condition_step) = self.condition_steps();
        let local = local_step
            .map(|step| format!(", {step}"))
            .unwrap_or_default();
        let condition = condition_step
            .map(|step| format!(", {step}"))
            .unwrap_or_default();
        if tail.is_empty() {
            self.eof_help(what, &format!("{suffix}{local}{condition}"), &[])
        } else {
            self.eof_help_for_accounted(
                &self.open_closers,
                what,
                &format!("{suffix}{local}{tail}{condition}"),
                &[],
                named_parens,
            )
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
            let slot = self.current_call.clone().and_then(|callee| {
                let index = args.len();
                self.declared.get(&callee).and_then(|sig| {
                    sig.params.get(index).map(|ty| match ty {
                        Type::Int => HType::Int,
                        Type::Bool => HType::Bool,
                    })
                })
            });
            self.constraints.push(Constraint {
                required: slot,
                origin: ConstraintOrigin::Argument,
            });
            let call_result = self.current_call.clone().and_then(|callee| {
                if callee == "print" {
                    return Some(HType::Unit);
                }
                self.declared
                    .get(&callee)
                    .map(|sig| HType::from_declared(sig.returns))
            });
            if let Some(result) = call_result {
                self.enclosing_call_results.push(result);
            }
            self.arg_indices.push(args.len());
            let arg_result = self.expression_height();
            self.arg_indices.pop();
            if call_result.is_some() {
                self.enclosing_call_results.pop();
            }
            self.constraints.pop();
            let (arg, height) = match arg_result {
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
                        let remaining = self.remaining_argument_samples(args.len());
                        let mut suffix = if owes_argument {
                            format!("write an argument after `,` (such as `{remaining}`)")
                        } else {
                            "remove the `,` after the last argument".to_string()
                        };
                        // A `print` inside another call's argument list cannot
                        // stay a nested value: closing it needs the move to a
                        // statement and a value of the enclosing parameter
                        // type (recheck28 P2-10).
                        let nested_print = is_print && self.call_stack.len() >= 2;
                        if nested_print {
                            let destination = if self.condition_base().is_some() {
                                "condition"
                            } else {
                                "enclosing call"
                            };
                            suffix.push_str(&format!(
                                ", add `)` to close the `print` call, move the `print(...)` statement before the {destination}, and "
                            ));
                            suffix.push_str(&self.enclosing_slot_value());
                        }
                        // Only a `print` that is itself the condition
                        // expression requires replacing the condition; an
                        // inner `print` feeding an outer `Bool` call does
                        // not (review30 P2-01).
                        let condition_is_print = is_print
                            && self.condition_base().is_some()
                            && self.call_stack.first().map(String::as_str) == Some("print");
                        if condition_is_print {
                            suffix.push_str(
                                ", write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`",
                            );
                        }
                        let (local_step, condition_step) = if condition_is_print {
                            (None, None)
                        } else {
                            self.condition_steps()
                        };
                        let local = local_step
                            .map(|step| format!(", {step}"))
                            .unwrap_or_default();
                        let condition = condition_step
                            .map(|step| format!(", {step}"))
                            .unwrap_or_default();
                        // A trailing comma closes the current call before
                        // naming the enclosing calls' remaining parameters
                        // and the condition steps, so the completion stays in
                        // the order the source must be written (review30
                        // P2-02).
                        let (tail, outer_named) = self.enclosing_argument_tail();
                        let current_named = if nested_print {
                            // The move sentence above already names the
                            // `print` call's `)`.
                            1
                        } else if !tail.is_empty()
                            || local_step.is_some()
                            || condition_step.is_some()
                        {
                            suffix.push_str(", add `)` to close the argument list");
                            1
                        } else {
                            0
                        };
                        let suffix = format!("{suffix}{local}{tail}{condition}");
                        let base = self.eof_help_for_accounted(
                            &self.open_closers,
                            "an expression",
                            &suffix,
                            &[],
                            outer_named + current_named,
                        );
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

/// The kind of an expression with any enclosing parentheses stripped.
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
mod tests;
