//! The Jaguar RISC (GPU/DSP) frontend: instruction parsing.
//!
//! The JRISC instruction set is a fixed-width 16-bit word with two 5-bit
//! register fields, so operand *forms* are decided by the mnemonic's type
//! (see [`JriscType`]) and the encodable details (register numbers, quick
//! immediates, index-base choice) are resolved at assembly time from the
//! operand expressions — register names can be `r0..r31` literals or
//! `REGEQU`/`EQU` symbols evaluating to 0..31, exactly like rmac.

use crate::frontend::{
    err_fatal, fatal, from_item_child_tspan, from_item_children_tspan, from_item_tspan, get_str,
    parse_expr, AstNodeKind, CpuAssemblyErrorKind, NodeId, PResult, TSpan, TokenKind,
};

use crate::cpujrisc::isa::{cond, find, JriscOp, JriscType};
use crate::cpukind::CpuKind::CpuJagrisc as Cpu;

use unraveler::{alt, Collection, Parser};

/// A register operand position: a literal `rN` or an expression child
/// (REGEQU/EQU name) that must evaluate to 0..31.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum JriscReg {
    Lit(u8),
    Expr(usize),
}

/// A JRISC operand. Expression-bearing operands consume the instruction
/// node's children in order; the index records the child slot.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum JriscOperand {
    /// A literal `r0..r31` register — no expression child.
    RegLit(u8),
    /// A register given by an expression (REGEQU/EQU name that must
    /// evaluate to 0..31) — one child.
    RegExpr(usize),
    /// `PC` (move's source) — no child.
    Pc,
    /// `#expr` immediate — one child.
    Imm(usize),
    /// `(reg + rN)` — literal index register — no children.
    ParenIndex { base: JriscReg, index: u8 },
    /// `(reg + expr)` — base register plus constant offset expression.
    ParenSum { base: JriscReg, offset: usize },
    /// A condition code resolved at parse time — no child.
    Cond(u8),
    /// The `jr` target expression — one child.
    Target(usize),
}

/// A parsed JRISC instruction.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct JriscInsnAst {
    #[serde(with = "opcode_row")]
    pub op: &'static JriscOp,
    pub op1: Option<JriscOperand>,
    pub op2: Option<JriscOperand>,
}

// GPU and DSP mnemonics can share an opcode. Store the unique table row
// and recover the static reference from this executable's instruction set.
mod opcode_row {
    use crate::cpujrisc::isa::{JriscOp, OPS};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(op: &JriscOp, serializer: S) -> Result<S::Ok, S::Error> {
        let row = OPS
            .iter()
            .position(|candidate| candidate == op)
            .ok_or_else(|| serde::ser::Error::custom("unknown JRISC instruction"))?;
        serializer.serialize_u32(row as u32)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<&'static JriscOp, D::Error> {
        let row = u32::deserialize(deserializer)?;
        OPS.get(row as usize)
            .ok_or_else(|| serde::de::Error::custom("invalid JRISC instruction row"))
    }
    #[test]
    fn cache_preserves_distinct_rows_with_shared_opcodes() {
        use super::JriscInsnAst;
        for op in OPS {
            let instruction = JriscInsnAst {
                op,
                op1: None,
                op2: None,
            };
            let bytes = bincode::serialize(&instruction).unwrap();
            let decoded: JriscInsnAst = bincode::deserialize(&bytes).unwrap();
            assert!(std::ptr::eq(decoded.op, op));
        }
        let mut invalid = [0; 6];
        invalid[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(bincode::deserialize::<JriscInsnAst>(&invalid).is_err());
    }
}

/// The JRISC node kinds.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum NodeKindJrisc {
    OpCode(JriscInsnAst),
}

impl From<NodeKindJrisc> for crate::frontend::CpuSpecific {
    fn from(value: NodeKindJrisc) -> Self {
        crate::frontend::CpuSpecific::CpuJagrisc(value)
    }
}

impl From<NodeKindJrisc> for crate::frontend::AstNodeKind {
    fn from(value: NodeKindJrisc) -> Self {
        crate::frontend::AstNodeKind::TargetSpecific(crate::frontend::CpuSpecific::CpuJagrisc(
            value,
        ))
    }
}

/// Classify an identifier for the JRISC backend: the mnemonic vocabulary
/// becomes `CpuOpcode`, everything else is a label.
pub fn lex_identifier(text: &str) -> TokenKind {
    use TokenKind::*;
    let text = crate::frontend::ascii_lowercase(text);
    if find(text.as_ref()).is_some() {
        CpuOpcode(Cpu)
    } else {
        Label
    }
}

// A parenthesised base, its displacement and a second register can each
// contribute an expression child.
type Operands = smallvec::SmallVec<[NodeId; 3]>;

fn register(text: &str) -> Option<u8> {
    let digits = text.strip_prefix(['r', 'R'])?;
    digits.parse::<u8>().ok().filter(|&n| n < 32)
}

