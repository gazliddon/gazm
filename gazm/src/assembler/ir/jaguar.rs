//! The two Jaguar backends share an operand adapter. Only resolved values,
//! the logical PC and instruction options cross into the CPU encoders.
use crate::{
    cpu68000::{assembler as m68k, frontend::Instr68000},
    cpujrisc::{assembler as risc, frontend::JriscInsnAst},
};
use gazm_ir::{Context, Error, Instruction, Value};
use smallvec::SmallVec;

pub(super) enum Form {
    M68k {
        row: usize,
        ins: Instr68000,
        madmac: bool,
        ignore_relative_errors: bool,
    },
    Jrisc(JriscInsnAst),
}

pub(in crate::assembler) struct Jaguar {
    pub(super) form: Form,
    pub(super) args: SmallVec<[Value; 2]>,
}

impl Instruction for Jaguar {
    type State = ();

    fn select(&self, ctx: &Context<'_>, _: &mut ()) -> Result<Option<Self>, Error> {
        let Form::M68k {
            row,
            ins,
            madmac,
            ignore_relative_errors,
        } = &self.form
        else {
            return Ok(None);
        };
        let selected =
            m68k::select_form(*row, ins, ctx.pc, |i| ctx.resolve(*self.args.get(i)?).ok());
        Ok(selected.map(|(row, ins)| Self {
            form: Form::M68k {
                row,
                ins,
                madmac: *madmac,
                ignore_relative_errors: *ignore_relative_errors,
            },
            args: self.args.clone(),
        }))
    }
    fn size(&self) -> usize {
        match &self.form {
            Form::M68k { row, ins, .. } => m68k::instruction_size(*row, ins),
            Form::Jrisc(ins) => risc::instruction_size(ins),
        }
    }
    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error> {
        let operands = self
            .args
            .iter()
            .map(|&arg| ctx.resolve(arg))
            .collect::<Result<SmallVec<[i64; 2]>, _>>()?;
        let mut values = operands.into_iter();
        match &self.form {
            Form::M68k {
                row,
                ins,
                madmac,
                ignore_relative_errors,
            } => {
                let (opcode, ext) = m68k::instruction_words(
                    *row,
                    ins,
                    ctx.pc,
                    &mut values,
                    *madmac,
                    *ignore_relative_errors,
                )
                .map_err(Error::Encoding)?;
                out.extend(opcode.to_be_bytes());
                for word in ext {
                    out.extend(word.to_be_bytes());
                }
            }
            Form::Jrisc(ins) => {
                for word in
                    risc::instruction_words(ins, ctx.pc, &mut values).map_err(Error::Encoding)?
                {
                    out.extend(word.to_be_bytes());
                }
            }
        }
        Ok(())
    }
}
