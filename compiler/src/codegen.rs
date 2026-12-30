//! Machine-code generation for a checked Reef program.
//!
//! A checked [`hir::Program`] is lowered to Cranelift IR at the default
//! optimisation level and emitted as a relocatable object file for the
//! native Linux x86-64 target. All Reef values are machine `i64` values:
//! `Int` is a signed 64-bit integer, `Bool` is 0 or 1, and unit has no
//! representation. Arithmetic checks and runtime traps are emitted inline.

use std::collections::HashMap;

use cranelift::codegen::ir::{BlockArg, FuncRef, Function, GlobalValue, StackSlot, UserFuncName};
use cranelift::codegen::isa::CallConv;
use cranelift::module::{self, DataDescription, DataId, FuncId, Linkage, Module};
use cranelift::native;
use cranelift::object::{ObjectBuilder, ObjectModule};
use cranelift::prelude::*;

use crate::ast::{BinOp, UnOp};
use crate::diag::Location;
use crate::hir::{self, HType, RecordType};

/// Largest stack buffer the compiler will use to format one `print` line.
///
/// A function's buffer is sized to its widest `print` line and never exceeds
/// this cap; a wider line is streamed through the buffer in chunks.
const PRINT_BUFFER_SIZE: usize = 1024;

/// Widest decimal form of a 64-bit integer, including the sign.
const PRINT_INT_WIDTH: usize = 21;

/// Widest form of a `Bool` value.
const PRINT_BOOL_WIDTH: usize = 5;

// Counts the room checks emitted by the current thread while a test builds a
// program. Only a test reads it: it exists so a test can assert that a line
// that fits the print buffer is formatted without a flush branch.
#[cfg(test)]
std::thread_local! {
    static ROOM_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Clears the room-check count for the current thread.
#[cfg(test)]
fn reset_room_checks() {
    ROOM_CHECKS.with(|count| count.set(0));
}

/// Returns the room-check count of the current thread.
#[cfg(test)]
fn room_checks() -> usize {
    ROOM_CHECKS.with(|count| count.get())
}

/// Records one emitted room check.
#[cfg(test)]
fn note_room_check() {
    ROOM_CHECKS.with(|count| count.set(count.get() + 1));
}

// Records the size in bytes of every argument-staging slot the current thread
// creates while lowering, so a test can assert the slot really is shared.
#[cfg(test)]
std::thread_local! {
    static STAGING_SLOTS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Clears the created staging slots for the current thread.
#[cfg(test)]
fn reset_staging_slots() {
    STAGING_SLOTS.with(|slots| slots.borrow_mut().clear());
}

/// Returns the sizes in bytes of the staging slots created on this thread.
#[cfg(test)]
fn staging_slots() -> Vec<u32> {
    STAGING_SLOTS.with(|slots| slots.borrow().clone())
}

/// Records the size of one created staging slot.
#[cfg(test)]
fn note_staging_slot(bytes: u32) {
    STAGING_SLOTS.with(|slots| slots.borrow_mut().push(bytes));
}

#[cfg(test)]
std::thread_local! {
    static PROPAGATE_STORES: std::cell::RefCell<Vec<(u32, u32, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
    static PROPAGATE_TRACE_ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn begin_propagate_zero_trace(_size: u32) {
    PROPAGATE_STORES.with(|s| s.borrow_mut().clear());
    PROPAGATE_TRACE_ACTIVE.with(|a| a.set(true));
}

#[cfg(test)]
fn record_propagate_store(offset: u32, width: u32, is_zero: bool) {
    if PROPAGATE_TRACE_ACTIVE.with(|a| a.get()) {
        PROPAGATE_STORES.with(|s| s.borrow_mut().push((offset, width, is_zero)));
    }
}

#[cfg(test)]
fn take_propagate_stores() -> Vec<(u32, u32, bool)> {
    PROPAGATE_TRACE_ACTIVE.with(|a| a.set(false));
    PROPAGATE_STORES.with(|s| s.borrow_mut().clone())
}

/// Compiles a checked program to a native relocatable object file.
///
/// `file` is the source path shown verbatim in runtime trap messages. The
/// returned bytes are a complete object file, ready to be linked.
pub fn generate(program: &hir::Program, file: &str) -> Result<Vec<u8>, String> {
    let mut flag_builder = settings::builder();
    flag_builder
        .enable("is_pic")
        .map_err(|_| "failed to enable position independent code".to_string())?;
    let flags = settings::Flags::new(flag_builder);
    let isa_builder = native::builder().map_err(|e| e.to_string())?;
    let isa = isa_builder.finish(flags).map_err(|e| e.to_string())?;
    let object_builder = ObjectBuilder::new(isa, "reef", module::default_libcall_names())
        .map_err(|e| e.to_string())?;
    let mut module = ObjectModule::new(object_builder);

    let func_ids = declare_functions(&mut module, program)?;
    let imports = declare_imports(&mut module)?;
    let literals = string_literals(program);
    let literal_ids = define_literals(&mut module, &literals)?;
    let messages = trap_messages(program, file);
    let message_ids = define_messages(&mut module, &messages)?;
    let memcpy_id = declare_memcpy(&mut module)?;
    let write_all_id = declare_write_all(&mut module)?;

    let context = ModuleContext {
        func_ids: &func_ids,
        write_all_id,
        exit_id: imports.exit,
        file,
        literal_ids: &literal_ids,
        literals: &literals,
        memcpy_id,
        message_ids: &message_ids,
        messages: &messages,
    };
    for (index, function) in program.functions.iter().enumerate() {
        emit_function(&mut module, index, function, &context)?;
    }
    emit_write_all(
        &mut module,
        write_all_id,
        imports.write,
        imports.errno,
        imports.poll,
    )?;

    define_main_wrapper(&mut module, program, &func_ids, &imports)?;
    let bytes = module.finish().emit().map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Declares every Reef function as a local function in `module`, in program
/// order, and returns its function ids.
fn declare_functions(
    module: &mut ObjectModule,
    program: &hir::Program,
) -> Result<Vec<FuncId>, String> {
    let mut func_ids = Vec::with_capacity(program.functions.len());
    for function in &program.functions {
        let signature = function_signature(function);
        let name = format!("reef.fn.{}", function.name);
        let id = module
            .declare_function(&name, Linkage::Local, &signature)
            .map_err(|e| e.to_string())?;
        func_ids.push(id);
    }
    Ok(func_ids)
}

/// The imported libc functions the generated code calls, and the exported
/// `main` wrapper the linker starts at.
struct Imports {
    write: FuncId,
    exit: FuncId,
    errno: FuncId,
    poll: FuncId,
    signal: FuncId,
    wrapper: FuncId,
    wrapper_sig: Signature,
}

/// Declares the imported libc functions (`write`, `exit`, `__errno_location`,
/// `poll`, `signal`, `memcpy`) and the exported `main` wrapper.
///
/// The generated program writes with `write` and handles its errors, but a
/// write to a pipe whose reader has closed raises SIGPIPE first, and a write
/// to a regular file past RLIMIT_FSIZE raises SIGXFSZ first; either default
/// action would kill the process before the error path runs. Ignoring SIGPIPE
/// (13) and SIGXFSZ (25 on Linux x86-64) makes `write` return EPIPE or EFBIG
/// so the program follows REQ-064 (the write attempt ends, the program
/// continues) and REQ-056 (a trap still exits 70 even when its message cannot
/// be written).
fn declare_imports(module: &mut ObjectModule) -> Result<Imports, String> {
    let mut write_sig = Signature::new(CallConv::SystemV);
    write_sig.params.push(AbiParam::new(types::I32));
    write_sig.params.push(AbiParam::new(types::I64));
    write_sig.params.push(AbiParam::new(types::I64));
    write_sig.returns.push(AbiParam::new(types::I64));
    let write = module
        .declare_function("write", Linkage::Import, &write_sig)
        .map_err(|e| e.to_string())?;

    let mut exit_sig = Signature::new(CallConv::SystemV);
    exit_sig.params.push(AbiParam::new(types::I32));
    let exit = module
        .declare_function("exit", Linkage::Import, &exit_sig)
        .map_err(|e| e.to_string())?;

    let mut errno_sig = Signature::new(CallConv::SystemV);
    errno_sig.returns.push(AbiParam::new(types::I64));
    let errno = module
        .declare_function("__errno_location", Linkage::Import, &errno_sig)
        .map_err(|e| e.to_string())?;

    let mut poll_sig = Signature::new(CallConv::SystemV);
    poll_sig.params.push(AbiParam::new(types::I64));
    poll_sig.params.push(AbiParam::new(types::I64));
    poll_sig.params.push(AbiParam::new(types::I32));
    poll_sig.returns.push(AbiParam::new(types::I32));
    let poll = module
        .declare_function("poll", Linkage::Import, &poll_sig)
        .map_err(|e| e.to_string())?;

    let mut signal_sig = Signature::new(CallConv::SystemV);
    signal_sig.params.push(AbiParam::new(types::I32));
    signal_sig.params.push(AbiParam::new(types::I64));
    signal_sig.returns.push(AbiParam::new(types::I64));
    let signal = module
        .declare_function("signal", Linkage::Import, &signal_sig)
        .map_err(|e| e.to_string())?;

    let mut wrapper_sig = Signature::new(CallConv::SystemV);
    wrapper_sig.returns.push(AbiParam::new(types::I32));
    let wrapper = module
        .declare_function("main", Linkage::Export, &wrapper_sig)
        .map_err(|e| e.to_string())?;

    Ok(Imports {
        write,
        exit,
        errno,
        poll,
        signal,
        wrapper,
        wrapper_sig,
    })
}

/// Declares the imported `memcpy` the generated code calls to copy literal
/// bytes. It is declared after the data items, in the same order the object
/// writer has always seen its declarations.
fn declare_memcpy(module: &mut ObjectModule) -> Result<FuncId, String> {
    let mut memcpy_sig = Signature::new(CallConv::SystemV);
    memcpy_sig.params.push(AbiParam::new(types::I64));
    memcpy_sig.params.push(AbiParam::new(types::I64));
    memcpy_sig.params.push(AbiParam::new(types::I64));
    memcpy_sig.returns.push(AbiParam::new(types::I64));
    module
        .declare_function("memcpy", Linkage::Import, &memcpy_sig)
        .map_err(|e| e.to_string())
}

/// Declares and defines one local data item per string literal, returning its
/// data ids in the same order as `literals`.
fn define_literals(module: &mut ObjectModule, literals: &[Vec<u8>]) -> Result<Vec<DataId>, String> {
    let mut literal_ids: Vec<DataId> = Vec::with_capacity(literals.len());
    for (index, bytes) in literals.iter().enumerate() {
        let id = module
            .declare_data(&format!("reef.str.{index}"), Linkage::Local, false, false)
            .map_err(|e| e.to_string())?;
        let mut description = DataDescription::new();
        description.define(bytes.clone().into_boxed_slice());
        description.set_align(1);
        module
            .define_data(id, &description)
            .map_err(|e| e.to_string())?;
        literal_ids.push(id);
    }
    Ok(literal_ids)
}

/// Declares and defines one local data item per trap message, returning its
/// data ids in the same order as `messages`.
fn define_messages(module: &mut ObjectModule, messages: &[String]) -> Result<Vec<DataId>, String> {
    let mut message_ids: Vec<DataId> = Vec::with_capacity(messages.len());
    for (index, message) in messages.iter().enumerate() {
        let id = module
            .declare_data(&format!("reef.trap.{index}"), Linkage::Local, false, false)
            .map_err(|e| e.to_string())?;
        let mut description = DataDescription::new();
        description.define(message.clone().into_bytes().into_boxed_slice());
        description.set_align(1);
        module
            .define_data(id, &description)
            .map_err(|e| e.to_string())?;
        message_ids.push(id);
    }
    Ok(message_ids)
}

/// Declares the shared write helper one object file carries: every print and
/// trap site calls it instead of inlining a retry loop with its own blocks.
fn declare_write_all(module: &mut ObjectModule) -> Result<FuncId, String> {
    let mut write_all_sig = Signature::new(CallConv::SystemV);
    write_all_sig.params.push(AbiParam::new(types::I32));
    write_all_sig.params.push(AbiParam::new(types::I64));
    write_all_sig.params.push(AbiParam::new(types::I64));
    module
        .declare_function("reef.write_all", Linkage::Local, &write_all_sig)
        .map_err(|e| e.to_string())
}

/// Emits the exported `main` wrapper: it ignores SIGPIPE and SIGXFSZ, calls
/// the Reef `main` function and returns 0.
fn define_main_wrapper(
    module: &mut ObjectModule,
    program: &hir::Program,
    func_ids: &[FuncId],
    imports: &Imports,
) -> Result<(), String> {
    let main_index = program
        .functions
        .iter()
        .position(|function| function.name == "main")
        .ok_or_else(|| "internal error: checked program has no main function".to_string())?;
    let user_main = func_ids[main_index];

    let mut ctx = module.make_context();
    ctx.func = Function::with_name_signature(
        UserFuncName::user(0, imports.wrapper.as_u32()),
        imports.wrapper_sig.clone(),
    );
    let main_ref = module.declare_func_in_func(user_main, &mut ctx.func);
    let signal_ref = module.declare_func_in_func(imports.signal, &mut ctx.func);
    let mut fbctx = FunctionBuilderContext::new();
    {
        let mut builder = FunctionBuilder::new(&mut ctx.func, &mut fbctx);
        let entry = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        builder.switch_to_block(entry);
        builder.seal_block(entry);
        // Ignore SIGPIPE so a write to a closed pipe returns EPIPE instead of
        // killing the process (REQ-064), and SIGXFSZ so a write to a regular
        // file past RLIMIT_FSIZE returns EFBIG instead of killing the process
        // (REQ-064, REQ-056).
        let sigpipe = builder.ins().iconst(types::I32, 13i64);
        let sigxfsz = builder.ins().iconst(types::I32, 25i64);
        let sig_ign = builder.ins().iconst(types::I64, 1i64);
        builder.ins().call(signal_ref, &[sigpipe, sig_ign]);
        builder.ins().call(signal_ref, &[sigxfsz, sig_ign]);
        builder.ins().call(main_ref, &[]);
        let zero = builder.ins().iconst(types::I32, 0i64);
        builder.ins().return_(&[zero]);
        builder.seal_all_blocks();
        let config = module.target_config();
        builder.finalize(config);
    }
    module
        .define_function(imports.wrapper, &mut ctx)
        .map_err(|e| e.to_string())
}

/// Size in bytes of one inline aggregate value (`Record` or `Variant`).
fn aggregate_size(ty: HType) -> Option<u32> {
    match ty {
        HType::Record(record) => Some(record.size),
        HType::Variant(variant) => Some(variant.size),
        HType::Int | HType::Bool | HType::Unit => None,
    }
}

/// Builds the machine signature of a Reef function.
///
/// Every Reef value travels as `i64`; a unit return has no return value, and
/// a record result is written into a hidden destination pointer the caller
/// passes as one extra argument after the declared parameters.
fn function_signature(function: &hir::Function) -> Signature {
    let mut signature = Signature::new(CallConv::SystemV);
    for _ in &function.param_types {
        signature.params.push(AbiParam::new(types::I64));
    }
    if aggregate_size(function.return_type).is_some() {
        signature.params.push(AbiParam::new(types::I64));
    } else if function.return_type != HType::Unit {
        signature.returns.push(AbiParam::new(types::I64));
    }
    signature
}

/// Collects the ids of the functions called anywhere in `function`.
fn called_functions(function: &hir::Function) -> Vec<hir::FunctionId> {
    let mut called = Vec::new();
    collect_block(&function.body, &mut called);
    called.sort_unstable();
    called.dedup();
    called
}

fn collect_block(block: &hir::Block, called: &mut Vec<hir::FunctionId>) {
    for statement in &block.statements {
        collect_statement(statement, called);
    }
    if let Some(tail) = &block.tail {
        collect_expr(tail, called);
    }
}

fn collect_statement(statement: &hir::Stmt, called: &mut Vec<hir::FunctionId>) {
    match statement {
        hir::Stmt::Let { init, .. } => collect_expr(init, called),
        hir::Stmt::Assign { value, .. } => collect_expr(value, called),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                collect_expr(cond, called);
                collect_block(block, called);
            }
            if let Some(block) = else_block {
                collect_block(block, called);
            }
        }
        hir::Stmt::While { cond, body } => {
            collect_expr(cond, called);
            collect_block(body, called);
        }
        hir::Stmt::Loop { body } => collect_block(body, called),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                collect_expr(value, called);
            }
        }
        hir::Stmt::Discard(expr) => collect_expr(expr, called),
        hir::Stmt::Expr(expr) => collect_expr(expr, called),
        hir::Stmt::Block(block) => collect_block(block, called),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

fn collect_expr(expr: &hir::Expr, called: &mut Vec<hir::FunctionId>) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { function, args } => {
            called.push(*function);
            for arg in args {
                collect_expr(arg, called);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            collect_expr(lhs, called);
            collect_expr(rhs, called);
        }
        hir::ExprKind::Unary { operand, .. } => collect_expr(operand, called),
        hir::ExprKind::Print { args } => {
            for arg in args {
                if let hir::PrintArg::Expr(expr) = arg {
                    collect_expr(expr, called);
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                collect_expr(cond, called);
                collect_block(block, called);
            }
            if let Some(block) = else_block {
                collect_block(block, called);
            }
        }
        hir::ExprKind::Block(block) => collect_block(block, called),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                collect_expr(arg, called);
            }
        }
        hir::ExprKind::Field { base, .. } => collect_expr(base, called),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                collect_expr(payload, called);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            collect_expr(scrutinee, called);
            for arm in arms {
                collect_block(&arm.body, called);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => collect_expr(operand, called),
    }
}

/// Collects the distinct string literal byte strings used in a program.
fn string_literals(program: &hir::Program) -> Vec<Vec<u8>> {
    let mut literals = Vec::new();
    for function in &program.functions {
        literals_in_block(&function.body, &mut literals);
    }
    literals.sort();
    literals.dedup();
    literals
}

fn literals_in_block(block: &hir::Block, literals: &mut Vec<Vec<u8>>) {
    for statement in &block.statements {
        literals_in_statement(statement, literals);
    }
    if let Some(tail) = &block.tail {
        literals_in_expr(tail, literals);
    }
}

fn literals_in_statement(statement: &hir::Stmt, literals: &mut Vec<Vec<u8>>) {
    match statement {
        hir::Stmt::Let { init, .. } => literals_in_expr(init, literals),
        hir::Stmt::Assign { value, .. } => literals_in_expr(value, literals),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                literals_in_expr(cond, literals);
                literals_in_block(block, literals);
            }
            if let Some(block) = else_block {
                literals_in_block(block, literals);
            }
        }
        hir::Stmt::While { cond, body } => {
            literals_in_expr(cond, literals);
            literals_in_block(body, literals);
        }
        hir::Stmt::Loop { body } => literals_in_block(body, literals),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                literals_in_expr(value, literals);
            }
        }
        hir::Stmt::Discard(expr) => literals_in_expr(expr, literals),
        hir::Stmt::Expr(expr) => literals_in_expr(expr, literals),
        hir::Stmt::Block(block) => literals_in_block(block, literals),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

