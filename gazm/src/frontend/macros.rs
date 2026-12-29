#![deny(unused_imports)]

use unraveler::{many0, match_span as ms, pair, preceded, sep_list0, tuple};

use super::{
    AstNodeKind::{MacroCall, MacroDef},
    TokenKind::Comma,
    *,
};

impl GazmParser {
    pub(super) fn parse_function(input: TSpan) -> PResult<NodeId> {
        let (rest, (_, (sp, name), params, _, body)) = tuple((
            keyword("fn"),
            ms(get_label_string),
            parse_macrodef_args,
            TokenKind::Equals,
            parse_expr,
        ))(input)?;
        Ok((
            rest,
            from_item_children_tspan(AstNodeKind::Function(name, params.into()), &[body], sp),
        ))
    }

    pub(super) fn macro_argument(input: TSpan) -> PResult<NodeId> {
        if let Ok((rest, (sp, path))) = ms(super::commands::get_file_name)(input) {
            return Ok((rest, from_item_tspan(AstNodeKind::PathArgument(path), sp)));
        }
        parse_expr(input)
    }

    pub fn parse_macro_call(input: TSpan) -> PResult<NodeId> {
        let (rest, (sp, (label, args))) = ms(pair(
            get_label_string,
            parse_bracketed(sep_list0(Self::macro_argument, Comma)),
        ))(input)?;

        let node = from_item_children_tspan(MacroCall(label), &args, sp);
        Ok((rest, node))
    }

    pub fn parse_macro_def(input: TSpan) -> PResult<NodeId> {
        let (rest, (sp, (label, args, body))) = ms(preceded(
            CommandKind::Macro,
            tuple((
                get_label_string,
                parse_macrodef_args,
                parse_block(many0(Self::parse_next_source_chunk)),
            )),
        ))(input)?;

        let node = from_item_children_tspan(MacroDef(label, args.into()), &body, sp);
        Ok((rest, node))
    }
}

fn parse_macrodef_args(input: TSpan) -> PResult<Vec<String>> {
    parse_bracketed(sep_list0(get_label_string, Comma))(input)
}
