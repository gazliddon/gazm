//! The Jaguar RISC (GPU/DSP) assembler: sizing and encoding.
//!
//! Every JRISC instruction is one 16-bit word (`op<<10 | r1<<5 | r2`);
//! `movei` adds a second word pair holding the 32-bit immediate, stored
//! low word first (rmac's `WORDSWAP32` long). `jr` encodes a word
//! displacement relative to the instruction address; everything else
//! resolves from operand expressions at assembly time.

use crate::assembler::{Assembler, Sizer};
use crate::cpujrisc::frontend::{JriscInsnAst, JriscOperand, JriscReg, NodeKindJrisc};
use crate::cpujrisc::isa::{JriscType, INDEX_REGS};
use crate::error::GResult;
use crate::semantic::{AstNodeId, AstNodeRef};

use NodeKindJrisc::OpCode;

/// Size a JRISC node: 2 bytes per instruction word; `movei` is 6
/// (opcode word + 32-bit immediate).
pub fn size_node_internal(
    sizer: &mut Sizer,
    _asm: &mut Assembler,
    _id: AstNodeId,
    node_kind: NodeKindJrisc,
) -> GResult<()> {
    let OpCode(ins) = node_kind;
    sizer.advance_pc(instruction_size(&ins));
    Ok(())
}

pub(crate) fn instruction_size(ins: &JriscInsnAst) -> usize {
    if ins.op.typ == JriscType::Movei {
        6
    } else {
        2
    }
}

/// Compile a JRISC node (registry entry: `crate::cpujrisc::assembler::compile_node`).
pub fn compile_node(
    asm: &mut Assembler,
    node: AstNodeRef,
    node_kind: NodeKindJrisc,
    current_scope_id: u64,
) -> GResult<()> {
    let OpCode(ins) = node_kind;
    let pc = asm.get_binary().get_write_address();

    let mut values = node
        .children()
        .map_while(|n| asm.try_eval_node(n, current_scope_id).ok());
    let words = instruction_words(&ins, pc, &mut values)
        .map_err(|msg| asm.make_user_error(msg, node, true))?;
    for word in words {
        asm.write_word(word, node)?;
    }
    Ok(())
}

/// Both assembly paths supply resolved operands in source order.
pub(crate) fn instruction_words(
    ins: &JriscInsnAst,
    pc: usize,
    values: &mut impl Iterator<Item = i64>,
) -> Result<smallvec::SmallVec<[u16; 3]>, String> {
    let imm = if ins.op.typ == JriscType::Movei {
        Some(values.next().ok_or("missing movei immediate")?)
    } else {
        None
    };
    let mut words = smallvec::SmallVec::new();
    words.push(encode(ins, pc, values)?);
    // Jaguar MOVEI stores the low word first.
    if let Some(v) = imm {
        words.push(v as u16);
        words.push((v >> 16) as u16);
    }
    Ok(words)
}

/// Resolve a register operand to a number; `what` describes the operand
/// for the error message (rmac: "missing register R0...R31").
fn eval_reg(
    values: &mut impl Iterator<Item = i64>,
    op: &JriscOperand,
    what: &str,
) -> Result<u8, String> {
    let v = match op {
        JriscOperand::RegLit(n) => *n as i64,
        JriscOperand::RegExpr(_) => values
            .next()
            .ok_or_else(|| "missing register R0...R31".to_string())?,
        _ => return Err("register expected".to_string()),
    };
    if !(0..=31).contains(&v) {
        return Err(format!("{what}: missing register R0...R31 ({v})"));
    }
    Ok(v as u8)
}

