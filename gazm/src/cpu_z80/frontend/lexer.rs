use crate::cpu_z80::assembler::ISA_DBASE;
use crate::cpukind::CpuKind;
use crate::frontend::TokenKind;

pub fn lex_identifier(text: &str) -> TokenKind {
    use TokenKind::*;

    if ISA_DBASE.get_info(text).is_some() {
        TokenKind::CpuOpcode(CpuKind::CpuZ80)
    } else {
        Label
    }
}
