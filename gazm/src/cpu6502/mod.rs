//! NMOS 6502 backend. Select the width during sizing and keep it through emission.
use crate::{
    assembler::{write_relative_byte, Assembler, Sizer},
    cpukind::CpuKind,
    error::GResult,
    frontend::{
        err_fatal, err_kind_nomatch, from_item_children_tspan, get_str, keyword, parse_expr,
        AstNodeKind, CpuAssemblyErrorKind, CpuSpecific, NodeId, PResult, TSpan, TokenKind,
    },
    semantic::{AstNodeId, AstNodeRef},
};
use emu6502::cpu_core::{builtin, AddrModeEnum as Mode};
use unraveler::{alt, kind, Collection};

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Op {
    opcode: u8,
    short: Option<u8>,
}
impl From<Op> for AstNodeKind {
    fn from(op: Op) -> Self {
        Self::TargetSpecific(CpuSpecific::Cpu6502(op))
    }
}

pub fn lex_identifier(text: &str) -> TokenKind {
    if builtin::modes(text).is_some() {
        TokenKind::CpuOpcode(CpuKind::Cpu6502)
    } else {
        TokenKind::Label
    }
}

fn take(input: TSpan, token: TokenKind) -> Option<TSpan> {
    if input.first()?.kind == token {
        input.drop(1).ok()
    } else {
        None
    }
}

pub fn parse_opcode<'a>(input: TSpan<'a>) -> PResult<'a, NodeId> {
    use Mode::*;
    use TokenKind::{
        CloseBracket, Comma, CpuOpcode, GreaterThan, Hash, Identifier, LessThan, OpenBracket,
    };
    let (rest, sp) = alt((Identifier, CpuOpcode(CpuKind::Cpu6502)))(input)?;
    let modes = builtin::modes(get_str(&sp)).ok_or_else(|| err_kind_nomatch(sp))?;
    let finish = |tail: TSpan<'a>, mode, short, children: &[NodeId]| {
        let Some(opcode) = modes.get(mode).filter(|_| tail.is_empty()) else {
            return err_fatal(sp, CpuAssemblyErrorKind::OperandsDontMatch);
        };
        Ok((
            tail,
            from_item_children_tspan(Op { opcode, short }, children, sp),
        ))
    };
    if rest.is_empty() {
        if modes.get(Accumulator).is_some() {
            return finish(rest, Accumulator, None, &[]);
        }
        if modes.get(Inherent).is_none() {
            return err_fatal(sp, CpuAssemblyErrorKind::MissingOperand);
        }
        return finish(rest, Inherent, None, &[]);
    }
    // The prefix distinguishes immediate, indirect and forced-width
    // operands. A bare identifier (including a symbol named A) is still
    // an expression unless this instruction accepts the accumulator.
    let (operand, force) = match rest.first().map(|t| t.kind) {
        Some(Hash) => {
            let (r, _) = kind(Hash)(rest)?;
            let (tail, expr) = parse_expr(r)?;
            return finish(tail, Immediate, None, &[expr]);
        }
        Some(OpenBracket) => {
            let (r, _) = kind(OpenBracket)(rest)?;
            let (r, expr) = parse_expr(r)?;
            if let Some(r) = take(r, Comma) {
                let (r, _) = keyword("x")(r)?;
                let (tail, _) = kind(CloseBracket)(r)?;
                return finish(tail, IndirectX, None, &[expr]);
            }
            let (r, _) = kind(CloseBracket)(r)?;
            if let Some(r) = take(r, Comma) {
                let (tail, _) = keyword("y")(r)?;
                return finish(tail, IndirectY, None, &[expr]);
            }
            return finish(r, Indirect, None, &[expr]);
        }
        Some(Identifier) if rest.length() == 1 && modes.get(Accumulator).is_some() => {
            if let Ok((tail, _)) = keyword("a")(rest) {
                return finish(tail, Accumulator, None, &[]);
            }
            (rest, None)
        }
        Some(LessThan) => (kind(LessThan)(rest)?.0, Some(true)),
        Some(GreaterThan) => (kind(GreaterThan)(rest)?.0, Some(false)),
        _ => (rest, None),
    };
    let (r, expr) = parse_expr(operand)?;
    if modes.get(Relative).is_some() && force.is_none() {
        return finish(r, Relative, None, &[expr]);
    }
    let (tail, small, large) = if let Some(r) = take(r, Comma) {
        if let Ok((tail, _)) = keyword("x")(r) {
            (tail, ZeroPageX, AbsoluteX)
        } else {
            let (tail, _) = keyword("y")(r)?;
            (tail, ZeroPageY, AbsoluteY)
        }
    } else {
        (r, ZeroPage, Absolute)
    };
    match force {
        Some(true) => finish(tail, small, None, &[expr]),
        Some(false) => finish(tail, large, None, &[expr]),
        None if modes.get(large).is_none() => finish(tail, small, None, &[expr]),
        None => finish(tail, large, modes.get(small), &[expr]),
    }
}

pub fn size_node_internal(
    sizer: &mut Sizer,
    asm: &mut Assembler,
    id: AstNodeId,
    mut op: Op,
) -> GResult<()> {
    let node = sizer.get_node(id);
    if let Some(short) = op.short {
        if matches!(
            asm.try_eval_first_arg(node, sizer.scopes.scope()),
            Some(0..=255)
        ) {
            op = Op {
                opcode: short,
                short: None,
            };
            sizer.set_node_fixup(id, op);
        }
    }
    let info = &builtin::OPCODES[op.opcode as usize];
    if info.undocumented && !asm.opts.allow_undocumented {
        return Err(asm.make_user_error(
            "Undocumented 6502 opcode. Set allow-undocumented = true on this target to enable it",
            node, true,
        ).into());
    }
    sizer.advance_pc(info.opcode_data.size as usize);
    Ok(())
}

pub fn compile_node(asm: &mut Assembler, node: AstNodeRef, op: Op, scope: u64) -> GResult<()> {
    let pc = asm.get_binary().get_write_address();
    let info = &builtin::OPCODES[op.opcode as usize];
    asm.write_byte(op.opcode, node)?;
    if info.opcode_data.size == 1 {
        return Ok(());
    }
    let (value, _) = asm.eval_first_arg(node, scope)?;
    match info.addr_mode {
        Mode::Relative => {
            if !(0..=65535).contains(&value) {
                return Err(asm
                    .make_user_error("Invalid 6502 branch address", node, true)
                    .into());
            }
            let delta = (value as u16).wrapping_sub((pc as u16).wrapping_add(2)) as i16;
            write_relative_byte(asm, node, pc as i64 + 2 + i64::from(delta), pc, 2)?
        }
        _ if info.opcode_data.size == 2 => asm.write_byte_check_size(value, node)?,
        _ => asm.write_word_check_size(value, node)?,
    }
    Ok(())
}

#[cfg(feature = "ir-verify")]
pub(crate) mod ir;

#[cfg(test)]
mod tests;
