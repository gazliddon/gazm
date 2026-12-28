#![deny(unused_imports)]
use crate::frontend::{
    err_kind_nomatch, fatal, parse_inherent, parse_opcode_operand, parse_prefixed_operand,
    AstNodeKind, CpuAssemblyErrorKind, CpuSpecific, FrontEndError, NodeId, PResult, TSpan,
    TokenKind,
};

use crate::cpu6809::assembler::ISA_DBASE;
use crate::cpukind::CpuKind;

use super::{
    parse_indexed, parse_opcode_reg_pair, parse_reg_set_operand, AddrModeParseType,
    AddrModeParseType::Inherent as ParseInherent,
    NodeKind6809::{OpCode, Operand, OperandIndexed},
};

use emu6809::isa::{AddrModeEnum, Instruction, InstructionId, InstructionInfo};
use unraveler::{alt, Collection};

pub fn get_opcode_info(id: InstructionId) -> Option<&'static InstructionInfo> {
    ISA_DBASE.get_info_by_id(id)
}

fn parse_immediate(input: TSpan) -> PResult<NodeId> {
    use AddrModeParseType::*;
    parse_prefixed_operand(input, Some(TokenKind::Hash), Immediate)
}

fn parse_force_dp(input: TSpan) -> PResult<NodeId> {
    use AddrModeParseType::*;
    parse_prefixed_operand(input, Some(TokenKind::LessThan), Direct)
}

fn parse_force_extended(input: TSpan) -> PResult<NodeId> {
    use AddrModeParseType::*;
    parse_prefixed_operand(input, Some(TokenKind::GreaterThan), Extended(true))
}

fn parse_extended(input: TSpan) -> PResult<NodeId> {
    use AddrModeParseType::*;
    parse_prefixed_operand(input, None, Extended(false))
}

fn parse_opcode_arg(input: TSpan) -> PResult<NodeId> {
    use TokenKind::{GreaterThan, Hash, LessThan, OpenSquareBracket};

    match input.first().map(|token| token.kind) {
        Some(Hash) => parse_immediate(input),
        Some(OpenSquareBracket | TokenKind::Comma) => parse_indexed(input),
        // A comma after the offset also selects indexed addressing,
        // including width-qualified offsets such as `<<5,u`.
        _ if input.iter().skip(1).any(|t| t.kind == TokenKind::Comma) => parse_indexed(input),
        Some(LessThan) => parse_force_dp(input),
        Some(GreaterThan) => parse_force_extended(input),
        _ => parse_extended(input),
    }
}

fn parse_opcode_with_arg_parts<'a>(
    rest: TSpan<'a>,
    sp: TSpan<'a>,
    info: &'a InstructionInfo,
) -> PResult<'a, NodeId> {
    // Register-list and transfer instructions each have just one mode.
    // Other mnemonics can dispatch directly on the operand tokens.
    let parse_arg = match info.ops.as_slice() {
        [row] if row.addr_mode == AddrModeEnum::RegisterSet => parse_reg_set_operand,
        [row] if row.addr_mode == AddrModeEnum::RegisterPair => parse_opcode_reg_pair,
        _ => parse_opcode_arg,
    };

    let resolve = |arg: &AstNodeKind| -> Result<(AddrModeParseType, InstructionId), FrontEndError> {
        let amode = match arg {
            AstNodeKind::TargetSpecific(CpuSpecific::Cpu6809(Operand(amode))) => *amode,
            AstNodeKind::TargetSpecific(CpuSpecific::Cpu6809(OperandIndexed(amode, indirect))) => {
                AddrModeParseType::Indexed(*amode, *indirect)
            }
            _ => return Err(fatal(sp, CpuAssemblyErrorKind::AddrModeUnsupported)),
        };

        match get_instruction(amode, info) {
            Some(instruction) => Ok((amode, instruction.id())),
            None => Err(fatal(
                sp,
                CpuAssemblyErrorKind::ThisAddrModeUnsupported(format!("{amode:?}")),
            )),
        }
    };

    parse_opcode_operand(rest, sp, parse_arg, resolve, |amode, ins| {
        OpCode(ins, amode).into()
    })
}

fn parse_opcode_no_arg_parts<'a>(
    rest: TSpan<'a>,
    sp: TSpan<'a>,
    ins: &'a InstructionInfo,
) -> PResult<'a, NodeId> {
    parse_inherent(
        rest,
        sp,
        || ins.get_instruction_id(AddrModeEnum::Inherent),
        |ins| OpCode(ins, ParseInherent).into(),
        CpuAssemblyErrorKind::MissingOperand,
    )
}

pub fn parse_opcode(input: TSpan) -> PResult<NodeId> {
    let (rest, (sp, info)) = get_opcode(input)?;
    if rest.is_empty() {
        parse_opcode_no_arg_parts(rest, sp, info)
    } else {
        parse_opcode_with_arg_parts(rest, sp, info)
    }
}

fn get_opcode(input: TSpan<'_>) -> PResult<'_, (TSpan<'_>, &InstructionInfo)> {
    use TokenKind::{CpuOpcode, Identifier};
    let (rest, sp) = alt((Identifier, CpuOpcode(CpuKind::Cpu6809)))(input)?;
    let info = ISA_DBASE
        .get_opcode(crate::frontend::get_str(&sp))
        .ok_or_else(|| err_kind_nomatch(sp))?;
    Ok((rest, (sp, info)))
}

fn get_instruction(amode: AddrModeParseType, info: &InstructionInfo) -> Option<&Instruction> {
    use AddrModeEnum::*;
    let get = |amode| info.get_instruction(&amode);

    match amode {
        AddrModeParseType::Indexed(..) => get(Indexed),

        AddrModeParseType::Direct => get(Direct),

        AddrModeParseType::Extended(_) => get(Extended)
            .or_else(|| get(Relative))
            .or_else(|| get(Relative16)),

        AddrModeParseType::Relative => get(Relative).or_else(|| get(Relative16)),

        AddrModeParseType::Inherent => get(Inherent),

        AddrModeParseType::Immediate => get(Immediate8).or_else(|| get(Immediate16)),
        AddrModeParseType::RegisterPair(..) => get(RegisterPair),

        AddrModeParseType::RegisterSet => get(RegisterSet),
    }
}

#[test]
fn register_grammars_are_exclusive() {
    for row in ISA_DBASE.instructions() {
        if matches!(
            row.addr_mode,
            AddrModeEnum::RegisterPair | AddrModeEnum::RegisterSet
        ) {
            let info = ISA_DBASE.get_info_by_id(row.id()).unwrap();
            assert_eq!(info.ops.as_slice(), std::slice::from_ref(row));
        }
    }
}
