//! Integer operands are evaluated at the PC of each individual visit.
use super::{Context, Error, Value};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BinaryOp {
    Mul,
    Div,
    Add,
    Sub,
    ShiftL,
    ShiftR,
    BitAnd,
    BitXor,
    BitOr,
    Equal,
    NotEqual,
    LessThan,
    LessThanEqual,
    GreaterThan,
    GreaterThanEqual,
    LogicalAnd,
    LogicalOr,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ArithmeticError {
    DivisionByZero,
    DivisionOverflow,
}

impl BinaryOp {
    /// Match release assembly arithmetic, including wrapping shifts and
    /// explicit errors for zero divisors and MIN / -1.
    #[inline]
    pub fn apply(self, l: i64, r: i64) -> Result<i64, ArithmeticError> {
        use BinaryOp::*;
        Ok(match self {
            Mul => l.wrapping_mul(r),
            Div if r == 0 => return Err(ArithmeticError::DivisionByZero),
            Div => l.checked_div(r).ok_or(ArithmeticError::DivisionOverflow)?,
            Add => l.wrapping_add(r),
            Sub => l.wrapping_sub(r),
            ShiftL => l.wrapping_shl(r as u32),
            ShiftR => l.wrapping_shr(r as u32),
            BitAnd => l & r,
            BitXor => l ^ r,
            BitOr => l | r,
            Equal => (l == r) as i64,
            NotEqual => (l != r) as i64,
            LessThan => (l < r) as i64,
            LessThanEqual => (l <= r) as i64,
            GreaterThan => (l > r) as i64,
            GreaterThanEqual => (l >= r) as i64,
            LogicalAnd => (l != 0 && r != 0) as i64,
            LogicalOr => (l != 0 || r != 0) as i64,
        })
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct ExprId {
    start: u32,
    end: u32,
}

#[derive(Debug, Copy, Clone)]
pub enum Term {
    Float(f64),
    Call(crate::Builtin),
    /// Arguments already on the operand stack become read-only locals.
    Enter(usize),
    Parameter(usize),
    Return,
    Push(Value),
    Negate,
    Binary(BinaryOp),
}

#[derive(Default)]
pub(super) struct Expressions(Vec<Term>);
impl Expressions {
    pub fn store(&mut self, terms: &[Term]) -> Result<Value, Error> {
        // Disallow expression references in a postfix stream. Flattening
        // keeps evaluation iterative and prevents cycles between programs.
        let mut depth = 0usize;
        let mut frames = Vec::new();
        for term in terms {
            match term {
                Term::Push(Value::Expr(_)) => return Err(Error::InvalidExpression),
                Term::Enter(n) if depth >= *n => {
                    frames.push((depth - *n, *n));
                    depth = 0;
                }
                Term::Parameter(i) if frames.last().is_some_and(|(_, n)| i < n) => depth += 1,
                Term::Return if depth == 1 => {
                    depth = frames.pop().ok_or(Error::InvalidExpression)?.0 + 1;
                }
                Term::Push(_) | Term::Float(_) => depth += 1usize,
                Term::Call(f) if depth >= f.arity() => depth = depth - f.arity() + 1,
                Term::Binary(_) if depth >= 2 => depth -= 1,
                Term::Negate if depth >= 1 => {}
                _ => return Err(Error::InvalidExpression),
            }
        }
        if depth != 1 || !frames.is_empty() {
            return Err(Error::InvalidExpression);
        }
        if let [Term::Push(value)] = terms {
            return Ok(*value);
        }
        let start = u32::try_from(self.0.len()).map_err(|_| Error::Overflow)?;
        let len = u32::try_from(terms.len()).map_err(|_| Error::Overflow)?;
        let end = start.checked_add(len).ok_or(Error::Overflow)?;
        self.0.extend_from_slice(terms);
        Ok(Value::Expr(ExprId { start, end }))
    }

    pub fn eval(&self, id: ExprId, ctx: &Context<'_>) -> Result<i64, Error> {
        let terms = self
            .0
            .get(id.start as usize..id.end as usize)
            .ok_or(Error::InvalidExpression)?;
        use crate::Number::{Float, Int};
        let mut stack = Vec::new();
        let mut frames = Vec::new();
        for &term in terms {
            let n = match term {
                Term::Push(Value::Expr(_)) => return Err(Error::InvalidExpression),
                Term::Push(v) => Int(ctx.resolve(v)?),
                Term::Float(f) => Float(f),
                Term::Enter(n) => {
                    frames.push(stack.len().checked_sub(n).ok_or(Error::InvalidExpression)?);
                    continue;
                }
                Term::Parameter(i) => {
                    let base = frames.last().ok_or(Error::InvalidExpression)?;
                    *stack.get(base + i).ok_or(Error::InvalidExpression)?
                }
                Term::Return => {
                    let value = stack.pop().ok_or(Error::InvalidExpression)?;
                    stack.truncate(frames.pop().ok_or(Error::InvalidExpression)?);
                    value
                }
                Term::Call(f) => {
                    let start = stack
                        .len()
                        .checked_sub(f.arity())
                        .ok_or(Error::InvalidExpression)?;
                    let result = f.apply(&stack[start..]).ok_or(Error::ExpectedInteger)?;
                    stack.truncate(start);
                    result
                }
                Term::Negate => match stack.pop().ok_or(Error::InvalidExpression)? {
                    Int(n) => Int(n.wrapping_neg()),
                    Float(n) => Float(-n),
                },
                Term::Binary(op) => {
                    let rhs = stack.pop().ok_or(Error::InvalidExpression)?;
                    let lhs = stack.pop().ok_or(Error::InvalidExpression)?;
                    match (lhs, rhs) {
                        (Int(a), Int(b)) => Int(op.apply(a, b).map_err(Error::Arithmetic)?),
                        _ => crate::apply_float(op, lhs.as_float(), rhs.as_float())
                            .ok_or(Error::FloatBitwiseOp)?,
                    }
                }
            };
            stack.push(n);
        }
        match stack.pop().ok_or(Error::InvalidExpression)? {
            Int(v) => Ok(v),
            Float(_) => Err(Error::FloatResult),
        }
    }
}
