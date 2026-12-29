//! NMOS 6502 layout and encoding. Keep unknown forward addresses absolute.
use super::{builtin, Mode, Op};
use gazm_ir::{Context, Error, Format, Instruction, Value};

pub(crate) struct Mos6502 {
    op: Op,
    operand: Option<Value>,
    allow_undocumented: bool,
    ignore_range: bool,
}

impl Mos6502 {
    pub(crate) fn new(
        op: Op,
        operand: Option<Value>,
        allow_undocumented: bool,
        ignore_range: bool,
    ) -> Self {
        Self {
            op,
            operand,
            allow_undocumented,
            ignore_range,
        }
    }
}

impl Instruction for Mos6502 {
    type State = ();
    fn select(&self, ctx: &Context<'_>, _: &mut ()) -> Result<Option<Self>, Error> {
        let mut opcode = self.op.opcode;
        if let (Some(short), Some(arg)) = (self.op.short, self.operand) {
            match ctx.resolve(arg) {
                Ok(0..=255) => opcode = short,
                Ok(_) | Err(Error::Undefined(_)) => {}
                Err(e) => return Err(e),
            }
        }
        if builtin::OPCODES[opcode as usize].undocumented && !self.allow_undocumented {
            return Err(Error::UndocumentedOpcode);
        }
        Ok((opcode != self.op.opcode).then_some(Self {
            op: Op {
                opcode,
                short: None,
            },
            ..*self
        }))
    }

    fn size(&self) -> usize {
        builtin::OPCODES[self.op.opcode as usize].opcode_data.size as usize
    }

    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error> {
        out.push(self.op.opcode);
        if self.size() == 1 {
            return Ok(());
        }
        let value = ctx.resolve(self.operand.ok_or(Error::InvalidInstruction)?)?;
        let info = &builtin::OPCODES[self.op.opcode as usize];
        if info.addr_mode == Mode::Relative {
            // The branch displacement uses the wrapping 16-bit PC.
            let dest = u16::try_from(value)
                .map_err(|_| Error::Encoding(format!("Invalid 6502 branch address {value}")))?;
            let delta = dest.wrapping_sub(ctx.next_pc as u16) as i16;
            crate::assembler::encode_branch(i64::from(delta), 0, self.ignore_range, out)
        } else if self.size() == 2 {
            Format::Byte.encode(value, ctx.next_pc, out)
        } else {
            Format::WordLe.encode(value, ctx.next_pc, out)
        }
    }
}
