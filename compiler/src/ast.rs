//! Abstract syntax tree produced by the parser.
//!
//! Every node records the one-based source location used by the type checker
//! for diagnostics. An expression's location is the location of its first
//! token; operators, names, and keywords keep their own locations where the
//! specification reports errors at them.

use crate::diag::Location;
use crate::source::Span;

/// The largest number of parameters one function declaration may have
/// (REQ-042).
///
/// The backend addresses a block's parameters with a 16-bit index, so a list
/// longer than that cannot be compiled. The limit is set far below the
/// backend's own bound, where no hand-written declaration comes near it. It
/// lives in the syntax module because both the parser's end-of-file
/// completions and the checker's declaration rules read it.
pub const MAX_FUNCTION_PARAMETERS: u32 = 1024;

/// A type that can be written in an annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    /// The 64-bit signed integer type.
    Int,
    /// The boolean type.
    Bool,
    /// A nominal record type (M2 edition), with the location of the written
    /// name.
    Record(&'static str, Location),
    /// A built-in `Option<T>` type (M2 edition) with its inner type and the
    /// location of the `Option` name token.
    Option(&'static Type, Location),
    /// A built-in `Result<T, E>` type (M2 edition) with its success and
    /// failure types and the location of the `Result` name token.
    Result(&'static Type, &'static Type, Location),
}

impl Type {
    /// Returns the source spelling of the type, as used in diagnostics.
    pub fn name(self) -> &'static str {
        match self {
            Type::Int => "Int",
            Type::Bool => "Bool",
            Type::Record(name, _) => name,
            Type::Option(_, _) => "Option",
            Type::Result(_, _, _) => "Result",
        }
    }

    /// Returns the full display spelling, such as `Option<Int>`.
    pub fn display(self) -> String {
        match self {
            Type::Int => "Int".to_string(),
            Type::Bool => "Bool".to_string(),
            Type::Record(name, _) => name.to_string(),
            Type::Option(inner, _) => format!("Option<{}>", inner.display()),
            Type::Result(ok, err, _) => {
                format!("Result<{}, {}>", ok.display(), err.display())
            }
        }
    }
}

/// A complete source file: top-level record declarations and functions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Record declarations in source order (M2 edition).
    pub records: Vec<Record>,
    /// Closed variant declarations in source order (M2 edition).
    pub variants: Vec<Variant>,
    /// Functions in source order.
    pub functions: Vec<Function>,
}

/// A top-level closed variant declaration (M2 edition): `variant Name { ... }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    /// The declared name.
    pub name: String,
    /// Location of the name token.
    pub name_loc: Location,
    /// Cases in declaration order.
    pub cases: Vec<VariantCase>,
}

/// One case of a closed variant declaration (M2 edition).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantCase {
    /// The case name.
    pub name: String,
    /// Location of the case name token.
    pub name_loc: Location,
    /// The optional payload type and the location of its written token.
    pub payload: Option<(Type, Location)>,
}

/// A top-level record declaration (M2 edition): a named product of named
/// fields, such as `record Point { x: Int, y: Int }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The declared name.
    pub name: String,
    /// Location of the name token.
    pub name_loc: Location,
    /// Fields in declaration order.
    pub fields: Vec<RecordField>,
}

/// One field of a record declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordField {
    /// The field name.
    pub name: String,
    /// Location of the field name token.
    pub name_loc: Location,
    /// The declared field type.
    pub ty: Type,
}

/// A top-level function definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// The declared name.
    pub name: String,
    /// Location of the name token.
    pub name_loc: Location,
    /// Single `Copy`-bounded type parameter `<T: Copy>` (M2 edition only).
    pub type_param: Option<TypeParam>,
    /// Parameters in declaration order.
    pub params: Vec<Param>,
    /// The declared return type, or `None` for unit.
    pub return_type: Option<Type>,
    /// The function body.
    pub body: Block,
}

/// A function's single `<T: Copy>` type parameter declaration (M2 edition).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeParam {
    /// Type parameter name (for example `T`).
    pub name: String,
    /// Location of the type parameter name token.
    pub name_loc: Location,
    /// Location of the `Copy` bound name token.
    pub bound_loc: Location,
}

/// A function parameter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    /// The parameter name.
    pub name: String,
    /// Location of the parameter name.
    pub name_loc: Location,
    /// The declared type.
    pub ty: Type,
}

