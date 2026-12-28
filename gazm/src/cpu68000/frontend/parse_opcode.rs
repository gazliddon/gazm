#![deny(unused_imports)]
use crate::frontend::{
    ascii_lowercase, err_fatal, fatal, from_item_children_tspan, from_item_tspan, get_str,
    parse_expr, AstNodeKind, CpuAssemblyErrorKind, CpuSpecific, FrontEndError, NodeId, PResult,
    TSpan, TokenKind,
};

use crate::cpu68000::isa::table;
use crate::cpukind::CpuKind::Cpu68000 as Cpu;

use unraveler::{alt, match_item, match_span as ms, preceded, Collection, Parser};

use emu68000::isa::{Form, Size};

use crate::frontend::LabelDefinition;

use super::{Ea68000, Instr68000, MovemList, NodeKind68000, Operand68000};

use NodeKind68000::OpCode;

// ---------------------------------------------------------------------------
// mnemonic + size suffix

fn suffix_size(text: &str) -> Option<Size> {
    match text.as_bytes() {
        [b'.', b'b' | b'B' | b's' | b'S'] => Some(Size::B),
        [b'.', b'w' | b'W'] => Some(Size::W),
        [b'.', b'l' | b'L'] => Some(Size::L),
        _ => None,
    }
}

fn identifier(input: TSpan) -> Option<(TSpan, TSpan)> {
    let mut kind = input.first()?.kind;
    if !matches!(kind, TokenKind::Identifier | TokenKind::Label) {
        return None;
    }
    kind.parse(input).ok()
}

fn register(text: &str) -> Option<Ea68000> {
    if text.eq_ignore_ascii_case("sp") {
        return Some(Ea68000::An(7));
    }
    let make = match text.as_bytes().first()? {
        b'a' | b'A' => Ea68000::An,
        b'd' | b'D' => Ea68000::Dn,
        _ => return None,
    };
    let n = text[1..].parse::<u8>().ok()?;
    (n < 8).then(|| make(n))
}

fn parse_reg(input: TSpan) -> Option<(Ea68000, TSpan)> {
    let (rest, sp) = identifier(input)?;
    Some((register(get_str(&sp))?, rest))
}

fn parse_an(input: TSpan) -> Option<(u8, TSpan)> {
    match parse_reg(input)? {
        (Ea68000::An(n), rest) => Some((n, rest)),
        _ => None,
    }
}

fn numbered_reg(input: TSpan) -> Option<(u8, bool, TSpan)> {
    match parse_reg(input)? {
        (Ea68000::Dn(n), rest) => Some((n, false, rest)),
        (Ea68000::An(n), rest) => Some((n, true, rest)),
        _ => None,
    }
}

/// index register: `Dn`/`An` with optional `.w`/`.l` and `*2/*4/*8`
fn parse_index(input: TSpan) -> Option<((u8, bool, u8, bool), TSpan)> {
    let (n, is_a, rest) = numbered_reg(input)?;
    let (rest, long) = match rest.first().map(|t| t.kind) {
        Some(TokenKind::Identifier) => {
            let (rest, label) = identifier(rest)?;
            match suffix_size(get_str(&label)) {
                Some(Size::L) => (rest, true),
                Some(_) => (rest, false),
                None => return None,
            }
        }
        _ => (rest, false),
    };
    let (rest, scale) = if rest.first().is_some_and(|t| t.kind == TokenKind::Star) {
        let (rest, _) = TokenKind::Star.parse(rest).ok()?;
        let (rest, (_, tok)) =
            ms::<_, TSpan<'_>, _, FrontEndError>(match_item(|t: &crate::frontend::Token<'_>| {
                matches!(t.kind, TokenKind::Number(..))
            }))(rest)
            .ok()?;
        let n = match tok.kind {
            TokenKind::Number((n, _)) => n,
            _ => return None,
        };
        match n {
            1 => (rest, 0),
            2 => (rest, 1),
            4 => (rest, 2),
            8 => (rest, 3),
            _ => return None,
        }
    } else {
        (rest, 0)
    };
    Some(((n, is_a, scale, long), rest))
}

