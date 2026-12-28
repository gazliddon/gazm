#![deny(unused_imports)]
use super::{to_pos, Token, TokenKind};
use crate::opts::Opts;
use grl_sources::{Position, SourceFile};
use unraveler::Collection;

/// Spans borrow one context for the entire file. The selected CPU comes
/// from the parse options, so splitting a span only copies a reference.
pub type ParseContext<'a> = &'a ParseInputs<'a>;

#[derive(Debug)]
pub struct ParseInputs<'a> {
    pub(crate) arena: &'a super::ParseArena,
    pub(crate) names: Option<&'a super::LabelNames>,
    pub source_file: &'a SourceFile,
    pub opts: &'a Opts,
}

impl<'a> ParseInputs<'a> {
    pub fn new(source_file: &'a SourceFile, opts: &'a Opts, arena: &'a super::ParseArena) -> Self {
        Self {
            source_file,
            opts,
            arena,
            names: None,
        }
    }

    pub fn span(&'a self, tokens: &'a [Token<'a>]) -> TSpan<'a> {
        TSpan::from_slice(tokens, self)
    }

    pub(crate) fn intern(&self, text: &str) -> std::sync::Arc<str> {
        match self.names {
            Some(names) => names.intern(text),
            None => text.into(),
        }
    }

    pub fn get_pos(&self, input: TSpan) -> Position {
        if let Some((s, e)) = get_start_end_token(input) {
            return get_start_end_position(&s, &e);
        }

        // An empty token document has no source token to anchor to. Keep the
        // diagnostic representable without panicking; normal lexed input is
        // non-empty, so this is only a defensive fallback.
        let offset = input.offset();
        Position::new(0, 0, offset..offset, self.source_file.file_id)
    }

    pub fn get_str(&self, input: TSpan) -> &str {
        let x = to_pos(input);
        let y = self.source_file.get_span(&x);
        y
    }
}

pub type TSpan<'a> = unraveler::Span<'a, Token<'a>, ParseContext<'a>>;

pub fn get_start_end_position(s: &Token, e: &Token) -> Position {
    let extra_start = &s.extra;
    let extra_end = &e.extra;

    let r = extra_start.as_range().start..extra_end.as_range().end;
    let tp = &extra_start.pos;
    let file_id = extra_start.source_file.file_id;
    Position::new(tp.line(), tp.col(), r, file_id)
}

pub fn get_start_end_token(input: TSpan) -> Option<(Token, Token)> {
    if input.is_empty() {
        let doc = input.get_document();
        let start = input.offset();
        let token = doc.get(start).or_else(|| doc.last())?;
        Some((*token, *token))
    } else {
        Some((*input.first()?, *input.last()?))
    }
}

impl unraveler::Item for Token<'_> {
    type Kind = TokenKind;

    fn get_kind(&self) -> Self::Kind {
        self.kind
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cpukind::CpuKind,
        frontend::{create_source_file, get_identifier, get_str, to_tokens_no_comment, ParseArena},
    };

    #[test]
    fn span_fits_in_five_machine_words() {
        // Document slice, offset, length and one reference to shared inputs.
        assert!(std::mem::size_of::<TSpan>() <= 5 * std::mem::size_of::<usize>());
    }

    #[test]
    fn split_preserves_file_and_target() {
        let opts = Opts {
            cpu: CpuKind::Cpu6800,
            ..Opts::default()
        };
        let source = create_source_file("ldaa 42");
        let tokens = to_tokens_no_comment(&source);
        let arena = ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let (rest, opcode) = inputs.span(&tokens).split(1).unwrap();

        for span in [opcode, rest] {
            assert!(std::ptr::eq(*span.extra(), &inputs));
        }
        assert_eq!(
            get_identifier(opcode).unwrap().1,
            TokenKind::CpuOpcode(CpuKind::Cpu6800)
        );
        assert_eq!(get_str(&rest), "42");
    }
}