/// A braced block of statements with an optional tail expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Location of the opening brace.
    pub location: Location,
    /// Statements in source order.
    pub statements: Vec<Stmt>,
    /// The final expression without a semicolon, if present.
    pub tail: Option<Expr>,
}

/// A statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    /// `let [mut] name [: ty] = init;`
    Let {
        /// Location of the `let` keyword.
        location: Location,
        /// The bound name.
        name: String,
        /// Location of the bound name.
        name_loc: Location,
        /// Whether the binding may be reassigned.
        mutable: bool,
        /// The optional type annotation.
        ty: Option<Type>,
        /// The initializer expression.
        init: Expr,
    },
    /// `name = value;`
    Assign {
        /// The assignment target name.
        name: String,
        /// Location of the target name.
        name_loc: Location,
        /// The assigned expression.
        value: Expr,
    },
    /// `if cond { ... } [else if cond { ... }]* [else { ... }]`
    If {
        /// Conditions paired with their blocks, in order.
        branches: Vec<(Expr, Block)>,
        /// The final `else` block, if present.
        else_block: Option<Block>,
    },
    /// `while cond { ... }`
    While {
        /// The loop condition.
        cond: Expr,
        /// The loop body.
        body: Block,
    },
    /// `loop { ... }`
    Loop {
        /// The loop body.
        body: Block,
    },
    /// `return;` or `return value;`
    Return {
        /// Location of the `return` keyword.
        kw_loc: Location,
        /// The returned expression, if present.
        value: Option<Expr>,
    },
    /// `break;`
    Break {
        /// Location of the `break` keyword.
        kw_loc: Location,
    },
    /// `continue;`
    Continue {
        /// Location of the `continue` keyword.
        kw_loc: Location,
    },
    /// `discard expr;` (M2 edition): explicitly discards the value of an
    /// expression in a statement position (RFC 0007 REQ-002).
    Discard {
        /// Location of the `discard` keyword.
        kw_loc: Location,
        /// The discarded expression.
        expr: Expr,
    },
    /// An expression statement: `print(...);` or a call `f(...);`.
    Expr {
        /// The expression.
        expr: Expr,
    },
    /// A nested block used as a statement.
    Block(Block),
}

/// Unary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    /// Arithmetic negation `-`.
    Neg,
    /// Logical negation `!`.
    Not,
}

/// Binary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`
    Rem,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `&&`
    And,
    /// `||`
    Or,
}

impl BinOp {
    /// Returns the source spelling of the operator.
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::And => "&&",
            BinOp::Or => "||",
        }
    }
}

/// An expression with its start location and the bytes it was parsed from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    /// The expression form.
    pub kind: ExprKind,
    /// Location of the expression's first token.
    pub location: Location,
    /// The half-open byte span the expression covers, from its first token to
    /// the end of its last token, so a repair action can replace exactly this
    /// expression in the source text.
    pub span: Span,
}

/// One named field initializer in a record construction (M2 edition).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldInit {
    /// The written field name.
    pub name: String,
    /// Location of the field name token.
    pub name_loc: Location,
    /// The field value.
    pub value: Expr,
}

/// A pattern in a `match` arm (M2 edition).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    /// The pattern form.
    pub kind: PatternKind,
    /// Location of the pattern's first token.
    pub location: Location,
}

/// The different pattern forms (M2 edition, language.md).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternKind {
    /// `true` or `false`.
    Bool(bool),
    /// An integer literal, optionally negated with `-`.
    Int(i64),
    /// The wildcard pattern `_`.
    Wildcard,
    /// A case path pattern: `Variant::Case` or `Variant::Case(binding)`, or
    /// unqualified `Some(binding)` / `None` when `qualifier` is `None`.
    Case {
        /// Qualifier identifier (e.g. `Color` or `Option`), or `None`.
        qualifier: Option<String>,
        /// Location of the qualifier (or case name when unqualified).
        qualifier_loc: Location,
        /// Case name.
        case: String,
        /// Location of the case name token.
        case_loc: Location,
        /// Optional payload binding: (binding name, its location).
        binding: Option<(String, Location)>,
        /// Whether parentheses were written after the case name.
        parenthesised: bool,
        /// Location of `)` when parenthesised.
        close_loc: Option<Location>,
    },
}