/// `(An)` / `(An)+` / `-(An)`
fn parse_paren_reg(input: TSpan) -> Option<(Ea68000, TSpan)> {
    if input.first().is_some_and(|t| t.kind == TokenKind::Minus) {
        let (rest, _) = TokenKind::Minus.parse(input).ok()?;
        let (rest, _) = TokenKind::OpenBracket.parse(rest).ok()?;
        let (n, rest) = parse_an(rest)?;
        let (rest, _) = TokenKind::CloseBracket.parse(rest).ok()?;
        return Some((Ea68000::AnPreDec(n), rest));
    }
    let (rest, _) = TokenKind::OpenBracket.parse(input).ok()?;
    let (n, rest) = parse_an(rest)?;
    let (rest, _) = TokenKind::CloseBracket.parse(rest).ok()?;
    if rest.first().is_some_and(|t| t.kind == TokenKind::Plus) {
        let (rest, _) = TokenKind::Plus.parse(rest).ok()?;
        return Some((Ea68000::AnPostInc(n), rest));
    }
    Some((Ea68000::AnInd(n), rest))
}

/// The `.w`/`.l` suffix token after an expression (a dot-label identifier).
fn parse_size_suffix(input: TSpan) -> Option<(Size, TSpan)> {
    let (rest, label) = identifier(input)?;
    suffix_size(get_str(&label)).map(|s| (s, rest))
}

// ---------------------------------------------------------------------------
// expression-bearing forms

/// Parse the register part of a displacement address.
fn displacement(input: TSpan) -> Option<(Ea68000, TSpan)> {
    let (rest, _) = TokenKind::OpenBracket.parse(input).ok()?;

    // base register: An or PC
    let (is_pc, an, rest) = match parse_an(rest) {
        Some((an, rest)) => (false, an, rest),
        None => {
            let (rest, label) = identifier(rest)?;
            if get_str(&label).eq_ignore_ascii_case("pc") {
                (true, 0, rest)
            } else {
                return None;
            }
        }
    };

    let (rest, idx) = if rest.first().is_some_and(|t| t.kind == TokenKind::Comma) {
        let (rest, _) = TokenKind::Comma.parse(rest).ok()?;
        let (idx, rest) = parse_index(rest)?;
        (rest, Some(idx))
    } else {
        (rest, None)
    };
    let (rest, _) = TokenKind::CloseBracket.parse(rest).ok()?;

    let ea = match (is_pc, idx) {
        (true, Some((idx, is_a, scale, long))) => Ea68000::PcDispIdx {
            idx,
            is_a,
            scale,
            long,
        },
        (true, None) => Ea68000::PcDisp16,
        (false, Some((idx, is_a, scale, long))) => Ea68000::DispIdx {
            an,
            idx,
            is_a,
            scale,
            long,
        },
        (false, None) => Ea68000::Disp16(an),
    };
    Some((ea, rest))
}

/// `(expr).w` / `(expr).l`
fn parse_paren_abs(input: TSpan) -> Option<(Ea68000, TSpan, NodeId)> {
    let (rest, _) = TokenKind::OpenBracket.parse(input).ok()?;
    let (rest, (_, expr)) = ms(parse_expr)(rest).ok()?;
    let (rest, _) = TokenKind::CloseBracket.parse(rest).ok()?;
    let (size, rest) = parse_size_suffix(rest)?;
    let ea = match size {
        Size::W => Ea68000::AbsW,
        _ => Ea68000::AbsL,
    };
    Some((ea, rest, expr))
}

/// `#expr`
fn parse_imm(input: TSpan) -> Option<(Ea68000, TSpan, NodeId)> {
    let (rest, (_, expr)) = ms(preceded(TokenKind::Hash, parse_expr))(input).ok()?;
    Some((Ea68000::Imm, rest, expr))
}

// ---------------------------------------------------------------------------
// movem register lists: `D0-D7/A0-A6`, `D0/D2`, `A0`

fn parse_reglist(input: TSpan) -> Option<(MovemList, TSpan)> {
    let mut list: MovemList = Vec::new();
    let mut cur = input;
    loop {
        let (n, is_a, rest) = numbered_reg(cur)?;
        let (last, rest) = if rest.first().is_some_and(|t| t.kind == TokenKind::Minus) {
            let (rest, _) = TokenKind::Minus.parse(rest).ok()?;
            let (n2, _, rest) = numbered_reg(rest)?;
            (n2, rest)
        } else {
            (n, rest)
        };
        list.push((if is_a { 1 } else { 0 }, n, last));
        match rest.first().map(|t| t.kind) {
            Some(TokenKind::Slash) => {
                let (rest, _) = TokenKind::Slash.parse(rest).ok()?;
                cur = rest;
            }
            _ => return Some((list, rest)),
        }
    }
}

