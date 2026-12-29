//! Standalone IR output. Source handles supply positions and diagnostics.
//! All byte values, addresses and directive operands come from the IR.
use super::{Action, Lowered, Target};
use crate::{
    assembler::{AccessType, Assembler, BinRef},
    error::{GResult, GazmErrorKind},
    frontend::MsgPart,
    sections::SectionDescriptor,
    semantic::{Ast, AstNodeId, AstNodeRef},
    status_mess,
};
use gazm_ir::{Context, Layout, Op, Value};
use grl_sources::ItemType;

pub(super) fn put_offset(ctx: &Context<'_>, arg: Value) -> Result<isize, String> {
    let dest = ctx.resolve(arg).map_err(|e| format!("IR put: {e:?}"))?;
    let addr = usize::try_from(dest).map_err(|_| "invalid put address")?;
    isize::try_from(addr as i128 - ctx.pc as i128).map_err(|_| "put offset overflow".to_string())
}

// Snapshot before writing so overlapping ranges behave like the legacy assembler.
pub(super) fn snapshot(memory: &[u8], ctx: &Context<'_>, source: Value) -> Result<Vec<u8>, String> {
    let start = ctx
        .resolve(source)
        .map_err(|e| format!("grabmem source: {e:?}"))?;
    usize::try_from(start)
        .ok()
        .and_then(|i| memory.get(i..))
        .and_then(|tail| tail.get(..ctx.next_pc - ctx.pc))
        .map(<[u8]>::to_vec)
        .ok_or_else(|| "grabmem range outside binary".to_string())
}

fn action(
    asm: &mut Assembler,
    node: AstNodeRef,
    ctx: &Context<'_>,
    action: &Action,
) -> GResult<()> {
    let value = |arg: Value| ctx.resolve(arg).map_err(|e| format!("IR directive: {e:?}"));
    let address =
        |arg| usize::try_from(value(arg)?).map_err(|_| "negative address or count".to_string());
    match action {
        Action::Exec(arg) => asm.asm_out.exec_addr = Some(address(*arg)?),
        Action::Put(arg) => {
            asm.get_binary_mut()
                .set_write_offset(put_offset(ctx, *arg)?);
        }
        Action::Write(path, start, count) => {
            let start = address(*start)?;
            let end = start
                .checked_add(address(*count)?)
                .filter(|&n| n <= asm.get_binary().data.len())
                .ok_or_else(|| asm.make_user_error("writebin outside binary", node, true))?;
            crate::messages::phase("rom_extract", || asm.add_bin_to_write(path, start..end))?;
        }
        Action::Reference(path, dest, count) => {
            let (_, data) = asm.read_binary_file(path)?;
            let dest = address(*dest)?;
            let size = count.map(address).transpose()?.unwrap_or(data.len());
            if size > data.len() || dest.checked_add(size).is_none() {
                return Err(asm
                    .make_user_error("invalid reference range", node, true)
                    .into());
            }
            asm.get_binary_mut().add_bin_reference(
                &BinRef {
                    file: path.clone(),
                    start: 0,
                    size,
                    dest,
                },
                &data,
            );
        }
        Action::Message {
            condition,
            parts,
            values,
        } => {
            if condition.map(value).transpose()?.is_some_and(|n| n != 0) {
                return Ok(());
            }
            let mut text = String::new();
            for part in parts {
                match part {
                    MsgPart::Text(t) => text.push_str(t),
                    MsgPart::Value(i) => text.push_str(
                        &value(
                            *values
                                .get(*i)
                                .ok_or("missing message operand".to_string())?,
                        )?
                        .to_string(),
                    ),
                }
            }
            if condition.is_some() {
                let suffix = if text.is_empty() {
                    text
                } else {
                    format!(": {text}")
                };
                return Err(asm
                    .make_user_error(format!("assertion failed{suffix}"), node, true)
                    .into());
            }
            if !text.is_empty() {
                status_mess!("{text}");
            }
        }
    }
    Ok(())
}

