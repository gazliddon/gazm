use super::{
    get_register, indexed::get_indexed, IndexParseType, IndexWidth, NodeKind6809::OperandIndexed,
};
use crate::frontend::{
    err_fatal, from_item_child_tspan, from_item_tspan, parse_expr, parse_sq_bracketed, NodeId,
    PResult, TSpan,
    TokenKind::{
        self, CloseSquareBracket, Comma, DoubleLessThan, GreaterThan, LessThan, OpenSquareBracket,
    },
};
use crate::help::ErrCode::{ExpectedIndexRegister6809, IndexModeNotValidIndirect6809};
use emu6809::cpu::RegEnum;
use unraveler::{alt, cut, match_span as ms, Collection, Parser};

fn offset_width(input: TSpan) -> PResult<IndexWidth> {
    let Some(mut prefix) = input.first().map(|token| token.kind) else {
        return Ok((input, IndexWidth::Auto));
    };
    let width = match prefix {
        DoubleLessThan => IndexWidth::Bits5,
        LessThan => IndexWidth::Byte,
        GreaterThan => IndexWidth::Word,
        _ => return Ok((input, IndexWidth::Auto)),
    };
    let (rest, _) = prefix.parse(input)?;
    Ok((rest, width))
}

/// Parse the expression once. The following register selects PC-relative
/// or constant-offset addressing. A closing bracket alone means [address].
fn offset(input: TSpan) -> PResult<(IndexParseType, NodeId)> {
    let (rest, width) = offset_width(input)?;
    let (rest, expr) = parse_expr(rest)?;
    if matches!(width, IndexWidth::Auto | IndexWidth::Word)
        && matches!(rest.first().map(|t| t.kind), Some(CloseSquareBracket))
    {
        return Ok((rest, (IndexParseType::ExtendedIndirect, expr)));
    }
    let (rest, _) = Comma.parse(rest)?;
    let (rest, (sp, reg)) =
        cut(ms(get_register))(rest).map_err(|e| e.change_kind(ExpectedIndexRegister6809))?;
    let mode = if reg == RegEnum::PC && width != IndexWidth::Bits5 {
        IndexParseType::PCOffset(width)
    } else if reg.valid_for_index() {
        IndexParseType::ConstantOffset(reg, width)
    } else {
        return err_fatal(sp, ExpectedIndexRegister6809);
    };
    Ok((rest, (mode, expr)))
}

fn parse_inner(input: TSpan, indirect: bool) -> PResult<NodeId> {
    let register_form = |input| {
        let (rest, (sp, mode)) = ms(get_indexed)(input)?;
        if indirect && matches!(mode, IndexParseType::PostInc(_) | IndexParseType::PreDec(_)) {
            return err_fatal(sp, IndexModeNotValidIndirect6809);
        }
        Ok((rest, from_item_tspan(OperandIndexed(mode, indirect), sp)))
    };
    let expression_form = |input| {
        let (rest, (sp, (mode, expr))) = ms(offset)(input)?;
        // ExtendedIndirect already includes the indirect bit in its postbyte.
        let item = OperandIndexed(mode, indirect && mode != IndexParseType::ExtendedIndirect);
        Ok((rest, from_item_child_tspan(item, expr, sp)))
    };
    match input.first().map(|t| t.kind) {
        Some(Comma) => register_form(input),
        Some(TokenKind::Identifier | TokenKind::Label)
            if matches!(input.at(1).map(|t| t.kind), Some(Comma)) =>
        {
            alt((register_form, expression_form))(input)
        }
        _ => expression_form(input),
    }
}

pub fn parse_indexed(input: TSpan) -> PResult<NodeId> {
    if matches!(input.first().map(|t| t.kind), Some(OpenSquareBracket)) {
        parse_sq_bracketed(|args| parse_inner(args, true))(input)
    } else {
        parse_inner(input, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::{create_source_file, to_tokens_no_comment, ParseArena, ParseInputs};
    use crate::opts::Opts;
    use IndexParseType::*;
    use RegEnum::{S, U, X, Y};

    fn parse(
        text: &str,
    ) -> Result<(crate::frontend::AstNodeKind, usize), crate::frontend::FrontEndError> {
        let source = create_source_file(text);
        let opts = Opts::default();
        let tokens = to_tokens_no_comment(&source);
        let arena = ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let input = inputs.span(&tokens);
        let (rest, node) = parse_indexed(input)?;
        assert!(rest.is_empty(), "{text}");
        Ok((arena.inspect(node, Clone::clone), arena.checkpoint()))
    }

    #[test]
    fn offset_expression_is_built_once() {
        for (text, mode, indirect) in [
            ("5,x", ConstantOffset(X, IndexWidth::Auto), false),
            ("offset,y", ConstantOffset(Y, IndexWidth::Auto), false),
            ("<<5,u", ConstantOffset(U, IndexWidth::Bits5), false),
            ("[<5,s]", ConstantOffset(S, IndexWidth::Byte), true),
            (">5,x", ConstantOffset(X, IndexWidth::Word), false),
            ("5,PC", PCOffset(IndexWidth::Auto), false),
            ("[5,pc]", PCOffset(IndexWidth::Auto), true),
            ("[$1234]", ExtendedIndirect, false),
        ] {
            let (item, count) = parse(text).unwrap();
            assert_eq!(item, OperandIndexed(mode, indirect).into(), "{text}");
            // Root, one offset and the operand. No speculative expression.
            assert_eq!(count, 3, "{text}");
        }
    }

    #[test]
    fn register_forms_and_forced_widths() {
        for (text, mode, indirect) in [
            (",x", Zero(X), false),
            (",y+", PostInc(Y), false),
            ("[,u++]", PostIncInc(U), true),
            (",-s", PreDec(S), false),
            ("[,--x]", PreDecDec(X), true),
            ("[a,u]", AddA(U), true),
            ("b,x", AddB(X), false),
            ("d,y", AddD(Y), false),
            (">5,pc", PCOffset(IndexWidth::Word), false),
            ("<5,pc", PCOffset(IndexWidth::Byte), false),
            ("[>5]", ExtendedIndirect, false),
        ] {
            let (item, _) = parse(text).unwrap();
            assert_eq!(item, OperandIndexed(mode, indirect).into(), "{text}");
        }
    }

    #[test]
    fn invalid_bases_and_indirect_single_steps_are_rejected() {
        for text in [
            "[,x+]", "[,-y]", "x,y", "5,a", "5,z", "5,", "<<5,pc", "[<5]", "[5,x",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
    }
}
