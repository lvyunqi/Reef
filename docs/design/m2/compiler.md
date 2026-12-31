# M2 compiler design

[Design 0004](../0004-m2-library-and-client.md) · Draft for review.
Keep the Rust workspace and Cranelift AOT backend. Share source handling,
name resolution, typed facts and rendering across entry points. Add data
at the earliest stage that can establish it. Preserve M1 behavior with
paired fixtures as the representation changes.

## Ownership of facts

| Stage today | Proposed output | Consumer and invariant |
| --- | --- | --- |
| [Driver](../../../compiler/src/driver.rs) | Edition, command, root, immutable file snapshots and ordered graph | All phases see the same bytes in one invocation |
| [Lexer](../../../compiler/src/lexer.rs) | Tokens with UTF-8 byte spans, line index, retained trivia for formatting | Recover scalar columns independently of byte length |
| [Parser](../../../compiler/src/parser/mod.rs) and [AST](../../../compiler/src/ast.rs) | Node IDs, type syntax, expression blocks, patterns, delimited lists | Grouping and punctuation remain available to diagnostics. Parsing never grants visibility. |
| [Declarations](../../../compiler/src/sema/check.rs) | Module table, declaration IDs, type constructors, signature modes and visibility | Identity before checking bodies, including mutual function recursion |
| [Checker](../../../compiler/src/sema/check/checker.rs) | Binding IDs, typed expressions, source origins, uses and match coverage | One resolution per reference, one declared type per live binding |
| [Flow](../../../compiler/src/sema/check/flow.rs) | Per-function control-flow graph and owner state on edges | Exactly one destination for each transfer, a cleanup plan per exit |
| [HIR](../../../compiler/src/hir.rs) | Resolved types, places, layout references, explicit evaluation and exit order | No unresolved path, pattern or implicit ownership operation reaches code generation |
| [Code generation](../../../compiler/src/codegen.rs) | Per-module objects and a single shared runtime object | Stable symbols, deterministic ordering, checked offsets, ordered calls |
| [Linker](../../../compiler/src/link.rs) | Ordered object list and temporary executable | Validate and atomically replace only after all inputs and cleanup succeed |
| [Diagnostics](../../../compiler/src/diag.rs) | Typed cause, source spans, optional repair plan, rendered message | The same fact feeds text, JSON, inspection and repair validation |

### From source to a checked body

1. Use a `FileId` into one source snapshot and half-open byte spans
   `[start,end)` on token boundaries. A zero-width span at EOF is legal.
   Track opening and closing tokens separately. Derive one-based lines and
   Unicode scalar columns through a line-start table. Retain the original
   path for traps. A syntax tree with recovery holes can serve inspection
   only.
2. Parse common M1 syntax once with an edition argument. Isolate list
   parsing from completion. Represent an unfinished list by delimiters,
   element index, separators and typed context if known. Fix the specific
   operand using operator rules, or the entire argument using the formal
   type. Never infer the latter from an inner operand.