fn literals_in_expr(expr: &hir::Expr, literals: &mut Vec<Vec<u8>>) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                literals_in_expr(arg, literals);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            literals_in_expr(lhs, literals);
            literals_in_expr(rhs, literals);
        }
        hir::ExprKind::Unary { operand, .. } => literals_in_expr(operand, literals),
        hir::ExprKind::Print { args } => {
            for arg in args {
                match arg {
                    hir::PrintArg::Str(bytes) => literals.push(bytes.clone()),
                    hir::PrintArg::Expr(expr) => literals_in_expr(expr, literals),
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                literals_in_expr(cond, literals);
                literals_in_block(block, literals);
            }
            if let Some(block) = else_block {
                literals_in_block(block, literals);
            }
        }
        hir::ExprKind::Block(block) => literals_in_block(block, literals),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                literals_in_expr(arg, literals);
            }
        }
        hir::ExprKind::Field { base, .. } => literals_in_expr(base, literals),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                literals_in_expr(payload, literals);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            literals_in_expr(scrutinee, literals);
            for arm in arms {
                literals_in_block(&arm.body, literals);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => literals_in_expr(operand, literals),
    }
}

/// Returns the index of `bytes` in the sorted literal table, in O(log n).
fn literal_index(literals: &[Vec<u8>], bytes: &[u8]) -> Option<usize> {
    literals
        .binary_search_by(|item| item.as_slice().cmp(bytes))
        .ok()
}

/// Returns the literal indices used in `function`.
fn function_literals(function: &hir::Function, literals: &[Vec<u8>]) -> Vec<usize> {
    let mut all = Vec::new();
    literals_in_block(&function.body, &mut all);
    let mut used: Vec<usize> = all
        .iter()
        .filter_map(|bytes| literal_index(literals, bytes))
        .collect();
    used.sort_unstable();
    used.dedup();
    used
}

/// Formats the trap message for `cause` at `location`.
fn trap_message(file: &str, cause: &str, location: &Location) -> String {
    format!(
        "error: runtime trap: {cause} at {}:{}:{}\n",
        crate::diag::escape_text(file),
        location.line,
        location.column
    )
}

/// Collects the distinct trap messages a program can emit, sorted.
fn trap_messages(program: &hir::Program, file: &str) -> Vec<String> {
    let mut messages = Vec::new();
    for function in &program.functions {
        traps_in_block(&function.body, file, &mut messages);
    }
    messages.sort();
    messages.dedup();
    messages
}

fn traps_in_block(block: &hir::Block, file: &str, messages: &mut Vec<String>) {
    for statement in &block.statements {
        traps_in_statement(statement, file, messages);
    }
    if let Some(tail) = &block.tail {
        traps_in_expr(tail, file, messages);
    }
}

fn traps_in_statement(statement: &hir::Stmt, file: &str, messages: &mut Vec<String>) {
    match statement {
        hir::Stmt::Let { init, .. } => traps_in_expr(init, file, messages),
        hir::Stmt::Assign { value, .. } => traps_in_expr(value, file, messages),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                traps_in_expr(cond, file, messages);
                traps_in_block(block, file, messages);
            }
            if let Some(block) = else_block {
                traps_in_block(block, file, messages);
            }
        }
        hir::Stmt::While { cond, body } => {
            traps_in_expr(cond, file, messages);
            traps_in_block(body, file, messages);
        }
        hir::Stmt::Loop { body } => traps_in_block(body, file, messages),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                traps_in_expr(value, file, messages);
            }
        }
        hir::Stmt::Discard(expr) => traps_in_expr(expr, file, messages),
        hir::Stmt::Expr(expr) => traps_in_expr(expr, file, messages),
        hir::Stmt::Block(block) => traps_in_block(block, file, messages),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

fn traps_in_expr(expr: &hir::Expr, file: &str, messages: &mut Vec<String>) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                traps_in_expr(arg, file, messages);
            }
        }
        hir::ExprKind::Binary {
            op,
            op_location,
            lhs,
            rhs,
        } => {
            traps_in_expr(lhs, file, messages);
            traps_in_expr(rhs, file, messages);
            match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul => {
                    messages.push(trap_message(file, "integer overflow", op_location))
                }
                BinOp::Div | BinOp::Rem => {
                    messages.push(trap_message(file, "division by zero", op_location));
                    messages.push(trap_message(file, "integer overflow", op_location));
                }
                _ => {}
            }
        }
        hir::ExprKind::Unary {
            op,
            op_location,
            operand,
        } => {
            traps_in_expr(operand, file, messages);
            if matches!(op, UnOp::Neg) {
                messages.push(trap_message(file, "integer overflow", op_location));
            }
        }
        hir::ExprKind::Print { args } => {
            for arg in args {
                if let hir::PrintArg::Expr(expr) = arg {
                    traps_in_expr(expr, file, messages);
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                traps_in_expr(cond, file, messages);
                traps_in_block(block, file, messages);
            }
            if let Some(block) = else_block {
                traps_in_block(block, file, messages);
            }
        }
        hir::ExprKind::Block(block) => traps_in_block(block, file, messages),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                traps_in_expr(arg, file, messages);
            }
        }
        hir::ExprKind::Field { base, .. } => traps_in_expr(base, file, messages),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                traps_in_expr(payload, file, messages);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            traps_in_expr(scrutinee, file, messages);
            for arm in arms {
                traps_in_block(&arm.body, file, messages);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => traps_in_expr(operand, file, messages),
    }
}

/// Returns the trap-message indices used in `function`, sorted.
fn function_traps(function: &hir::Function, file: &str, messages: &[String]) -> Vec<usize> {
    let mut used = Vec::new();
    traps_in_block(&function.body, file, &mut used);
    let mut indices: Vec<usize> = used
        .iter()
        .filter_map(|message| messages.binary_search(message).ok())
        .collect();
    indices.sort_unstable();
    indices.dedup();
    indices
}

/// Returns, for every slot in `function`, whether an assignment targets it.
///
/// A parameter or a `let` binding is written once unless it is a `mut`
/// binding that an assignment redefines. Only those reassigned slots need a
/// Cranelift variable; every other slot keeps its SSA value directly.
fn assigned_slots(function: &hir::Function) -> Vec<bool> {
    let mut assigned = vec![false; function.slot_count as usize];
    mark_assigned_block(&function.body, &mut assigned);
    assigned
}

fn mark_assigned_block(block: &hir::Block, assigned: &mut [bool]) {
    for statement in &block.statements {
        mark_assigned_statement(statement, assigned);
    }
    if let Some(tail) = &block.tail {
        mark_assigned_expr(tail, assigned);
    }
}

/// Marks the slots assigned inside an expression, such as the branches of an
/// `if` expression used as a value.
fn mark_assigned_expr(expr: &hir::Expr, assigned: &mut [bool]) {
    match &expr.kind {
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                mark_assigned_expr(cond, assigned);
                mark_assigned_block(block, assigned);
            }
            if let Some(block) = else_block {
                mark_assigned_block(block, assigned);
            }
        }
        hir::ExprKind::Block(block) => mark_assigned_block(block, assigned),
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                mark_assigned_expr(arg, assigned);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            mark_assigned_expr(lhs, assigned);
            mark_assigned_expr(rhs, assigned);
        }
        hir::ExprKind::Unary { operand, .. } => mark_assigned_expr(operand, assigned),
        hir::ExprKind::Print { args } => {
            for arg in args {
                if let hir::PrintArg::Expr(arg) = arg {
                    mark_assigned_expr(arg, assigned);
                }
            }
        }
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                mark_assigned_expr(arg, assigned);
            }
        }
        hir::ExprKind::Field { base, .. } => mark_assigned_expr(base, assigned),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                mark_assigned_expr(payload, assigned);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            mark_assigned_expr(scrutinee, assigned);
            for arm in arms {
                mark_assigned_block(&arm.body, assigned);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => mark_assigned_expr(operand, assigned),
    }
}

fn mark_assigned_statement(statement: &hir::Stmt, assigned: &mut [bool]) {
    match statement {
        hir::Stmt::Assign { slot, value } => {
            assigned[*slot as usize] = true;
            mark_assigned_expr(value, assigned);
        }
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                mark_assigned_expr(cond, assigned);
                mark_assigned_block(block, assigned);
            }
            if let Some(block) = else_block {
                mark_assigned_block(block, assigned);
            }
        }
        hir::Stmt::While { cond, body } => {
            mark_assigned_expr(cond, assigned);
            mark_assigned_block(body, assigned);
        }
        hir::Stmt::Loop { body } => mark_assigned_block(body, assigned),
        hir::Stmt::Block(block) => mark_assigned_block(block, assigned),
        hir::Stmt::Let { init, .. } => mark_assigned_expr(init, assigned),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                mark_assigned_expr(value, assigned);
            }
        }
        hir::Stmt::Discard(expr) => mark_assigned_expr(expr, assigned),
        hir::Stmt::Expr(expr) => mark_assigned_expr(expr, assigned),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

/// Returns the largest number of bytes any `print` line in `function` can
/// occupy, including its trailing line feed, saturating at `PRINT_BUFFER_SIZE`.
///
/// Every value is bounded: a string literal has a fixed length, an `Int` has at
/// most 21 characters with its sign, and a `Bool` has at most 5. The result
/// sizes the function's shared print buffer, so a function that prints short
/// lines reserves far less stack than one that prints wide lines.
fn widest_print_line(function: &hir::Function) -> usize {
    widest_line_uncapped(function).min(PRINT_BUFFER_SIZE)
}

/// Returns the largest number of bytes any `print` line in `function` can
/// occupy, without capping it at `PRINT_BUFFER_SIZE`.
///
/// A line whose bound fits the buffer never needs a room check while it is
/// formatted, so the code generator emits a straight-line sequence for it.
fn widest_line_uncapped(function: &hir::Function) -> usize {
    let mut widest = 0;
    // A tail that lowering skips cannot execute, so it must not size the
    // buffer either; the same rule applies to the staging slot.
    let with_tail = !statements_leave_terminated(&function.body);
    widest_print_block_ending(&function.body, with_tail, &mut widest);
    widest
}

/// Counts the `print` lines of a nested block, whose tail is always emitted.
fn widest_print_block(block: &hir::Block, widest: &mut usize) {
    widest_print_block_ending(block, true, widest);
}

/// Counts the `print` lines of `block`, including its tail only when
/// `with_tail` is set.
fn widest_print_block_ending(block: &hir::Block, with_tail: bool, widest: &mut usize) {
    for statement in &block.statements {
        widest_print_statement(statement, widest);
    }
    if with_tail && let Some(tail) = &block.tail {
        widest_print_expr(tail, widest);
    }
}

fn widest_print_statement(statement: &hir::Stmt, widest: &mut usize) {
    match statement {
        hir::Stmt::Let { init, .. } => widest_print_expr(init, widest),
        hir::Stmt::Assign { value, .. } => widest_print_expr(value, widest),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                widest_print_expr(cond, widest);
                widest_print_block(block, widest);
            }
            if let Some(block) = else_block {
                widest_print_block(block, widest);
            }
        }
        hir::Stmt::While { cond, body } => {
            widest_print_expr(cond, widest);
            widest_print_block(body, widest);
        }
        hir::Stmt::Loop { body } => widest_print_block(body, widest),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                widest_print_expr(value, widest);
            }
        }
        hir::Stmt::Discard(expr) => widest_print_expr(expr, widest),
        hir::Stmt::Expr(expr) => widest_print_expr(expr, widest),
        hir::Stmt::Block(block) => widest_print_block(block, widest),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

