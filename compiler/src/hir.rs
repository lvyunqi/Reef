//! Typed intermediate representation produced by the type checker.
//!
//! Every expression in this tree has a type and every variable reference
//! names a slot allocated for the function it belongs to. Slots are numbered
//! per function: parameters take the first slots, in declaration order, and
//! each `let` allocates the next free slot. Shadowing therefore needs no
//! special handling: the newest binding simply has a new slot.
//!
//! Beside the slots, each function lists its resolved binding uses: every
//! parameter and `let` declaration, every read and every assignment, each
//! with the `BindingId` it resolves to and the location of the name. A
//! `BindingId` names the declaration itself and does not follow the slot
//! numbering, so a shadowing binding has its own id.

use crate::ast::{BinOp, UnOp};
use crate::diag::Location;

/// A type in the intermediate representation. `Unit` is the type of a block
/// or statement that produces no value.
#[derive(Debug, Clone, Copy)]
pub enum HType {
    /// The 64-bit signed integer type.
    Int,
    /// The boolean type.
    Bool,
    /// The type of expressions that produce no value.
    Unit,
    /// A nominal record type, carrying its resolved declaration and layout.
    Record(&'static RecordType),
    /// A nominal closed variant type (or built-in `Option<T>`), carrying its
    /// resolved declaration and layout (M2 edition).
    Variant(&'static VariantType),
}

// Nominal `RecordType` and `VariantType` values are interned canonically
// (`intern_record_layout` / `intern_variant_layout`), so pointer identity is
// semantic equality. Comparing pointers avoids walking shared layout DAGs
// exponentially and keeps `HashMap<HType, _>` lookups constant time.
impl PartialEq for HType {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (HType::Int, HType::Int) | (HType::Bool, HType::Bool) | (HType::Unit, HType::Unit) => {
                true
            }
            (HType::Record(a), HType::Record(b)) => std::ptr::eq(*a, *b),
            (HType::Variant(a), HType::Variant(b)) => std::ptr::eq(*a, *b),
            _ => false,
        }
    }
}

impl Eq for HType {}

impl std::hash::Hash for HType {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        match self {
            HType::Int => std::hash::Hash::hash(&0_u8, state),
            HType::Bool => std::hash::Hash::hash(&1_u8, state),
            HType::Unit => std::hash::Hash::hash(&2_u8, state),
            HType::Record(r) => {
                std::hash::Hash::hash(&3_u8, state);
                std::hash::Hash::hash(&std::ptr::from_ref(*r), state);
            }
            HType::Variant(v) => {
                std::hash::Hash::hash(&4_u8, state);
                std::hash::Hash::hash(&std::ptr::from_ref(*v), state);
            }
        }
    }
}

/// One case of a resolved closed variant: its name, zero-based tag and
/// optional payload type (M2 edition).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VariantCase {
    /// Case name (e.g. `Red`, `Some`).
    pub name: &'static str,
    /// Zero-based declaration-order tag (`None` is 0 and `Some` is 1 for `Option`).
    pub tag: u32,
    /// Payload type when the case carries one value.
    pub payload: Option<HType>,
}

/// A resolved closed variant type: its name, cases, size, alignment and a
/// sample value for diagnostic help.
///
/// For `Option<T>`, `name` is `Option<T>`, `builtin` is `true` and
/// `inner` holds `T`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VariantType {
    /// Display name of the type, such as `Color` or `Option<Int>`.
    pub name: &'static str,
    /// Cases in declaration order (or `[None, Some]` for `Option`).
    pub cases: &'static [VariantCase],
    /// Size of one value in bytes: 8-byte tag + largest payload area.
    pub size: u32,
    /// Alignment in bytes (always 8 in M2).
    pub align: u32,
    /// A sample value for help sentences, such as `Color::Red` or `Option::None`.
    pub sample: &'static str,
    /// Set for the built-in `Option<T>` instantiation.
    pub builtin: bool,
    /// For a built-in sum type constructor, its source qualifier (`"Option"`
    /// or `"Result"`); `None` for user-declared variants.
    pub builtin_name: Option<&'static str>,
}

