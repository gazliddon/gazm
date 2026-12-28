//! Register-only indexed forms. The comma or accumulator selects the form
//! before we consume the base register.
use super::{get_index_reg, get_register, IndexParseType, IndexWidth};
use crate::frontend::{
    err_fatal, PResult, TSpan,
    TokenKind::{Comma, Minus, Plus},
};
use crate::help::ErrCode::{ExpectedAbd6809, ExpectedIndexRegister6809};
use emu6809::cpu::RegEnum;
use unraveler::{cut, match_span as ms, Collection, Parser};

fn index_register(input: TSpan) -> PResult<IndexParseType> {
    use IndexParseType::*;
    if matches!(input.first().map(|t| t.kind), Some(Minus)) {
        let (rest, _) = Minus.parse(input)?;
        if matches!(rest.first().map(|t| t.kind), Some(Minus)) {
            let (rest, _) = Minus.parse(rest)?;
            let (rest, reg) = get_index_reg(rest)?;
            return Ok((rest, PreDecDec(reg)));
        }
        let (rest, reg) = get_index_reg(rest)?;
        return Ok((rest, PreDec(reg)));
    }

    let (rest, (sp, reg)) =
        ms(get_register)(input).map_err(|e| e.change_kind(ExpectedIndexRegister6809))?;
    if reg == RegEnum::PC && !matches!(rest.first().map(|t| t.kind), Some(Plus)) {
        return Ok((rest, PCOffset(IndexWidth::Auto)));
    }
    if !reg.valid_for_index() {
        return err_fatal(sp, ExpectedIndexRegister6809);
    }

    if !matches!(rest.first().map(|t| t.kind), Some(Plus)) {
        return Ok((rest, Zero(reg)));
    }
    let (rest, _) = Plus.parse(rest)?;
    if matches!(rest.first().map(|t| t.kind), Some(Plus)) {
        let (rest, _) = Plus.parse(rest)?;
        Ok((rest, PostIncInc(reg)))
    } else {
        Ok((rest, PostInc(reg)))
    }
}

pub(super) fn get_indexed(input: TSpan) -> PResult<IndexParseType> {
    use IndexParseType::*;
    if matches!(input.first().map(|t| t.kind), Some(Comma)) {
        let (rest, _) = Comma.parse(input)?;
        return cut(index_register)(rest);
    }

    // A non-register name before a comma is a symbolic offset.
    let (rest, (sp, reg)) = ms(get_register)(input)?;
    let (rest, _) = Comma.parse(rest)?;
    let mode = match reg {
        RegEnum::A => AddA,
        RegEnum::B => AddB,
        RegEnum::D => AddD,
        _ => return err_fatal(sp, ExpectedAbd6809),
    };
    let (rest, base) = cut(get_index_reg)(rest)?;
    Ok((rest, mode(base)))
}