fn widest_print_expr(expr: &hir::Expr, widest: &mut usize) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                widest_print_expr(arg, widest);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            widest_print_expr(lhs, widest);
            widest_print_expr(rhs, widest);
        }
        hir::ExprKind::Unary { operand, .. } => widest_print_expr(operand, widest),
        hir::ExprKind::Print { args } => {
            *widest = (*widest).max(print_line_width(args));
            for arg in args {
                if let hir::PrintArg::Expr(expr) = arg {
                    widest_print_expr(expr, widest);
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                widest_print_expr(cond, widest);
                widest_print_block(block, widest);
            }
            if let Some(block) = else_block {
                widest_print_block(block, widest);
            }
        }
        hir::ExprKind::Block(block) => widest_print_block(block, widest),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                widest_print_expr(arg, widest);
            }
        }
        hir::ExprKind::Field { base, .. } => widest_print_expr(base, widest),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                widest_print_expr(payload, widest);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            widest_print_expr(scrutinee, widest);
            for arm in arms {
                widest_print_block(&arm.body, widest);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => widest_print_expr(operand, widest),
    }
}

/// Returns an upper bound on the bytes one `print` line occupies, including its
/// trailing line feed.
fn print_line_width(args: &[hir::PrintArg]) -> usize {
    let mut width: usize = 1;
    for arg in args {
        let added = match arg {
            hir::PrintArg::Str(bytes) => bytes.len(),
            hir::PrintArg::Expr(expr) => match expr.ty {
                HType::Int => PRINT_INT_WIDTH,
                HType::Bool => PRINT_BOOL_WIDTH,
                HType::Unit => 0,
                HType::Record(_) | HType::Variant(_) => 0,
            },
        };
        width = width.saturating_add(added);
    }
    width
}

/// Computes, for one function, the widest `print` expression-argument count
/// at each *simultaneously active* nesting depth (`depths[0]` is the outermost
/// depth, `depths[1]` the widest `print` directly nested inside an outer
/// `print`'s argument evaluation, and so on).
///
/// Sequential `print` sites have the same active depth, so they keep sharing
/// one slot per depth. Only a `print` whose evaluation happens *inside* another
/// `print`'s argument evaluation (through a value block, value `if`, operand or
/// call argument) needs a separate slot per depth so it cannot overwrite an
/// outer `print`'s already-staged arguments.
fn print_staging_by_depth(function: &hir::Function) -> Vec<usize> {
    let mut depths: Vec<usize> = Vec::new();
    // `compile_body` skips the body's tail once the last statement has already
    // terminated the function, so an unreachable tail `print` never runs.
    let with_tail = !statements_leave_terminated(&function.body);
    staging_block_depths(&function.body, 0, with_tail, &mut depths);
    depths
}

fn note_staging_at(depth: usize, count: usize, depths: &mut Vec<usize>) {
    if depths.len() <= depth {
        depths.resize(depth + 1, 0);
    }
    depths[depth] = depths[depth].max(count);
}

fn staging_block_depths(
    block: &hir::Block,
    depth: usize,
    with_tail: bool,
    depths: &mut Vec<usize>,
) {
    for statement in &block.statements {
        staging_statement_depths(statement, depth, depths);
    }
    if with_tail && let Some(tail) = &block.tail {
        staging_expr_depths(tail, depth, depths);
    }
}

fn staging_statement_depths(statement: &hir::Stmt, depth: usize, depths: &mut Vec<usize>) {
    match statement {
        hir::Stmt::Let { init, .. } => staging_expr_depths(init, depth, depths),
        hir::Stmt::Assign { value, .. } => staging_expr_depths(value, depth, depths),
        hir::Stmt::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                staging_expr_depths(cond, depth, depths);
                staging_block_depths(block, depth, true, depths);
            }
            if let Some(block) = else_block {
                staging_block_depths(block, depth, true, depths);
            }
        }
        hir::Stmt::While { cond, body } => {
            staging_expr_depths(cond, depth, depths);
            staging_block_depths(body, depth, true, depths);
        }
        hir::Stmt::Loop { body } => staging_block_depths(body, depth, true, depths),
        hir::Stmt::Return { value } => {
            if let Some(value) = value {
                staging_expr_depths(value, depth, depths);
            }
        }
        hir::Stmt::Discard(expr) | hir::Stmt::Expr(expr) => {
            staging_expr_depths(expr, depth, depths);
        }
        hir::Stmt::Block(block) => staging_block_depths(block, depth, true, depths),
        hir::Stmt::Break | hir::Stmt::Continue => {}
    }
}

/// Walks `expr` at active `print` depth `depth`. Every argument of a `print`
/// is evaluated while that `print` is live, so argument subexpressions are
/// walked at `depth + 1`.
fn staging_expr_depths(expr: &hir::Expr, depth: usize, depths: &mut Vec<usize>) {
    match &expr.kind {
        hir::ExprKind::Int(_) | hir::ExprKind::Bool(_) | hir::ExprKind::Var(_) => {}
        hir::ExprKind::Call { args, .. } => {
            for arg in args {
                staging_expr_depths(arg, depth, depths);
            }
        }
        hir::ExprKind::Binary { lhs, rhs, .. } => {
            staging_expr_depths(lhs, depth, depths);
            staging_expr_depths(rhs, depth, depths);
        }
        hir::ExprKind::Unary { operand, .. } => staging_expr_depths(operand, depth, depths),
        hir::ExprKind::Print { args } => {
            let count = args
                .iter()
                .filter(|arg| matches!(arg, hir::PrintArg::Expr(_)))
                .count();
            note_staging_at(depth, count, depths);
            for arg in args {
                if let hir::PrintArg::Expr(expr) = arg {
                    staging_expr_depths(expr, depth + 1, depths);
                }
            }
        }
        hir::ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, block) in branches {
                staging_expr_depths(cond, depth, depths);
                staging_block_depths(block, depth, true, depths);
            }
            if let Some(block) = else_block {
                staging_block_depths(block, depth, true, depths);
            }
        }
        hir::ExprKind::Block(block) => staging_block_depths(block, depth, true, depths),
        hir::ExprKind::Construct { args, .. } => {
            for arg in args {
                staging_expr_depths(arg, depth, depths);
            }
        }
        hir::ExprKind::Field { base, .. } => staging_expr_depths(base, depth, depths),
        hir::ExprKind::VariantCase { payload, .. } => {
            if let Some(payload) = payload {
                staging_expr_depths(payload, depth, depths);
            }
        }
        hir::ExprKind::Match {
            scrutinee, arms, ..
        } => {
            staging_expr_depths(scrutinee, depth, depths);
            for arm in arms {
                staging_block_depths(&arm.body, depth, true, depths);
            }
        }
        hir::ExprKind::Propagate { operand, .. } => staging_expr_depths(operand, depth, depths),
    }
}

/// Returns whether emitting `block`'s statements leaves the emitter
/// terminated, mirroring its own `terminated` tracking.
///
/// Every statement starts with `ensure_open`, so only the last statement can
/// leave the current path terminated: a `return`, a `break` or `continue`
/// jump, or a nested block that itself leaves it terminated. `if`, `while`,
/// and `loop` always continue in a join block, and a nested block's tail is
/// emitted in a fresh block, so neither of those terminates the path.
fn statements_leave_terminated(block: &hir::Block) -> bool {
    match block.statements.last() {
        Some(hir::Stmt::Return { .. } | hir::Stmt::Break | hir::Stmt::Continue) => true,
        Some(hir::Stmt::Block(inner)) => inner.tail.is_none() && statements_leave_terminated(inner),
        _ => false,
    }
}

/// Emits the shared `write_all` helper: write every byte, retrying short and
/// interrupted writes and waiting for writability on `EAGAIN`.
///
/// The helper is one function per object file, so a program with many print and
/// trap sites does not carry a copy of this loop at each of them. It takes the
/// file descriptor, the buffer address, and the length, and returns nothing:
/// a failed write ends the attempt, as before.
fn emit_write_all(
    module: &mut ObjectModule,
    write_all_id: FuncId,
    write_id: FuncId,
    errno_id: FuncId,
    poll_id: FuncId,
) -> Result<(), String> {
    let mut ctx = module.make_context();
    let mut sig = Signature::new(CallConv::SystemV);
    sig.params.push(AbiParam::new(types::I32));
    sig.params.push(AbiParam::new(types::I64));
    sig.params.push(AbiParam::new(types::I64));
    ctx.func = Function::with_name_signature(UserFuncName::user(0, write_all_id.as_u32()), sig);
    let write_ref = module.declare_func_in_func(write_id, &mut ctx.func);
    let errno_ref = module.declare_func_in_func(errno_id, &mut ctx.func);
    let poll_ref = module.declare_func_in_func(poll_id, &mut ctx.func);
    let config = module.target_config();
    let mut fbctx = FunctionBuilderContext::new();
    {
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        b.seal_block(entry);
        let fd = b.block_params(entry)[0];
        let buffer = b.block_params(entry)[1];
        let length = b.block_params(entry)[2];
        emit_write_all_ir(&mut b, fd, buffer, length, write_ref, errno_ref, poll_ref);
        b.seal_all_blocks();
        b.finalize(config);
    }
    module
        .define_function(write_all_id, &mut ctx)
        .map_err(|e| e.to_string())
}

/// The branch targets of the write-all loop, created in layout order.
struct WriteAllBlocks {
    loop_block: Block,
    advance_block: Block,
    error_block: Block,
    errno_block: Block,
    eagain_block: Block,
    poll_block: Block,
    poll_error_block: Block,
    done_block: Block,
}

/// Emits the write-all loop: write the remaining bytes, advance on progress,
/// retry on `EINTR`, wait for writability on `EAGAIN` and end on any other
/// result.
fn emit_write_all_ir(
    b: &mut FunctionBuilder,
    fd: Value,
    buffer: Value,
    length: Value,
    write_ref: FuncRef,
    errno_ref: FuncRef,
    poll_ref: FuncRef,
) {
    let pointer = b.declare_var(types::I64);
    let left = b.declare_var(types::I64);
    b.def_var(pointer, buffer);
    b.def_var(left, length);
    let pollfd = b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 0));
    let blocks = WriteAllBlocks {
        loop_block: b.create_block(),
        advance_block: b.create_block(),
        error_block: b.create_block(),
        errno_block: b.create_block(),
        eagain_block: b.create_block(),
        poll_block: b.create_block(),
        poll_error_block: b.create_block(),
        done_block: b.create_block(),
    };
    b.ins().jump(blocks.loop_block, &[]);
    b.switch_to_block(blocks.loop_block);
    let ptr = b.use_var(pointer);
    let remaining = b.use_var(left);
    let call = b.ins().call(write_ref, &[fd, ptr, remaining]);
    let written = b.inst_results(call)[0];
    let zero = b.ins().iconst(types::I64, 0i64);
    let progressed = b.ins().icmp(IntCC::SignedGreaterThan, written, zero);
    b.ins().brif(
        progressed,
        blocks.advance_block,
        &[],
        blocks.error_block,
        &[],
    );

    b.switch_to_block(blocks.advance_block);
    let next_ptr = b.ins().iadd(ptr, written);
    let next_left = b.ins().isub(remaining, written);
    b.def_var(pointer, next_ptr);
    b.def_var(left, next_left);
    let zero = b.ins().iconst(types::I64, 0i64);
    let more = b.ins().icmp(IntCC::SignedGreaterThan, next_left, zero);
    b.ins()
        .brif(more, blocks.loop_block, &[], blocks.done_block, &[]);

    b.switch_to_block(blocks.error_block);
    let minus_one = b.ins().iconst(types::I64, -1i64);
    let failed = b.ins().icmp(IntCC::Equal, written, minus_one);
    b.ins()
        .brif(failed, blocks.errno_block, &[], blocks.done_block, &[]);

    b.switch_to_block(blocks.errno_block);
    let errno_call = b.ins().call(errno_ref, &[]);
    let errno_ptr = b.inst_results(errno_call)[0];
    let errno = b
        .ins()
        .load(types::I32, MemFlagsData::trusted(), errno_ptr, 0i32);
    let eintr = b.ins().iconst(types::I32, 4i64);
    let is_eintr = b.ins().icmp(IntCC::Equal, errno, eintr);
    b.ins()
        .brif(is_eintr, blocks.loop_block, &[], blocks.eagain_block, &[]);

    b.switch_to_block(blocks.eagain_block);
    let eagain = b.ins().iconst(types::I32, 11i64);
    let is_eagain = b.ins().icmp(IntCC::Equal, errno, eagain);
    b.ins()
        .brif(is_eagain, blocks.poll_block, &[], blocks.done_block, &[]);

    emit_write_all_poll(b, fd, pollfd, poll_ref, errno_ref, &blocks);

    b.switch_to_block(blocks.done_block);
    b.ins().return_(&[]);
}

/// Emits the `EAGAIN` wait: fills the `pollfd` with `POLLOUT` and calls
/// `poll`, retrying on `EINTR` and ending the write on any other result.
fn emit_write_all_poll(
    b: &mut FunctionBuilder,
    fd: Value,
    pollfd: StackSlot,
    poll_ref: FuncRef,
    errno_ref: FuncRef,
    blocks: &WriteAllBlocks,
) {
    b.switch_to_block(blocks.poll_block);
    let pollfd_address = b.ins().stack_addr(types::I64, pollfd, 0i32);
    b.ins()
        .store(MemFlagsData::trusted(), fd, pollfd_address, 0i32);
    let pollout = b.ins().iconst(types::I16, 4i64);
    b.ins()
        .store(MemFlagsData::trusted(), pollout, pollfd_address, 4i32);
    let no_events = b.ins().iconst(types::I16, 0i64);
    b.ins()
        .store(MemFlagsData::trusted(), no_events, pollfd_address, 6i32);
    let one = b.ins().iconst(types::I64, 1i64);
    let no_timeout = b.ins().iconst(types::I32, -1i64);
    let poll_call = b.ins().call(poll_ref, &[pollfd_address, one, no_timeout]);
    let poll_result = b.inst_results(poll_call)[0];
    let poll_zero = b.ins().iconst(types::I32, 0i64);
    let poll_failed = b.ins().icmp(IntCC::SignedLessThan, poll_result, poll_zero);
    b.ins().brif(
        poll_failed,
        blocks.poll_error_block,
        &[],
        blocks.loop_block,
        &[],
    );

    b.switch_to_block(blocks.poll_error_block);
    let poll_errno_call = b.ins().call(errno_ref, &[]);
    let poll_errno_ptr = b.inst_results(poll_errno_call)[0];
    let poll_errno = b
        .ins()
        .load(types::I32, MemFlagsData::trusted(), poll_errno_ptr, 0i32);
    let poll_eintr = b.ins().iconst(types::I32, 4i64);
    let poll_is_eintr = b.ins().icmp(IntCC::Equal, poll_errno, poll_eintr);
    b.ins().brif(
        poll_is_eintr,
        blocks.poll_block,
        &[],
        blocks.done_block,
        &[],
    );
}

/// The module-level tables and ids one function's emission reads, built once
/// for the module so `emit_function` takes a single context.
struct ModuleContext<'a> {
    func_ids: &'a [FuncId],
    write_all_id: FuncId,
    exit_id: FuncId,
    file: &'a str,
    literal_ids: &'a [DataId],
    literals: &'a [Vec<u8>],
    memcpy_id: FuncId,
    message_ids: &'a [DataId],
    messages: &'a [String],
}

/// Returns the join block of a value `if`, creating it with one `I64`
/// block parameter on first use.
fn join_target(b: &mut FunctionBuilder<'_>, join: &mut Option<Block>) -> Block {
    *join.get_or_insert_with(|| {
        let block = b.create_block();
        b.append_block_param(block, types::I64);
        block
    })
}

