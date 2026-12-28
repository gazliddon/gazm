#![deny(unused_imports)]
use unraveler::{
    alt, cut, delimited_kind, kind, match_span as ms, opt, preceded, sep_list, tuple, Collection,
    ParseErrorKind, Parser,
};

use super::{
    command_kind, err_nomatch, from_item_children_tspan, from_item_tspan, get_str, keyword,
    parse_expr, AstNodeKind, CommandKind, FrontEndError, GazmParser, LabelDefinition, NodeId,
    NumberKind, PResult, ParsedFrom, TSpan, Token, TokenKind,
};

impl GazmParser {
    // A single-token term already has an exact source position. Use it
    // directly and only add an arena node once the token has matched.
    #[inline]
    fn parse_leaf(
        input: TSpan,
        empty: ParseErrorKind,
        classify: impl FnOnce(&Token) -> Option<AstNodeKind>,
    ) -> PResult<NodeId> {
        let token = input
            .first()
            .ok_or_else(|| FrontEndError::error(input, empty))?;
        let Some(item) = classify(token) else {
            return err_nomatch(input);
        };
        let rest = input.drop(1).map_err(|e| FrontEndError::error(input, e))?;
        Ok((rest, input.extra().arena.add(item, token.extra.pos, &[])))
    }

    #[inline]
    pub fn parse_number(input: TSpan) -> PResult<NodeId> {
        Self::parse_leaf(
            input,
            ParseErrorKind::IllegalSplitIndex,
            |token| match token.kind {
                TokenKind::Number((n, format)) => Some(AstNodeKind::Num(n, format.into())),
                _ => None,
            },
        )
    }

    #[inline]
    pub fn parse_float(input: TSpan) -> PResult<NodeId> {
        Self::parse_leaf(
            input,
            ParseErrorKind::IllegalSplitIndex,
            |token| match token.kind {
                TokenKind::Float(n) => Some(AstNodeKind::Fnum(n, ParsedFrom::Decimal)),
                _ => None,
            },
        )
    }

    pub(crate) fn get_label<F: Fn(std::sync::Arc<str>) -> LabelDefinition>(
        input: TSpan,
        mut tag_kind: TokenKind,
        to_label_def: F,
    ) -> PResult<NodeId> {
        let (rest, sp) = tag_kind.parse(input)?;
        let node = from_item_tspan(
            AstNodeKind::Label(to_label_def(sp.extra().intern(get_str(&sp)))),
            sp,
        );
        Ok((rest, node))
    }

    pub(crate) fn parse_local_label(input: TSpan) -> PResult<NodeId> {
        use TokenKind::{At, LocalIdentifier, Pling};
        use {AstNodeKind::LocalLabel, LabelDefinition::Text};
        if let Ok((rest, span)) = LocalIdentifier.parse(input) {
            let text = get_str(&span);
            return Ok((
                rest,
                from_item_tspan(LocalLabel(Text(span.extra().intern(&text[1..]))), span),
            ));
        }
        let (rest, (sp, matched)) = ms(preceded(
            alt((Pling, At)),
            alt((TokenKind::Identifier, TokenKind::Label)),
        ))(input)?;

        let label_def = Text(matched.extra().intern(get_str(&matched)));
        let node = from_item_tspan(LocalLabel(label_def), sp);
        Ok((rest, node))
    }

    #[inline]
    pub fn parse_non_scoped_label(input: TSpan) -> PResult<NodeId> {
        use LabelDefinition::Text;
        Self::parse_leaf(input, ParseErrorKind::NoMatch, |token| match token.kind {
            TokenKind::Identifier | TokenKind::Label => {
                let name = input.extra().intern(token.extra.get_text());
                Some(AstNodeKind::Label(Text(name)))
            }
            _ => None,
        })
    }

    pub fn parse_scoped_label(input: TSpan) -> PResult<NodeId> {
        use LabelDefinition::TextScoped;
        use TokenKind::FqnIdentifier;
        Self::get_label(input, FqnIdentifier, TextScoped)
    }

    pub fn parse_label(input: TSpan) -> PResult<NodeId> {
        alt((
            Self::parse_non_scoped_label,
            Self::parse_local_label,
            Self::parse_scoped_label,
        ))(input)
    }

