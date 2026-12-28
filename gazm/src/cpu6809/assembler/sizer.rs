#![forbid(unused_imports)]

use crate::cpu6809::frontend::{
    get_opcode_info, AddrModeParseType, IndexParseType, IndexWidth,
    NodeKind6809::{self, OpCode},
};

use emu6809::isa::{AddrModeEnum, InstructionId};

use crate::{
    assembler::{Assembler, ByteSize, ByteSizes, Sizer},
    error::GResult,
    semantic::AstNodeId,
};

fn size_indexed(
    sizer: &mut Sizer,
    asm: &mut Assembler,
    id: AstNodeId,
    pmode: IndexParseType,
    indirect: bool,
    ins: InstructionId,
) -> GResult<()> {
    {
        let current_scope_id = sizer.scopes.scope();
        let instruction = crate::cpu6809::assembler::ISA_DBASE.get_by_id(ins);

        sizer.advance_pc(instruction.size);
        use IndexParseType::*;

        match pmode {
            Zero(..) | AddA(..) | AddB(..) | AddD(..) | PostInc(..) | PostIncInc(..)
            | PreDec(..) | PreDecDec(..) => (),

            ConstantByteOffset(..)
            | PcOffsetByte(..)
            | PcOffsetWord(..)
            | ConstantWordOffset(..)
            | Constant5BitOffset(..) => {}

            ConstantOffset(r, width) => {
                let node = sizer.get_node(id);
                let (v, _) = asm.eval_first_arg(node, current_scope_id)?;

                let mut bs = match width {
                    IndexWidth::Auto => v.byte_size(),
                    IndexWidth::Bits5 if (-16..=15).contains(&v) => ByteSizes::Bits5(v as i8),
                    IndexWidth::Byte if (-128..=127).contains(&v) => ByteSizes::Byte(v as i8),
                    IndexWidth::Word if (-32768..=32767).contains(&v) => ByteSizes::Word(v as i16),
                    IndexWidth::Bits5 => {
                        return Err(crate::assembler::BinaryError::DoesNotFit {
                            dest_type: "5-bit indexed offset".to_string(),
                            val: v,
                        }
                        .into())
                    }
                    IndexWidth::Byte => {
                        return Err(crate::assembler::BinaryError::DoesNotFit {
                            dest_type: "8-bit indexed offset".to_string(),
                            val: v,
                        }
                        .into())
                    }
                    IndexWidth::Word => {
                        return Err(crate::assembler::BinaryError::DoesNotFit {
                            dest_type: "16-bit indexed offset".to_string(),
                            val: v,
                        }
                        .into())
                    }
                };

                if let ByteSizes::Bits5(val) = bs {
                    if indirect {
                        if width == IndexWidth::Bits5 {
                            return Err(crate::assembler::BinaryError::DoesNotFit {
                                dest_type: "5-bit indirect indexed offset".to_string(),
                                val: v,
                            }
                            .into());
                        }
                        // Indirect constant offset does not support
                        // 5 bit offsets so promote to 8 bit
                        bs = ByteSizes::Byte(val);
                    }
                }

                let new_amode = match bs {
                    ByteSizes::Zero => Zero(r),
                    ByteSizes::Bits5(v) => Constant5BitOffset(r, v),
                    ByteSizes::Word(v) => {
                        sizer.advance_pc(2);
                        ConstantWordOffset(r, v)
                    }
                    ByteSizes::Byte(v) => {
                        sizer.advance_pc(1);
                        ConstantByteOffset(r, v)
                    }
                };

                let new_item = OpCode(ins, AddrModeParseType::Indexed(new_amode, indirect));

                sizer.set_node_fixup(id, new_item);
            }

            PCOffset(width) => {
                let node = sizer.get_node(id);
                let (v, _) = asm.eval_first_arg(node, current_scope_id)?;
                // PC-relative addressing never has a 5-bit or zero-byte form.
                let new_amode = match width {
                    IndexWidth::Auto | IndexWidth::Byte if i8::try_from(v).is_ok() => {
                        sizer.advance_pc(1);
                        PcOffsetByte(v as i8)
                    }
                    IndexWidth::Auto | IndexWidth::Word if i16::try_from(v).is_ok() => {
                        sizer.advance_pc(2);
                        PcOffsetWord(v as i16)
                    }
                    _ => {
                        let dest_type = match width {
                            IndexWidth::Bits5 => "5-bit PC-relative offset",
                            IndexWidth::Byte => "8-bit PC-relative offset",
                            _ => "16-bit PC-relative offset",
                        };
                        return Err(crate::assembler::BinaryError::DoesNotFit {
                            dest_type: dest_type.to_owned(),
                            val: v,
                        }
                        .into());
                    }
                };

                let new_item = OpCode(ins, AddrModeParseType::Indexed(new_amode, indirect));
                sizer.set_node_fixup(id, new_item);
            }

            ExtendedIndirect => {
                sizer.advance_pc(2);
            }
        };
        Ok(())
    }
}

pub fn size_node_internal(
    sizer: &mut Sizer,
    asm: &mut Assembler,
    id: AstNodeId,
    node_kind: NodeKind6809,
) -> GResult<()> {
    let current_scope_id = sizer.scopes.scope();
    let node = sizer.get_node(id);
    match &node_kind {
        NodeKind6809::SetDp => {
            let (dp, _) = asm.eval_first_arg(node, current_scope_id)?;
            if dp < 0 {
                panic!("Less than zerp?!?!?");
            }

            if dp >= 256 {
                panic!("Too big!")
            }

            asm.asm_out.set_dp(((dp as u64) & 0xff) as u8);
        }

        NodeKind6809::OpCode(ins, amode) => {
            let instruction = crate::cpu6809::assembler::ISA_DBASE.get_by_id(*ins);
            match amode {
                AddrModeParseType::Extended(false) => {
                    let mut size = instruction.size;
                    if let Some(new_size) = crate::assembler::try_direct_page_lazy(
                        asm.asm_out.direct_page,
                        || asm.try_eval_first_arg(node, current_scope_id),
                        || {
                            get_opcode_info(*ins)
                                .and_then(|i_type| i_type.get_instruction(&AddrModeEnum::Direct))
                                .map(|i| (i.size, i.id().0))
                        },
                        |new_id| {
                            let new_item = OpCode(InstructionId(new_id), AddrModeParseType::Direct);
                            sizer.set_node_fixup(id, new_item);
                        },
                    ) {
                        size = new_size;
                    }
                    sizer.advance_pc(size);
                }

                AddrModeParseType::Indexed(pmode, indirect) => {
                    size_indexed(sizer, asm, id, *pmode, *indirect, *ins)?;
                }

                _ => {
                    sizer.advance_pc(instruction.size);
                }
            };
        }

        _ => panic!(),
    }
    Ok(())
}