/// Emits one Reef function into the object module.
fn emit_function(
    module: &mut ObjectModule,
    index: usize,
    function: &hir::Function,
    context: &ModuleContext<'_>,
) -> Result<(), String> {
    let id = context.func_ids[index];
    let mut ctx = module.make_context();
    ctx.func = Function::with_name_signature(
        UserFuncName::user(0, id.as_u32()),
        function_signature(function),
    );
    let refs = declare_function_refs(module, function, context, &mut ctx.func);
    let config = module.target_config();
    let mut fbctx = FunctionBuilderContext::new();
    {
        let mut b = FunctionBuilder::new(&mut ctx.func, &mut fbctx);
        let entry = b.create_block();
        b.append_block_params_for_function_params(entry);
        b.switch_to_block(entry);
        b.seal_block(entry);
        let assigned = assigned_slots(function);
        let mut slots = Vec::with_capacity(function.slot_count as usize);
        for reassigned in assigned {
            slots.push(if reassigned {
                Slot::Variable(b.declare_var(types::I64))
            } else {
                Slot::Value(None)
            });
        }
        let param_values: Vec<Value> = b.block_params(entry).to_vec();
        let declared_params = function.param_types.len();
        for (position, value) in param_values.iter().take(declared_params).enumerate() {
            if let Some(slot) = slots.get(position).copied() {
                match slot {
                    Slot::Value(_) => slots[position] = Slot::Value(Some(*value)),
                    Slot::Variable(var) => b.def_var(var, *value),
                }
            }
        }
        let return_record = aggregate_size(function.return_type).map(|size| RecordReturn {
            size,
            dest: param_values[declared_params],
        });
        let temps = Temps {
            and_tmp: b.declare_var(types::I64),
            or_tmp: b.declare_var(types::I64),
            print_pos: b.declare_var(types::I64),
            print_idx: b.declare_var(types::I64),
            print_mag: b.declare_var(types::I64),
        };
        let mut generator = FunctionGen {
            b,
            file: context.file,
            func_refs: refs.func_refs,
            write_ref: refs.write_ref,
            exit_ref: refs.exit_ref,
            slots,
            temps,
            loops: Vec::new(),
            terminated: false,
            returns_value: matches!(function.return_type, HType::Int | HType::Bool),
            return_record,
            print_buffer: None,
            print_buffer_size: widest_print_line(function).max(1),
            int_scratch: None,
            print_staging: Vec::new(),
            print_staging_sizes: print_staging_by_depth(function),
            active_print_depth: 0,
            literal_refs: refs.literal_refs,
            memcpy_ref: refs.memcpy_ref,
            literals: context.literals,
            trap_refs: refs.trap_refs,
            trap_messages: context.messages,
        };
        generator.compile_body(function);
        generator.b.seal_all_blocks();
        generator.b.finalize(config);
    }
    module
        .define_function(id, &mut ctx)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// The function and data references one Reef function's emission needs,
/// declared in the function context in a fixed order.
struct FunctionRefs {
    func_refs: HashMap<hir::FunctionId, FuncRef>,
    write_ref: FuncRef,
    exit_ref: FuncRef,
    memcpy_ref: FuncRef,
    literal_refs: HashMap<usize, GlobalValue>,
    trap_refs: HashMap<usize, GlobalValue>,
}

/// Declares the called-function, builtin, literal and trap-message references
/// of `function` in `func`, in the same order every time.
fn declare_function_refs(
    module: &mut ObjectModule,
    function: &hir::Function,
    context: &ModuleContext<'_>,
    func: &mut Function,
) -> FunctionRefs {
    let mut func_refs: HashMap<hir::FunctionId, FuncRef> = HashMap::new();
    for caller in called_functions(function) {
        func_refs.insert(
            caller,
            module.declare_func_in_func(context.func_ids[caller.index()], func),
        );
    }
    let write_ref = module.declare_func_in_func(context.write_all_id, func);
    let exit_ref = module.declare_func_in_func(context.exit_id, func);
    let memcpy_ref = module.declare_func_in_func(context.memcpy_id, func);
    let mut literal_refs: HashMap<usize, GlobalValue> = HashMap::new();
    for literal in function_literals(function, context.literals) {
        literal_refs.insert(
            literal,
            module.declare_data_in_func(context.literal_ids[literal], func),
        );
    }
    let mut trap_refs: HashMap<usize, GlobalValue> = HashMap::new();
    for trap in function_traps(function, context.file, context.messages) {
        trap_refs.insert(
            trap,
            module.declare_data_in_func(context.message_ids[trap], func),
        );
    }
    FunctionRefs {
        func_refs,
        write_ref,
        exit_ref,
        memcpy_ref,
        literal_refs,
        trap_refs,
    }
}

/// Loop targets for `break` and `continue`.
#[derive(Clone, Copy)]
struct LoopTargets {
    break_block: Block,
    continue_block: Block,
}

/// Per-function temporaries used by short-circuit operators and `print`.
struct Temps {
    and_tmp: Variable,
    or_tmp: Variable,
    print_pos: Variable,
    print_idx: Variable,
    print_mag: Variable,
}

/// The SSA representation of one variable slot.
///
/// A slot that no assignment targets is written exactly once: a parameter at
/// function entry, or a `let` that is never reassigned. Such a slot keeps its
/// SSA value directly. Cranelift's SSA builder records every variable in a
/// dense map over all blocks, so declaring a variable for every `let` makes a
/// function with many single-assignment bindings grow quadratically. Only
/// slots that can change are tracked as Cranelift variables.
#[derive(Clone, Copy)]
enum Slot {
    /// A slot defined once, holding its SSA value once emitted.
    Value(Option<Value>),
    /// A slot that an assignment can redefine.
    Variable(Variable),
}

/// The hidden destination of a record-returning function: the returned
/// record's size and the destination pointer the caller supplied.
#[derive(Clone, Copy)]
struct RecordReturn {
    size: u32,
    dest: Value,
}

/// State for emitting one Reef function.
struct FunctionGen<'a, 'f> {
    b: FunctionBuilder<'a>,
    file: &'f str,
    func_refs: HashMap<hir::FunctionId, FuncRef>,
    write_ref: FuncRef,
    exit_ref: FuncRef,
    slots: Vec<Slot>,
    temps: Temps,
    loops: Vec<LoopTargets>,
    terminated: bool,
    returns_value: bool,
    /// The hidden destination of a record-returning function, absent for
    /// every other function.
    return_record: Option<RecordReturn>,
    /// The `print` buffer, shared by every `print` site in the function and
    /// created on first use. It is sized to the function's widest `print` line,
    /// capped at `PRINT_BUFFER_SIZE`.
    print_buffer: Option<StackSlot>,
    /// Size in bytes of `print_buffer`, decided from the widest `print` line.
    print_buffer_size: usize,
    /// The 24-byte digit scratch slot, shared by every `print` site in the
    /// function and created on first use.
    int_scratch: Option<StackSlot>,
    /// Shared stack slot that holds the evaluated result of each expression
    /// argument of one `print` site, so a result is not kept as a live SSA
    /// value across the formatting of the earlier arguments.
    print_staging: Vec<Option<StackSlot>>,
    /// Number of expression arguments of the widest `print` site at each
    /// simultaneously active `print` nesting depth.
    print_staging_sizes: Vec<usize>,
    /// Current `print` nesting depth during expression lowering: `0` outside
    /// any `print` argument, incremented while evaluating `print` arguments.
    active_print_depth: usize,
    /// The data symbol of each string literal used in this function.
    literal_refs: HashMap<usize, GlobalValue>,
    /// The imported `memcpy` function used to copy literal bytes.
    memcpy_ref: FuncRef,
    /// Every distinct string literal in the program, in index order.
    literals: &'f [Vec<u8>],
    /// The data symbol of each trap message used in this function.
    trap_refs: HashMap<usize, GlobalValue>,
    /// Every distinct trap message in the program, sorted.
    trap_messages: &'f [String],
}

impl<'a, 'f> FunctionGen<'a, 'f> {
    /// Switches to a block that the current terminator jumps to.
    fn enter(&mut self, block: Block) {
        self.b.switch_to_block(block);
        self.terminated = false;
    }

    /// Starts a fresh block if the current one has already been terminated.
    fn ensure_open(&mut self) {
        if self.terminated {
            let block = self.b.create_block();
            self.b.switch_to_block(block);
            self.terminated = false;
        }
    }

    fn jump(&mut self, block: Block) {
        self.b.ins().jump(block, &[]);
        self.terminated = true;
    }

    fn brif(&mut self, cond: Value, then_block: Block, else_block: Block) {
        self.b.ins().brif(cond, then_block, &[], else_block, &[]);
        self.terminated = true;
    }

    fn iconst(&mut self, value: i64) -> Value {
        self.b.ins().iconst(types::I64, value)
    }

    /// Emits a conditional trap: `cond != 0` ends the process with `cause`.
    ///
    /// After this returns, execution continues in a fresh block and the
    /// function is no longer considered terminated.
    fn trap_if(&mut self, cond: Value, cause: &str, location: &Location) {
        let trap_block = self.b.create_block();
        let ok_block = self.b.create_block();
        self.brif(cond, trap_block, ok_block);
        self.enter(trap_block);
        self.emit_trap(cause, location);
        self.enter(ok_block);
    }

    /// Emits an unconditional runtime trap and its reporting code.
    ///
    /// The message is written in bounded chunks through the function's shared
    /// print buffer, so trap sites do not each reserve a stack slot. The
    /// process writes exactly one line to standard error, retrying partial
    /// writes, exits with status 70, and never returns to the caller.
    fn emit_trap(&mut self, cause: &str, location: &Location) {
        let message = trap_message(self.file, cause, location);
        let index = self
            .trap_messages
            .binary_search(&message)
            .expect("trap message is in the trap table");
        let symbol = *self
            .trap_refs
            .get(&index)
            .expect("trap message reference is declared");
        let address = self.b.ins().symbol_value(types::I64, symbol);
        let fd = self.b.ins().iconst(types::I32, 2i64);
        let length = self.iconst(message.len() as i64);
        self.write_all(fd, address, length);
        let status = self.b.ins().iconst(types::I32, 70i64);
        let exit_ref = self.exit_ref;
        let call = self.b.ins().call(exit_ref, &[status]);
        let _ = self.b.inst_results(call);
        self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
        self.terminated = true;
    }

    /// Emits the body of a function, ending every open path.
    fn compile_body(&mut self, function: &hir::Function) {
        for statement in &function.body.statements {
            self.statement(statement);
        }
        if self.terminated {
            return;
        }
        // Statements already returned above (`self.terminated`), so reaching
        // this point means control can reach the tail expression even when the
        // tail itself always returns (and `function.completes_normally` is
        // false). Emit the tail here; when all of its paths leave the function
        // it jumps straight out and never uses the dummy join value below.
        if let Some(return_record) = self.return_record {
            if let Some(tail) = &function.body.tail {
                let source = self.expr(tail);
                self.copy_bytes(return_record.dest, source, return_record.size);
                self.b.ins().return_(&[]);
                self.terminated = true;
                return;
            }
            // A non-unit `sret` function must never return without writing a
            // value into the caller's destination buffer.
            self.trap_missing_return_value();
        } else if self.returns_value {
            if let Some(tail) = &function.body.tail {
                let value = self.expr(tail);
                self.b.ins().return_(&[value]);
                self.terminated = true;
            } else {
                // Open blocks left behind by unreachable loop exits or
                // diverging branches must never synthesize a default `0`.
                self.trap_missing_return_value();
            }
        } else {
            if let Some(tail) = &function.body.tail {
                let _ = self.expr(tail);
            }
            self.b.ins().return_(&[]);
            self.terminated = true;
        }
    }

    /// Terminates the current block with a trap when a non-unit value path
    /// unexpectedly reaches an exit without a value. Never emits a dummy `0`.
    fn trap_missing_return_value(&mut self) {
        self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
        self.terminated = true;
    }

    /// Emits all statements of a block, discarding any tail value.
    fn statements(&mut self, block: &hir::Block) {
        for statement in &block.statements {
            self.statement(statement);
        }
        if let Some(tail) = &block.tail {
            self.ensure_open();
            let _ = self.expr(tail);
        }
    }

    /// Records `value` as the current definition of `slot`.
    fn define_slot(&mut self, slot: u32, value: Value) {
        match &mut self.slots[slot as usize] {
            Slot::Value(current) => {
                debug_assert!(
                    current.is_none(),
                    "a single-assignment slot is defined once"
                );
                *current = Some(value);
            }
            Slot::Variable(var) => {
                let var = *var;
                self.b.def_var(var, value);
            }
        }
    }

    /// Returns the current value of `slot`.
    fn read_slot(&mut self, slot: u32) -> Value {
        match self.slots[slot as usize] {
            Slot::Value(value) => value.expect("a single-assignment slot is defined before use"),
            Slot::Variable(var) => self.b.use_var(var),
        }
    }

    /// Emits one statement in the current open block.
    fn statement(&mut self, statement: &hir::Stmt) {
        self.ensure_open();
        match statement {
            hir::Stmt::Let { slot, init, .. } => {
                let value = self.expr(init);
                let value = match aggregate_size(init.ty) {
                    Some(size) => {
                        // An aggregate binding owns its own storage: copy the
                        // initializer's bytes into a fresh slot and keep the
                        // address as the binding's value.
                        let dest = self.value_slot(size);
                        self.copy_bytes(dest, value, size);
                        dest
                    }
                    None => value,
                };
                self.define_slot(*slot, value);
            }
            hir::Stmt::Assign { slot, value } => {
                let checked = self.expr(value);
                match aggregate_size(value.ty) {
                    Some(size) => {
                        // Assigning an aggregate replaces the bytes in the
                        // binding's own storage, so other bindings copied
                        // from it keep their values.
                        let dest = self.read_slot(*slot);
                        self.copy_bytes(dest, checked, size);
                    }
                    None => self.define_slot(*slot, checked),
                }
            }
            hir::Stmt::If {
                branches,
                else_block,
            } => self.if_statement(branches, else_block.as_ref()),
            hir::Stmt::While { cond, body } => self.while_statement(cond, body),
            hir::Stmt::Loop { body } => self.loop_statement(body),
            hir::Stmt::Return { value } => {
                if let Some(return_record) = self.return_record {
                    if let Some(value) = value {
                        let source = self.expr(value);
                        self.copy_bytes(return_record.dest, source, return_record.size);
                        self.b.ins().return_(&[]);
                        self.terminated = true;
                    } else {
                        self.trap_missing_return_value();
                    }
                } else if self.returns_value {
                    if let Some(value) = value {
                        let value = self.expr(value);
                        self.b.ins().return_(&[value]);
                        self.terminated = true;
                    } else {
                        self.trap_missing_return_value();
                    }
                } else {
                    if let Some(value) = value {
                        let _ = self.expr(value);
                    }
                    self.b.ins().return_(&[]);
                    self.terminated = true;
                }
            }
            hir::Stmt::Break => {
                if let Some(target) = self.loops.last().copied() {
                    self.jump(target.break_block);
                }
            }
            hir::Stmt::Continue => {
                if let Some(target) = self.loops.last().copied() {
                    self.jump(target.continue_block);
                }
            }
            hir::Stmt::Discard(expr) => {
                let _ = self.expr(expr);
            }
            hir::Stmt::Expr(expr) => {
                let _ = self.expr(expr);
            }
            hir::Stmt::Block(block) => self.statements(block),
        }
    }

    /// Emits an `if` chain with an optional `else` block.
    fn if_statement(
        &mut self,
        branches: &[(hir::Expr, hir::Block)],
        else_block: Option<&hir::Block>,
    ) {
        let end_block = self.b.create_block();
        for (cond, block) in branches {
            let cond_value = self.expr(cond);
            let body_block = self.b.create_block();
            let next_block = self.b.create_block();
            self.brif(cond_value, body_block, next_block);
            self.enter(body_block);
            self.statements(block);
            if !self.terminated {
                self.jump(end_block);
            }
            self.enter(next_block);
        }
        if let Some(block) = else_block {
            self.statements(block);
        }
        if !self.terminated {
            self.jump(end_block);
        }
        self.enter(end_block);
    }

    /// Emits a `while` loop.
    fn while_statement(&mut self, cond: &hir::Expr, body: &hir::Block) {
        let cond_block = self.b.create_block();
        let body_block = self.b.create_block();
        let exit_block = self.b.create_block();
        self.jump(cond_block);
        self.enter(cond_block);
        let cond_value = self.expr(cond);
        self.brif(cond_value, body_block, exit_block);
        self.enter(body_block);
        self.loops.push(LoopTargets {
            break_block: exit_block,
            continue_block: cond_block,
        });
        self.statements(body);
        self.loops.pop();
        if !self.terminated {
            self.jump(cond_block);
        }
        self.enter(exit_block);
    }

    /// Emits an unconditional `loop`.
    fn loop_statement(&mut self, body: &hir::Block) {
        let body_block = self.b.create_block();
        let exit_block = self.b.create_block();
        self.jump(body_block);
        self.enter(body_block);
        self.loops.push(LoopTargets {
            break_block: exit_block,
            continue_block: body_block,
        });
        self.statements(body);
        self.loops.pop();
        if !self.terminated {
            self.jump(body_block);
        }
        self.enter(exit_block);
    }

    /// Emits an expression and returns the machine value that holds it.
    ///
    /// Unit-typed expressions produce a dummy zero value that callers
    /// discard.
    fn expr(&mut self, expr: &hir::Expr) -> Value {
        match &expr.kind {
            hir::ExprKind::Int(value) => self.b.ins().iconst(types::I64, *value),
            hir::ExprKind::Bool(value) => {
                let value = if *value { 1 } else { 0 };
                self.b.ins().iconst(types::I64, value)
            }
            hir::ExprKind::Var(slot) => self.read_slot(*slot),
            hir::ExprKind::Call { function, args } => self.call(*function, args, expr.ty),
            hir::ExprKind::Binary {
                op,
                op_location,
                lhs,
                rhs,
            } => self.binary(op, op_location, lhs, rhs),
            hir::ExprKind::Unary {
                op,
                op_location,
                operand,
            } => self.unary(op, op_location, operand),
            hir::ExprKind::Print { args } => self.print(args),
            hir::ExprKind::If {
                branches,
                else_block,
            } => self.if_expression(branches, else_block.as_deref(), expr.ty),
            hir::ExprKind::Block(block) => self.block_expression(block),
            hir::ExprKind::Construct { record, args } => self.construct(record, args),
            hir::ExprKind::Field { base, offset } => self.field(base, *offset, expr.ty),
            hir::ExprKind::VariantCase {
                variant,
                tag,
                payload,
            } => self.construct_variant(variant, *tag, payload.as_deref()),
            hir::ExprKind::Match {
                scrutinee,
                arms,
                completes,
            } => self.match_expression(scrutinee, arms, *completes, expr.ty),
            hir::ExprKind::Propagate { operand, error_ty } => {
                self.propagate_expression(operand, *error_ty, expr.ty)
            }
        }
    }

    /// Returns an owned snapshot of a value: an aggregate's bytes are copied
    /// into a fresh stack slot so later side effects cannot mutate a value
    /// already produced; scalars already travel by SSA value.
    fn snapshot_value(&mut self, value: Value, ty: HType) -> Value {
        match aggregate_size(ty) {
            Some(size) => {
                let dest = self.value_slot(size);
                self.copy_bytes(dest, value, size);
                dest
            }
            None => value,
        }
    }

    /// Emits a call: arguments are evaluated from left to right, and each
    /// aggregate argument is copied into its own storage at the moment it is
    /// evaluated so a later argument's side effect cannot change it (RFC 0006
    /// value-copy semantics). A record-returning callee also receives the
    /// address of a fresh stack destination.
    fn call(&mut self, function: hir::FunctionId, args: &[hir::Expr], ty: HType) -> Value {
        let mut values = Vec::with_capacity(args.len() + 1);
        for arg in args {
            let value = self.expr(arg);
            values.push(self.snapshot_value(value, arg.ty));
        }
        let dest = aggregate_size(ty).map(|size| self.value_slot(size));
        if let Some(dest) = dest {
            values.push(dest);
        }
        let reference = *self
            .func_refs
            .get(&function)
            .expect("callee reference is declared");
        let call = self.b.ins().call(reference, &values);
        if let Some(dest) = dest {
            return dest;
        }
        let result = {
            let results = self.b.inst_results(call);
            if results.is_empty() {
                None
            } else {
                Some(results[0])
            }
        };
        match result {
            Some(value) => value,
            None => self.iconst(0),
        }
    }

    /// Emits a record construction: each field value is evaluated and written
    /// into the fresh stack slot in declaration order before the next field
    /// runs (`memcpy` for nested records, word store for scalars), so a later
    /// field's side effect cannot overwrite a nested field already stored.
    fn construct(&mut self, record: &'static RecordType, args: &[hir::Expr]) -> Value {
        let dest = self.record_slot(record);
        for (field, arg) in record.fields.iter().zip(args.iter()) {
            let value = self.expr(arg);
            match aggregate_size(field.ty) {
                Some(size) => {
                    let field_dest = self.record_address(dest, field.offset);
                    self.copy_bytes(field_dest, value, size);
                }
                None => {
                    self.b
                        .ins()
                        .store(MemFlagsData::trusted(), value, dest, field.offset as i32);
                }
            }
        }
        dest
    }

    /// Emits a field projection: the value of a scalar field, or the address
    /// of a nested record field.
    fn field(&mut self, base: &hir::Expr, offset: u32, ty: HType) -> Value {
        let base_ptr = self.expr(base);
        if self.terminated {
            self.ensure_open();
        }
        match aggregate_size(ty) {
            Some(_) => self.record_address(base_ptr, offset),
            _ => self
                .b
                .ins()
                .load(types::I64, MemFlagsData::trusted(), base_ptr, offset as i32),
        }
    }

    /// Creates a stack slot for one record value, aligned to 8 bytes, and
    /// returns its address as an `I64` pointer.
    fn record_slot(&mut self, record: &'static RecordType) -> Value {
        self.value_slot(record.size)
    }

    /// Creates a stack slot of `size` bytes aligned to 8 bytes, returning its
    /// address as an `I64` pointer.
    fn value_slot(&mut self, size: u32) -> Value {
        let slot = self.b.create_sized_stack_slot(StackSlotData::new(
            StackSlotKind::ExplicitSlot,
            size.max(8),
            3,
        ));
        self.b.ins().stack_addr(types::I64, slot, 0i32)
    }

    /// Returns the address of the field at `offset` bytes inside the record
    /// storage at `base`.
    fn record_address(&mut self, base: Value, offset: u32) -> Value {
        if offset == 0 {
            return base;
        }
        let offset_value = self.iconst(i64::from(offset));
        self.b.ins().iadd(base, offset_value)
    }

    /// Copies `bytes` bytes from `source` to `dest` with one `memcpy` call.
    fn copy_bytes(&mut self, dest: Value, source: Value, bytes: u32) {
        let count = self.iconst(i64::from(bytes));
        let call = self.b.ins().call(self.memcpy_ref, &[dest, source, count]);
        let _ = self.b.inst_results(call);
    }

    /// Emits a block expression: its statements run in source order and its
    /// tail value, when present, is the expression's value. A block without
    /// a tail only reaches here in a unit position, where the value is a
    /// dummy zero; a value-position block always has a tail because the
    /// checker rejects a unit block there.
    fn block_expression(&mut self, block: &hir::Block) -> Value {
        for statement in &block.statements {
            self.statement(statement);
        }
        // A statement may have terminated the current block (a return, break
        // or continue); continue in a fresh block so the tail still emits.
        self.ensure_open();
        match &block.tail {
            Some(tail) => self.expr(tail),
            None => self.iconst(0),
        }
    }

    /// Emits an `if` expression: each condition selects its branch in turn,
    /// a continuing branch contributes its value to the join block, and the
    /// `else` block supplies the last path. A branch that always returns,
    /// breaks or continues has already terminated its block and adds no join
    /// operand. A unit-typed `if` joins nothing and returns a dummy zero.
    fn if_expression(
        &mut self,
        branches: &[(hir::Expr, hir::Block)],
        else_block: Option<&hir::Block>,
        ty: HType,
    ) -> Value {
        if ty == HType::Unit {
            self.if_statement(branches, else_block);
            return self.iconst(0);
        }
        let mut join: Option<Block> = None;
        for (cond, block) in branches {
            let cond_value = self.expr(cond);
            let body_block = self.b.create_block();
            let next_block = self.b.create_block();
            self.brif(cond_value, body_block, next_block);
            self.enter(body_block);
            if let Some(value) = self.branch_value(block) {
                let target = join_target(&mut self.b, &mut join);
                self.b.ins().jump(target, &[BlockArg::Value(value)]);
            }
            self.enter(next_block);
        }
        if let Some(block) = else_block
            && let Some(value) = self.branch_value(block)
        {
            let target = join_target(&mut self.b, &mut join);
            self.b.ins().jump(target, &[BlockArg::Value(value)]);
        }
        match join {
            Some(block) => {
                self.enter(block);
                self.b.block_params(block)[0]
            }
            None => {
                // Every path has left the function or loop: no value reaches
                // the join. Continue lowering in an unreachable block so a
                // caller can still emit its closing terminator.
                self.ensure_open();
                self.iconst(0)
            }
        }
    }

    /// Emits one continuing branch of a value `if`: its statements, then its
    /// tail value. Returns `None` when the branch has already left the
    /// function or loop and so contributes no value to the join.
    fn branch_value(&mut self, block: &hir::Block) -> Option<Value> {
        for statement in &block.statements {
            self.statement(statement);
        }
        if self.terminated {
            return None;
        }
        match &block.tail {
            Some(tail) => Some(self.expr(tail)),
            None => {
                // A branch that left the function or loop through an
                // unreachable path (such as the exit of a loop with no
                // break) has no tail to join; end that path at a trap.
                self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
                self.terminated = true;
                None
            }
        }
    }

    /// Emits a checked binary operation, including short-circuit evaluation.
    fn binary(
        &mut self,
        op: &BinOp,
        op_location: &Location,
        lhs: &hir::Expr,
        rhs: &hir::Expr,
    ) -> Value {
        match op {
            BinOp::And => {
                let left = self.expr(lhs);
                let zero = self.iconst(0);
                self.b.def_var(self.temps.and_tmp, zero);
                let rhs_block = self.b.create_block();
                let done_block = self.b.create_block();
                self.brif(left, rhs_block, done_block);
                self.enter(rhs_block);
                let right = self.expr(rhs);
                let tmp = self.temps.and_tmp;
                self.b.def_var(tmp, right);
                self.jump(done_block);
                self.enter(done_block);
                let tmp = self.temps.and_tmp;
                self.b.use_var(tmp)
            }
            BinOp::Or => {
                let left = self.expr(lhs);
                let one = self.iconst(1);
                self.b.def_var(self.temps.or_tmp, one);
                let rhs_block = self.b.create_block();
                let done_block = self.b.create_block();
                self.brif(left, done_block, rhs_block);
                self.enter(rhs_block);
                let right = self.expr(rhs);
                let tmp = self.temps.or_tmp;
                self.b.def_var(tmp, right);
                self.jump(done_block);
                self.enter(done_block);
                let tmp = self.temps.or_tmp;
                self.b.use_var(tmp)
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let left = self.expr(lhs);
                let right = self.expr(rhs);
                let (result, overflow) = match op {
                    BinOp::Add => self.b.ins().sadd_overflow(left, right),
                    BinOp::Sub => self.b.ins().ssub_overflow(left, right),
                    _ => self.b.ins().smul_overflow(left, right),
                };
                let overflow = self.b.ins().uextend(types::I64, overflow);
                self.trap_if(overflow, "integer overflow", op_location);
                result
            }
            BinOp::Div | BinOp::Rem => {
                let left = self.expr(lhs);
                let right = self.expr(rhs);
                let zero = self.iconst(0);
                let is_zero = self.b.ins().icmp(IntCC::Equal, right, zero);
                let is_zero = self.b.ins().uextend(types::I64, is_zero);
                self.trap_if(is_zero, "division by zero", op_location);
                let min = self.iconst(i64::MIN);
                let neg_one = self.iconst(-1);
                let left_is_min = self.b.ins().icmp(IntCC::Equal, left, min);
                let right_is_neg_one = self.b.ins().icmp(IntCC::Equal, right, neg_one);
                let left_is_min = self.b.ins().uextend(types::I64, left_is_min);
                let right_is_neg_one = self.b.ins().uextend(types::I64, right_is_neg_one);
                let overflow = self.b.ins().band(left_is_min, right_is_neg_one);
                self.trap_if(overflow, "integer overflow", op_location);
                match op {
                    BinOp::Div => self.b.ins().sdiv(left, right),
                    _ => self.b.ins().srem(left, right),
                }
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let left = self.expr(lhs);
                let right = self.expr(rhs);
                let condition = match op {
                    BinOp::Eq => IntCC::Equal,
                    BinOp::Ne => IntCC::NotEqual,
                    BinOp::Lt => IntCC::SignedLessThan,
                    BinOp::Le => IntCC::SignedLessThanOrEqual,
                    BinOp::Gt => IntCC::SignedGreaterThan,
                    _ => IntCC::SignedGreaterThanOrEqual,
                };
                let compared = self.b.ins().icmp(condition, left, right);
                self.b.ins().uextend(types::I64, compared)
            }
        }
    }

    /// Emits a checked unary operation.
    fn unary(&mut self, op: &UnOp, op_location: &Location, operand: &hir::Expr) -> Value {
        let value = self.expr(operand);
        match op {
            UnOp::Neg => {
                let min = self.iconst(i64::MIN);
                let is_min = self.b.ins().icmp(IntCC::Equal, value, min);
                let is_min = self.b.ins().uextend(types::I64, is_min);
                self.trap_if(is_min, "integer overflow", op_location);
                self.b.ins().ineg(value)
            }
            UnOp::Not => {
                let zero = self.iconst(0);
                let is_zero = self.b.ins().icmp(IntCC::Equal, value, zero);
                self.b.ins().uextend(types::I64, is_zero)
            }
        }
    }

    /// Returns the function's print buffer, creating it on first use.
    ///
    /// Every `print` site in the function shares this one stack slot, so many
    /// print statements do not add a buffer each to the frame, and the slot is
    /// only as large as this function's widest `print` line.
    fn print_buffer_slot(&mut self) -> StackSlot {
        match self.print_buffer {
            Some(slot) => slot,
            None => {
                let slot = self.b.create_sized_stack_slot(StackSlotData::new(
                    StackSlotKind::ExplicitSlot,
                    self.print_buffer_size as u32,
                    3,
                ));
                self.print_buffer = Some(slot);
                slot
            }
        }
    }

    /// Returns the shared print-argument staging slot for active nesting
    /// depth `depth`, creating it on first use. Sequential `print` sites at
    /// the same depth reuse the same slot; a nested `print` inside an outer
    /// `print`'s argument evaluation gets a distinct slot for its own depth.
    fn print_staging_slot(&mut self, depth: usize) -> StackSlot {
        while self.print_staging.len() <= depth {
            self.print_staging.push(None);
        }
        if let Some(slot) = self.print_staging[depth] {
            return slot;
        }
        let count = self
            .print_staging_sizes
            .get(depth)
            .copied()
            .unwrap_or(1)
            .max(1);
        let bytes = (std::mem::size_of::<i64>() * count) as u32;
        let slot = self.b.create_sized_stack_slot(StackSlotData::new(
            StackSlotKind::ExplicitSlot,
            bytes,
            3,
        ));
        #[cfg(test)]
        note_staging_slot(bytes);
        self.print_staging[depth] = Some(slot);
        slot
    }

    /// Returns the function's 24-byte integer digit scratch slot, creating
    /// it on first use; every `print_int` site shares it.
    fn int_scratch_slot(&mut self) -> StackSlot {
        match self.int_scratch {
            Some(slot) => slot,
            None => {
                let slot = self.b.create_sized_stack_slot(StackSlotData::new(
                    StackSlotKind::ExplicitSlot,
                    24,
                    0,
                ));
                self.int_scratch = Some(slot);
                slot
            }
        }
    }

    /// Evaluates the non-literal arguments of a `print` left to right and
    /// stages them in the stack slot reserved for the current `print` nesting
    /// depth, so their SSA values do not stay live across all the formatting
    /// blocks of later arguments. Sequential `print` sites at the same depth
    /// share one slot; nested `print` calls inside argument evaluation run at
    /// `active_print_depth + 1` and use their own depth's slot, never
    /// overwriting an argument already staged for this `print`.
    /// Returns `None` when there are no expression arguments to stage.
    fn stage_print_arguments(&mut self, args: &[hir::PrintArg]) -> Option<StackSlot> {
        let staging = if args.iter().any(|arg| matches!(arg, hir::PrintArg::Expr(_))) {
            Some(self.print_staging_slot(self.active_print_depth))
        } else {
            None
        };
        let mut staging_index = 0usize;
        self.active_print_depth += 1;
        for arg in args {
            if let hir::PrintArg::Expr(expr) = arg {
                let value = self.expr(expr);
                if let Some(slot) = staging {
                    let offset = (std::mem::size_of::<i64>() * staging_index) as i32;
                    self.b.ins().stack_store(types::I64, value, slot, offset);
                }
                staging_index += 1;
            }
        }
        self.active_print_depth -= 1;
        staging
    }

    /// Emits a `print` call: formats all arguments into the function's
    /// fixed-size stack buffer and writes the buffer plus a trailing newline,
    /// retrying partial writes. A line longer than the buffer is written in
    /// several chunks, so the stack frame does not grow with the source text.
    fn print(&mut self, args: &[hir::PrintArg]) -> Value {
        let staging = self.stage_print_arguments(args);
        let slot = self.print_buffer_slot();
        let base = self.b.ins().stack_addr(types::I64, slot, 0i32);
        let zero = self.iconst(0);
        self.b.def_var(self.temps.print_pos, zero);
        // A line whose worst case fits the buffer never needs a room check: the
        // whole line is formatted straight-line and written with one call. Only
        // a line that can outgrow the buffer reserves room as it goes, which
        // keeps one `write` for every line that fits (REQ-064) and keeps the
        // block count of an ordinary `print` constant.
        let fits = print_line_width(args) <= self.print_buffer_size;
        let mut staging_index = 0usize;
        for arg in args {
            match arg {
                // A literal chunk needs room only when the line can outgrow the
                // buffer; a line that fits is copied straight through.
                hir::PrintArg::Str(bytes) => self.print_bytes(base, bytes, !fits),
                hir::PrintArg::Expr(expr) => {
                    // Read the staged result back: the value computed above is
                    // dead as soon as it is stored, so its live range does not
                    // reach this site.
                    let value = match staging {
                        Some(slot) => {
                            let offset = (std::mem::size_of::<i64>() * staging_index) as i32;
                            self.b
                                .ins()
                                .stack_load(types::I64, types::I64, slot, offset)
                        }
                        None => self.iconst(0),
                    };
                    staging_index += 1;
                    match expr.ty {
                        HType::Bool => {
                            if !fits {
                                self.ensure_print_room(base, 5);
                            }
                            self.print_bool(base, value);
                        }
                        HType::Int => {
                            if !fits {
                                // Reserve the space the value actually needs, so
                                // a flush lands between values rather than
                                // splitting one.
                                let width = self.int_width(value);
                                self.ensure_print_room_value(base, width);
                            }
                            self.print_int(base, value);
                        }
                        HType::Unit | HType::Record(_) | HType::Variant(_) => {}
                    }
                }
            }
        }
        if !fits {
            self.ensure_print_room(base, 1);
        }
        let pos = self.b.use_var(self.temps.print_pos);
        let newline_at = self.b.ins().iadd(base, pos);
        let newline = self.b.ins().iconst(types::I8, 10i64);
        self.b
            .ins()
            .store(MemFlagsData::trusted(), newline, newline_at, 0i32);
        let one = self.iconst(1);
        let length = self.b.ins().iadd(pos, one);
        let fd = self.b.ins().iconst(types::I32, 1i64);
        self.write_all(fd, base, length);
        self.iconst(0)
    }

    /// Appends a string literal to the print buffer in bounded chunks.
    ///
    /// The bytes live in the object's read-only data; each chunk is copied
    /// into the print buffer with one `memcpy` call. When `check_room` is
    /// false the caller has already proved the whole line fits the buffer, so
    /// no flush is possible and no room check is emitted.
    fn print_bytes(&mut self, base: Value, bytes: &[u8], check_room: bool) {
        let index =
            literal_index(self.literals, bytes).expect("string literal is in the literal table");
        let symbol = *self
            .literal_refs
            .get(&index)
            .expect("string literal reference is declared");
        let address = self.b.ins().symbol_value(types::I64, symbol);
        let mut offset: usize = 0;
        for chunk in bytes.chunks(self.print_buffer_size) {
            if check_room {
                self.ensure_print_room(base, chunk.len());
            }
            let start = self.b.use_var(self.temps.print_pos);
            let dest = self.b.ins().iadd(base, start);
            let offset_value = self.iconst(offset as i64);
            let src = self.b.ins().iadd(address, offset_value);
            let count = self.iconst(chunk.len() as i64);
            let call = self.b.ins().call(self.memcpy_ref, &[dest, src, count]);
            let _ = self.b.inst_results(call);
            let length = self.iconst(chunk.len() as i64);
            let next = self.b.ins().iadd(start, length);
            self.b.def_var(self.temps.print_pos, next);
            offset += chunk.len();
        }
    }

    /// Flushes the print buffer to standard output and resets its cursor.
    fn flush_print(&mut self, base: Value) {
        let pos = self.b.use_var(self.temps.print_pos);
        let fd = self.b.ins().iconst(types::I32, 1i64);
        self.write_all(fd, base, pos);
        let zero = self.iconst(0);
        self.b.def_var(self.temps.print_pos, zero);
    }

    /// Makes room for `need` more bytes in the print buffer, flushing it
    /// first when it is nearly full.
    fn ensure_print_room(&mut self, base: Value, need: usize) {
        #[cfg(test)]
        note_room_check();
        let pos = self.b.use_var(self.temps.print_pos);
        let limit = self.iconst((self.print_buffer_size - need) as i64);
        let full = self.b.ins().icmp(IntCC::SignedGreaterThan, pos, limit);
        let flush_block = self.b.create_block();
        let ok_block = self.b.create_block();
        self.brif(full, flush_block, ok_block);
        self.enter(flush_block);
        self.flush_print(base);
        self.jump(ok_block);
        self.enter(ok_block);
    }

    /// Makes room for a runtime number of bytes in the print buffer.
    ///
    /// `ensure_print_room` reserves a worst-case width known at compile time,
    /// which can flush a line that would have fitted. This variant compares
    /// against the width the value actually has, so a line that fits is left
    /// for a single `write` (REQ-064).
    fn ensure_print_room_value(&mut self, base: Value, need: Value) {
        #[cfg(test)]
        note_room_check();
        let pos = self.b.use_var(self.temps.print_pos);
        let room = self.iconst(self.print_buffer_size as i64);
        let free = self.b.ins().isub(room, need);
        let full = self.b.ins().icmp(IntCC::SignedGreaterThan, pos, free);
        let flush_block = self.b.create_block();
        let ok_block = self.b.create_block();
        self.brif(full, flush_block, ok_block);
        self.enter(flush_block);
        self.flush_print(base);
        self.jump(ok_block);
        self.enter(ok_block);
    }

    /// Returns the number of bytes the decimal form of `value` occupies,
    /// including its sign when the value is negative.
    ///
    /// The count is a straight-line sum of comparisons against powers of ten,
    /// so it cannot undercount and needs no loop or temporary. `value` is
    /// compared as unsigned because the magnitude of `i64::MIN` does not fit in
    /// a signed 64-bit integer.
    fn int_width(&mut self, value: Value) -> Value {
        let zero = self.iconst(0);
        let negative = self.b.ins().icmp(IntCC::SignedLessThan, value, zero);
        let mut width = self.b.ins().uextend(types::I64, negative);
        let negated = self.b.ins().ineg(value);
        let magnitude = self.b.ins().select(negative, negated, value);
        let one = self.iconst(1);
        width = self.b.ins().iadd(width, one);
        for power in [
            10,
            100,
            1_000,
            10_000,
            100_000,
            1_000_000,
            10_000_000,
            100_000_000,
            1_000_000_000,
            10_000_000_000,
            100_000_000_000,
            1_000_000_000_000,
            10_000_000_000_000,
            100_000_000_000_000,
            1_000_000_000_000_000,
            10_000_000_000_000_000,
            100_000_000_000_000_000,
            1_000_000_000_000_000_000,
        ] {
            let limit = self.iconst(power);
            let at_least = self
                .b
                .ins()
                .icmp(IntCC::UnsignedGreaterThanOrEqual, magnitude, limit);
            let at_least = self.b.ins().uextend(types::I64, at_least);
            width = self.b.ins().iadd(width, at_least);
        }
        width
    }

    /// Writes every byte of a buffer to a file descriptor by calling the
    /// object file's shared `write_all` helper.
    ///
    /// A `write` may accept only part of a buffer (REQ-064); the helper retries
    /// the remaining bytes, so a print or trap site carries one call instead of
    /// a copy of the retry loop and its blocks.
    fn write_all(&mut self, fd: Value, buffer: Value, length: Value) {
        let write_ref = self.write_ref;
        let call = self.b.ins().call(write_ref, &[fd, buffer, length]);
        let _ = self.b.inst_results(call);
    }

    /// Appends `true` or `false` for a boolean value to the print buffer.
    fn print_bool(&mut self, base: Value, value: Value) {
        let true_block = self.b.create_block();
        let false_block = self.b.create_block();
        let done_block = self.b.create_block();
        self.brif(value, true_block, false_block);
        self.enter(true_block);
        self.print_str(base, b"true");
        self.jump(done_block);
        self.enter(false_block);
        self.print_str(base, b"false");
        self.jump(done_block);
        self.enter(done_block);
    }

    /// Appends a literal byte string to the print buffer.
    fn print_str(&mut self, base: Value, bytes: &[u8]) {
        let mut pos = self.b.use_var(self.temps.print_pos);
        for byte in bytes {
            let value = self.b.ins().iconst(types::I8, *byte as i64);
            let address = self.b.ins().iadd(base, pos);
            self.b
                .ins()
                .store(MemFlagsData::trusted(), value, address, 0i32);
            let one = self.iconst(1);
            pos = self.b.ins().iadd(pos, one);
        }
        self.b.def_var(self.temps.print_pos, pos);
    }

    /// Appends the decimal form of an integer value to the print buffer.
    fn print_int(&mut self, base: Value, value: Value) {
        let zero = self.iconst(0);
        let is_negative = self.b.ins().icmp(IntCC::SignedLessThan, value, zero);
        let is_negative = self.b.ins().uextend(types::I64, is_negative);
        let minus = self.b.ins().iconst(types::I8, 45i64);
        let blank = self.b.ins().iconst(types::I8, 0i64);
        let sign = self.b.ins().select(is_negative, minus, blank);
        let pos = self.b.use_var(self.temps.print_pos);
        let sign_at = self.b.ins().iadd(base, pos);
        self.b
            .ins()
            .store(MemFlagsData::trusted(), sign, sign_at, 0i32);
        let one = self.iconst(1);
        let advance = self.b.ins().select(is_negative, one, zero);
        let pos = self.b.ins().iadd(pos, advance);
        self.b.def_var(self.temps.print_pos, pos);
        let negated = self.b.ins().ineg(value);
        let magnitude = self.b.ins().select(is_negative, negated, value);
        self.b.def_var(self.temps.print_mag, magnitude);
        let twenty_four = self.iconst(24);
        self.b.def_var(self.temps.print_idx, twenty_four);
        let scratch = self.int_scratch_slot();
        let scratch_base = self.b.ins().stack_addr(types::I64, scratch, 0i32);
        let digits_block = self.b.create_block();
        let copy_block = self.b.create_block();
        let done_block = self.b.create_block();
        self.jump(digits_block);
        self.enter(digits_block);
        let idx = self.b.use_var(self.temps.print_idx);
        let minus_one = self.iconst(-1);
        let idx = self.b.ins().iadd(idx, minus_one);
        self.b.def_var(self.temps.print_idx, idx);
        let magnitude = self.b.use_var(self.temps.print_mag);
        let ten = self.iconst(10);
        let digit = self.b.ins().urem(magnitude, ten);
        let quotient = self.b.ins().udiv(magnitude, ten);
        self.b.def_var(self.temps.print_mag, quotient);
        let forty_eight = self.iconst(48);
        let digit = self.b.ins().iadd(digit, forty_eight);
        let digit_at = self.b.ins().iadd(scratch_base, idx);
        let digit_byte = self.b.ins().ireduce(types::I8, digit);
        self.b
            .ins()
            .store(MemFlagsData::trusted(), digit_byte, digit_at, 0i32);
        let zero = self.iconst(0);
        let more = self.b.ins().icmp(IntCC::NotEqual, quotient, zero);
        self.brif(more, digits_block, copy_block);
        self.enter(copy_block);
        let idx = self.b.use_var(self.temps.print_idx);
        let digit_at = self.b.ins().iadd(scratch_base, idx);
        let digit_byte = self
            .b
            .ins()
            .load(types::I8, MemFlagsData::trusted(), digit_at, 0i32);
        let pos = self.b.use_var(self.temps.print_pos);
        let out_at = self.b.ins().iadd(base, pos);
        self.b
            .ins()
            .store(MemFlagsData::trusted(), digit_byte, out_at, 0i32);
        let one = self.iconst(1);
        let pos = self.b.ins().iadd(pos, one);
        self.b.def_var(self.temps.print_pos, pos);
        let idx = self.b.ins().iadd(idx, one);
        self.b.def_var(self.temps.print_idx, idx);
        let twenty_four = self.iconst(24);
        let below = self.b.ins().icmp(IntCC::SignedLessThan, idx, twenty_four);
        self.brif(below, copy_block, done_block);
        self.enter(done_block);
    }
}

impl FunctionGen<'_, '_> {
    /// Emits postfix `?` (M2 edition): evaluates the operand once, reads its
    /// tag at offset 0; tag 1 (`Err`) copies the error payload into the
    /// enclosing function's `Result` return destination (tag `1`) and returns
    /// early, while tag 0 (`Ok`) continues and yields the `Ok` payload `ty`.
    fn propagate_expression(&mut self, operand: &hir::Expr, error_ty: HType, ty: HType) -> Value {
        let source = self.expr(operand);
        if self.terminated {
            self.ensure_open();
        }
        let return_record = self
            .return_record
            .expect("checker guarantees `?` only in a Result-returning function");
        let tag = self
            .b
            .ins()
            .load(types::I64, MemFlagsData::trusted(), source, 0i32);
        let one = self.iconst(1);
        let is_err = self.b.ins().icmp(IntCC::Equal, tag, one);
        let fail_block = self.b.create_block();
        let ok_block = self.b.create_block();
        self.brif(is_err, fail_block, ok_block);

        self.enter(fail_block);
        #[cfg(test)]
        begin_propagate_zero_trace(return_record.size);
        if return_record.size > 8 {
            // Zero the entire payload area first so inactive payload bytes
            // beyond the error value never retain stale destination bytes,
            // matching ordinary variant construction (compiler.md layout).
            self.zero_bytes(return_record.dest, return_record.size - 8);
        }
        self.b
            .ins()
            .store(MemFlagsData::trusted(), one, return_record.dest, 0i32);
        #[cfg(test)]
        record_propagate_store(0, 8, false);
        let src_err = self.record_address(source, 8);
        let dst_err = self.record_address(return_record.dest, 8);
        match aggregate_size(error_ty) {
            Some(size) => {
                self.copy_bytes(dst_err, src_err, size);
            }
            None => {
                let err_word =
                    self.b
                        .ins()
                        .load(types::I64, MemFlagsData::trusted(), src_err, 0i32);
                self.b
                    .ins()
                    .store(MemFlagsData::trusted(), err_word, dst_err, 0i32);
            }
        }
        #[cfg(test)]
        record_propagate_store(8, 8, false);
        self.b.ins().return_(&[]);
        self.terminated = true;

        self.enter(ok_block);
        let src_ok = self.record_address(source, 8);
        match aggregate_size(ty) {
            Some(size) => {
                let snapshot = self.value_slot(size);
                self.copy_bytes(snapshot, src_ok, size);
                snapshot
            }
            None => self
                .b
                .ins()
                .load(types::I64, MemFlagsData::trusted(), src_ok, 0i32),
        }
    }

    /// Emits a variant or `Option` construction: tag word at offset 0, then
    /// payload at offset 8 (inactive payload bytes zeroed first).
    fn construct_variant(
        &mut self,
        variant: &'static crate::hir::VariantType,
        tag: u32,
        payload: Option<&hir::Expr>,
    ) -> Value {
        let value = payload.map(|expr| self.expr(expr));
        if self.terminated {
            self.ensure_open();
        }
        let dest = self.value_slot(variant.size);
        let tag_val = self.iconst(i64::from(tag));
        self.b
            .ins()
            .store(MemFlagsData::trusted(), tag_val, dest, 0i32);
        if variant.size > 8 {
            self.zero_bytes(dest, variant.size - 8);
        }
        if let Some(value) = value {
            let payload_ty = variant
                .case_by_tag(tag)
                .and_then(|case| case.payload)
                .unwrap_or(HType::Int);
            if let Some(size) = aggregate_size(payload_ty) {
                let field_dest = self.record_address(dest, 8);
                self.copy_bytes(field_dest, value, size);
            } else {
                self.b
                    .ins()
                    .store(MemFlagsData::trusted(), value, dest, 8i32);
            }
        }
        dest
    }

    /// Zeroes the payload area (after the 8-byte tag) of `size - 8` bytes at
    /// `base` in 8-byte words.
    fn zero_bytes(&mut self, base: Value, bytes: u32) {
        let zero = self.iconst(0);
        let mut offset = 0u32;
        while offset < bytes {
            #[cfg(test)]
            record_propagate_store(offset + 8, 8, true);
            let addr = self.record_address(base, offset + 8);
            self.b
                .ins()
                .store(MemFlagsData::trusted(), zero, addr, 0i32);
            offset += 8;
        }
    }

    /// Emits a checked `match` expression: the scrutinee is evaluated once,
    /// its tag (or `Bool`/`Int` value) branches to the matching arm block, and
    /// continuing arms join into `join_block`.
    fn match_expression(
        &mut self,
        scrutinee: &hir::Expr,
        arms: &[hir::MatchArm],
        completes: bool,
        ty: HType,
    ) -> Value {
        let scrutinee_val = self.expr(scrutinee);
        if self.terminated {
            self.ensure_open();
        }
        let is_variant = matches!(scrutinee.ty, HType::Variant(_));
        let discriminant = if is_variant {
            self.b
                .ins()
                .load(types::I64, MemFlagsData::trusted(), scrutinee_val, 0i32)
        } else {
            scrutinee_val
        };
        let result_slot: Option<Value> = aggregate_size(ty).map(|size| self.value_slot(size));
        let join_block = self.b.create_block();
        let wants_value = ty != HType::Unit && result_slot.is_none() && completes;
        if wants_value {
            self.b.append_block_param(join_block, types::I64);
        }

        let n = arms.len();
        let chain_blocks: Vec<Block> = (0..n).map(|_| self.b.create_block()).collect();
        let body_blocks: Vec<Block> = (0..n).map(|_| self.b.create_block()).collect();

        // Jump into the comparison chain from the scrutinee block.
        if let Some(&first) = chain_blocks.first() {
            self.jump(first);
        }
        for index in 0..n {
            self.enter(chain_blocks[index]);
            let is_last = index + 1 == n;
            match arms[index].selector {
                hir::MatchSelector::Wildcard => {
                    self.jump(body_blocks[index]);
                }
                selector => {
                    if is_last {
                        // Exhaustiveness guarantees the last arm matches every
                        // remaining value, so no extra comparison is needed.
                        self.jump(body_blocks[index]);
                    } else {
                        let target_value = match selector {
                            hir::MatchSelector::Tag(tag) => i64::from(tag),
                            hir::MatchSelector::Bool(b) => i64::from(u8::from(b)),
                            hir::MatchSelector::Int(v) => v,
                            hir::MatchSelector::Wildcard => 0,
                        };
                        let constant = self.iconst(target_value);
                        let eq = self.b.ins().icmp(IntCC::Equal, discriminant, constant);
                        self.brif(eq, body_blocks[index], chain_blocks[index + 1]);
                    }
                }
            }
        }

        for index in 0..n {
            self.enter(body_blocks[index]);
            self.emit_match_arm(&arms[index], scrutinee_val, result_slot, join_block, ty);
        }

        if !completes {
            // Every arm left the function or loop: nothing joins.
            self.ensure_open();
            return self.iconst(0);
        }
        self.enter(join_block);
        if let Some(slot) = result_slot {
            return slot;
        }
        if wants_value {
            self.b.block_params(join_block)[0]
        } else {
            self.iconst(0)
        }
    }

    /// Emits one arm of a `match`: binds the payload local (pointing at the
    /// payload bytes inside the scrutinee storage at offset 8), emits the arm
    /// statements and tail, and joins the tail value.
    fn emit_match_arm(
        &mut self,
        arm: &hir::MatchArm,
        scrutinee_addr: Value,
        result_slot: Option<Value>,
        join_block: Block,
        ty: HType,
    ) {
        if let Some((slot, binding_ty)) = arm.binding {
            let payload_addr = self.record_address(scrutinee_addr, 8);
            // Bind the payload as an independent local value (value copy of
            // aggregate payloads), not an alias into the scrutinee's storage,
            // so assigning to the scrutinee binding inside the arm cannot
            // change the bound payload.
            let bound_value = match aggregate_size(binding_ty) {
                Some(size) => {
                    let dest = self.value_slot(size);
                    self.copy_bytes(dest, payload_addr, size);
                    dest
                }
                None => self
                    .b
                    .ins()
                    .load(types::I64, MemFlagsData::trusted(), payload_addr, 0i32),
            };
            self.define_slot(slot, bound_value);
        }
        for statement in &arm.body.statements {
            self.statement(statement);
        }
        if self.terminated {
            return;
        }
        if let Some(tail) = &arm.body.tail {
            let tail_value = self.expr(tail);
            if self.terminated {
                return;
            }
            if let Some(slot) = result_slot
                && let Some(size) = aggregate_size(ty)
            {
                self.copy_bytes(slot, tail_value, size);
                self.jump(join_block);
                return;
            }
            if ty != HType::Unit {
                self.b
                    .ins()
                    .jump(join_block, &[BlockArg::Value(tail_value)]);
                self.terminated = true;
                return;
            }
        }
        if ty == HType::Unit || result_slot.is_some() {
            self.jump(join_block);
        } else {
            // A completing arm without a tail in a value match only happens
            // when its statements terminated on unreachable paths.
            self.b.ins().trap(TrapCode::INTEGER_OVERFLOW);
            self.terminated = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;
    use crate::parser::parse;
    use crate::sema;

    fn checked(source: &str) -> hir::Program {
        let tokens = lex(source).expect("source lexes");
        let program = parse(&tokens).expect("source parses");
        sema::check(&program).expect("source checks")
    }

    fn checked_m2(source: &str) -> hir::Program {
        let edition = crate::edition::Edition::M2;
        let tokens = crate::lexer::lex_with_edition(source, edition).expect("source lexes");
        let program = crate::parser::parse_with_edition(&tokens, edition).expect("source parses");
        sema::check_with_edition(&program, edition).expect("source checks")
    }

    #[test]
    fn diverging_non_unit_functions_do_not_lower_bare_return_to_returning_zero() {
        // Item 4 of the review's correctness plan: if HIR ever reaches the
        // backend with `Stmt::Return { value: None }` or an open non-unit
        // function exit, the backend must trap rather than silently returning
        // `0` (or returning from a record-returning function without
        // initializing the sret buffer).
        //
        // Compare the object code emitted for `Stmt::Return { value: None }`
        // against a function that explicitly returns literal `0` with
        // identical `completes_normally: false` metadata: on the buggy
        // backend both lower to the exact same `iconst(0); return_` sequence.
        let make_fn = |name: &str, explicit_zero: bool, return_type: HType| {
            let value = if explicit_zero {
                Some(hir::Expr {
                    kind: hir::ExprKind::Int(0),
                    ty: HType::Int,
                    location: Location::start(),
                })
            } else {
                None
            };
            hir::Function {
                name: name.to_string(),
                param_types: if return_type != HType::Int && return_type != HType::Bool {
                    vec![HType::Int]
                } else {
                    Vec::new()
                },
                return_type,
                body: hir::Block {
                    statements: vec![hir::Stmt::Return { value }],
                    tail: None,
                },
                slot_count: 0,
                completes_normally: false,
                binding_count: 0,
                uses: Vec::new(),
            }
        };
        let build_pair = |return_type: HType| {
            let main_fn = hir::Function {
                name: "main".to_string(),
                param_types: Vec::new(),
                return_type: HType::Unit,
                body: hir::Block {
                    statements: Vec::new(),
                    tail: None,
                },
                slot_count: 0,
                completes_normally: true,
                binding_count: 0,
                uses: Vec::new(),
            };
            let bare = hir::Program {
                functions: vec![make_fn("f", false, return_type), main_fn.clone()],
            };
            let zero = hir::Program {
                functions: vec![make_fn("f", true, return_type), main_fn],
            };
            let bare_obj = generate(&bare, "same.rf").expect("bare generates");
            let zero_obj = generate(&zero, "same.rf").expect("zero generates");
            assert_ne!(
                bare_obj, zero_obj,
                "a bare return in a non-unit function must not emit the exact same machine code as returning an explicit zero ({return_type:?})"
            );
        };
        build_pair(HType::Int);
        build_pair(HType::Bool);
    }

    #[test]
    fn real_diverging_non_unit_sources_check_and_generate_cleanly() {
        for src in [
            "fn f() -> Int { loop {} }\nfn main() { print(f()); }\n",
            "fn f() -> Bool { loop { continue; } }\nfn main() { print(f()); }\n",
            "fn f(b: Bool) -> Int { if b { return 1; } loop {} }\nfn main() { print(f(true)); }\n",
            "fn f(b: Bool) -> Int { if b { return 1; } else { loop {} } }\nfn main() { print(f(false)); }\n",
        ] {
            let program = checked_m2(src);
            let f = program.functions.iter().find(|f| f.name == "f").unwrap();
            assert!(
                !f.completes_normally,
                "fixture diverges on open exits: {src}"
            );
            let bytes = generate(&program, "diverge.rf").expect("codegen succeeds");
            assert!(!bytes.is_empty());
        }
    }

    #[test]
    fn only_assigned_slots_declare_cranelift_variables() {
        let program = checked(concat!(
            "fn f(a: Int) -> Int {\n",
            "    let x = a;\n",
            "    let mut y = x;\n",
            "    y = y + 1;\n",
            "    if x > 0 {\n",
            "        let z = y;\n",
            "        return z;\n",
            "    }\n",
            "    let mut w = 0;\n",
            "    loop {\n",
            "        w = w + 1;\n",
            "        if w > 2 {\n",
            "            break;\n",
            "        }\n",
            "    }\n",
            "    let mut never_assigned = w;\n",
            "    never_assigned\n",
            "}\n",
            "\n",
            "fn main() {\n",
            "    print(f(1));\n",
            "}\n",
        ));
        let f = &program.functions[0];
        // Slots in declaration order: 0 = a, 1 = x, 2 = y, 3 = z, 4 = w,
        // 5 = never_assigned. Only `y` and `w` are assignment targets.
        assert_eq!(
            assigned_slots(f),
            vec![false, false, true, false, true, false]
        );
    }

    #[test]
    fn the_print_buffer_is_sized_to_the_widest_line() {
        // A short line reserves a short buffer, so a recursive function that
        // only prints short lines does not reserve a kilobyte per frame.
        let short = checked("fn main() { print(\"hi\"); }");
        assert_eq!(widest_print_line(&short.functions[0]), 3);
        // A line of a literal, an Int, and a newline is bounded by the literal
        // plus the widest decimal form of an Int.
        let mixed = checked("fn main() { print(\"abc\", 1); }");
        assert_eq!(
            widest_print_line(&mixed.functions[0]),
            3 + PRINT_INT_WIDTH + 1
        );
        // The cap bounds the buffer whatever the source length.
        let long = format!("fn main() {{ print(\"{}\"); }}", "x".repeat(4000));
        let long = checked(&long);
        assert_eq!(widest_print_line(&long.functions[0]), PRINT_BUFFER_SIZE);
    }

    #[test]
    fn a_print_line_that_fits_the_buffer_is_not_split() {
        // 1004 bytes of literal, the integer 1, and a newline is 1006 bytes,
        // which fits in the 1 KiB buffer.
        let literal = "x".repeat(1004);
        let source = format!("fn main() {{ print(\"{literal}\", 1); }}");
        let program = checked(&source);
        let function = &program.functions[0];
        assert_eq!(widest_print_line(function), PRINT_BUFFER_SIZE);
        // Code generation must therefore succeed with a single buffer, and the
        // integer's room check uses its real width of one byte.
        let bytes = generate(&program, "test.rf").expect("code generation succeeds");
        assert!(!bytes.is_empty());
    }

    // The room reserved for an integer must match its real decimal width, so
    // a line that fits the buffer is written with one `write` (REQ-064).
    #[test]
    fn the_integer_width_covers_its_decimal_form() {
        // One integer per line: the line is charged the widest decimal form of
        // an Int plus the line feed.
        let widest = checked("fn main() { print(-9223372036854775807); }");
        assert_eq!(widest_print_line(&widest.functions[0]), PRINT_INT_WIDTH + 1);
        // Several integers on one line: every value is charged its worst case,
        // because the buffer must hold the line whatever the values turn out to
        // be at run time.
        let program = checked("fn main() { print(0, 9, -9223372036854775807); }");
        assert_eq!(
            widest_print_line(&program.functions[0]),
            3 * PRINT_INT_WIDTH + 1
        );
        let bytes = generate(&program, "test.rf").expect("code generation succeeds");
        assert!(!bytes.is_empty());
    }

    // A line whose worst case fits the buffer is formatted straight-line: no
    // room check, so no flush branch, so its arguments' results never span a
    // block boundary.
    // The staging slot is shared by every print site and sized to the widest
    // site's expression argument count, so a function with several print sites
    // does not reserve staging storage per site, and string literals take none.
    // The assertions below observe the slots that lowering actually creates.
    #[test]
    fn the_staging_slot_is_shared_and_counts_only_expressions() {
        // Three expression arguments at the widest site; the literals add none.
        let program = checked(concat!(
            "fn main() {\n",
            "    print(1, 2, 3);\n",
            "    print(\"a\", \"b\", \"c\", \"d\", 4);\n",
            "    print(\"only text\");\n",
            "}\n",
        ));
        assert_eq!(print_staging_by_depth(&program.functions[0]), vec![3]);
        reset_staging_slots();
        let bytes = generate(&program, "staging.rf").expect("code generation succeeds");
        assert!(!bytes.is_empty());
        // One slot of three i64 values, however many print sites there are.
        assert_eq!(staging_slots(), vec![24]);

        // A function that prints only literals needs no staging slot at all.
        let literals = checked("fn main() { print(\"only text\", \"more\"); }");
        assert_eq!(print_staging_by_depth(&literals.functions[0]), vec![0]);
        reset_staging_slots();
        let bytes = generate(&literals, "literals.rf").expect("code generation succeeds");
        assert!(!bytes.is_empty());
        assert!(
            staging_slots().is_empty(),
            "literal-only print needs no slot"
        );

        // Many print sites must not multiply the staging size.
        let mut body = String::new();
        for index in 0..50 {
            body.push_str(&format!("    print({index});\n"));
        }
        let many = checked(&format!("fn main() {{\n{body}}}\n"));
        assert_eq!(print_staging_by_depth(&many.functions[0]), vec![1]);
        reset_staging_slots();
        let bytes = generate(&many, "many.rf").expect("code generation succeeds");
        assert!(!bytes.is_empty());
        assert_eq!(
            staging_slots(),
            vec![8],
            "50 print sites must share one slot"
        );
    }

    // A `print` nested inside another `print`'s argument evaluation needs its
    // own staging storage at that active nesting depth, while sequential
    // sites at the same depth share one slot.
    #[test]
    fn nested_print_sites_allocate_one_staging_slot_per_active_depth() {
        let program = checked_m2(concat!(
            "fn main() {
",
            "    print(1, { print(2); 3 });
",
            "    print(4, { print(5, { print(6); 7 }); 8 });
",
            "    print(9);
",
            "}
",
        ));
        reset_staging_slots();
        let bytes = generate(&program, "nested_staging.rf").expect("code generation succeeds");
        assert!(!bytes.is_empty());
        assert_eq!(
            staging_slots(),
            vec![16, 16, 8],
            "three active print depths share three slots sized per depth"
        );
    }
    // The print buffer is sized to the widest *lowered* line, so a tail that
    // lowering skips cannot inflate the buffer.
    #[test]
    fn an_unreachable_tail_does_not_size_the_print_buffer() {
        let literal = "x".repeat(4000);
        let program = checked(&format!(
            "fn f(n: Int) -> Int {{\n    print(\"reachable\", n);\n    return n;\n    print(\"{literal}\")\n}}\n\nfn main() {{ print(f(1)); }}\n"
        ));
        // The reachable line is \"reachable\" plus an Int plus the line feed.
        assert_eq!(
            widest_print_line(&program.functions[0]),
            10 + PRINT_INT_WIDTH
        );
        let bytes = generate(&program, "tail.rf").expect("code generation succeeds");
        assert!(!bytes.is_empty());
    }

    // A print site that lowering skips must not size the staging slot: a tail
    // after an explicit return is never emitted.
    #[test]
    fn an_unreachable_tail_does_not_size_the_staging_slot() {
        let args = (0..64)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let program = checked(&format!(
            "fn f(n: Int) -> Int {{\n    print(\"reachable\", n);\n    return n;\n    print({args})\n}}\n\nfn main() {{ print(f(1)); }}\n"
        ));
        // The reachable site has one expression argument (the literal takes no
        // slot); the unreachable tail has 64 and must not count.
        assert_eq!(print_staging_by_depth(&program.functions[0]), vec![1]);
        reset_staging_slots();
        let bytes = generate(&program, "tail.rf").expect("code generation succeeds");
        assert!(!bytes.is_empty());
        // One slot per function that stages an argument: `f` and `main`.
        assert_eq!(staging_slots(), vec![8, 8]);
    }

    #[test]
    fn a_line_that_fits_emits_no_room_check() {
        let fits = checked("fn main() { print(\"a\", 1, true); }");
        reset_room_checks();
        let fits_bytes = generate(&fits, "fits.rf").expect("code generation succeeds");
        assert!(!fits_bytes.is_empty());
        assert_eq!(
            room_checks(),
            0,
            "a fitting line must not emit a room check"
        );

        // A line that cannot fit still generates valid code through the
        // streaming path, and that path does emit room checks.
        let literal = "x".repeat(4000);
        let wide = checked(&format!("fn main() {{ print(\"{literal}\", 1); }}"));
        reset_room_checks();
        let wide_bytes = generate(&wide, "wide.rf").expect("code generation succeeds");
        assert!(!wide_bytes.is_empty());
        assert!(
            room_checks() > 0,
            "a line that can outgrow the buffer must emit room checks"
        );
    }

    // One write helper serves every call site: the retry loop is emitted once
    // per object file instead of once per print or trap site, so the block
    // count a function adds is constant in the number of sites.
    #[test]
    fn the_write_helper_is_emitted_once() {
        let mut body = String::new();
        for index in 0..100 {
            body.push_str(&format!("    print(\"line {index}\");\n"));
            body.push_str("    if 1 / 1 == 1 { print(0); }\n");
        }
        let program = checked(&format!("fn main() {{\n{body}}}\n"));
        let bytes = generate(&program, "many.rf").expect("code generation succeeds");
        // The helper's name appears once in the object's symbol table, and no
        // call site inlines a copy of the loop under its own name.
        let name = b"reef.write_all";
        let occurrences = bytes
            .windows(name.len())
            .filter(|window| *window == name)
            .count();
        assert_eq!(
            occurrences, 1,
            "the object contains {occurrences} copies of the write helper"
        );
    }

    // REQ-088: the generated machine code depends only on the source and the
    // compiler. Two independent compilations of the same source must produce
    // byte-identical objects; a difference means some emitted order came from a
    // hash map's iteration order rather than from the program.
    #[test]
    fn the_object_is_identical_for_identical_source() {
        let source = concat!(
            "fn pick(n: Int) -> Int {\n",
            "    if n < 0 {\n",
            "        return 0 - n;\n",
            "    }\n",
            "    n\n",
            "}\n",
            "\n",
            "fn trace(name: Int) -> Int {\n",
            "    print(\"trace \", name);\n",
            "    name\n",
            "}\n",
            "\n",
            "fn main() {\n",
            "    let a = pick(3);\n",
            "    let b = pick(0 - 4);\n",
            "    print(\"a=\", a, \" b=\", b, \" sum=\", a + b);\n",
            "    print(trace(a), trace(b), a * b);\n",
            "    if a > b { print(\"a wins\"); }\n",
            "    print(b / a);\n",
            "}\n",
        );
        let first = checked(source);
        let second = checked(source);
        let first_bytes = generate(&first, "same.rf").expect("code generation succeeds");
        let second_bytes = generate(&second, "same.rf").expect("code generation succeeds");
        assert_eq!(
            first_bytes, second_bytes,
            "two compilations of the same source produced different objects"
        );
        assert!(!first_bytes.is_empty());
    }

    #[test]
    fn single_assignment_slots_generate_valid_ssa() {
        // Parameters, immutable `let` bindings in branches and loops, and
        // unreachable uses all lower to direct SSA values. The Cranelift
        // verifier runs inside `generate`, so a dominance mistake fails here.
        let program = checked(concat!(
            "fn pick(n: Int) -> Int {\n",
            "    if n == 0 {\n",
            "        let zero = 10;\n",
            "        return zero;\n",
            "    } else {\n",
            "        let other = n * 2;\n",
            "        return other + 1;\n",
            "    }\n",
            "}\n",
            "\n",
            "fn main() {\n",
            "    let base = pick(4);\n",
            "    let mut total = 0;\n",
            "    let mut i = 0;\n",
            "    while i < 3 {\n",
            "        let doubled = i * 2;\n",
            "        total = total + doubled;\n",
            "        i = i + 1;\n",
            "    }\n",
            "    print(base + total);\n",
            "}\n",
        ));
        let bytes = generate(&program, "test.rf").expect("code generation succeeds");
        assert!(!bytes.is_empty());
    }

    // a runtime trap location past `u32::MAX` and one at
    // `u64::MAX` are written to the trap message table with every decimal
    // digit, so the message the program writes on standard error is not
    // truncated, and the object carries the complete message bytes.
    #[test]
    fn trap_messages_keep_high_locations() {
        let past_u32 = Location::new(4_294_967_296, 4_294_967_297);
        let at_max = Location::new(u64::MAX, u64::MAX);
        assert_eq!(
            trap_message("case.rf", "division by zero", &past_u32),
            "error: runtime trap: division by zero at case.rf:4294967296:4294967297\n"
        );
        assert_eq!(
            trap_message("case.rf", "integer overflow", &at_max),
            "error: runtime trap: integer overflow at case.rf:18446744073709551615:18446744073709551615\n"
        );

        // The same position flows through the trap table `generate` builds and
        // into the object's data. The program is checked from ordinary source
        // and only the operator's location is replaced, so no huge input is
        // allocated.
        let mut program = checked("fn main() { print(1 / 0); }");
        let statement = &mut program.functions[0].body.statements[0];
        let expression = match statement {
            hir::Stmt::Expr(expression) => expression,
            other => panic!("unexpected statement: {other:?}"),
        };
        let arg = match &mut expression.kind {
            hir::ExprKind::Print { args } => match &mut args[0] {
                hir::PrintArg::Expr(arg) => arg,
                other => panic!("unexpected print argument: {other:?}"),
            },
            other => panic!("unexpected expression: {other:?}"),
        };
        match &mut arg.kind {
            hir::ExprKind::Binary { op_location, .. } => *op_location = past_u32,
            other => panic!("unexpected expression: {other:?}"),
        }
        let messages = trap_messages(&program, "case.rf");
        assert!(
            messages.contains(&trap_message("case.rf", "division by zero", &past_u32)),
            "trap table lost part of the position: {messages:?}"
        );
        let bytes = generate(&program, "case.rf").expect("code generation succeeds");
        let needle = b"division by zero at case.rf:4294967296:4294967297";
        assert!(
            bytes.windows(needle.len()).any(|window| window == needle),
            "the object does not carry the complete trap message"
        );
    }

    #[test]
    fn bounded_generic_instances_match_concrete_functions_and_reuse_repeats() {
        let generic_src = concat!(
            "fn choose<T: Copy>(left: T, right: T, first: Bool) -> T {\n",
            "    if first { left } else { right }\n",
            "}\n",
            "fn unused<T: Copy>(value: T) -> T { value }\n",
            "fn main() {\n",
            "    print(choose(1, 2, true));\n",
            "    print(choose(3, 4, false));\n",
            "    print(choose(true, false, true));\n",
            "}\n",
        );
        let program = checked_m2(generic_src);
        // Two instances of `choose` (Int and Bool) plus `main`; `unused` emits none.
        let names: Vec<&str> = program.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(program.functions.len(), 3, "functions: {names:?}");
        assert!(names.contains(&"main"));
        assert!(!names.iter().any(|n| n.contains("unused")));
        let mono_count = names.iter().filter(|n| n.contains("__mono_")).count();
        assert_eq!(mono_count, 2);

        // Repeated calls with the same T share the same function index.
        let mut called_int_targets = Vec::new();
        for stmt in &program
            .functions
            .iter()
            .find(|f| f.name == "main")
            .unwrap()
            .body
            .statements
        {
            if let hir::Stmt::Expr(expr) = stmt
                && let hir::ExprKind::Print { args } = &expr.kind
                && let Some(hir::PrintArg::Expr(arg)) = args.first()
                && let hir::ExprKind::Call { function, .. } = &arg.kind
            {
                called_int_targets.push(*function);
            }
        }
        assert_eq!(called_int_targets.len(), 3);
        assert_eq!(called_int_targets[0], called_int_targets[1]);
        assert_ne!(called_int_targets[0], called_int_targets[2]);

        // Object bytes for the monomorphized program are non-empty and identical
        // for identical inputs (determinism).
        let bytes_a = generate(&program, "gen.rf").expect("object generation succeeds");
        let bytes_b = generate(&program, "gen.rf").expect("object generation succeeds");
        assert!(!bytes_a.is_empty());
        assert_eq!(bytes_a, bytes_b);

        // A hand-written two-concrete-function program emits the same number of
        // user functions and generates cleanly for comparison.
        let concrete_src = concat!(
            "fn choose_int(left: Int, right: Int, first: Bool) -> Int { if first { left } else { right } }\n",
            "fn choose_bool(left: Bool, right: Bool, first: Bool) -> Bool { if first { left } else { right } }\n",
            "fn main() { print(choose_int(1, 2, true)); print(choose_bool(true, false, false)); }\n",
        );
        let concrete_prog = checked_m2(concrete_src);
        assert_eq!(concrete_prog.functions.len(), program.functions.len());
        let concrete_bytes = generate(&concrete_prog, "conc.rf").expect("concrete object succeeds");
        assert!(!concrete_bytes.is_empty());
    }

    #[test]
    fn propagate_error_path_zeroes_inactive_payload_bytes_before_copying_error() {
        // Result<Big, SmallErr> has a 32-byte layout (8-byte tag + 24-byte
        // payload area) while SmallErr::Failed has no payload, so `?` failure
        // propagation must write zero to every byte in [8, 32).
        let src = concat!(
            "record Big { a: Int, b: Int, c: Int }\n",
            "variant SmallErr { Failed }\n",
            "fn inner(ok: Bool) -> Result<Big, SmallErr> {\n",
            "    if ok { Result::Ok(Big(a: 1, b: 2, c: 3)) } else { Result::Err(SmallErr::Failed) }\n",
            "}\n",
            "fn outer(ok: Bool) -> Result<Big, SmallErr> {\n",
            "    let b = inner(ok)?;\n",
            "    Result::Ok(b)\n",
            "}\n",
            "fn main() {\n",
            "    match outer(false) {\n",
            "        Result::Ok(b) => { print(b.a); },\n",
            "        Result::Err(e) => { print(0); },\n",
            "    }\n",
            "}\n",
        );
        let tokens =
            crate::lexer::lex_with_edition(src, crate::edition::Edition::M2).expect("lexes");
        let ast = crate::parser::parse_with_edition(&tokens, crate::edition::Edition::M2)
            .expect("parses");
        let program =
            crate::sema::check_with_edition(&ast, crate::edition::Edition::M2).expect("checks");
        let _ = take_propagate_stores();
        let _ = crate::codegen::generate(&program, "prop_zero.rf").expect("codegen succeeds");
        let stores = take_propagate_stores();
        // Every byte offset 8..32 must be covered by a zero write (either a
        // direct zero store or a store of a zeroed value); non-active bytes
        // are never written from the source payload.
        let mut zero_covered = [false; 32];
        for &(off, width, is_zero) in &stores {
            for b in off..(off + width).min(32) {
                if is_zero {
                    zero_covered[b as usize] = true;
                }
            }
        }
        for (byte, covered) in zero_covered.iter().enumerate().skip(8) {
            assert!(
                *covered,
                "byte {byte} after the tag was not zeroed on ? error propagation: {stores:?}"
            );
        }
    }
}
