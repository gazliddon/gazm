#![deny(unused_imports)]
use crate::cpukind::CpuKind;
use crate::frontend::{
    err_fatal, from_item_children_tspan, from_item_tspan, get_str, parse_expr, AstNodeKind, NodeId,
    PResult, ParsedFrom, TSpan, TokenKind,
};
use smallvec::SmallVec;

use emuz80::isa::{forms, Form, Forms, Operand};
use unraveler::{alt, Collection};

use super::{NodeKindZ80::OpCode, OperandParseType, Pair, Reg8};

/// One bound operand: a register/pair/bit/vector value or an expression
/// child (n/nn/d/e, or the displacement inside `(IX+d)`).
enum Part {
    Reg(Reg8),
    Pair(Pair),
    Bit(u8),
    Restart(u8),
    Expr(NodeId),
    IndexedExpr(NodeId),
}

fn consume(input: TSpan<'_>, kind: TokenKind) -> Option<TSpan<'_>> {
    if input.first()?.kind != kind {
        return None;
    }
    input.drop(1).ok()
}

fn named<'a>(input: TSpan<'a>, name: &str) -> Option<TSpan<'a>> {
    let rest = consume(input, TokenKind::Identifier)?;
    get_str(&input.take(1).ok()?)
        .eq_ignore_ascii_case(name)
        .then_some(rest)
}

fn match_part<'a>(part: Operand, input: TSpan<'a>) -> Option<(Option<Part>, TSpan<'a>)> {
    use TokenKind::{CloseBracket, OpenBracket};
    match part {
        Operand::Reg | Operand::Pair => {
            let rest = consume(input, TokenKind::Identifier)?;
            let token = input.take(1).ok()?;
            let name = get_str(&token);
            if name.len() > 3 {
                return None;
            }
            let value = emuz80::isa::with_normalized_mnemonic(name, |name| {
                if matches!(part, Operand::Reg) {
                    Reg8::from_text(name).map(Part::Reg)
                } else {
                    Pair::from_text(name).map(Part::Pair)
                }
            })?;
            Some((Some(value), rest))
        }
        Operand::Number(_) | Operand::Bit | Operand::Restart => {
            let TokenKind::Number((n, _)) = input.first()?.kind else {
                return None;
            };
            let value = match part {
                Operand::Number(expected) if n == expected => None,
                Operand::Bit if (0..=7).contains(&n) => Some(Part::Bit(n as u8)),
                // Accept either the vector number or its byte address.
                Operand::Restart if (0..=7).contains(&n) => Some(Part::Restart(n as u8)),
                Operand::Restart if (8..=56).contains(&n) && n % 8 == 0 => {
                    Some(Part::Restart((n / 8) as u8))
                }
                _ => return None,
            };
            Some((value, input.drop(1).ok()?))
        }
        Operand::Expr => {
            let (rest, node) = parse_expr(input).ok()?;
            Some((Some(Part::Expr(node)), rest))
        }
        Operand::AfPrime => {
            let rest = if input.first()?.kind == TokenKind::AfPrime {
                input.drop(1).ok()?
            } else {
                consume(named(input, "af")?, TokenKind::Apostrophe)?
            };
            Some((None, rest))
        }
        Operand::Literal(name) => Some((None, named(input, name)?)),
        Operand::Indirect(name) => {
            let rest = named(consume(input, OpenBracket)?, name)?;
            Some((None, consume(rest, CloseBracket)?))
        }
        Operand::IndirectExpr => {
            let (rest, node) = parse_expr(consume(input, OpenBracket)?).ok()?;
            Some((Some(Part::Expr(node)), consume(rest, CloseBracket)?))
        }
        Operand::Indexed(name) => {
            let rest = named(consume(input, OpenBracket)?, name)?;
            let (rest, node) = match rest.first()?.kind {
                CloseBracket => {
                    let zero = AstNodeKind::from_number(0, ParsedFrom::Expression);
                    (rest, from_item_tspan(zero, rest.take(1).ok()?))
                }
                TokenKind::Plus => parse_expr(rest.drop(1).ok()?).ok()?,
                _ => parse_expr(rest).ok()?,
            };
            Some((Some(Part::IndexedExpr(node)), consume(rest, CloseBracket)?))
        }
    }
}