impl VariantType {
    /// The case named `name`, if declared by this variant.
    pub fn case(&self, name: &str) -> Option<&'static VariantCase> {
        let cases: &'static [VariantCase] = self.cases;
        cases.iter().find(|case| case.name == name)
    }

    /// The case at zero-based tag `tag`, if present.
    pub fn case_by_tag(&self, tag: u32) -> Option<&'static VariantCase> {
        let cases: &'static [VariantCase] = self.cases;
        cases.get(tag as usize)
    }

    /// The qualifier written before `::` for this variant's cases
    /// (`"Option"` for `Option<T>`, `"Result"` for `Result<T, E>`, or the
    /// declared variant name).
    pub fn qualifier(&self) -> &str {
        self.builtin_name.unwrap_or(self.name)
    }

    /// Whether this variant is a built-in `Result<T, E>` instantiation.
    pub fn is_result(&self) -> bool {
        self.builtin_name == Some("Result")
    }
}

/// One field of a nominal record type: its name, type and byte offset within
/// the record value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecordField {
    /// The declared field name.
    pub name: &'static str,
    /// The field's type.
    pub ty: HType,
    /// The field's byte offset within the record value.
    pub offset: u32,
}

/// A resolved nominal record type: its name, fields, computed layout and a
/// sample constructor for diagnostic help.
///
/// The checker builds one value per declared record and shares it by
/// `'static` reference through every type and expression that names it, so
/// `Copy` types carry the full declaration without a lookup table. Two
/// records are equal only when their names and layouts agree, which keeps
/// same-shaped records distinct.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RecordType {
    /// The declared record name.
    pub name: &'static str,
    /// Fields in declaration order.
    pub fields: &'static [RecordField],
    /// Total size of one record value in bytes, including any padding.
    pub size: u32,
    /// Alignment of a record value in bytes.
    pub align: u32,
    /// A sample constructor of this type, such as `Point(x: 0, y: 0)`.
    pub sample: &'static str,
}

impl HType {
    /// Returns the source spelling used in diagnostics.
    pub fn name(self) -> &'static str {
        match self {
            HType::Int => "Int",
            HType::Bool => "Bool",
            HType::Unit => "()",
            HType::Record(record) => record.name,
            HType::Variant(variant) => variant.name,
        }
    }

    /// The type an operator produces from its operands, shared by the parser's
    /// syntactic view and the type checker, so the two cannot disagree.
    pub fn binary_result(op: BinOp) -> Self {
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => HType::Int,
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => HType::Bool,
        }
    }

    /// The type a unary operator produces: `-` yields `Int` and `!` yields
    /// `Bool`.
    pub fn unary_result(op: UnOp) -> Self {
        match op {
            UnOp::Neg => HType::Int,
            UnOp::Not => HType::Bool,
        }
    }

    /// The operand type a unary operator requires: `-` needs `Int` and `!`
    /// needs `Bool`.
    pub fn unary_operand(op: UnOp) -> Self {
        match op {
            UnOp::Neg => HType::Int,
            UnOp::Not => HType::Bool,
        }
    }

    /// The operand rule of a binary operator, replacing the historical
    /// `HType::Unit` sentinel with an explicit rule:
    /// - arithmetic and ordering: `Exact(Int)`
    /// - logical `&&`/`||`: `Exact(Bool)`
    /// - equality `==`/`!=`: `SameComparable` (two equal `Int` or `Bool` operands)
    pub fn binary_operand_rule(op: BinOp) -> OperandRule {
        match op {
            BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Div
            | BinOp::Rem
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge => OperandRule::Exact(HType::Int),
            BinOp::And | BinOp::Or => OperandRule::Exact(HType::Bool),
            BinOp::Eq | BinOp::Ne => OperandRule::SameComparable,
        }
    }
}

/// Operand type rule of a binary operator, shared by the parser, name-use
/// analysis and the semantic checker (`docs/design/m2/compiler.md` step 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperandRule {
    /// Both operands must have exactly this type.
    Exact(HType),
    /// Both operands must have the same scalar value type (`Int` or `Bool`);
    /// the type comes from the operands, not a fixed operator constant.
    SameComparable,
}

impl OperandRule {
    /// Returns the fixed operand `HType` for `Exact` rules, or `None` for
    /// `SameComparable` where the operand types come from the operands.
    pub fn exact_type(self) -> Option<HType> {
        match self {
            OperandRule::Exact(ty) => Some(ty),
            OperandRule::SameComparable => None,
        }
    }
}