// ---------------------------------------------------------------------------
// one operand

fn parse_operand(input: TSpan) -> Option<(Operand68000, TSpan, Option<NodeId>)> {
    use TokenKind::*;
    let first = input.first()?.kind;
    if first == Hash {
        let (ea, rest, expr) = parse_imm(input)?;
        return Some((Operand68000::Ea(ea), rest, Some(expr)));
    }
    if matches!(first, OpenBracket | Minus) {
        if let Some((ea, rest)) = parse_paren_reg(input) {
            return Some((Operand68000::Ea(ea), rest, None));
        }
        if let Some((ea, rest, expr)) = parse_paren_abs(input) {
            return Some((Operand68000::Ea(ea), rest, Some(expr)));
        }
    }

    // A standalone register needs no expression node. Leave suffixed
    // and displacement forms to the address parsers below.
    let mut reg = None;
    if let Some((rest, label)) = identifier(input) {
        let text = get_str(&label);
        // Recognise symbol(An) before the expression parser treats it as a call.
        if first == Identifier && rest.first().is_some_and(|t| t.kind == OpenBracket) {
            if let Some((ea, rest)) = displacement(rest) {
                return Some((Operand68000::Ea(ea), rest, Some(symbol_node(text, label))));
            }
        }
        let ea = match first {
            Identifier if text.eq_ignore_ascii_case("sr") => Some(Ea68000::Sr),
            Identifier if text.eq_ignore_ascii_case("ccr") => Some(Ea68000::Ccr),
            _ => register(text),
        };
        if let Some(ea) = ea {
            if rest.is_empty() || rest.first()?.kind == Comma {
                return Some((Operand68000::Ea(ea), rest, None));
            }
            reg = Some((ea, rest));
        }
    }
    let parsed = parse_expr(input).ok();
    if let Some((rest, expr)) = parsed {
        if !matches!(first, Identifier | Label)
            && rest.first().is_some_and(|t| t.kind == OpenBracket)
        {
            if let Some((ea, rest)) = displacement(rest) {
                return Some((Operand68000::Ea(ea), rest, Some(expr)));
            }
        }
        if let Some((size, rest)) = parse_size_suffix(rest) {
            let ea = if size == Size::W {
                Ea68000::AbsW
            } else {
                Ea68000::AbsL
            };
            return Some((Operand68000::Ea(ea), rest, Some(expr)));
        }
    }
    if let Some((ea, rest)) = reg {
        return Some((Operand68000::Ea(ea), rest, None));
    }
    let (rest, expr) = parsed?;
    Some((Operand68000::Ea(Ea68000::Abs), rest, Some(expr)))
}

// ---------------------------------------------------------------------------
// row resolution

/// The EA mode/reg encoding of a parsed EA.
pub fn ea_mode_reg(ea: &Ea68000) -> (u8, u8) {
    match *ea {
        Ea68000::Dn(n) => (0, n),
        Ea68000::An(n) => (1, n),
        Ea68000::AnInd(n) => (2, n),
        Ea68000::AnPostInc(n) => (3, n),
        Ea68000::AnPreDec(n) => (4, n),
        Ea68000::Disp16(n) => (5, n),
        Ea68000::DispIdx { an, .. } => (6, an),
        Ea68000::AbsW | Ea68000::Abs => (7, 0),
        Ea68000::AbsL => (7, 1),
        Ea68000::PcDisp16 => (7, 2),
        Ea68000::PcDispIdx { .. } => (7, 3),
        Ea68000::Imm => (7, 4),
        // sr/ccr are never encoded as EAs; (7,7) is not a valid EA and
        // matches no ea_mask bit.
        Ea68000::Sr | Ea68000::Ccr => (7, 7),
    }
}

fn as_ea(op: &Option<Operand68000>) -> Option<&Ea68000> {
    match op {
        Some(Operand68000::Ea(ea)) => Some(ea),
        _ => None,
    }
}

