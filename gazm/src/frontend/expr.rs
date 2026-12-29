#![deny(unused_imports)]

use unraveler::{
    alt, many0_into, match_span as ms, pair, sep_list0_into, sep_list_into, Collection, Parser,
};

use super::{
    from_item_children_tspan, from_item_tspan, parse_bracketed, AstNodeKind, GazmParser, NodeId,
    PResult, TSpan,
    TokenKind::{self, *},
};

pub type ExprList = smallvec::SmallVec<[NodeId; 4]>;
type OpTerms = smallvec::SmallVec<[(NodeId, NodeId); 2]>;

impl GazmParser {
    pub fn op_to_node(input: TSpan, toke: TokenKind, item: AstNodeKind) -> PResult<NodeId> {
        let (rest, (sp, _)) = ms(toke)(input)?;
        Ok((rest, from_item_tspan(item, sp)))
    }

    pub fn parse_expr_list0(input: TSpan) -> PResult<ExprList> {
        sep_list0_into(parse_expr, Comma)(input)
    }
    pub fn parse_expr_list(input: TSpan) -> PResult<ExprList> {
        sep_list_into(parse_expr, Comma)(input)
    }

    pub fn parse_term(input: TSpan) -> PResult<NodeId> {
        match input.first().map(|token| token.kind) {
            Some(Tilde) => {
                let (rest, (sp, (_, value))) = ms(pair(Tilde, Self::parse_non_unary_term))(input)?;
                // Use the existing integer XOR operator for a bitwise complement.
                let mask = from_item_tspan(AstNodeKind::Num(-1, super::ParsedFrom::Expression), sp);
                let xor = from_item_tspan(AstNodeKind::BitXor, sp);
                Ok((
                    rest,
                    from_item_children_tspan(AstNodeKind::PostFixExpr, &[value, mask, xor], sp),
                ))
            }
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

        if super::get_str(&sp).eq_ignore_ascii_case("filesize") {
            let file = alt((
                unraveler::map(super::commands::get_file_name, AstNodeKind::FileSize),
                unraveler::map(super::get_label_string, AstNodeKind::FileSizeParameter),
            ));
            let (rest, (span, kind)) = ms(parse_bracketed(file))(rest)?;
            return Ok((rest, from_item_tspan(kind, span)));
        }
        let (rest, args) = parse_bracketed(Self::parse_expr_list0)(rest)?;
        let name = super::get_text(sp);
        let node = from_item_children_tspan(AstNodeKind::Call(name), &args, sp);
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

    fn binary_op(input: TSpan) -> Option<(TokenKind, AstNodeKind)> {
        let kind = input.first()?.kind;
        let op = match kind {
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
            _ => return None,
        };
        Some((kind, op))
    }

    pub fn parse_op_term(input: TSpan) -> PResult<(NodeId, NodeId)> {
        let Some((kind, op)) = Self::binary_op(input) else {
            return super::err_nomatch(input);
        };
        let (rest, op) = Self::op_to_node(input, kind, op)?;
        let (rest, term) = Self::parse_term(rest)?;
        Ok((rest, (op, term)))
    }

    fn parse_op_terms(input: TSpan) -> PResult<OpTerms> {
        // Most expressions are a single term. Avoid constructing a diagnostic
        // for the common case where there is no binary operator at all.
        if Self::binary_op(input).is_none() {
            return Ok((input, OpTerms::new()));
        }
        many0_into(Self::parse_op_term)(input)
    }
}

pub fn parse_expr(input: TSpan) -> PResult<NodeId> {
    let (rest, (sp, (term, pairs))) =
        ms(pair(GazmParser::parse_term, GazmParser::parse_op_terms))(input)?;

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
    use crate::frontend::{create_source_file, to_tokens_no_comment, ParseArena, ParseInputs};
    use crate::opts::Opts;

    #[test]
    fn expression_lists_spill_only_after_four_items() {
        for (text, count) in [("1", 1), ("1,2,3,4", 4), ("1,2,3,4,5", 5)] {
            let source = create_source_file(text);
            let tokens = to_tokens_no_comment(&source);
            let arena = ParseArena::default();
            let opts = Opts::default();
            let inputs = ParseInputs::new(&source, &opts, &arena);
            let (rest, items) = GazmParser::parse_expr_list(inputs.span(&tokens)).unwrap();
            assert!(rest.is_empty());
            assert_eq!(items.len(), count);
            assert_eq!(items.spilled(), count > 4);
        }
    }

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
            let inputs = ParseInputs::new(&source, &opts, &arena);
            let input = inputs.span(&tokens);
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