/// A checked program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Functions in source order.
    pub functions: Vec<Function>,
}

/// Identifies one binding by its declaration site in a function, independent
/// of the slot code generation allocates for it. Two bindings with the same
/// spelling in different scopes have different ids, and a shadowing `let`
/// gets a new id rather than reusing the one it hides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BindingId(
    /// Zero-based index of the binding in its function: parameters first, in
    /// declaration order, then each `let` in the order it is checked.
    pub u32,
);

/// What one resolved use of a binding does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingUseKind {
    /// The declaration introducing the binding: a parameter or a `let`.
    Declare,
    /// A read of the binding's value.
    Read,
    /// An assignment to the binding.
    Write,
}

/// Semantic type identity handle backed by a canonical interned [`HType`].
///
/// Two `TypeId` values are equal (and hash equally) if and only if they denote
/// the same semantic type layout: `Int`, `Bool`, `Unit`, or a canonically
/// interned `RecordType` / `VariantType` layout pointer. Callers key type
/// tables, generic instance caches and memoization sets by `TypeId` instead
/// of formatting type names into strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypeId(HType);

impl TypeId {
    /// Wraps a resolved semantic type as its canonical identity handle.
    pub fn of(ht: HType) -> Self {
        Self(ht)
    }

    /// Unwraps the underlying `HType` for layout and codegen queries.
    pub fn htype(self) -> HType {
        self.0
    }
}

impl From<HType> for TypeId {
    fn from(ht: HType) -> Self {
        Self::of(ht)
    }
}

/// Identifier of a checked function in [`Program::functions`].
///
/// Distinct from slot numbers, `BindingId` and raw slice indices so call
/// edges are typed as function references from the checker through HIR and
/// resource analysis to code generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FunctionId(pub u32);

impl FunctionId {
    /// Creates a `FunctionId` from a position in `Program::functions`.
    pub fn new(index: usize) -> Self {
        Self(u32::try_from(index).expect("function index fits in u32"))
    }

    /// Returns the position in `Program::functions` for slice lookup.
    pub fn index(self) -> usize {
        usize::try_from(self.0).expect("u32 fits in usize")
    }
}

/// One resolved use of a binding in a checked function: which binding it
/// names, what the use does, and where the name sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingUse {
    /// The binding this use resolves to.
    pub binding: BindingId,
    /// What the use does.
    pub kind: BindingUseKind,
    /// Location of the name at this use.
    pub location: Location,
}

/// A checked function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// The declared name.
    pub name: String,
    /// Parameter types in declaration order.
    pub param_types: Vec<HType>,
    /// The return type; `Unit` when no return type is declared.
    pub return_type: HType,
    /// The body.
    pub body: Block,
    /// Number of variable slots the function needs.
    pub slot_count: u32,
    /// Whether the body can complete normally, used by code generation to
    /// decide whether the final path needs a value.
    pub completes_normally: bool,
    /// How many distinct bindings the function declares.
    pub binding_count: u32,
    /// Every resolved use of a binding in source order: each parameter and
    /// `let` declaration, each read and each assignment. A use that failed to
    /// resolve is reported as a diagnostic and has no entry.
    pub uses: Vec<BindingUse>,
}

/// A checked block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Statements in source order.
    pub statements: Vec<Stmt>,
    /// The tail expression, if the block has one.
    pub tail: Option<Expr>,
}

/// A checked statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    /// Bind a value to a fresh slot.
    Let {
        /// The slot allocated for the new binding.
        slot: u32,
        /// Whether the binding was declared with `let mut`.
        mutable: bool,
        /// The initializer.
        init: Expr,
    },
    /// Store a value into an existing mutable slot.
    Assign {
        /// The slot to store into.
        slot: u32,
        /// The value.
        value: Expr,
    },
    /// An `if` chain.
    If {
        /// Conditions paired with their blocks.
        branches: Vec<(Expr, Block)>,
        /// The final `else` block, if present.
        else_block: Option<Block>,
    },
    /// A `while` loop.
    While {
        /// The loop condition.
        cond: Expr,
        /// The loop body.
        body: Block,
    },
    /// A `loop` loop.
    Loop {
        /// The loop body.
        body: Block,
    },
    /// Return from the enclosing function.
    Return {
        /// The returned value; `None` returns unit.
        value: Option<Expr>,
    },
    /// Exit the innermost loop.
    Break,
    /// Continue the innermost loop.
    Continue,
    /// An explicit discard statement (M2 edition): matches the expression's
    /// value; the value is dropped and the expression's evaluation kept.
    Discard(Expr),
    /// An expression statement whose value is discarded.
    Expr(Expr),
    /// A nested block used as a statement.
    Block(Block),
}