fn is_dn(ea: &Ea68000) -> bool {
    matches!(ea, Ea68000::Dn(_))
}
fn is_an(ea: &Ea68000) -> bool {
    matches!(ea, Ea68000::An(_))
}
fn is_predec(ea: &Ea68000) -> bool {
    matches!(ea, Ea68000::AnPreDec(_))
}
fn is_postinc(ea: &Ea68000) -> bool {
    matches!(ea, Ea68000::AnPostInc(_))
}
fn is_imm(ea: &Ea68000) -> bool {
    matches!(ea, Ea68000::Imm)
}
fn is_sr(ea: &Ea68000) -> bool {
    matches!(ea, Ea68000::Sr)
}
fn is_ccr(ea: &Ea68000) -> bool {
    matches!(ea, Ea68000::Ccr)
}
fn is_disp16(ea: &Ea68000) -> bool {
    matches!(ea, Ea68000::Disp16(_))
}
fn is_reg(ea: &Ea68000) -> bool {
    is_dn(ea) || is_an(ea)
}

/// Is this row's register operand the special SR/CCR register? The rows
/// are `move SR,<ea>` (src = M_AM_SR) and `move <ea>,SR` (dst = M_AM_SR);
/// the generic reg_ea/ea_reg forms must not accept a Dn here.
fn special_reg(ea: &Ea68000, slot: &str) -> bool {
    match slot {
        "M_AM_SR" => is_sr(ea),
        "M_AM_CCR" => is_ccr(ea),
        _ => false,
    }
}

/// Does this form match the parsed operand shapes? The ea_mask of the
/// entry's EA operand is checked too.
fn form_matches(
    form: Form,
    insn: &emu68000::isa::Insn,
    op1: &Option<Operand68000>,
    op2: &Option<Operand68000>,
) -> bool {
    use Form::*;
    let e1 = as_ea(op1);
    let e2 = as_ea(op2);

    let ea_ok = |ea: &Ea68000, mask: u16| {
        if mask == 0 {
            return true;
        }
        let (mode, reg) = ea_mode_reg(ea);
        emu68000::isa::mode_bit(mode, reg) & mask != 0
    };

    match form {
        RegEa => {
            // move SR,<ea> / move CCR,<ea> use the same reg_ea form
            if insn.src == "M_AM_SR" || insn.src == "M_AM_CCR" {
                matches!(e1, Some(e) if special_reg(e, insn.src))
                    && matches!(e2, Some(e) if ea_ok(e, insn.ea_mask))
            } else {
                matches!(e1, Some(e) if is_dn(e)) && matches!(e2, Some(e) if ea_ok(e, insn.ea_mask))
            }
        }
        EaReg => {
            // move <ea>,SR / move <ea>,CCR
            if insn.dst == "M_AM_SR" || insn.dst == "M_AM_CCR" {
                matches!(e2, Some(e) if special_reg(e, insn.dst))
                    && matches!(e1, Some(e) if ea_ok(e, insn.ea_mask))
            } else {
                matches!(e2, Some(e) if is_dn(e)) && matches!(e1, Some(e) if ea_ok(e, insn.ea_mask))
            }
        }
        EaAddr => {
            matches!(e2, Some(e) if is_an(e)) && matches!(e1, Some(e) if ea_ok(e, insn.ea_mask))
        }
        RegReg => matches!(e1, Some(e) if is_reg(e)) && matches!(e2, Some(e) if is_reg(e)),
        Exg => matches!(e1, Some(e) if is_reg(e)) && matches!(e2, Some(e) if is_reg(e)),
        PredecPredec => {
            matches!(e1, Some(e) if is_predec(e)) && matches!(e2, Some(e) if is_predec(e))
        }
        PostincPostinc => {
            matches!(e1, Some(e) if is_postinc(e)) && matches!(e2, Some(e) if is_postinc(e))
        }
        ImmEa | BitImmEa => {
            matches!(e1, Some(e) if is_imm(e)) && matches!(e2, Some(e) if ea_ok(e, insn.ea_mask))
        }
        ImmOnly => matches!(e1, Some(e) if is_imm(e)) && op2.is_none(),
        Move => {
            matches!(e1, Some(e) if ea_ok(e, insn.ea_mask))
                && matches!(e2, Some(e) if ea_ok(e, insn.ea_mask))
        }
        Moveq => matches!(e1, Some(e) if is_imm(e)) && matches!(e2, Some(e) if is_dn(e)),
        Addq => {
            matches!(e1, Some(e) if is_imm(e)) && matches!(e2, Some(e) if ea_ok(e, insn.ea_mask))
        }
        ShiftImm => matches!(e1, Some(e) if is_imm(e)) && matches!(e2, Some(e) if is_dn(e)),
        ShiftReg => matches!(e1, Some(e) if is_dn(e)) && matches!(e2, Some(e) if is_dn(e)),
        ShiftEa => matches!(e1, Some(e) if ea_ok(e, insn.ea_mask)) && op2.is_none(),
        Bcc8 | Bcc16 => matches!(e1, Some(_)) && op2.is_none(),
        Dbcc => matches!(e1, Some(e) if is_dn(e)) && matches!(e2, Some(_)),
        Scc => matches!(e1, Some(e) if ea_ok(e, insn.ea_mask)) && op2.is_none(),
        MovemRe => {
            matches!(op1, Some(Operand68000::Movem(_)))
                && matches!(e2, Some(e) if !is_predec(e) && ea_ok(e, insn.ea_mask))
        }
        MovemPd => {
            matches!(op1, Some(Operand68000::Movem(_))) && matches!(e2, Some(e) if is_predec(e))
        }
        MovemEr => {
            matches!(e1, Some(e) if ea_ok(e, insn.ea_mask))
                && matches!(op2, Some(Operand68000::Movem(_)))
        }
        Link => matches!(e1, Some(e) if is_an(e)) && matches!(e2, Some(e) if is_imm(e)),
        Movep => {
            (matches!(e1, Some(e) if is_disp16(e)) && matches!(e2, Some(e) if is_dn(e)))
                || (matches!(e1, Some(e) if is_dn(e)) && matches!(e2, Some(e) if is_disp16(e)))
        }
        Trap => matches!(e1, Some(e) if is_imm(e)) && op2.is_none(),
        Ea => matches!(e1, Some(e) if ea_ok(e, insn.ea_mask)) && op2.is_none(),
        Dreg => matches!(e1, Some(e) if is_dn(e)) && op2.is_none(),
        Areg => matches!(e1, Some(e) if is_an(e)) && op2.is_none(),
        Imm16 => matches!(e1, Some(e) if is_imm(e)) && op2.is_none(),
        None => op1.is_none() && op2.is_none(),
    }
}

