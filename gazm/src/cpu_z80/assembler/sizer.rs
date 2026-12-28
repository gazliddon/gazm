#![forbid(unused_imports)]

use crate::cpu_z80::frontend::NodeKindZ80;

use crate::{
    assembler::{Assembler, Sizer},
    error::GResult,
    semantic::AstNodeId,
};

pub fn size_node_internal(
    sizer: &mut Sizer,
    _asm: &mut Assembler,
    _id: AstNodeId,
    node_kind: NodeKindZ80,
) -> GResult<()> {
    match &node_kind {
        NodeKindZ80::OpCode(ins, _) => {
            sizer.advance_pc(emuz80::isa::ROWS[ins.0].size);
        }
        NodeKindZ80::Illegal => panic!(),
    }
    Ok(())
}
