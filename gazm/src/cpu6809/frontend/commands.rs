use crate::frontend::{
    from_item_child_tspan, parse_expr, AstNodeKind, CommandKind, NodeId, PResult, TSpan,
};

use super::NodeKind6809;

use unraveler::{cut, match_span as ms, preceded};

pub fn parse_set_dp(input: TSpan) -> PResult<NodeId> {
    let (rest, (sp, matched)) = ms(preceded(CommandKind::SetDp, cut(parse_expr)))(input)?;
    let node = from_item_child_tspan(
        AstNodeKind::TargetSpecific(NodeKind6809::SetDp.into()),
        matched,
        sp,
    );
    Ok((rest, node))
}

pub fn parse_commands(input: TSpan) -> PResult<NodeId> {
    parse_set_dp(input)
}
