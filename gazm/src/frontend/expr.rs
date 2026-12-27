#![deny(unused_imports)]

use unraveler::{alt, many0, match_span as ms, pair, sep_list, sep_list0, Parser};

use super::{
    from_item_children_tspan, from_item_tspan, parse_bracketed, AstNodeKind, GazmParser, Node,
    PResult, TSpan,
    TokenKind::{self, *},
};

impl GazmParser {
    pub fn op_to_node(input: TSpan, toke: TokenKind, item: AstNodeKind) -> PResult<Node> {
        let (rest, (sp, _)) = ms(toke)(input)?;
        Ok((rest, from_item_tspan(item, sp)))
    }

    pub fn parse_expr_list0(input: TSpan) -> PResult<Vec<Node>> {
        sep_list0(parse_expr, Comma)(input)
    }
    pub fn parse_expr_list(input: TSpan) -> PResult<Vec<Node>> {
        sep_list(parse_expr, Comma)(input)
    }

    pub fn parse_term(input: TSpan) -> PResult<Node> {
        alt((Self::parse_unary_term, Self::parse_non_unary_term))(input)
    }

    fn parse_unary_op(input: TSpan) -> PResult<Node> {
        alt((
            |i| Self::op_to_node(i, Minus, AstNodeKind::Sub),
            |i| Self::op_to_node(i, GreaterThan, AstNodeKind::UnaryGreaterThan),
        ))(input)
    }

    fn parse_bracketed_expr(input: TSpan) -> PResult<Node> {
        let (rest, (sp, mut matched)) = ms(parse_bracketed(parse_expr))(input)?;
        matched.ctx = super::to_pos(sp);
        Ok((rest, matched))
    }

    /// A compile-time function call: a plain identifier followed by a
    /// bracketed argument list, e.g. `sin(x)` / `round(v * 3.14)`.
    fn parse_call(input: TSpan) -> PResult<Node> {
        let (rest, sp) = TokenKind::Identifier.parse(input)?;
        let name = super::get_text(sp).to_string();
        let (rest, (csp, args)) = ms(parse_bracketed(Self::parse_expr_list0))(rest)?;
        let node = from_item_children_tspan(AstNodeKind::Call(name), &args, csp);
        Ok((rest, node))
    }

    pub fn parse_non_unary_term(input: TSpan) -> PResult<Node> {
        let parse_pc = |i| Self::op_to_node(i, Star, AstNodeKind::Pc);
        alt((
            Self::parse_bracketed_expr,
            Self::parse_number,
            Self::parse_float,
            Self::parse_call,
            Self::parse_label,
            parse_pc,
        ))(input)
    }

    fn parse_unary_term(input: TSpan) -> PResult<Node> {
        let (rest, (sp, (op, term))) =
            ms(pair(Self::parse_unary_op, Self::parse_non_unary_term))(input)?;
        let node = from_item_children_tspan(AstNodeKind::UnaryTerm, &[op, term], sp);
        Ok((rest, node))
    }

    fn parse_binary_op(input: TSpan) -> PResult<Node> {
        alt((
            |i| Self::op_to_node(i, Plus, AstNodeKind::Add),
            |i| Self::op_to_node(i, Minus, AstNodeKind::Sub),
            |i| Self::op_to_node(i, Star, AstNodeKind::Mul),
            |i| Self::op_to_node(i, Slash, AstNodeKind::Div),
            |i| Self::op_to_node(i, Bar, AstNodeKind::BitOr),
            |i| Self::op_to_node(i, Ampersand, AstNodeKind::BitAnd),
            |i| Self::op_to_node(i, Caret, AstNodeKind::BitXor),
            |i| Self::op_to_node(i, DoubleGreaterThan, AstNodeKind::ShiftR),
            |i| Self::op_to_node(i, DoubleLessThan, AstNodeKind::ShiftL),
            |i| Self::op_to_node(i, DoubleEquals, AstNodeKind::Equal),
            |i| Self::op_to_node(i, NotEquals, AstNodeKind::NotEqual),
            |i| Self::op_to_node(i, LessThan, AstNodeKind::LessThan),
            |i| Self::op_to_node(i, LessThanEqual, AstNodeKind::LessThanEqual),
            |i| Self::op_to_node(i, GreaterThan, AstNodeKind::GreaterThan),
            |i| Self::op_to_node(i, GreaterThanEqual, AstNodeKind::GreaterThanEqual),
            |i| Self::op_to_node(i, DoubleAmpersand, AstNodeKind::LogicalAnd),
            |i| Self::op_to_node(i, DoubleBar, AstNodeKind::LogicalOr),
        ))(input)
    }

    pub fn parse_op_term(input: TSpan) -> PResult<(Node, Node)> {
        let (rest, (op, term)) = pair(Self::parse_binary_op, Self::parse_term)(input)?;
        Ok((rest, (op, term)))
    }
}

pub fn parse_expr(input: TSpan) -> PResult<Node> {
    let (rest, (sp, (term, pairs))) = ms(pair(
        GazmParser::parse_term,
        many0(GazmParser::parse_op_term),
    ))(input)?;

    if pairs.is_empty() {
        return Ok((rest, term));
    }

    // Emit postfix directly into the cached tree. Parenthesized expressions
    // and calls are already single operands here.
    let mut expr = from_item_tspan(AstNodeKind::PostFixExpr, sp);
    expr.children.reserve_exact(1 + 2 * pairs.len());
    expr.children.push(term);
    let mut pending = smallvec::SmallVec::<[(usize, Node); 2]>::new();
    for (op, rhs) in pairs {
        let (priority, _) = op.item.binary_operator().expect("parsed binary operator");
        // All binary operators are left-associative. Keep lower-precedence
        // operators pending until their right-hand side is complete.
        while pending.last().is_some_and(|(top, _)| *top >= priority) {
            expr.children.push(pending.pop().unwrap().1);
        }
        pending.push((priority, op));
        expr.children.push(rhs);
    }
    while let Some((_, op)) = pending.pop() {
        expr.children.push(op);
    }
    Ok((rest, expr))
}
