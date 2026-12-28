#![deny(unused_imports)]
pub use crate::cpu6809::regutils::RegisterMask;
use crate::help::ErrCode::*;
use emu6809::cpu::RegEnum;
use unraveler::{alt, cut, kind, map, match_span as ms, sep_list, sep_pair};

use crate::frontend::{
    err_error, err_fatal, error, from_item_tspan, get_str, NodeId, PResult, TSpan, TokenKind::*,
};

use crate::cpu6809::{
    frontend::{
        AddrModeParseType,
        NodeKind6809::{Operand, RegisterSet},
    },
    NodeKind,
};

pub fn get_comma_sep_reg_pair(input: TSpan) -> PResult<(TSpan, RegEnum, TSpan, RegEnum)> {
    let (rest, ((sp_r1, r1), (sp_r2, r2))) =
        sep_pair(ms(get_register), Comma, ms(get_register))(input)?;
    Ok((rest, (sp_r1, r1, sp_r2, r2)))
}

pub fn parse_reg_set_operand(input: TSpan) -> PResult<NodeId> {
    let (rest, (sp, matched)) = ms(parse_reg_set)(input)?;
    let matched = crate::frontend::from_item_child_tspan(
        Operand(AddrModeParseType::RegisterSet),
        matched,
        sp,
    );
    Ok((rest, matched))
}

pub fn parse_reg_set(input: TSpan) -> PResult<NodeId> {
    let (rest, (sp, matched)) = ms(get_reg_set)(input)?;
    let item = NodeKind::TargetSpecific(RegisterSet(matched).into());
    let node = from_item_tspan(item, sp);
    Ok((rest, node))
}

/// Parse opcodes with 2 reg list
/// eg tfr a,b
pub fn parse_opcode_reg_pair(input: TSpan) -> PResult<NodeId> {
    use AddrModeParseType::RegisterPair;
    let (rest, (sp, (a, b))) = ms(sep_pair(get_register, Comma, cut(get_register)))(input)
        .map_err(|e| e.change_kind(ExpectedRegisterPair6809))?;
    let node = from_item_tspan(Operand(RegisterPair(a, b)), sp);
    Ok((rest, node))
}

fn parse_this_reg_local(input: TSpan, r: RegEnum) -> PResult<RegEnum> {
    use crate::help::ErrCode;

    let (rest, (sp, matched)) = ms(get_register)(input)?;

    if matched != r {
        err_error(sp, ErrCode::ExpectedRegister6809)
    } else {
        Ok((rest, matched))
    }
}

pub fn get_this_reg(r: RegEnum) -> impl FnMut(TSpan) -> PResult<RegEnum> + Copy {
    move |i| parse_this_reg_local(i, r)
}

fn get_reg_set(input: TSpan) -> PResult<RegisterMask> {
    let mut regs = RegisterMask::default();
    let mut duplicate = false;
    // Accumulate directly into the mask. sep_list collects only (), so it
    // needs no backing allocation. Keep the full list span for diagnostics.
    let register = map(get_register, |reg| {
        if !regs.insert(reg) {
            duplicate = true;
        }
    });
    let (rest, (sp, _)) = ms(sep_list(register, Comma))(input)?;
    if duplicate {
        return err_fatal(sp, DuplicateRegisters6809);
    }
    Ok((rest, regs))
}

pub fn get_index_reg(input: TSpan) -> PResult<RegEnum> {
    let (rest, (sp, matched)) =
        ms(get_register)(input).map_err(|e| e.change_kind(ExpectedIndexRegister6809))?;

    matched
        .valid_for_index()
        .then_some((rest, matched))
        .ok_or(error(sp, ExpectedIndexRegister6809))
}

/// Parse a single register
pub fn get_register(input: TSpan) -> PResult<RegEnum> {
    let (rest, sp) = alt((kind(Identifier), kind(Label)))(input)?;

    get_str(&sp)
        .parse::<RegEnum>()
        .map(|reg| (rest, reg))
        .map_err(|_| error(sp, ExpectedRegister6809))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cpu6809::regutils::registers_to_flags,
        frontend::{
            create_source_file, to_tokens_no_comment, FrontEndError, ParseArena, ParseInputs,
        },
        opts::Opts,
    };
    use unraveler::{Collection, Severity};

    fn parse_list(text: &str) -> Result<RegisterMask, FrontEndError> {
        let opts = Opts::default();
        let source = create_source_file(text);
        let tokens = to_tokens_no_comment(&source);
        let arena = ParseArena::default();
        let inputs = ParseInputs::new(&source, &opts, &arena);
        let input = inputs.span(&tokens);
        let (rest, regs) = get_reg_set(input)?;
        assert_eq!(rest.length(), 0);
        Ok(regs)
    }

    #[test]
    fn register_list_preserves_aliases_until_encoding() {
        for (names, flags) in [
            ("D", 0x06),
            ("a,b", 0x06),
            ("D,A,B", 0x06),
            ("u,s", 0x40),
            ("Cc,Dp,x,y,pC", 0xb9),
            ("cc,a,b,d,dp,x,y,u,s,pc", 0xff),
        ] {
            assert_eq!(
                registers_to_flags(&parse_list(names).unwrap()),
                flags,
                "{names}"
            );
        }
    }

    #[test]
    fn duplicate_register_is_fatal_even_with_mixed_case() {
        for names in ["a,A", "pc,x,Pc", "d,a,D", "s,u,S"] {
            let error = parse_list(names).unwrap_err();
            assert_eq!(error.kind, DuplicateRegisters6809.into());
            assert_eq!(error.severity, Severity::Fatal);
        }
    }
}
