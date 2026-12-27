#![deny(unused_imports)]

use unraveler::{alt, many0, match_span as ms, pair, sep_list, sep_list0, Collection, Parser};

use super::{
    from_item_children_tspan, from_item_tspan, parse_bracketed, AstNodeKind, GazmParser, NodeId,
    PResult, TSpan,
    TokenKind::{self, *},
};

impl GazmParser {
    pub fn op_to_node(input: TSpan, toke: TokenKind, item: AstNodeKind) -> PResult<NodeId> {
        let (rest, (sp, _)) = ms(toke)(input)?;
        Ok((rest, from_item_tspan(item, sp)))
    }

    pub fn parse_expr_list0(input: TSpan) -> PResult<Vec<NodeId>> {
        sep_list0(parse_expr, Comma)(input)
    }
    pub fn parse_expr_list(input: TSpan) -> PResult<Vec<NodeId>> {
        sep_list(parse_expr, Comma)(input)
    }

    pub fn parse_term(input: TSpan) -> PResult<NodeId> {
        match input.first().map(|token| token.kind) {
            Some(Minus | GreaterThan) => Self::parse_unary_term(input),
            _ => Self::parse_non_unary_term(input),
        }
    }

    fn parse_unary_op(input: TSpan) -> PResult<NodeId> {
        alt((
            |i| Self::op_to_node(i, Minus, AstNodeKind::Sub),
            |i| Self::op_to_node(i, GreaterThan, AstNodeKind::UnaryGreaterThan),
        ))(input)
    }

    fn parse_bracketed_expr(input: TSpan) -> PResult<NodeId> {
        let (rest, (sp, matched)) = ms(parse_bracketed(parse_expr))(input)?;
        sp.extra()
            .arena
            .edit(matched, |node| node.pos = super::to_pos(sp));
        Ok((rest, matched))
    }

    /// A compile-time function call: a plain identifier followed by a
    /// bracketed argument list, e.g. `sin(x)` / `round(v * 3.14)`.
    fn parse_call(input: TSpan) -> PResult<NodeId> {
        let (rest, sp) = TokenKind::Identifier.parse(input)?;

        let (rest, (csp, args)) = ms(parse_bracketed(Self::parse_expr_list0))(rest)?;
        let name = super::get_text(sp);
        let node = from_item_children_tspan(AstNodeKind::Call(name), &args, csp);
        Ok((rest, node))
    }

    pub fn parse_non_unary_term(input: TSpan) -> PResult<NodeId> {
        match input.first().map(|token| token.kind) {
            Some(OpenBracket) => Self::parse_bracketed_expr(input),
            Some(Number(_)) => Self::parse_number(input),
            Some(Float(_)) => Self::parse_float(input),
            Some(Star) => Self::op_to_node(input, Star, AstNodeKind::Pc),
            Some(Identifier) if matches!(input.at(1).map(|t| t.kind), Some(OpenBracket)) => {
                alt((Self::parse_call, Self::parse_non_scoped_label))(input)
            }
            Some(Identifier | Label) => Self::parse_non_scoped_label(input),
            Some(FqnIdentifier) => Self::parse_scoped_label(input),
            Some(LocalIdentifier | Pling | At) => Self::parse_local_label(input),
            _ => super::err_nomatch(input),
        }
    }

    fn parse_unary_term(input: TSpan) -> PResult<NodeId> {
        let (rest, (sp, (op, term))) =
            ms(pair(Self::parse_unary_op, Self::parse_non_unary_term))(input)?;
        let node = from_item_children_tspan(AstNodeKind::UnaryTerm, &[op, term], sp);
        Ok((rest, node))
    }

    fn parse_binary_op(input: TSpan) -> PResult<NodeId> {
        // End of expression is the common case. Inspect the token once
        // instead of trying every operator parser in turn.
        let Some(token) = input.first() else {
            return super::err_nomatch(input);
        };
        let op = match token.kind {
            Plus => AstNodeKind::Add,
            Minus => AstNodeKind::Sub,
            Star => AstNodeKind::Mul,
            Slash => AstNodeKind::Div,
            Bar => AstNodeKind::BitOr,
            Ampersand => AstNodeKind::BitAnd,
            Caret => AstNodeKind::BitXor,
            DoubleGreaterThan => AstNodeKind::ShiftR,
            DoubleLessThan => AstNodeKind::ShiftL,
            DoubleEquals => AstNodeKind::Equal,
            NotEquals => AstNodeKind::NotEqual,
            LessThan => AstNodeKind::LessThan,
            LessThanEqual => AstNodeKind::LessThanEqual,
            GreaterThan => AstNodeKind::GreaterThan,
            GreaterThanEqual => AstNodeKind::GreaterThanEqual,
            DoubleAmpersand => AstNodeKind::LogicalAnd,
            DoubleBar => AstNodeKind::LogicalOr,
            _ => return super::err_nomatch(input),
        };
        Self::op_to_node(input, token.kind, op)
    }

    pub fn parse_op_term(input: TSpan) -> PResult<(NodeId, NodeId)> {
        let (rest, (op, term)) = pair(Self::parse_binary_op, Self::parse_term)(input)?;
        Ok((rest, (op, term)))
    }
}

pub fn parse_expr(input: TSpan) -> PResult<NodeId> {
    let (rest, (sp, (term, pairs))) = ms(pair(
        GazmParser::parse_term,
        many0(GazmParser::parse_op_term),
    ))(input)?;

    if pairs.is_empty() {
        return Ok((rest, term));
    }

    // Emit postfix directly into the cached tree. Parenthesized expressions
    // and calls are already single operands here.
    let mut children = smallvec::SmallVec::<[NodeId; 9]>::new();
    children.push(term);
    let mut pending = smallvec::SmallVec::<[(usize, NodeId); 4]>::new();
    for (op, rhs) in pairs {
        let Some((priority, _)) = sp.extra().arena.inspect(op, AstNodeKind::binary_operator) else {
            return super::err_nomatch(sp);
        };
        while let Some(&(top, op)) = pending.last() {
            if top < priority {
                break;
            }
            pending.pop();
            children.push(op);
        }
        pending.push((priority, op));
        children.push(rhs);
    }
    children.extend(pending.into_iter().rev().map(|(_, op)| op));
    Ok((
        rest,
        from_item_children_tspan(AstNodeKind::PostFixExpr, &children, sp),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::{create_source_file, make_tspan, to_tokens_no_comment, ParseArena};
    use crate::opts::Opts;

    #[test]
    fn operators_depend_on_operand_position() {
        use AstNodeKind as Node;
        for (text, operator, operand) in [
            (" * * 2", Node::Mul, Node::Pc),
            ("-1 - 2", Node::Sub, Node::UnaryTerm),
            (">1 > 2", Node::GreaterThan, Node::UnaryTerm),
        ] {
            let source = create_source_file(text);
            let tokens = to_tokens_no_comment(&source);
            let arena = ParseArena::default();
            let opts = Opts::default();
            let input = make_tspan(&tokens, &source, &opts, &arena);
            let (rest, expr) = parse_expr(input).unwrap();
            assert_eq!(rest.length(), 0);
            arena.commit(expr);
            let tree = arena.finish();
            let postfix = tree.root().first_child().unwrap();
            let items: Vec<_> = postfix.children().map(|n| &n.value().item).collect();
            assert_eq!(items.len(), 3);
            assert_eq!(items[0], &operand);
            assert_eq!(items[2], &operator);
        }
    }
}
