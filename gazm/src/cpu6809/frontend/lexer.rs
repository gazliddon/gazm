use crate::cpu6809::assembler::ISA_DBASE;

use crate::cpukind::CpuKind;
use crate::frontend::TokenKind;

pub fn lex_identifier(text: &str) -> TokenKind {
    use TokenKind::*;

    if ISA_DBASE.get_opcode(text).is_some() {
        TokenKind::CpuOpcode(CpuKind::Cpu6809)
    } else {
        Label
    }
}