/// Build the AST operand type from the bound parts.
fn operand_type(parts: &[Part]) -> Option<OperandParseType> {
    use Part::{
        Bit, Expr as PExpr, IndexedExpr as PIndexed, Pair as PPair, Reg as PReg,
        Restart as PRestart,
    };
    Some(match parts {
        [] => OperandParseType::None,
        [PExpr(_)] | [PIndexed(_)] => OperandParseType::Expr,
        [PExpr(_), PExpr(_)] | [PIndexed(_), PExpr(_)] | [PExpr(_), PIndexed(_)] => {
            OperandParseType::ExprExpr
        }
        [PReg(r)] => OperandParseType::Reg(*r),
        // IN0 r,(n) and OUT0 (n),r both bind one register and one
        // expression. The row determines the physical operand order.
        [PReg(r), PExpr(_)] | [PExpr(_), PReg(r)] => OperandParseType::RegExpr(*r),
        [PReg(r), PIndexed(_)] => OperandParseType::RegIndexed(*r),
        [PIndexed(_), PReg(r)] => OperandParseType::IndexedReg(*r),
        [PReg(a), PReg(b)] => OperandParseType::RegReg(*a, *b),
        [PPair(p)] => OperandParseType::Pair(*p),
        [PPair(p), PExpr(_)] => OperandParseType::PairExpr(*p),
        [Bit(b)] => OperandParseType::BitIndirect(*b),
        [Bit(b), PIndexed(_)] => OperandParseType::BitIndexed(*b),
        [Bit(b), PReg(r)] => OperandParseType::BitReg(*b, *r),
        [Bit(b), PIndexed(_), PReg(r)] => OperandParseType::BitIndexedReg(*b, *r),
        [PRestart(p)] => OperandParseType::Restart(*p),
        _ => return None,
    })
}

fn children(parts: &[Part]) -> SmallVec<[NodeId; 2]> {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Expr(n) | Part::IndexedExpr(n) => Some(*n),
            _ => None,
        })
        .collect()
}

fn match_form<'a>(form: &Form, mut cur: TSpan<'a>, sp: TSpan<'a>) -> Option<(TSpan<'a>, NodeId)> {
    let mut bound = SmallVec::<[Part; 3]>::new();
    for (index, &part) in form.parts.iter().enumerate() {
        if index > 0 {
            cur = consume(cur, TokenKind::Comma)?;
        }
        let (value, rest) = match_part(part, cur)?;
        if let Some(value) = value {
            bound.push(value);
        }
        cur = rest;
    }
    if !cur.is_empty() {
        return None;
    }
    let op = operand_type(&bound)?;
    let prefix = bound.iter().find_map(|part| match part {
        Part::Reg(r) => r.prefix(),
        _ => None,
    });
    let id = match prefix {
        Some(0xdd00) => form.dd,
        Some(0xfd00) => form.fd,
        _ => form.plain,
    };
    let node = from_item_children_tspan(OpCode(id, op), &children(&bound), sp);
    Some((cur, node))
}

fn get_opcode(input: TSpan<'_>) -> PResult<'_, (TSpan<'_>, &'static Forms)> {
    use TokenKind::{CpuOpcode, Identifier};
    let (rest, sp) = alt((Identifier, CpuOpcode(CpuKind::CpuZ80)))(input)?;
    let info = forms(get_str(&sp)).ok_or_else(|| {
        crate::frontend::FrontEndError::error(
            input,
            crate::frontend::CpuAssemblyErrorKind::UnknownOpcode("Z80"),
        )
    })?;
    Ok((rest, (sp, info)))
}

pub fn parse_opcode(input: TSpan) -> PResult<NodeId> {
    let (rest, (sp, info)) = get_opcode(input)?;
    if rest.is_empty() {
        // Inherent forms (NOP, LDIR, RET, ...).
        let row = info.inherent.ok_or_else(|| {
            crate::frontend::FrontEndError::error(
                sp,
                crate::frontend::CpuAssemblyErrorKind::MissingOperand,
            )
        })?;
        let item = OpCode(row, OperandParseType::None);
        let node = from_item_tspan(item, sp);
        return Ok((rest, node));
    }

    let arena = rest.extra().arena;
    let mark = arena.checkpoint();
    let indirect = rest
        .first()
        .is_some_and(|token| token.kind == TokenKind::OpenBracket);
    for form in info.candidates(indirect) {
        if let Some(result) = match_form(form, rest, sp) {
            return Ok(result);
        }
        // A later operand can reject a form after parsing an expression.
        // Only this trial owns nodes created since the checkpoint.
        arena.rollback(mark);
    }
    err_fatal(sp, crate::frontend::CpuAssemblyErrorKind::OperandsDontMatch)
}
