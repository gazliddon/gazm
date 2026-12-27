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

        let (rest, matched) = alt((
            Self::parse_macro_def,
            Self::parse_struct,
            Self::parse_import,
            Self::parse_repeat,
            Self::parse_if,
            Self::parse_while,
            Self::parse_for,
            Self::parse_assert,
            Self::parse_log,
            Self::parse_single_line,
        ))(input)
        .map_err(err_map)?;

        Ok((rest, matched))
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
        frontend::{create_source_file, make_tspan, to_tokens_no_comment, ParseArena},
        opts::Opts,
    };

    #[test]
    fn recovery_preserves_complete_statements_at_eof_and_between_lines() {
        for (suffix, expected) in [("", 1), ("\n", 1), ("\nlast: equ 3", 2)] {
            let text = format!("first: equ 1\nbroken: equ (2{suffix}");
            let opts = Opts::default();
            let source = create_source_file(&text);
            let tokens = to_tokens_no_comment(&source);
            let arena = ParseArena::default();
            let input = make_tspan(&tokens, &source, &opts, &arena);
            let errors = GazmParser::parse_all_with_resume(input).unwrap_err();
            assert_eq!(errors.num_of_errors(), 1);
            // Before compaction only the root and each valid label/value pair remain.
            assert_eq!(arena.checkpoint(), 1 + 2 * expected);
            let tree = arena.finish();
            assert_eq!(tree.root().children().count(), expected);
        }
    }
}