3. Resolve the graph as in [the module rules](tools-and-builds.md#module-identity).
   Intern signatures before bodies. A `DefId` identifies one declaration in
   this snapshot. A durable symbol key is the logical module, declaration
   kind and name. Key locals by `BindingId`, independent of allocated slots.
   Resolve a `let` initializer before introducing its binding. Record reads,
   writes, moves and declaration spans in an indexed use list. Recovered
   unknowns stay unknown.
4. Use syntax types until resolution. Intern semantic types by identity and
   arguments in a type table. Keep scalar operator rules in one place.
   Replace the current use of `Unit` as an equality sentinel with an
   operand rule such as `Exact(Int)` or `SameComparable`. Represent
   divergence as a control-flow property. Neither unknown nor divergent
   is a storable type.
5. Check calls in order of callee, arity, formal modes and expressions
   left to right. Validate the subject, patterns, coverage and arm types.
   Preserve every operator's own span. Record whether the parent consumes
   the result separately from child uses. Even a discarded call consumes
   its arguments.
6. Construct a graph with explicit branch, loop, early return, propagation
   and trap edges. Analyze moves and loans on this graph using the
   [resource state table](ownership.md#transfers-and-control-flow).
   Publish diagnostics only after a fixed point. Reuse facts for diagnostics
   and lowering, including incomplete paths where facts are known.

A name-use query reads the use list of the resolved binding. A same-spelled
binding in another scope has a different entry. Keep spelling only for
display. In an invalid declaration, build a best-effort local scope for
help without emitting later errors. Track visits in a test for 50, 100,
200 and 400 used bindings. Review growth of visits independently of timing.

### Lowering a fallible call

For `let q = parse_quantity(text)?;` with a live local `buf` and a
following `return Result::Ok(value(q));` the essential edges are

```text
entry   r = call parse_quantity(text)
        switch tag(r) -> success, failure
success q = take_ok(r)
        t = call value(q)
        write_ok(return_slot, t)
        jump cleanup
failure e = take_err(r)
        write_err(return_slot, e)
        jump cleanup
cleanup release(buf)
        return
```

A moved buffer inside the returned success value would instead be absent
from that edge's release list. Shared cleanup blocks require identical
live obligations or explicit live flags. An arithmetic trap has no ordinary
cleanup successor. Calls to view producers extend the originating loan to
the consuming call. Preserve short-circuit edges when lowering `?` inside
an operand. Run a verifier over typed blocks in tests before generating IR.
Check that every reachable block terminates, every placed value has its
type's layout, each access is live and cleanup cannot consume a transferred
owner.

## Private layout and calling convention

This candidate layout is internal to a Linux x86-64 compiler build. It has
no C or persisted data compatibility guarantee. Reuse the existing i64
scalar convention initially.

| Kind | Representation | Example |
| --- | --- | --- |
| `Int`, `Bool` | One 8-byte word. Bool holds only 0 or 1. | `Quantity` also occupies 8 bytes. |
| Unit | No slot | Effect-only function has no return word |
| Record, Array | Declared field order with natural padding, or constant element stride | Two Int fields occupy 16 bytes |
| Variant, Option, Result | 8-byte zero-based declaration-order tag followed by space for the largest payload, rounded to alignment | `ParseError` is 8 bytes. `Result<Quantity, ParseError>` is 16 bytes. |
| `Str`, `Bytes`, `Slice<T>` | Address and length in bytes for text and bytes, in elements for a slice | Empty view has zero length. No dereference. |
| `String`, `ByteBuffer`, `Vec<T>` | Address, initialized length and capacity in matching units | 24 bytes. Only initialized storage is readable. |

Use checked arithmetic for sizes, offsets and stride. Reject a recursive
layout at the edge that closes the cycle and an unrepresentable layout at
its type. Cap alignment at 8 for these types. Tag order for built-ins is
`None, Some` and `Ok, Err`. Initialize padding and inactive payload bytes
to zero before copying aggregate storage. Never inspect or destroy an
inactive payload. Avoid machine-word assumptions in semantic checking.

Pass scalars directly. Pass a copied aggregate via caller-owned temporary
storage and an owning argument by transferring its storage obligation.
Shared and exclusive parameters carry a pointer to the original place.
Views pass address and length. Return aggregates via a hidden destination
owned by the caller. Keep runtime helpers and symbol names versioned with
the target layout. No pointers or compiler IDs appear in public source.
Choose a deterministic module order, sort emitted instances by their stable
keys and keep error locations in their originating module.

### Generic functions

Start with one type parameter bounded by `Copy` on a function. No implicit
numeric operations, interface lookup, user bounds or generic type definitions.
Infer by structural agreement of all argument types, with no inference from
the return position. A call without a unique substitution fails. Example

```text
fn choose<T: Copy>(left: T, right: T, first: Bool) -> T {
    if first { left } else { right }
}
```

Implementation boundary: Non-`T` subexpressions nested inside `T`-dependent positions (for example a
concrete block tail inside `if b { ... } else { t }` or an argument inside
`Option::Some(...)`) likewise delegate to `PlainBridge` once `plain_expr_ok`
proves they reference no `T` binding and call no template, and `Specializer`
uses `TypeId` solely as the monomorphization cache key while retaining the
original `Type` (and source locations) for AST substitution. generic templates go through a definition-site
`Copy`-bound precheck (`sema/check/generic.rs` and `sema/check/generic/bound.rs`)
and structural `T` inference, then each reachable `(template, T)` instance is
expanded into a concrete AST function and re-checked by the ordinary semantic
checker (`sema/check.rs`), which produces the HIR with typed `FunctionId` call
edges. Symbolic `T` unification,
`Copy`-substitution validation and shared call-argument inference live in
`sema/check/generic/unify.rs`, and concrete AST instance expansion plus
internal instance-name isolation live in `sema/check/generic/rewrite.rs`. All three `T`-inference consumers — expression typing
(`infer_template_return_type`), template-definition call validation and AST
instance rewriting — share one symbolic unifier (`Specializer::infer_template_call`),
so caller-`T` arguments are unified symbolically rather than skipped or probed
against `Int`, and template calls never emit instances during definition
checking. Templates also reuse `infer_template_call` to check argument shapes,
arity (`E1103`), concrete non-`T` argument types (`E1101`), unit arguments and
non-`Copy` substitutions before any expansion. Non-branch concrete subexpressions
inside templates (`let`/`assign`/`return` concrete types, unary/binary operands,
`print` arguments, field projections, record construction and plain function
calls) reuse the ordinary checker's operand rules and diagnostic builders
(`sema/check/generic/concrete.rs`, with the expression precheck walk in
`sema/check/generic/expr.rs` and bound rules in `generic/bound.rs`) even when
the template is never called; `print` in non-unit value positions reports `E1111`
(with argument errors checked first and parenthesised help tracked), and
postfix `?` uses the same operand type and `Context::PropagateResult` rules
(`E1021` for untyped `Option` constructors, `E1132` for non-`Result` operands),
carrying the ordinary position `Context` (including operand-cut and untyped
branch-tail prose-only rules so partial `Replace` edits are not emitted);
statement-like and value-position `if`/`match`/block rules (`else` presence,
branch discard `E1112` versus value joins `E1113`/`E1114`/`E1129`/`E1105`,
branch-tail `Result` positions, `match` scrutinee and `?` operand types) share
a single context model (`sema/check/generic/branch.rs` carries both the
position `Context` and `ResultUse` through value blocks and continuing branch
tails, and exposes `Specializer::check_operand_htype` so unary, binary, `print`,
`?` and `match` positions obtain an operand's concrete `HType` from the same
walker; `sema/check/generic/stmts.rs` handles implicit discard and explicit
`discard expr;`); `return` operands, function tails and annotated/unannotated
`let` unit initializers share `sema/check/generic/returns.rs` constructors
(`type_mismatch_in_return`, `type_mismatch_in_tail`,
`unit_where_value_parenthesised`) and the template's `BodySummary`, and
`concrete.rs` routes binary operand types through `check_binary_operand_types`; bare/missing return (`E1107`), unit return or
`let` initializers (`E1105`/`E1111`) and postfix `?` operand/enclosing/error-domain
rules (`E1132`–`E1134`) are shared through `sema/check/generic/returns.rs`;
`Result` constructor context (`E1135`) and concrete `Result` exit
(`E1130`/`E1131`) rules are shared through `sema/check/generic/results.rs`,
and `Option` case context rules (`E1021`/`E1017`) through
`sema/check/generic/options.rs`;
`let` duplicate/parameter-shadowing (`E1009`), immutable or parameter assignment
(`E1106`), non-variable targets/references and case-constructor path/payload-shape
rules are shared through `sema/check/generic/bindings.rs` (templates track
`mutable`/`parameter` in precheck `Env` bindings). Remaining template-specific
rules are only `Copy`-bound prohibitions on `T` (operators, `print`, `?`, field
access, direct `T` scrutinee, `T`/`Option<T>` branch and annotation consistency).
Positions and subexpressions that do not reference symbolic `T` locals or
call generic templates are delegated directly to short-lived ordinary
`Checker` instances (`sema/check/checker/plain_bridge.rs`, bridged via
`sema/check/generic/bridge.rs` while preserving enclosing `let` scope
boundaries, `mutable` and `parameter` flags and `BodySummary`), so non-`T`
code inside templates runs the exact `infer_with_use`, `expected`,
`expected_let_init`, `expected_tail`, `return_value`, `discard_block` and
statement rules rather than a parallel implementation. Positions whose
expected type involves symbolic `T` carry `Context::SymbolicParam(ResultUse)`
(never `Context::ConsumeResult`, which is reserved for `match` scrutinee and
`?` operand consumption) so `Result` exit modes forward the outer `ResultUse`
and `Option::None`/`Some` constructor context does not leak into `match` or `?`
operands. Differential
execution tests comparing generic instances against handwritten
specializations (`compiler/tests/cross_feature_differential.rs`) and
plain-versus-template diagnostic comparisons guard these boundaries.

`choose(1, 2, true)` and `choose(false, true, false)` give two instances.
Repeated calls with the same type in the same graph reuse the same instance.
Reject mixed types, a `String` substitution and type-changing recursion.
Require an acyclic generic call graph for this slice. Check the generic
body under its bound once. Each reachable substitution gets one emitted
instance in a separate object keyed by definition, body and concrete layouts.
The defining module supplies private helper dependencies. Compare with two
hand-written scalar functions on the same calls, including one unused
candidate. Record generated bytes and distinct instance counts.

### Resource limits to validate before adoption

Retain the M1 512-level syntax budget and 1024 formal parameters. Charge
each new expression, pattern or type wrapper once along its path. Test
the last accepted and first rejected level. Proposed additional limits are
1024 modules, 1024 fields or cases per type, 65535 array elements, 64 KiB
per inline value and 1024 distinct generic instances per graph. Reject the
first item beyond a limit before allocating its expanded representation.
Walk import and layout graphs iteratively. Budget the total function frame
separately, including temporaries and outgoing arguments. Measure backend
frame size and stack behavior before fixing a frame cap. A per-value
limit alone cannot bound recursion or a whole frame.

## Diagnostic policy

Symbolic names below are test labels. Reserve numeric codes only in an
accepted registry change. Existing M1 codes keep their meanings. Use
a stable primary token, optional related locations and a structured cause.

| Label | Primary token | Distinguishing fact or repair |
| --- | --- | --- |
| `ImportCycle` / `PrivateItem` | Closing import / inaccessible segment | Ordered path back to origin / defining module |
| `RecursiveLayout` / `LimitExceeded` | Cycle-closing type / first excess item | Full type path / actual limit |
| `DuplicateBinding` | New name | Prior binding and different-name suggestion |
| `MissingField` / `FieldOrder` | Constructor close / first displaced name | List missing names / preserve expression effects |
| `MissingArms` / `RedundantArm` | `match` / later pattern | Declared-order omissions / covering arm |
| `BranchType` / `MissingElse` | Conflicting tail / `if` | Expected type and first determining branch |
| `UnusedResult` / `ErrorDomain` | Producer / `?` | Match or propagate / name both error domains |
| `MovedValue` / `ConflictingLoan` | Later use / second access | Move site or predecessor / live loan origin |
| `EscapingView` / `WrongMode` | Escaping expression / argument start | Shorter scope or explicit copy / declared mode |
| `BoundFailed` / `CannotInfer` | Type-determining argument / constructor | Actual type and required bound / missing expected type |

Select the first error deterministically within each invocation. Resolve
usage, input and syntax during graph discovery, then declarations and
layout, then body typing, then ownership. Check modules in dependency order
and declarations in source order within each pass. Order flow errors by
source start and then registry code. Render through the existing first-error
path for a build. A clean build and a cache hit use identical ordering.

Adopt the [structured repair proposal](../0003-structured-repair-actions.md)
incrementally. An internal plan identifies the node, span, action, expected
type and applicability. Deduplicate by target and action. Render English
after the plan is complete. Recheck the emitted edits on the same source
snapshot, including Unicode and CRLF. A missing terminator before a known
brace can be mechanical. Choosing a handler, moving a declaration across a
loop or duplicating a call needs intent and stays advisory. An action-free
explanation is preferable to an edit that changes execution silently.
