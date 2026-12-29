//! Z80 encoder for fixed-width IR instructions.
use super::frontend::{field_value, OperandParseType};
use emuz80::isa::{InstructionId, ROWS};
use gazm_ir::{Context, Error, Format, Instruction, Value};
pub(crate) struct Z80 {
    pub(crate) id: InstructionId,
    pub(crate) operands: OperandParseType,
    pub(crate) args: [Option<Value>; 2],
}

impl Instruction for Z80 {
    type State = ();
    fn size(&self) -> usize {
        ROWS[self.id.0].size
    }

    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error> {
        use emuz80::isa::AddrModeEnum::*;
        let row = &ROWS[self.id.0];
        let mut opcode = row.opcode;
        for &(field, shift) in row.bit_fields {
            let bits = field_value(field, &self.operands).ok_or(Error::InvalidInstruction)?;
            opcode |= usize::from(bits) << shift;
        }
        // DD/FD CB d op sandwiches the displacement between opcode bytes.
        let packed = opcode.to_be_bytes();
        let code = &packed[packed.len() - (row.size - row.operand_size)..];
        let (head, tail) = code.split_at(row.operand_offset.min(code.len()));
        out.extend_from_slice(head);
        let mut operand = |format: Format, v| format.encode(ctx.resolve(v)?, ctx.next_pc, out);
        match self.args {
            [None, None] => {}
            [Some(d), Some(n)] => {
                operand(Format::SignedByte, d)?;
                operand(Format::Byte, n)?;
            }
            [Some(v), None] => {
                let fmt = match row.addr_mode {
                    Immediate8 | Port | Indirect => Format::Byte,
                    Immediate16 | AbsoluteIndirect | AbsoluteIndirect16 | ConditionImmediate => {
                        Format::WordLe
                    }
                    Indexed | BitIndexed => Format::SignedByte,
                    Relative | ConditionRelative => Format::Relative8,
                    _ => return Err(Error::InvalidInstruction),
                };
                operand(fmt, v)?;
            }
            _ => return Err(Error::InvalidInstruction),
        }
        out.extend_from_slice(tail);
        Ok(())
    }
}