/// One `match` arm (M2 edition): `pattern => block`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchArm {
    /// The arm pattern.
    pub pattern: Pattern,
    /// Location of the `=>` token.
    pub arrow_loc: Location,
    /// The arm body block.
    pub body: Block,
}

/// The different expression forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    /// An integer literal.
    Int(i64),
    /// `true` or `false`.
    Bool(bool),
    /// A string literal with its decoded bytes.
    Str(Vec<u8>),
    /// A variable reference.
    Var {
        /// The referenced name.
        name: String,
        /// Location of the name.
        name_loc: Location,
    },
    /// A call `name(args...)`.
    Call {
        /// The callee name.
        name: String,
        /// Location of the callee name.
        callee_loc: Location,
        /// Argument expressions in source order.
        args: Vec<Expr>,
        /// Location of the closing `)`.
        close_loc: Location,
    },
    /// A record construction `Name(field: value, ...)` (M2 edition).
    Construct {
        /// The record type name.
        name: String,
        /// Location of the type name.
        name_loc: Location,
        /// Field initializers in written order.
        fields: Vec<FieldInit>,
        /// Location of the closing `)`.
        close_loc: Location,
    },
    /// A field projection `base.field` (M2 edition).
    Field {
        /// The record value being projected.
        base: Box<Expr>,
        /// The field name.
        name: String,
        /// Location of the field name token.
        name_loc: Location,
    },
    /// A case construction `Qualifier::Case` or `Qualifier::Case(value)` (M2).
    Case {
        /// Qualifier identifier (e.g. `Color` or `Option`), or `None` for an
        /// unqualified `Some`/`None`.
        qualifier: Option<String>,
        /// Location of the qualifier token (or case token when unqualified).
        qualifier_loc: Location,
        /// The case name.
        case: String,
        /// Location of the case name token.
        case_loc: Location,
        /// Optional payload expression.
        value: Option<Box<Expr>>,
        /// Whether parentheses were written after the case name.
        parenthesised: bool,
        /// Location of `(` if parentheses were written.
        open_loc: Option<Location>,
        /// Location of `)` if parentheses were written.
        close_loc: Option<Location>,
    },
    /// A `match` expression (M2 edition): scrutinee and ordered arms.
    Match {
        /// The matched value.
        scrutinee: Box<Expr>,
        /// Location of the `match` keyword.
        kw_loc: Location,
        /// Arms in written order.
        arms: Vec<MatchArm>,
        /// Location of the closing `}` of the arm list.
        close_loc: Location,
    },
    /// A prefix unary operation.
    Unary {
        /// The operator.
        op: UnOp,
        /// Location of the operator token.
        op_loc: Location,
        /// The operand.
        operand: Box<Expr>,
    },
    /// A binary operation.
    Binary {
        /// The operator.
        op: BinOp,
        /// Location of the operator token.
        op_loc: Location,
        /// Left operand.
        lhs: Box<Expr>,
        /// Right operand.
        rhs: Box<Expr>,
    },
    /// A builtin `print(args...)` call.
    Print {
        /// Location of the `print` keyword.
        kw_loc: Location,
        /// Argument expressions in source order.
        args: Vec<Expr>,
    },
    /// A parenthesised expression. Kept in the tree so that rules about
    /// "directly an argument" remain syntactic.
    Paren(Box<Expr>),
    /// An `if` expression used in a value position (M2 edition):
    /// `if cond { ... } else { ... }`, with an optional `else` for a
    /// statement-like use. The `else` block is boxed because a block holds
    /// a tail expression.
    If {
        /// Conditions paired with their branch blocks, in order.
        branches: Vec<(Expr, Block)>,
        /// The final `else` block, if present.
        else_block: Option<Box<Block>>,
    },
    /// A block expression used in a value position (M2 edition, RFC 0007
    /// REQ-001): `{ ... tail }` whose tail is the block's value. Boxed
    /// because a block holds a tail expression.
    Block(Box<Block>),
    /// A postfix `operand?` propagation expression (M2 edition): unwraps
    /// `Ok` to its payload or returns `Err` from the enclosing function.
    Propagate {
        /// The operand of `?`, which must have type `Result<T, E>`.
        operand: Box<Expr>,
        /// Location of the `?` token.
        q_loc: Location,
    },
}
