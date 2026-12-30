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

#[path = "codegen/analysis.rs"]
mod analysis;
use analysis::{
    assigned_slots, called_functions, function_literals, function_traps, literal_index,
    print_line_width, print_staging_by_depth, string_literals, trap_message, trap_messages,
    widest_print_line,
};

#[path = "codegen/write_all.rs"]
mod write_all;

#[path = "codegen/print.rs"]
mod print;
use write_all::{
    declare_memcpy, declare_write_all, define_literals, define_messages, emit_write_all,
};

#[cfg(test)]
#[path = "codegen/tests.rs"]
mod tests;

/// Largest stack buffer the compiler will use to format one `print` line.
///
/// A function's buffer is sized to its widest `print` line and never exceeds
/// this cap; a wider line is streamed through the buffer in chunks.
const PRINT_BUFFER_SIZE: usize = 1024;

/// Widest decimal form of a 64-bit integer, including the sign.
const PRINT_INT_WIDTH: usize = 21;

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
