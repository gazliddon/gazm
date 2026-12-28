use crate::error::{ErrorCollectorTrait, NewErrorCollector};

use super::{
    parse_line, split_at_next_line, FrontEndError, FrontEndErrorKind, GazmParser, NodeId, PResult,
    TSpan,
};

use unraveler::{alt, Collection, ParseErrorKind};
impl GazmParser {
    pub fn parse_single_line(input: TSpan) -> PResult<NodeId> {
        parse_line(Self::parse_statement)(input)
    }

    pub fn parse_pc_equate(input: TSpan) -> PResult<NodeId> {
        let (rest, node) = Self::parse_label(input)?;
        Ok((rest, Self::assign_label(node, input, None)?))
    }

    /// Parse the next chunk of valid source
    pub fn parse_next_source_chunk(input: TSpan) -> PResult<NodeId> {
        use FrontEndErrorKind::*;

        // If we can't parse this chunk we need to xform the ParseError into
        // something relevant upstream
        let err_map = |e: FrontEndError| match &e.kind {
            ParseError(ParseErrorKind::NoMatch) => FrontEndError {
                kind: FrontEndErrorKind::Unexpected,
                ..e
            },
            _ => e,
        };

        match Self::multiline_parser(input) {
            Some(special) => alt((special, Self::parse_single_line))(input).map_err(err_map),
            None => Self::parse_single_line(input).map_err(err_map),
        }
    }

    pub(super) fn multiline_parser(input: TSpan) -> Option<fn(TSpan) -> PResult<NodeId>> {
        // Most lines are ordinary statements. Only try a block or directive
        // parser when its keyword is present. A keyword can still be a label.
        let word = input
            .first()
            .map(|t| t.extra.get_text())
            .unwrap_or_default();
        Some(match word {
            w if w.eq_ignore_ascii_case("macro") => Self::parse_macro_def,
            w if w.eq_ignore_ascii_case("struct") => Self::parse_struct,
            w if w.eq_ignore_ascii_case("import") => Self::parse_import,
            w if w.eq_ignore_ascii_case("repeat") => Self::parse_repeat,
            w if w.eq_ignore_ascii_case("if") => Self::parse_if,
            w if w.eq_ignore_ascii_case("while") => Self::parse_while,
            w if w.eq_ignore_ascii_case("for") => Self::parse_for,
            w if w.eq_ignore_ascii_case("assert") => Self::parse_assert,
            w if w.eq_ignore_ascii_case("log") => Self::parse_log,
            _ => return None,
        })
    }

    /// Parse all of this span
    /// until we have too many errors or have parsed everything
    pub fn parse_all_with_resume(
        mut input: TSpan,
    ) -> Result<TSpan, NewErrorCollector<FrontEndError>> {
        let arena = input.extra().arena;
        let max_errors = input.extra().opts.max_errors;
        let mut errors: NewErrorCollector<FrontEndError> = NewErrorCollector::new(max_errors);

        while !errors.is_over_max_errors() && input.length() > 0 {
            let mark = arena.checkpoint();
            match Self::parse_next_source_chunk(input) {
                Err(e) => {
                    // A failed chunk can leave partial expressions in the arena.
                    // Only committed chunks link to the root, so discard this suffix.
                    arena.rollback(mark);
                    errors.add(e);

                    // At EOF the last line consumes all remaining tokens. If we
                    // can't advance, stop and preserve the original diagnostic.
                    match split_at_next_line(input) {
                        Ok((rest, _)) if rest.length() < input.length() => input = rest,
                        _ => break,
                    }
                }
                Ok((rest, matched)) => {
                    if rest.length() >= input.length() {
                        // A non-consuming match is invalid. Discard its uncommitted
                        // nodes before stopping to avoid retrying the same input.
                        arena.rollback(mark);
                        errors.add(FrontEndError::error(input, FrontEndErrorKind::Unexpected));
                        break;
                    }
                    arena.commit(matched);
                    input = rest;
                }
            };
        }

        if !errors.has_errors() {
            Ok(input)
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        frontend::{create_source_file, to_tokens_no_comment, ParseArena, ParseInputs},
        opts::Opts,
    };

    #[test]
    fn literal_lists_use_one_node_and_mixed_lists_keep_expressions() {
        let opts = Opts::default();
        let source = create_source_file(" fcb 1,2,3\n fcb 1,2+3,4");
        let tokens = to_tokens_no_comment(&source);
        let arena = ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let input = inputs.span(&tokens);
        let (rest, first) = GazmParser::parse_next_source_chunk(input).unwrap();
        use crate::frontend::AstNodeKind;
        arena.inspect(first, |item| {
            assert!(matches!(item, AstNodeKind::LiteralBytes(bytes) if **bytes == [1, 2, 3]))
        });
        assert_eq!(arena.checkpoint(), 2);
        let (rest, second) = GazmParser::parse_next_source_chunk(rest).unwrap();
        arena.inspect(second, |item| assert_eq!(item, &AstNodeKind::EmitBytes(3)));
        assert!(rest.is_empty());
    }

    #[test]
    fn recovery_preserves_complete_statements_at_eof_and_between_lines() {
        for (suffix, expected) in [("", 1), ("\n", 1), ("\nlast: equ 3", 2)] {
            let text = format!("first: equ 1\nbroken: equ (2{suffix}");
            let opts = Opts::default();
            let source = create_source_file(&text);
            let tokens = to_tokens_no_comment(&source);
            let arena = ParseArena::default();
            let inputs = ParseInputs::new(&source, &opts, &arena);
            let input = inputs.span(&tokens);
            let errors = GazmParser::parse_all_with_resume(input).unwrap_err();
            assert_eq!(errors.num_of_errors(), 1);
            // Before compaction only the root and each valid label/value pair remain.
            assert_eq!(arena.checkpoint(), 1 + 2 * expected);
            let tree = arena.finish();
            assert_eq!(tree.root().children().count(), expected);
        }
    }
}