pub(in crate::assembler) fn emit(
    asm: &mut Assembler,
    tree: &Ast,
    ir: &Lowered,
    layout: &Layout<AstNodeId, Target>,
) -> GResult<()> {
    for (symbol, label) in ir.labels.iter() {
        if let Some(value) = layout.label_value(label) {
            asm.set_symbol_value_internal(symbol, value as usize)?;
        }
    }
    asm.asm_out.sections = ir
        .sections
        .iter()
        .filter_map(|(name, &id)| {
            let range = layout.section_range(id)?;
            Some(SectionDescriptor::new(
                name,
                range.clone(),
                range,
                AccessType::ReadWrite,
            ))
        })
        .collect();
    if !asm.opts.skip_source_map {
        asm.asm_out.source_map.reserve(layout.visits());
    }
    // Match the symbol snapshot exposed by the debugger. Layout binds every
    // frame, then replay restores the indices of the last visited statement.
    let mut values = vec![None; ir.symbols.len()];
    let mut bind = |slot: u32, n| values[slot as usize] = Some(n);
    layout
        .for_each_binding(&mut bind)
        .map_err(|e| format!("IR binding: {e:?}"))?;
    enum ReplayError {
        Encoding(gazm_ir::Failure<AstNodeId>),
        Output(GazmErrorKind),
    }
    let mut write = |stmt: &gazm_ir::Statement<AstNodeId, Target>,
                     ctx: &Context<'_>,
                     data: Option<&[u8]>|
     -> GResult<()> {
        let node = tree
            .tree
            .get(stmt.source)
            .ok_or_else(|| "missing IR source".to_string())?;
        ctx.for_each_index(&mut bind);
        let mut kind = ItemType::Command;
        match &stmt.op {
            Op::Section { .. } | Op::Origin(_) => asm.get_binary_mut().set_write_address(ctx.pc, 0),
            Op::Align(_) | Op::Reserve { .. } => asm.get_binary_mut().skip(ctx.next_pc - ctx.pc),
            Op::Action(i) => {
                action(asm, node, ctx, &ir.actions[*i])?;
                if matches!(ir.actions[*i], Action::Message { .. }) {
                    return Ok(());
                }
            }
            Op::Copy { source, .. } => {
                let bytes = snapshot(&asm.get_binary().data, ctx, *source)
                    .map_err(|msg| asm.make_user_error(msg, node, true))?;
                let result = asm.get_binary_mut().write_bytes(&bytes);
                asm.binary_error_map(node, result)?;
            }
            Op::Instruction(Target::M6809(crate::cpu6809::ir::M6809::SetDp(page))) => {
                let n = ctx.resolve(*page).map_err(|e| format!("setdp: {e:?}"))?;
                asm.asm_out
                    .set_dp(u8::try_from(n).map_err(|_| "invalid direct page".to_string())?);
                kind = ItemType::OpCode;
            }
            Op::Instruction(_) => kind = ItemType::OpCode,
            _ => {}
        }
        if let Some(bytes) = data {
            let result = asm.get_binary_mut().write_bytes(bytes);
            asm.binary_error_map(node, result)?;
        }
        if asm.get_binary().get_write_address() != ctx.next_pc {
            return Err(asm
                .make_user_error("IR output address differs from layout", node, true)
                .into());
        }
        if let Some(facts) = &mut asm.asm_out.source_facts {
            if ctx.next_pc > ctx.pc && (data.is_some() || matches!(stmt.op, Op::Copy { .. })) {
                let (logical, physical) = asm.asm_out.binary.range_to_write_address(ctx.pc);
                let mut macros: Vec<_> = ctx.call_sites().collect();
                macros.reverse();
                facts.writes.push(crate::assembler::facts::EmittedRange {
                    logical,
                    physical,
                    origin: facts.origin(node),
                    macros,
                    instruction: matches!(stmt.op, Op::Instruction(_)),
                });
            }
        }
        if !asm.opts.skip_source_map {
            asm.add_source_mapping(&node.value().pos, ctx.pc, kind);
        }
        Ok(())
    };
    layout
        .replay(ReplayError::Encoding, |stmt, ctx, data| {
            write(stmt, ctx, data).map_err(ReplayError::Output)
        })
        .map_err(|err| match err {
            ReplayError::Output(e) => e,
            ReplayError::Encoding(e) => ir.diagnostic(asm, tree, e),
        })?;
    for (&symbol, value) in ir.symbols.iter().zip(values) {
        if let Some(n) = value {
            asm.get_symbols_mut()
                .set_value_for_id(symbol, n)
                .map_err(|e| format!("IR symbol: {e}"))?;
        }
    }
    asm.set_pc_symbol_internal(layout.end_pc())
}
