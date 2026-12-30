//! Declaration and Cranelift lowering of the shared `reef.write_all` runtime
//! helper (short writes, `EINTR` retry and `EAGAIN` poll loop).

use super::*;

/// Declares the imported `memcpy` the generated code calls to copy literal
/// bytes. It is declared after the data items, in the same order the object
/// writer has always seen its declarations.
pub(super) fn declare_memcpy(module: &mut ObjectModule) -> Result<FuncId, String> {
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
pub(super) fn define_literals(
    module: &mut ObjectModule,
    literals: &[Vec<u8>],
) -> Result<Vec<DataId>, String> {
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
pub(super) fn define_messages(
    module: &mut ObjectModule,
    messages: &[String],
) -> Result<Vec<DataId>, String> {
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
pub(super) fn declare_write_all(module: &mut ObjectModule) -> Result<FuncId, String> {
    let mut write_all_sig = Signature::new(CallConv::SystemV);
    write_all_sig.params.push(AbiParam::new(types::I32));
    write_all_sig.params.push(AbiParam::new(types::I64));
    write_all_sig.params.push(AbiParam::new(types::I64));
    module
        .declare_function("reef.write_all", Linkage::Local, &write_all_sig)
        .map_err(|e| e.to_string())
}

/// Emits the shared `write_all` helper: write every byte, retrying short and
/// interrupted writes and waiting for writability on `EAGAIN`.
///
/// The helper is one function per object file, so a program with many print and
/// trap sites does not carry a copy of this loop at each of them. It takes the
/// file descriptor, the buffer address, and the length, and returns nothing:
/// a failed write ends the attempt, as before.
pub(super) fn emit_write_all(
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