fn parse_reg_lit(input: TSpan) -> Option<(u8, TSpan)> {
    let token = input.first()?;
    if !matches!(token.kind, TokenKind::Identifier | TokenKind::Label) {
        return None;
    }
    let n = register(token.extra.get_text())?;
    Some((n, input.drop(1).ok()?))
}

/// A register operand: `rN` literal, or an expression (REGEQU/EQU symbol)
/// that must evaluate to a register number. Pushes the expression child
/// when needed.
fn reg_operand<'a>(input: TSpan<'a>, children: &mut Operands) -> Option<(JriscOperand, TSpan<'a>)> {
    if let Some((n, rest)) = parse_reg_lit(input) {
        return Some((JriscOperand::RegLit(n), rest));
    }
    let (rest, expr) = parse_expr(input).ok()?;
    children.push(expr);
    Some((JriscOperand::RegExpr(children.len() - 1), rest))
}

/// A `#expr` immediate operand (with the `#` already consumed).
fn imm_after_hash<'a>(
    children: &mut Operands,
    input: TSpan<'a>,
) -> Option<(JriscOperand, TSpan<'a>)> {
    let (rest, expr) = parse_expr(input).ok()?;
    children.push(expr);
    Some((JriscOperand::Imm(children.len() - 1), rest))
}

/// A parenthesised operand: `(reg)`, `(reg + offset)` or `(reg + rN)`.
/// The plain `(reg)` form is returned as [`JriscOperand::RegLit`] /
/// [`JriscOperand::RegExpr`] (the enclosing mnemonic type tells the
/// assembler it was parenthesised).
fn paren_operand<'a>(
    input: TSpan<'a>,
    children: &mut Operands,
) -> Option<(JriscOperand, TSpan<'a>)> {
    let (rest, _) = TokenKind::OpenBracket.parse(input).ok()?;

    // The base must be a register name (rN literal or a single REGEQU/
    // EQU symbol); the offset after '+' is a full expression.
    let (after_base, sp) = alt((TokenKind::Identifier, TokenKind::Label))(rest).ok()?;
    let text = get_str(&sp);
    let base = if let Some(n) = register(text) {
        JriscReg::Lit(n)
    } else {
        children.push(symbol_node(text, sp));
        JriscReg::Expr(children.len() - 1)
    };

    let (operand, after_plus) = if after_base
        .first()
        .is_some_and(|t| t.kind == TokenKind::Plus)
    {
        let (rest, _) = TokenKind::Plus.parse(after_base).ok()?;
        if let Some((n, rest)) = parse_reg_lit(rest) {
            (JriscOperand::ParenIndex { base, index: n }, rest)
        } else {
            let (rest, expr) = parse_expr(rest).ok()?;
            children.push(expr);
            (
                JriscOperand::ParenSum {
                    base,
                    offset: children.len() - 1,
                },
                rest,
            )
        }
    } else {
        (
            match base {
                JriscReg::Lit(n) => JriscOperand::RegLit(n),
                JriscReg::Expr(i) => JriscOperand::RegExpr(i),
            },
            after_base,
        )
    };

    let (rest, _) = TokenKind::CloseBracket.parse(after_plus).ok()?;
    Some((operand, rest))
}

