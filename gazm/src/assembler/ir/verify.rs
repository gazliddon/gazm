//! Compare writes in order. A later write can overwrite an earlier one,
//! so inspecting the final binary alone cannot check a relocated program.
use super::{Action, Assembler, AssemblyPlan, Ast, AstNodeId, Lowered, Target};
use crate::{assembler::compile, error::GResult, frontend::AstNodeKind::*, messages::phase};
use gazm_ir::{Layout, Op};

pub(in crate::assembler) fn verify(
    ir: &Lowered,
    layout: &Layout<AstNodeId, Target>,
    asm: &mut Assembler,
    tree: &Ast,
    plan: &AssemblyPlan,
) -> GResult<()> {
    // Only grabmem needs to observe the memory image before later overwrites.
    let mut memory = plan
        .entries()
        .iter()
        .any(|entry| {
            tree.tree
                .get(entry.node_id)
                .is_some_and(|n| matches!(n.value().item, GrabMem))
        })
        .then(|| asm.get_binary().data.to_vec());
    let mut bytes = Vec::new();
    let mut writes = Vec::new();
    phase("emission", || {
        compile::compile_observed(asm, tree, plan, |asm, entry, fixup| {
            let node = tree
                .tree
                .get(entry.node_id)
                .ok_or_else(|| "missing plan source".to_string())?;
            let kind = fixup.unwrap_or(&node.value().item);
            if matches!(
                kind,
                TargetSpecific(_)
                    | LiteralBytes(_)
                    | EmitBytes(_)
                    | EmitWords(_)
                    | EmitLongs(_)
                    | EmitQuads(_)
                    | GrabMem
                    | Fill
                    | ZeroWords
                    | DcbFill(_)
                    | EmitString(_)
                    | IncBinResolved { .. }
            ) {
                let binary = asm.get_binary();
                let (logical, physical) = binary.range_to_write_address(entry.pc);
                let data = binary
                    .data
                    .get(physical.clone())
                    .ok_or_else(|| format!("invalid physical range {physical:?}"))?;
                bytes.extend_from_slice(data);
                writes.push((entry.node_id, logical.start, physical.start, bytes.len()));
            }
            Ok(())
        })
    })?;
    phase("ir_verify", || {
        let mut expected = writes.into_iter();
        let mut start = 0;
        let mut offset = 0isize;
        layout.replay(
            |e| format!("IR verification at {:?}: {:?}", e.source, e.error),
            |stmt, ctx, data| {
                match stmt.op {
                    Op::Origin(_) | Op::Section { .. } => offset = 0,
                    Op::Action(id) => {
                        if let Action::Put(arg) = ir.actions[id] {
                            offset = super::output::put_offset(ctx, arg)?;
                        }
                    }
                    _ => {}
                }
                let copy;
                let data = if let Op::Copy { source, .. } = stmt.op {
                    copy = super::output::snapshot(
                        memory.as_deref().ok_or("missing grabmem image")?,
                        ctx,
                        source,
                    )?;
                    Some(copy.as_slice())
                } else {
                    data
                };
                let Some(data) = data else {
                    return Ok(());
                };
                let physical = ctx
                    .pc
                    .checked_add_signed(offset)
                    .ok_or_else(|| "physical address overflow".to_string())?;
                let (source, pc, dest, end) = expected
                    .next()
                    .ok_or_else(|| format!("extra IR write at ${:04X}", ctx.pc))?;
                if (source, pc, dest) != (stmt.source, ctx.pc, physical)
                    || bytes[start..end] != *data
                {
                    let actual = (stmt.source, ctx.pc, physical, data.len());
                    let expected = (source, pc, dest, end - start);
                    let before = &bytes[start..end];
                    let diff = before.iter().zip(data).position(|(x, y)| x != y);
                    return Err(format!(
                        "IR write mismatch {actual:?} vs {expected:?}, byte {diff:?}"
                    ));
                }
                if let Some(image) = &mut memory {
                    // The matched legacy write above already checked this range.
                    image[physical..physical + data.len()].copy_from_slice(data);
                }
                start = end;
                Ok(())
            },
        )?;
        let binary = asm.get_binary();
        if expected.next().is_some()
            || layout.end_pc() != binary.get_write_address()
            || offset != binary.get_write_offset()
        {
            return Err(
                "IR and legacy layout have different writes or final addresses".to_string(),
            );
        }
        for section in &asm.asm_out.sections {
            if ir
                .sections
                .get(&section.name)
                .and_then(|id| layout.section_range(*id))
                .as_ref()
                != Some(&section.logical_range)
            {
                return Err(format!("IR section range differs for {}", section.name));
            }
        }
        Ok(())
    })?;
    Ok(())
}