/// A checked expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    /// The expression form.
    pub kind: ExprKind,
    /// The static type of the expression.
    pub ty: HType,
    /// Location of the expression's first token.
    pub location: Location,
}

/// The checked expression forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    /// An integer literal.
    Int(i64),
    /// A boolean literal.
    Bool(bool),
    /// A reference to the value in a slot.
    Var(u32),
    /// A call to the function with this id.
    Call {
        /// Identifier of the target function in [`Program::functions`].
        function: FunctionId,
        /// Arguments in evaluation order.
        args: Vec<Expr>,
    },
    /// A checked arithmetic or comparison operation.
    Binary {
        /// The operator.
        op: BinOp,
        /// Location of the operator token, used for trap messages.
        op_location: Location,
        /// Left operand.
        lhs: Box<Expr>,
        /// Right operand.
        rhs: Box<Expr>,
    },
    /// A checked unary operation.
    Unary {
        /// The operator.
        op: UnOp,
        /// Location of the operator token, used for trap messages.
        op_location: Location,
        /// The operand.
        operand: Box<Expr>,
    },
    /// A builtin `print` call.
    Print {
        /// Arguments in evaluation order.
        args: Vec<PrintArg>,
    },
    /// A checked `if` expression (M2 edition) whose continuing branches
    /// join into one value.
    If {
        /// Conditions paired with their blocks, in order.
        branches: Vec<(Expr, Block)>,
        /// The final `else` block, if present.
        else_block: Option<Box<Block>>,
    },
    /// A checked block expression (M2 edition): its statements run in their
    /// own scope and its tail expression is the block's value.
    Block(Box<Block>),
    /// A record construction (M2 edition): field values in declaration order.
    Construct {
        /// The constructed record type and its layout.
        record: &'static RecordType,
        /// Field values in declaration order.
        args: Vec<Expr>,
    },
    /// A field projection of a record value (M2 edition).
    Field {
        /// The record value.
        base: Box<Expr>,
        /// Byte offset of the field within the record.
        offset: u32,
    },
    /// A case construction of a closed variant (M2 edition).
    VariantCase {
        /// The constructed variant type.
        variant: &'static VariantType,
        /// Zero-based tag of the case.
        tag: u32,
        /// Optional payload value.
        payload: Option<Box<Expr>>,
    },
    /// A checked `match` expression (M2 edition).
    Match {
        /// The scrutinee, evaluated once.
        scrutinee: Box<Expr>,
        /// Arms in written order.
        arms: Vec<MatchArm>,
        /// Whether control can continue after the match (at least one arm
        /// completes normally).
        completes: bool,
    },
    /// A postfix `?` propagation (M2 edition): evaluates the operand once;
    /// tag 0 (`Ok`) continues with the payload of type `expr.ty`, tag 1
    /// (`Err`) returns early from the enclosing function with the error
    /// payload type `error_ty`.
    Propagate {
        /// The `Result<T, E>` operand.
        operand: Box<Expr>,
        /// The failure payload type `E` (payload of tag 1).
        error_ty: HType,
    },
}

/// How a checked `match` arm is selected at run time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchSelector {
    /// A variant tag.
    Tag(u32),
    /// A `Bool` scrutinee value (false = 0, true = 1).
    Bool(bool),
    /// An `Int` literal value.
    Int(i64),
    /// The final wildcard arm on `Int`.
    Wildcard,
}

/// One checked arm of a `match` expression (M2 edition).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchArm {
    /// Which values select this arm.
    pub selector: MatchSelector,
    /// For a payload binding pattern, the slot and type of the arm local.
    pub binding: Option<(u32, HType)>,
    /// The arm body.
    pub body: Block,
}

/// One argument of `print`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintArg {
    /// A string literal, contributing its bytes.
    Str(Vec<u8>),
    /// An `Int` or `Bool` expression, formatted at run time.
    Expr(Expr),
}