/// Parse one JRISC instruction. Returns the node and the rest of the input.
pub fn parse_opcode(input: TSpan) -> PResult<NodeId> {
    use TokenKind::{Comma, CpuOpcode, Identifier};

    let (rest, msp) = alt((Identifier, CpuOpcode(Cpu)))(input)?;
    let name = crate::frontend::ascii_lowercase(get_str(&msp));
    let op = find(&name).ok_or_else(|| fatal(msp, CpuAssemblyErrorKind::UnknownOpcode("JRISC")))?;

    let mut children = Operands::new();
    let mut rest = rest;
    let mut op1: Option<JriscOperand> = None;
    let mut op2: Option<JriscOperand> = None;

    let missing = || fatal(msp, CpuAssemblyErrorKind::MissingOperand);

    match op.typ {
        JriscType::None => {}

        JriscType::One => {
            let (opd, r) = reg_operand(rest, &mut children).ok_or_else(missing)?;
            op2 = Some(opd);
            rest = r;
        }

        JriscType::Two => {
            let (opd, r) = reg_operand(rest, &mut children).ok_or_else(missing)?;
            op1 = Some(opd);
            rest = r;
            let (r, _) = Comma.parse(rest)?;
            rest = r;
            let (opd, r) = reg_operand(rest, &mut children).ok_or_else(missing)?;
            op2 = Some(opd);
            rest = r;
        }

        JriscType::Num15 | JriscType::Num31 | JriscType::Num32 | JriscType::Movei => {
            let (r, _) = TokenKind::Hash.parse(rest).map_err(|_| missing())?;
            rest = r;
            let (opd, r) = imm_after_hash(&mut children, rest).ok_or_else(missing)?;
            op1 = Some(opd);
            rest = r;
            let (r, _) = Comma.parse(rest)?;
            rest = r;
            let (opd, r) = reg_operand(rest, &mut children).ok_or_else(missing)?;
            op2 = Some(opd);
            rest = r;
        }

        JriscType::Move => {
            // `PC` or a register as the source.
            if rest.first().is_some_and(|t| {
                t.kind == Identifier && t.extra.get_text().eq_ignore_ascii_case("pc")
            }) {
                op1 = Some(JriscOperand::Pc);
                rest = Identifier.parse(rest)?.0;
            } else {
                let (opd, r) = reg_operand(rest, &mut children).ok_or_else(missing)?;
                op1 = Some(opd);
                rest = r;
            }
            let (r, _) = Comma.parse(rest)?;
            rest = r;
            let (opd, r) = reg_operand(rest, &mut children).ok_or_else(missing)?;
            op2 = Some(opd);
            rest = r;
        }

        JriscType::Load | JriscType::Loadn => {
            let (opd, r) = paren_operand(rest, &mut children).ok_or_else(missing)?;
            op1 = Some(opd);
            rest = r;
            let (r, _) = Comma.parse(rest)?;
            rest = r;
            let (opd, r) = reg_operand(rest, &mut children).ok_or_else(missing)?;
            op2 = Some(opd);
            rest = r;
        }

        JriscType::Store | JriscType::Storen => {
            let (opd, r) = reg_operand(rest, &mut children).ok_or_else(missing)?;
            op1 = Some(opd);
            rest = r;
            let (r, _) = Comma.parse(rest)?;
            rest = r;
            let (opd, r) = paren_operand(rest, &mut children).ok_or_else(missing)?;
            op2 = Some(opd);
            rest = r;
        }

        JriscType::Jr | JriscType::Jump => {
            // Optional condition code as the first operand. A leading '('
            // means "jump always" (cc = 0).
            if let Some(code) = rest
                .first()
                .filter(|t| t.kind == Identifier)
                .and_then(|t| cond(t.extra.get_text()))
            {
                op1 = Some(JriscOperand::Cond(code));
                rest = Identifier.parse(rest)?.0;
                rest = Comma.parse(rest)?.0;
            }
            if op.typ == JriscType::Jr {
                let (r, expr) = parse_expr(rest)?;
                children.push(expr);
                op2 = Some(JriscOperand::Target(children.len() - 1));
                rest = r;
            } else {
                let (opd, r) = paren_operand(rest, &mut children).ok_or_else(missing)?;
                op2 = Some(opd);
                rest = r;
            }
        }
    }

    let ins = JriscInsnAst { op, op1, op2 };
    let node = from_item_children_tspan(NodeKindJrisc::OpCode(ins), &children, msp);
    Ok((rest, node))
}

/// `name REGEQU rN` — equate a name to a JRISC register (rmac). Parsed
/// like `equ` but the value is the register number, so the register field
/// evaluation in the assembler can resolve the name.
pub fn parse_reg_equate(input: TSpan) -> PResult<NodeId> {
    use crate::frontend::{keyword, GazmParser, ParsedFrom};
    use unraveler::opt;

    let (rest, label_node) = GazmParser::parse_label(input)?;
    let def = match input.extra().arena.inspect(label_node, Clone::clone) {
        AstNodeKind::Label(d) => d,
        _ => return err_fatal(input, CpuAssemblyErrorKind::MissingOperand),
    };

    let (rest, _) = opt(TokenKind::Colon).parse(rest)?;
    let (rest, _) = keyword("regequ")(rest)?;
    let (rest, tsp) = alt((TokenKind::Identifier, TokenKind::Label))(rest)?;
    let n = register(get_str(&tsp)).ok_or_else(|| {
        crate::frontend::FrontEndError::error(tsp, crate::frontend::FrontEndErrorKind::Unexpected)
    })?;

    let value = from_item_tspan(AstNodeKind::Num(n as i64, ParsedFrom::Decimal), tsp);
    let node = from_item_child_tspan(AstNodeKind::Assignment(def), value, input);
    Ok((rest, node))
}

/// Build a symbol expression node for a bare identifier (used by the
/// assembler when resolving an absolute).
pub fn symbol_node(text: &str, sp: TSpan) -> NodeId {
    from_item_tspan(
        AstNodeKind::Label(crate::frontend::LabelDefinition::Text(
            sp.extra().intern(text),
        )),
        sp,
    )
}

#[test]
fn register_names_and_symbol_fallback() {
    assert_eq!(register("R31"), Some(31));
    assert_eq!(register("r00"), Some(0));
    for name in ["r", "r32", "r256", "result", "r1_tmp"] {
        assert_eq!(register(name), None);
    }
}
