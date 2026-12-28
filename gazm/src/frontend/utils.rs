#![deny(unused_imports)]

use super::{
    AstNodeKind, FrontEndError, FrontEndErrorKind, GazmParser, NodeId, PResult, ParsedFrom, TSpan,
    TokenKind::*,
};

use grl_sources::{Position, SourceFile};
use thin_vec::{thin_vec, ThinVec};
use unraveler::{
    alt, delimited_kind, kind, map, spanned, Collection, ParseErrorKind, Parser, Severity,
};

pub fn from_item_tspan<K>(item: K, sp: TSpan) -> NodeId
where
    K: Into<AstNodeKind>,
{
    from_item_children_tspan(item, &[], sp)
}

pub fn from_item_children_tspan<K: Into<AstNodeKind>>(
    item: K,
    children: &[NodeId],
    sp: TSpan,
) -> NodeId {
    sp.extra().arena.add(item.into(), to_pos(sp), children)
}

pub fn from_item_child_tspan<K: Into<AstNodeKind>>(item: K, child: NodeId, sp: TSpan) -> NodeId {
    from_item_children_tspan(item, &[child], sp)
}

impl GazmParser {
    /// Reuse the parsed label. Without an explicit expression its value is the PC.
    pub(crate) fn assign_label(
        id: NodeId,
        sp: TSpan,
        expr: Option<NodeId>,
    ) -> super::FeResult<NodeId> {
        use AstNodeKind::{
            Assignment, AssignmentFromPc, Label, LocalAssignment, LocalAssignmentFromPc, LocalLabel,
        };
        let arena = sp.extra().arena;
        arena.edit(id, |node| {
            node.item = match (&node.item, expr) {
                (Label(l), None) => AssignmentFromPc(l.clone()),
                (LocalLabel(l), None) => LocalAssignmentFromPc(l.clone()),
                (Label(l), Some(_)) => Assignment(l.clone()),
                (LocalLabel(l), Some(_)) => LocalAssignment(l.clone()),
                _ => return Err(FrontEndError::error(sp, FrontEndErrorKind::Unexpected)),
            };
            if expr.is_some() {
                node.pos = to_pos(sp);
            }
            Ok(())
        })?;
        if let Some(child) = expr {
            arena.attach(id, child);
        }
        Ok(id)
    }

    pub fn block(items: ThinVec<NodeId>, sp: TSpan) -> NodeId {
        from_item_children_tspan(AstNodeKind::Block, &items, sp)
    }

    pub fn from_num_tspan(num: i64, sp: TSpan) -> NodeId {
        from_item_tspan(AstNodeKind::from_number(num, ParsedFrom::Expression), sp)
    }
}

pub fn to_pos(input: TSpan) -> Position {
    let r = input.extra().get_pos(input);
    r
}

pub fn get_text(sp: TSpan) -> String {
    get_str(&sp).to_owned()
}

pub fn get_str<'a>(sp: &'a TSpan<'a>) -> &'a str {
    sp.extra().get_str(*sp)
}

pub fn concat<I, II>(xxs: (I, II)) -> ThinVec<I>
where
    II: IntoIterator<Item = I>,
{
    let x = thin_vec![xxs.0];
    x.into_iter().chain(xxs.1).collect()
}

pub fn create_source_file(text: &str) -> SourceFile {
    SourceFile::new("No file", text, grl_sources::AsmSource::FileId(0))
}

fn wrong_termination(e: FrontEndError, kind: FrontEndErrorKind) -> FrontEndError {
    use FrontEndErrorKind::*;
    match e.kind {
        ParseError(ParseErrorKind::MissingWrapTerminator) => FrontEndError { kind, ..e },
        _ => e,
    }
}

pub fn parse_block<'a, O, P>(p: P) -> impl FnMut(TSpan<'a>) -> PResult<O>
where
    P: Parser<TSpan<'a>, O, FrontEndError>,
{
    use FrontEndErrorKind::*;
    let mut parser = delimited_kind(OpenBrace, p, CloseBrace);
    move |i| parser(i).map_err(|e| wrong_termination(e, NoCloseBrace))
}

pub fn parse_bracketed<'a, O, P>(p: P) -> impl FnMut(TSpan<'a>) -> PResult<O>
where
    P: Parser<TSpan<'a>, O, FrontEndError>,
{
    use FrontEndErrorKind::*;
    let mut parser = delimited_kind(OpenBracket, p, CloseBracket);
    move |i| parser(i).map_err(|e| wrong_termination(e, NoCloseBracket))
}

pub fn parse_sq_bracketed<'a, O, P>(p: P) -> impl FnMut(TSpan<'a>) -> PResult<O>
where
    P: Parser<TSpan<'a>, O, FrontEndError>,
{
    use FrontEndErrorKind::*;
    let mut parser = delimited_kind(OpenSquareBracket, p, CloseSquareBracket);
    move |i| parser(i).map_err(|e| wrong_termination(e, NoCloseSqBracket))
}

/// Split this span at the next line
/// used for error recovery
pub fn split_at_next_line(full_span: TSpan) -> PResult<TSpan> {
    use FrontEndErrorKind::*;
    let this_line = take_line(full_span);
    let (rest, matched) = full_span
        .split(this_line.length())
        .map_err(|_| FrontEndError::new(this_line, UnableToFindNextLine, Severity::Error))?;
    Ok((rest, matched))
}

pub fn take_line(full_span: TSpan) -> TSpan {
    let boundary = full_span
        .as_slice()
        .windows(2)
        .position(|pair| pair[0].extra.pos.line() != pair[1].extra.pos.line());
    match boundary {
        Some(i) => full_span.take(i + 1).unwrap_or(full_span),
        None => full_span,
    }
}

pub fn parse_line<'a, P, O>(p: P) -> impl FnMut(TSpan<'a>) -> PResult<O>
where
    P: FnMut(TSpan<'a>) -> PResult<O>,
{
    let mut parser = spanned(p);
    move |i| {
        // grab 1 lines worth
        let line = take_line(i);
        // parse that line and capture what was parsed
        let (_, (sp, matched)) = parser(line)?;
        // drop however many we parsed
        let new_span = i
            .drop(sp.length())
            .map_err(|_| FrontEndError::error(i, FrontEndErrorKind::Unexpected))?;
        Ok((new_span, matched))
    }
}

/// Get's a string if this is label
pub fn get_label_string(input: TSpan) -> PResult<String> {
    map(alt((kind(Identifier), kind(Label))), |sp| get_text(sp))(input)
}

#[allow(unused_imports)]
mod test {
    use super::*;
    use crate::frontend::*;
    use crate::opts::Opts;

    use unraveler::*;

    #[test]
    fn test_parse_line() {
        let opts = Opts::default();
        let text = r#"Line1 Line2
        Line2"#;

        let sf = create_source_file(text);
        let tokens = to_tokens_no_comment(&sf);

        let ts: Vec<_> = tokens.iter().map(|t| t.kind).collect();
        println!("{:?}", ts);

        let arena = crate::frontend::ParseArena::default();
        let inputs = ParseInputs::new(&sf, &opts, &arena);
        let span = inputs.span(&tokens);

        let x = take_line(span);
        let ts: Vec<_> = x.as_slice().iter().map(|t| t.kind).collect();
        println!("took line {:?}", ts);

        // assert!(false)
    }
}
