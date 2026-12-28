#![deny(unused_imports)]

use unraveler::{many0, match_span as ms, pair, preceded, sep_list0, tuple};

use super::{
    AstNodeKind::{MacroCall, MacroDef},
    TokenKind::Comma,
    *,
};

impl GazmParser {
    pub fn parse_macro_call(input: TSpan) -> PResult<NodeId> {
        let (rest, (sp, (label, args))) = ms(pair(
            get_label_string,
            parse_bracketed(Self::parse_expr_list0),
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
