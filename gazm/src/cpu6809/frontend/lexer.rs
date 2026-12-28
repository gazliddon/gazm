use emu6809::builtin;

use crate::cpukind::CpuKind;
use crate::frontend::TokenKind;

pub fn lex_identifier(text: &str) -> TokenKind {
    use TokenKind::*;

    if builtin::modes(text).is_some() {
        TokenKind::CpuOpcode(CpuKind::Cpu6809)
    } else {
        Label
    }
}
