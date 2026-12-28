use crate::cpukind::CpuKind;
use crate::frontend::TokenKind;
use emuz80::isa::forms;

pub fn lex_identifier(text: &str) -> TokenKind {
    use TokenKind::*;

    if forms(text).is_some() {
        TokenKind::CpuOpcode(CpuKind::CpuZ80)
    } else {
        Label
    }
}
