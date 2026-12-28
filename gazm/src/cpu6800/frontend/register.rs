use emu6800::cpu_core::RegEnum;

use crate::{
    frontend::{err_error, error, get_str, PResult, TSpan, TokenKind},
    help::ErrCode::ExpectedRegister6800,
};

use unraveler::match_span as ms;

pub fn parse_this_reg_local(input: TSpan, r: RegEnum) -> PResult<RegEnum> {
    use crate::help::ErrCode;

    let (rest, (sp, matched)) = ms(get_register)(input)?;

    if matched != r {
        err_error(sp, ErrCode::ExpectedRegister6800)
    } else {
        Ok((rest, matched))
    }
}

pub fn get_this_reg(r: RegEnum) -> impl FnMut(TSpan) -> PResult<RegEnum> + Copy {
    move |i| parse_this_reg_local(i, r)
}

/// Parse a single register
pub fn get_register(input: TSpan) -> PResult<RegEnum> {
    let (rest, sp) = unraveler::alt((TokenKind::Identifier, TokenKind::Label))(input)?;

    get_str(&sp)
        .parse::<RegEnum>()
        .map(|reg| (rest, reg))
        .map_err(|_| error(sp, ExpectedRegister6800))
}
