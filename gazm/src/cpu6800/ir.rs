//! 6800 fixed opcodes and optional page-zero selection.
use emu6800::cpu_core::{AddrModeEnum as Mode, OpcodeId, DBASE};
use gazm_ir::{Context, Error, Format, Instruction, Value};

pub(crate) struct M6800 {
    ignore_range: bool,
    opcode: u8,
    size: usize,
    format: Option<Format>,
    arg: Option<Value>,
    direct: Option<OpcodeId>,
}
impl M6800 {
    pub(crate) fn new(
        id: OpcodeId,
        forced: bool,
        arg: Option<Value>,
        ignore_range: bool,
    ) -> Result<Self, Error> {
        let row = DBASE
            .get_instruction_info_from_opcode(id.0)
            .ok_or(Error::InvalidInstruction)?;
        let format = match row.addr_mode {
            Mode::Inherent => None,
            Mode::Relative => Some(Format::Relative8),
            Mode::Extended | Mode::Immediate16 => Some(Format::WordBe),
            Mode::Immediate8 | Mode::Indexed | Mode::Direct => Some(Format::Byte),
            Mode::Illegal => return Err(Error::InvalidInstruction),
        };
        let direct = if row.addr_mode == Mode::Extended && !forced {
            row.instruction
                .get_opcode_data(Mode::Direct)
                .map(|i| i.id())
        } else {
            None
        };
        Ok(Self {
            ignore_range,
            opcode: row.opcode_data.opcode as u8,
            size: row.opcode_data.size,
            format,
            arg,
            direct,
        })
    }
}
impl Instruction for M6800 {
    type State = ();
    fn select(&self, ctx: &Context<'_>, _: &mut ()) -> Result<Option<Self>, Error> {
        if let (Some(id), Some(arg)) = (self.direct, self.arg) {
            match ctx.resolve(arg) {
                Ok(n) if (n >> 8) as u8 == 0 => {
                    return Self::new(id, true, self.arg, self.ignore_range).map(Some)
                }
                Ok(_) | Err(Error::Undefined(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
    fn size(&self) -> usize {
        self.size
    }
    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error> {
        out.push(self.opcode);
        if let Some(format) = self.format {
            let n = ctx.resolve(self.arg.ok_or(Error::InvalidInstruction)?)?;
            if matches!(format, Format::Relative8) {
                return crate::assembler::encode_branch(n, ctx.next_pc, self.ignore_range, out);
            }
            format.encode(n, ctx.next_pc, out)?;
        }
        Ok(())
    }
}
