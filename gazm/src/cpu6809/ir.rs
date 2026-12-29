//! Addressing choices belong to visits, not to the original expression.
use super::{
    assembler::{index_bytes, resolve_indexed},
    frontend::{AddrModeParseType as Mode, IndexParseType as Index},
    regutils::reg_pair_to_flags,
};
use emu6809::{
    builtin,
    isa::{AddrModeEnum as Address, InstructionId},
};
use gazm_ir::{Context, Error, Format, Instruction, Value};

pub(crate) use super::regutils::registers_to_flags as mask;

#[derive(Clone, Copy)]
pub(crate) enum M6809 {
    SetDp(Value),
    Op {
        ignore_range: bool,
        id: InstructionId,
        mode: Mode,
        arg: Option<Value>,
    },
}

impl Instruction for M6809 {
    type State = Option<u8>;
    fn select(&self, ctx: &Context<'_>, dp: &mut Option<u8>) -> Result<Option<Self>, Error> {
        let (id, mode, arg) = match *self {
            Self::SetDp(page) => {
                let value = ctx.resolve(page)?;
                *dp = Some(u8::try_from(value).map_err(|_| Error::Range(Format::Byte, value))?);
                return Ok(None);
            }
            Self::Op { id, mode, arg, .. } => (id, mode, arg),
        };
        let value = || ctx.resolve(arg.ok_or(Error::InvalidInstruction)?);
        match mode {
            Mode::Indexed(index @ (Index::ConstantOffset(..) | Index::PCOffset(_)), indirect) => {
                let n = value()?;
                let resolved = resolve_indexed(index, indirect, n)
                    .map_err(|e| Error::Encoding(e.to_string()))?;
                Ok(Some(Self::Op {
                    id,
                    mode: Mode::Indexed(resolved, indirect),
                    arg: None,
                    ignore_range: false,
                }))
            }
            Mode::Extended(false) => {
                // Like the original assembler, leave unresolved forward
                // addresses extended. Emission must not shrink them later.
                if let (Some(page), Some(direct)) = (*dp, builtin::direct_encoding(id)) {
                    match value() {
                        Ok(n) if (n >> 8) as u8 == page => {
                            return Ok(Some(Self::Op {
                                id: direct,
                                mode: Mode::Direct,
                                arg,
                                ignore_range: false,
                            }))
                        }
                        Ok(_) | Err(Error::Undefined(_)) => {}
                        Err(e) => return Err(e),
                    }
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn size(&self) -> usize {
        match *self {
            Self::SetDp(_) => 0,
            Self::Op { id, mode, .. } => {
                builtin::instruction(id).size
                    + match mode {
                        Mode::Indexed(index, _) => index_bytes(index),
                        _ => 0,
                    }
            }
        }
    }

    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error> {
        let Self::Op {
            id,
            mode,
            arg,
            ignore_range,
        } = *self
        else {
            return Ok(());
        };
        let row = builtin::instruction(id);
        if row.opcode > 255 {
            out.push((row.opcode >> 8) as u8);
        }
        out.push(row.opcode as u8);
        let value = || ctx.resolve(arg.ok_or(Error::InvalidInstruction)?);
        match row.addr_mode {
            Address::Indexed => {
                let Mode::Indexed(index, indirect) = mode else {
                    return Err(Error::InvalidInstruction);
                };
                if matches!(index, Index::ConstantOffset(..) | Index::PCOffset(_)) {
                    return Err(Error::InvalidInstruction);
                }
                out.push(index.get_index_byte(indirect));
                match index {
                    Index::ConstantWordOffset(_, n) | Index::PcOffsetWord(n) => {
                        out.extend(n.to_be_bytes())
                    }
                    Index::ConstantByteOffset(_, n) | Index::PcOffsetByte(n) => out.push(n as u8),
                    Index::ExtendedIndirect => {
                        let n = value()?;
                        out.extend(
                            u16::try_from(n)
                                .map_err(|_| Error::Range(Format::WordBe, n))?
                                .to_be_bytes(),
                        );
                    }
                    _ => {}
                }
            }
            Address::Inherent => {}
            Address::RegisterPair => {
                let Mode::RegisterPair(a, b) = mode else {
                    return Err(Error::InvalidInstruction);
                };
                out.push(reg_pair_to_flags(a, b));
            }
            Address::Direct | Address::RegisterSet => out.push(value()? as u8),
            Address::Immediate8 => Format::Byte.encode(value()?, ctx.next_pc, out)?,
            Address::Immediate16 | Address::Extended => {
                Format::WordBe.encode(value()?, ctx.next_pc, out)?
            }
            Address::Relative => {
                crate::assembler::encode_branch(value()?, ctx.next_pc, ignore_range, out)?
            }
            Address::Relative16 => out.extend(
                (value()? as u16)
                    .wrapping_sub(ctx.next_pc as u16)
                    .to_be_bytes(),
            ),
        }
        Ok(())
    }
}