// ---------------------------------------------------------------------------
// entry

/// Parse operands once, including at most one expression per operand.
fn parse_opcode_operands<'a>(
    input: TSpan<'a>,
    sp: TSpan<'a>,
    is_movem: bool,
) -> PResult<'a, (Instr68000, smallvec::SmallVec<[NodeId; 2]>)> {
    let mismatch = || fatal(sp, CpuAssemblyErrorKind::OperandsDontMatch);
    let list =
        |input| parse_reglist(input).map(|(regs, rest)| (Operand68000::Movem(regs), rest, None));
    let (first, rest, expr1) = if is_movem {
        list(input).or_else(|| parse_operand(input))
    } else {
        parse_operand(input)
    }
    .ok_or_else(mismatch)?;

    let (rest, op2, expr2) = if rest.first().is_some_and(|t| t.kind == TokenKind::Comma) {
        let (rest, _) = TokenKind::Comma.parse(rest)?;
        let (second, rest, expr) = if is_movem && matches!(first, Operand68000::Ea(_)) {
            list(rest)
        } else {
            parse_operand(rest)
        }
        .ok_or_else(mismatch)?;
        (rest, Some(second), expr)
    } else {
        (rest, None, None)
    };

    let ins = Instr68000 {
        op1: Some(first),
        op2,
        short: false,
    };
    let mut children = smallvec::SmallVec::new();
    if let Some(e) = expr1 {
        children.push(e);
    }
    if let Some(e) = expr2 {
        children.push(e);
    }

    Ok((rest, (ins, children)))
}

