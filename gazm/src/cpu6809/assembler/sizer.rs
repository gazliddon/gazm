#![forbid(unused_imports)]

use crate::cpu6809::frontend::{
    AddrModeParseType, IndexParseType, IndexWidth,
    NodeKind6809::{self, OpCode},
};

use emu6809::{builtin, isa::InstructionId};

use crate::{
    assembler::{Assembler, ByteSize, ByteSizes, Sizer},
    error::GResult,
    semantic::AstNodeId,
};

/// Resolve the width once, using the operand at this visit's PC. The IR
/// and AST walkers supply their own evaluation and store their own fixups.
pub(crate) fn resolve_indexed(
    mode: IndexParseType,
    indirect: bool,
    v: i64,
) -> Result<IndexParseType, crate::assembler::BinaryError> {
    use IndexParseType::*;
    match mode {
        ConstantOffset(r, width) => {
            let mut bs = match width {
                IndexWidth::Auto => v.byte_size(),
                IndexWidth::Bits5 if (-16..=15).contains(&v) => ByteSizes::Bits5(v as i8),
                IndexWidth::Byte if (-128..=127).contains(&v) => ByteSizes::Byte(v as i8),
                IndexWidth::Word if (-32768..=32767).contains(&v) => ByteSizes::Word(v as i16),
                IndexWidth::Bits5 => {
                    return Err(crate::assembler::BinaryError::DoesNotFit {
                        dest_type: "5-bit indexed offset".to_string(),
                        val: v,
                    })
                }
                IndexWidth::Byte => {
                    return Err(crate::assembler::BinaryError::DoesNotFit {
                        dest_type: "8-bit indexed offset".to_string(),
                        val: v,
                    })
                }
                IndexWidth::Word => {
                    return Err(crate::assembler::BinaryError::DoesNotFit {
                        dest_type: "16-bit indexed offset".to_string(),
                        val: v,
                    })
                }
            };

            if let ByteSizes::Bits5(val) = bs {
                if indirect {
                    if width == IndexWidth::Bits5 {
                        return Err(crate::assembler::BinaryError::DoesNotFit {
                            dest_type: "5-bit indirect indexed offset".to_string(),
                            val: v,
                        });
                    }
                    // Indirect constant offset does not support
                    // 5 bit offsets so promote to 8 bit
                    bs = ByteSizes::Byte(val);
                }
            }

            let new_amode = match bs {
                ByteSizes::Zero => Zero(r),
                ByteSizes::Bits5(v) => Constant5BitOffset(r, v),
                ByteSizes::Word(v) => ConstantWordOffset(r, v),
                ByteSizes::Byte(v) => ConstantByteOffset(r, v),
            };

            Ok(new_amode)
        }
        PCOffset(width) => {
            // PC-relative addressing never has a 5-bit or zero-byte form.
            let new_amode = match width {
                IndexWidth::Auto | IndexWidth::Byte if i8::try_from(v).is_ok() => {
                    PcOffsetByte(v as i8)
                }
                IndexWidth::Auto | IndexWidth::Word if i16::try_from(v).is_ok() => {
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
                    });
                }
            };

            Ok(new_amode)
        }
        _ => Ok(mode),
    }
}

pub(crate) fn index_bytes(mode: IndexParseType) -> usize {
    use IndexParseType::*;
    match mode {
        ConstantByteOffset(..) | PcOffsetByte(_) => 1,
        ConstantWordOffset(..) | PcOffsetWord(_) | ExtendedIndirect => 2,
        _ => 0,
    }
}

fn size_indexed(
    sizer: &mut Sizer,
    asm: &mut Assembler,
    id: AstNodeId,
    pmode: IndexParseType,
    indirect: bool,
    ins: InstructionId,
) -> GResult<()> {
    use IndexParseType::*;
    sizer.advance_pc(builtin::instruction(ins).size);
    let resolved = if matches!(pmode, ConstantOffset(..) | PCOffset(_)) {
        let (v, _) = asm.eval_first_arg(sizer.get_node(id), sizer.scopes.scope())?;
        let mode = resolve_indexed(pmode, indirect, v)?;
        sizer.set_node_fixup(id, OpCode(ins, AddrModeParseType::Indexed(mode, indirect)));
        mode
    } else {
        pmode
    };
    sizer.advance_pc(index_bytes(resolved));
    Ok(())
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
            let page = u8::try_from(dp).map_err(|_| {
                asm.make_user_error("SETDP value must be between 0 and 255", node, true)
            })?;
            asm.asm_out.set_dp(page);
        }

        NodeKind6809::OpCode(ins, amode) => {
            let instruction = builtin::instruction(*ins);
            match amode {
                AddrModeParseType::Extended(false) => {
                    let mut size = instruction.size;
                    if let Some(new_size) = crate::assembler::try_direct_page_lazy(
                        asm.asm_out.direct_page,
                        || asm.try_eval_first_arg(node, current_scope_id),
                        || {
                            builtin::direct_encoding(*ins)
                                .map(|id| (builtin::instruction(id).size, id.0))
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
