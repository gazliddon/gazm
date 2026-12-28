//! Integer operands are evaluated at the PC of each individual visit.
use super::{Context, Error, Value};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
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
        let mut depth = 0;
        for term in terms {
            match term {
                Term::Push(Value::Expr(_)) => return Err(Error::InvalidExpression),
                Term::Push(_) => depth += 1usize,
                Term::Binary(_) if depth >= 2 => depth -= 1,
                Term::Negate if depth >= 1 => {}
                _ => return Err(Error::InvalidExpression),
            }
        }
        if depth != 1 {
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
        let mut stack = Vec::<i64>::new();
        for &term in terms {
            let n = match term {
                Term::Push(Value::Expr(_)) => return Err(Error::InvalidExpression),
                Term::Push(v) => ctx.resolve(v)?,
                Term::Negate => stack.pop().ok_or(Error::InvalidExpression)?.wrapping_neg(),
                Term::Binary(op) => {
                    let rhs = stack.pop().ok_or(Error::InvalidExpression)?;
                    let lhs = stack.pop().ok_or(Error::InvalidExpression)?;
                    op.apply(lhs, rhs).map_err(Error::Arithmetic)?
                }
            };
            stack.push(n);
        }
        stack.pop().ok_or(Error::InvalidExpression)
    }
}