fn encode(
    ins: &JriscInsnAst,
    pc: usize,
    values: &mut impl Iterator<Item = i64>,
) -> Result<u16, String> {
    use JriscOperand::*;
    let op = ins.op;
    let base = (op.op & 0x3f) << 10;

    let first = || ins.op1.as_ref().ok_or("missing first operand");
    let second = || ins.op2.as_ref().ok_or("missing second operand");

    match op.typ {
        JriscType::None => Ok(base),

        JriscType::One => {
            let rd = eval_reg(values, second()?, "destination")?;
            // rmac stores bit 6 of the opcode parameter in reg1 (pack).
            Ok(base | (((op.op >> 6) & 0x1f) << 5) | rd as u16)
        }

        JriscType::Two => {
            let r1 = eval_reg(values, first()?, "operand 1")?;
            let r2 = eval_reg(values, second()?, "operand 2")?;
            Ok(base | ((r1 as u16) << 5) | r2 as u16)
        }

        JriscType::Num15 | JriscType::Num31 | JriscType::Num32 => {
            let imm = match first()? {
                Imm(_) => values
                    .next()
                    .ok_or_else(|| "missing immediate".to_string())?,
                _ => return Err("immediate expected".to_string()),
            };
            let (lo, hi, what) = match op.typ {
                JriscType::Num15 => (-16i64, 15i64, "constant out of range (-16 to 15)"),
                JriscType::Num31 => (0i64, 31i64, "constant out of range (0 to 31)"),
                _ => (1i64, 32i64, "constant out of range (1 to 32)"),
            };
            if !(lo..=hi).contains(&imm) {
                return Err(format!("{what} ({imm})"));
            }
            let field = if op.sub32 {
                32 - imm
            } else if op.typ == JriscType::Num32 && imm == 32 {
                0
            } else {
                imm
            };
            let rd = eval_reg(values, second()?, "destination")?;
            Ok(base | (((field as u16) & 0x1f) << 5) | rd as u16)
        }

        JriscType::Movei => {
            // First word: opcode with reg2 = destination, reg1 = 0.
            let rd = eval_reg(values, second()?, "destination")?;
            Ok(base | rd as u16)
        }

        JriscType::Move => {
            // `move pc,rd` -> opcode 51; `move rs,rd` -> opcode 34.
            let (opcode, r1) = match first()? {
                Pc => (51u16, 0u16),
                reg => (34u16, eval_reg(values, reg, "source")? as u16),
            };
            let rd = eval_reg(values, second()?, "destination")?;
            Ok((opcode << 10) | (r1 << 5) | rd as u16)
        }

        JriscType::Load | JriscType::Loadn => {
            // (Rn),Rd / (R14|R15 + n),Rd / (R14|R15 + rN),Rd.
            // loadb/loadw/loadp have their own fixed opcodes; the plain
            // `load` polymorphic form resolves the index variants.
            let plain = if op.typ == JriscType::Loadn {
                op.op
            } else {
                41
            };
            let (opcode, r1) = load_store_index(values, first()?, plain)?;
            let rd = eval_reg(values, second()?, "destination")?;
            Ok((opcode << 10) | ((r1 as u16) << 5) | rd as u16)
        }

        JriscType::Store | JriscType::Storen => {
            // Rs,(Rn) — note the swapped register fields.
            let rs = eval_reg(values, first()?, "source")?;
            let plain = if op.typ == JriscType::Storen {
                op.op
            } else {
                47
            };
            let (opcode, r1) = load_store_index(values, second()?, plain)?;
            Ok((opcode << 10) | ((r1 as u16) << 5) | rs as u16)
        }

        JriscType::Jr => {
            let cc = match ins.op1.as_ref() {
                Some(Cond(n)) => *n as u16,
                _ => 0,
            };
            let target = values
                .next()
                .ok_or_else(|| "missing jump target".to_string())?;
            let disp = target.wrapping_sub(pc as i64 + 2) / 2;
            if !(-16..=15).contains(&disp) {
                return Err(format!(
                    "PC relative overflow in JR (outside of -16 to 15): {disp}"
                ));
            }
            Ok(base | (((disp as u16) & 0x1f) << 5) | cc)
        }

        JriscType::Jump => {
            let cc = match ins.op1.as_ref() {
                Some(Cond(n)) => *n as u16,
                _ => 0,
            };
            // The ROM's encoding puts the register in reg1 and the
            // condition in reg2 (`jump mi,(r0)` = $D018: reg1=0, reg2=24).
            let (opcode, rn) = load_store_index(values, second()?, 52)?;
            Ok((opcode << 10) | ((rn as u16) << 5) | cc)
        }
    }
}

/// Resolve a `(reg)` / `(reg + offset)` / `(reg + rN)` operand to the
/// (opcode, reg1 field) pair. `plain_op` is the opcode for the unindexed
/// form; `store_like` swaps the meaning of the field for stores (the field
/// holds the destination base, the other operand the source).
fn load_store_index(
    values: &mut impl Iterator<Item = i64>,
    op: &JriscOperand,
    plain_op: u16,
) -> Result<(u16, u8), String> {
    // Indexed opcodes follow the plain form: load 41 -> 43/44 (R14/R15),
    // store 47 -> 49/50; register-indexed load 58/59, store 60/61.
    let (disp_op, reg_op) = match plain_op {
        41 => (43u16, 58u16),
        47 => (49u16, 60u16),
        _ => (0, 0),
    };
    let _ = (disp_op, reg_op);
    use JriscOperand::*;
    match op {
        // (Rn)
        RegLit(n) => Ok((plain_op, *n)),
        RegExpr(_) => {
            let v = values
                .next()
                .ok_or_else(|| "missing register".to_string())?;
            if !(0..=31).contains(&v) {
                return Err(format!("missing register R0...R31 ({v})"));
            }
            Ok((plain_op, v as u8))
        }
        // (R14|R15 + n) / (R14|R15 + rN)
        ParenSum { base, .. } | ParenIndex { base, .. } => {
            let is_index = matches!(op, ParenIndex { .. });
            let base_v = match base {
                JriscReg::Lit(n) => *n as i64,
                JriscReg::Expr(_) => values
                    .next()
                    .ok_or_else(|| "missing base register".to_string())?,
            };
            if !INDEX_REGS.contains(&(base_v as u8)) {
                return Err(format!(
                    "Attempted index reference with non-indexable register (r{base_v})"
                ));
            }
            let r14 = INDEX_REGS[0] as u16;
            if is_index {
                let idx = match op {
                    ParenIndex { index, .. } => *index,
                    _ => unreachable!(),
                };
                // reg_op/reg_op+1: base + register index.
                let opcode = if base_v as u16 == r14 {
                    reg_op
                } else {
                    reg_op + 1
                };
                Ok((opcode, idx))
            } else {
                let off = values.next().ok_or_else(|| "missing offset".to_string())?;
                if off == 0 {
                    // rmac: "NULL offset in LOAD/STORE ignored" — plain form.
                    return Ok((plain_op, base_v as u8));
                }
                if !(1..=32).contains(&off) {
                    return Err(format!("constant in LOAD out of range (1-32): {off}"));
                }
                let field = if off == 32 { 0 } else { off as u8 };
                let opcode = if base_v as u16 == r14 {
                    disp_op
                } else {
                    disp_op + 1
                };
                Ok((opcode, field))
            }
        }
        _ => Err("expected (register)".to_string()),
    }
}
