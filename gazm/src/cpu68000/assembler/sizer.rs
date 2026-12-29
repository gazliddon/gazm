#![deny(unused_imports)]
use crate::assembler::{Assembler, Sizer};
use crate::cpu68000::{
    frontend::{Ea68000, Instr68000, NodeKind68000, Operand68000},
    isa::table,
};
use crate::error::GResult;
use crate::semantic::AstNodeId;

use emu68000::isa::{Form, Size};

use NodeKind68000::OpCode;

/// Extension words for one EA operand.
fn ea_ext_words(ea: &Ea68000, size: Size) -> usize {
    match ea {
        Ea68000::Dn(_)
        | Ea68000::An(_)
        | Ea68000::AnInd(_)
        | Ea68000::AnPostInc(_)
        | Ea68000::AnPreDec(_)
        | Ea68000::Sr
        | Ea68000::Ccr => 0,
        Ea68000::Disp16(_)
        | Ea68000::DispIdx { .. }
        | Ea68000::AbsW
        | Ea68000::PcDisp16
        | Ea68000::PcDispIdx { .. } => 1,
        Ea68000::AbsL => 2,
        Ea68000::Imm => match size {
            Size::L => 2,
            _ => 1,
        },
        Ea68000::Abs => 0, // resolved below
    }
}

/// Size a 68000 node (registry entry: `crate::cpu68000::assembler::size_node_internal`).
pub fn size_node_internal(
    sizer: &mut Sizer,
    asm: &mut Assembler,
    id: AstNodeId,
    node_kind: NodeKind68000,
) -> GResult<()> {
    let current_scope_id = sizer.scopes.scope();
    let OpCode(row, ins) = node_kind else {
        return Err("expected 68000 instruction".to_string().into());
    };
    let node = sizer.get_node(id);
    let form = select_form(row, &ins, sizer.get_pc(), |index| {
        let expr = node.children().nth(index)?;
        asm.try_eval_node(expr, current_scope_id).ok()
    });
    let size = if let Some((row, ins)) = form {
        let size = instruction_size(row, &ins);
        sizer.set_node_fixup(id, OpCode(row, ins));
        size
    } else {
        instruction_size(row, &ins)
    };
    sizer.advance_pc(size);
    Ok(())
}

/// Resolve only operands known at this visit. Forward references keep
/// the conservative width even if a later pass could shorten them.
pub(crate) fn select_form(
    row: usize,
    ins: &Instr68000,
    pc: usize,
    mut value: impl FnMut(usize) -> Option<i64>,
) -> Option<(usize, Instr68000)> {
    let insn = table().row(row);
    match insn.form {
        Form::Bcc8 if !ins.short => {
            if value(0).is_some_and(|target| {
                let disp = target.wrapping_sub(pc as i64 + 2);
                disp != 0 && i8::try_from(disp).is_ok()
            }) {
                return None;
            }
            return Some((table().branch_w_row(insn.mnemonic)?, ins.clone()));
        }
        Form::Move
            if insn.size == Size::L
                && matches!(
                    (&ins.op1, &ins.op2),
                    (
                        Some(Operand68000::Ea(Ea68000::Imm)),
                        Some(Operand68000::Ea(Ea68000::Dn(_)))
                    )
                )
                && value(0).is_some_and(|v| i8::try_from(v).is_ok()) =>
        {
            let quick = table()
                .lookup("moveq", None)?
                .iter()
                .copied()
                .find(|&i| table().row(i).form == Form::Moveq)?;
            return Some((quick, ins.clone()));
        }
        _ => {}
    }
    let mut selected = None;
    let mut child = 0;
    for (index, operand) in [&ins.op1, &ins.op2].into_iter().enumerate() {
        let Some(operand) = operand else { continue };
        if matches!(operand, Operand68000::Ea(Ea68000::Abs)) {
            let short = value(child).is_some_and(|v| v < 0x8000);
            let updated = selected.get_or_insert_with(|| ins.clone());
            let dest = if index == 0 {
                &mut updated.op1
            } else {
                &mut updated.op2
            };
            *dest = Some(Operand68000::Ea(if short {
                Ea68000::AbsW
            } else {
                Ea68000::AbsL
            }));
        }
        child += usize::from(operand.has_expr());
    }
    selected.map(|ins| (row, ins))
}

pub(crate) fn instruction_size(row: usize, ins: &Instr68000) -> usize {
    let insn = table().row(row);
    match insn.form {
        Form::Bcc8 => return 2,
        Form::Bcc16 | Form::Dbcc => return 4,
        _ => {}
    }
    let mut size = 2;
    let imm_in_word = matches!(
        insn.form,
        Form::Addq | Form::ShiftImm | Form::Moveq | Form::Trap
    );
    for operand in [&ins.op1, &ins.op2].into_iter().flatten() {
        match operand {
            Operand68000::Ea(Ea68000::Imm) if imm_in_word => {}
            Operand68000::Ea(ea) => size += 2 * ea_ext_words(ea, insn.size),
            Operand68000::Movem(_) => size += 2,
        }
    }
    size
}