pub fn parse_opcode(input: TSpan) -> PResult<NodeId> {
    // mnemonic (an identifier or classified opcode) plus an optional
    // trailing `.b`/`.w`/`.l` suffix token.
    use TokenKind::{CpuOpcode, Identifier, Label};
    let (rest, (sp, matched)) = ms(alt((CpuOpcode(Cpu), Identifier, Label)))(input)?;
    let text = ascii_lowercase(get_str(&matched));
    let (mn, embedded) = text
        .rfind('.')
        .and_then(|i| suffix_size(&text[i..]).map(|size| (&text[..i], Some(size))))
        .unwrap_or((&text, None));
    let (suffix, rest) = match parse_size_suffix(rest) {
        Some((size, rest)) => (Some(size), rest),
        None => (embedded, rest),
    };

    // dc.b / dc.w / dc.l data directives and ds.b / ds.w / ds.l space
    // reservations (MadMac spellings).
    if mn == "dc" || mn == "ds" {
        let size = suffix.ok_or_else(|| fatal(sp, CpuAssemblyErrorKind::MissingOperand))?;
        let item = match (mn, size) {
            ("dc", Size::B) => AstNodeKind::EmitBytes(0),
            ("dc", Size::W) => AstNodeKind::EmitWords(0),
            ("dc", Size::L) => AstNodeKind::EmitLongs(0),
            ("ds", Size::B) => AstNodeKind::ReserveBytes,
            ("ds", Size::W) => AstNodeKind::ReserveWords,
            ("ds", Size::L) => AstNodeKind::ReserveLongs,
            _ => return err_fatal(sp, CpuAssemblyErrorKind::MissingOperand),
        };
        let (rest, (esp, exprs)) = if mn == "dc" {
            ms(crate::frontend::GazmParser::parse_expr_list)(rest)?
        } else {
            let (rest, (esp, e)) = ms(crate::frontend::parse_expr)(rest)?;
            (rest, (esp, smallvec::smallvec![e]))
        };
        let node = match item {
            AstNodeKind::EmitBytes(_) => {
                let len = exprs.len();
                from_item_children_tspan(AstNodeKind::EmitBytes(len), &exprs, esp)
            }
            AstNodeKind::EmitWords(_) => {
                let len = exprs.len();
                from_item_children_tspan(AstNodeKind::EmitWords(len), &exprs, esp)
            }
            AstNodeKind::EmitLongs(_) => {
                let len = exprs.len();
                from_item_children_tspan(AstNodeKind::EmitLongs(len), &exprs, esp)
            }
            _ => from_item_children_tspan(item, &exprs, esp),
        };
        return Ok((rest, node));
    }

    let rows = table()
        .lookup(mn, suffix)
        .ok_or_else(|| fatal(sp, CpuAssemblyErrorKind::UnknownOpcode("68000")))?;

    // Inherent forms (nop, rts).
    if rest.is_empty() {
        let row = rows
            .iter()
            .copied()
            .find(|&i| table().row(i).form == Form::None);
        if let Some(row) = row {
            if table().row(row).mnemonic == "dc.w" {
                return err_fatal(sp, CpuAssemblyErrorKind::OperandsDontMatch);
            }
            let item = OpCode(
                row,
                Instr68000 {
                    op1: None,
                    op2: None,
                    short: false,
                },
            );
            return Ok((rest, from_item_tspan(item, sp)));
        }
        return err_fatal(sp, CpuAssemblyErrorKind::OperandsDontMatch);
    }

    let is_movem = rows.iter().any(|&i| {
        matches!(
            table().row(i).form,
            Form::MovemRe | Form::MovemEr | Form::MovemPd
        )
    });
    let (rest, (mut ins, children)) = parse_opcode_operands(rest, sp, is_movem)?;
    // MadMac aliases share the base instruction's operand syntax. Only
    // retry row selection so expressions enter the arena once.
    let select = |rows: &[usize]| {
        rows.iter().copied().find(|&i| {
            let row = table().row(i);
            form_matches(row.form, row, &ins.op1, &ins.op2)
        })
    };
    let row = select(rows)
        .or_else(|| table().alias_rows(mn, suffix).and_then(select))
        .or_else(|| table().an_alias_rows(mn, suffix).and_then(select))
        .ok_or_else(|| fatal(sp, CpuAssemblyErrorKind::OperandsDontMatch))?;
    ins.short = suffix == Some(Size::B) && table().row(row).form == Form::Bcc8;
    let item = OpCode(row, ins);
    let node = from_item_children_tspan(item, &children, sp);
    Ok((rest, node))
}

/// Build a symbol expression node for a bare identifier (used by the
/// sizer when widening a bare absolute).
pub fn symbol_node(text: &str, sp: TSpan) -> NodeId {
    from_item_tspan(
        AstNodeKind::Label(LabelDefinition::Text(sp.extra().intern(text))),
        sp,
    )
}

#[allow(unused_imports)]
use CpuSpecific::Cpu68000 as CpuSpec;
