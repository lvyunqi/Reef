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

#[path = "codegen/branch.rs"]
mod branch;
#[path = "codegen/stmts.rs"]
mod stmts;
#[path = "codegen/values.rs"]
mod values;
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
}

impl FunctionGen<'_, '_> {}