    pub fn parse_label_assignment_pc(input: TSpan) -> PResult<NodeId> {
        Self::parse_label(input)
    }
    pub fn parse_big_import(input: TSpan) -> PResult<NodeId> {
        use CommandKind::Import;
        use TokenKind::{CloseBrace, Comma, OpenBrace};
        let (rest, (span, matched)) = ms(preceded(
            Import,
            delimited_kind(
                OpenBrace,
                sep_list(Self::parse_scoped_label, Comma),
                CloseBrace,
            ),
        ))(input)?;
        let node = from_item_children_tspan(AstNodeKind::Import, &matched, span);
        Ok((rest, node))
    }
}

impl<'a> Parser<TSpan<'a>, TSpan<'a>, FrontEndError> for CommandKind {
    fn parse(&mut self, i: TSpan<'a>) -> Result<(TSpan<'a>, TSpan<'a>), FrontEndError> {
        // Match the command's keyword by text through the current CPU's
        // directive table, not as a reserved token: a word is a command only
        // where a parser chooses to match it, so user identifiers with the
        // same spelling keep working elsewhere. Aliases (`db` on the 6502)
        // classify to the same kind as the canonical spelling and match here.
        let cpu = i.extra().opts.cpu;
        let (rest, (matched, command)) = super::with_identifier(i, |text| command_kind(cpu, text))?;
        if command == Some(*self) {
            Ok((rest, matched))
        } else {
            err_nomatch(i)
        }
    }
}

impl<'a> Parser<TSpan<'a>, TSpan<'a>, FrontEndError> for TokenKind {
    fn parse(&mut self, i: TSpan<'a>) -> Result<(TSpan<'a>, TSpan<'a>), FrontEndError> {
        kind(*self)(i)
    }
}

impl From<NumberKind> for ParsedFrom {
    fn from(nk: NumberKind) -> Self {
        match nk {
            NumberKind::Char => ParsedFrom::Character,
            NumberKind::Hex => ParsedFrom::Hexadecimal,
            NumberKind::Dec => ParsedFrom::Decimal,
            NumberKind::Bin => ParsedFrom::Binary,
        }
    }
}

impl GazmParser {
    pub fn parse_equate(input: TSpan) -> PResult<NodeId> {
        let (rest, (sp, (assignment, _, _, expr))) = ms(tuple((
            Self::parse_label,
            // MadMac spellings: `G_END EQU $4040` (no colon) and the
            // gazm-style `G_END: EQU $4040`.
            opt(kind(TokenKind::Colon)),
            keyword("equ"),
            cut(parse_expr),
        )))(input)?;

        Ok((rest, Self::assign_label(assignment, sp, Some(expr))?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::{
        create_source_file, parse_expr, to_tokens_no_comment, ParseArena, ParseInputs,
    };
    use crate::opts::Opts;

    #[test]
    fn expression_leaves_keep_the_lexed_value_and_position() {
        let opts = Opts::default();
        for (source_text, expected) in [
            ("  $2A,0", AstNodeKind::Num(42, ParsedFrom::Hexadecimal)),
            ("  1.25,0", AstNodeKind::Fnum(1.25, ParsedFrom::Decimal)),
            (
                "  Target,0",
                AstNodeKind::Label(LabelDefinition::Text("Target".into())),
            ),
        ] {
            let source = create_source_file(source_text);
            let tokens = to_tokens_no_comment(&source);
            let arena = ParseArena::default();
            let inputs = ParseInputs::new(&source, &opts, &arena);
            let (rest, id) = parse_expr(inputs.span(&tokens)).unwrap();
            assert_eq!(rest.offset(), 1);
            arena.commit(id);
            let tree = arena.finish();
            let leaf = tree.get(id).unwrap();
            assert_eq!(leaf.value().item, expected);
            assert_eq!(leaf.value().pos, tokens[0].extra.pos);
        }
    }

    #[test]
    fn leaf_misses_do_not_add_nodes_or_change_eof_diagnostics() {
        use crate::frontend::FrontEndErrorKind::ParseError;
        use unraveler::ParseErrorKind::{IllegalSplitIndex, NoMatch};
        let opts = Opts::default();
        let source = create_source_file(",");
        let tokens = to_tokens_no_comment(&source);
        let arena = ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let input = inputs.span(&tokens);
        let end = input.drop(1).unwrap();
        let mark = arena.checkpoint();
        for parse in [GazmParser::parse_number, GazmParser::parse_float] {
            assert_eq!(parse(input).unwrap_err().kind, ParseError(NoMatch));
            assert_eq!(parse(end).unwrap_err().kind, ParseError(IllegalSplitIndex));
        }
        assert_eq!(
            GazmParser::parse_non_scoped_label(end).unwrap_err().kind,
            ParseError(NoMatch)
        );
        assert_eq!(arena.checkpoint(), mark);
    }
}
