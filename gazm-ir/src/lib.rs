//! Fixed-width assembly IR. A producer supplies source handles and typed
//! instructions. Layout and emission have no dependency on the producer.
use std::sync::Arc;
mod expr;
pub use expr::{ArithmeticError, BinaryOp, ExprId, Term};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Constant(i64),
    Address(Label),
    Pc,
    Expr(ExprId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Byte,
    SignedByte,
    Relative8,
    WordLe,
    WordBe,
}

impl Format {
    pub fn width(self) -> usize {
        match self {
            Self::WordLe | Self::WordBe => 2,
            _ => 1,
        }
    }

    /// Relative offsets use the address following the entire instruction.
    pub fn encode(self, value: i64, next_pc: usize, out: &mut Vec<u8>) -> Result<(), Error> {
        match self {
            Self::Byte if (-128..=255).contains(&value) => out.push(value as u8),
            Self::SignedByte => {
                out.push(i8::try_from(value).map_err(|_| Error::Range(self, value))? as u8)
            }
            Self::Relative8 => {
                let delta = value
                    .checked_sub(i64::try_from(next_pc).map_err(|_| Error::Overflow)?)
                    .ok_or(Error::Overflow)?;
                out.push(i8::try_from(delta).map_err(|_| Error::Range(self, delta))? as u8);
            }
            Self::WordLe | Self::WordBe if (-32768..=65535).contains(&value) => {
                let word = value as u16;
                out.extend(if self == Self::WordLe {
                    word.to_le_bytes()
                } else {
                    word.to_be_bytes()
                });
            }
            _ => return Err(Error::Range(self, value)),
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Undefined(Label),
    Duplicate(Label),
    Range(Format, i64),
    Overflow,
    Budget,
    Depth,
    InvalidInstruction,
    InvalidExpression,
    Arithmetic(ArithmeticError),
    SizeMismatch,
}

/// A backend may retain the opcode and register operands for later analysis.
pub trait Instruction {
    fn size(&self) -> usize;
    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error>;
}

pub struct Context<'a> {
    pub pc: usize,
    pub next_pc: usize,
    expressions: &'a expr::Expressions,
    labels: &'a [Option<usize>],
}
impl Context<'_> {
    pub fn resolve(&self, value: Value) -> Result<i64, Error> {
        let n = match value {
            Value::Constant(n) => return Ok(n),
            Value::Pc => self.pc,
            Value::Expr(id) => return self.expressions.eval(id, self),
            Value::Address(id) => self
                .labels
                .get(id.0 as usize)
                .copied()
                .flatten()
                .ok_or(Error::Undefined(id))?,
        };
        i64::try_from(n).map_err(|_| Error::Overflow)
    }
}

pub struct Statement<S, I> {
    pub source: S,
    pub op: Op<S, I>,
}
pub enum Op<S, I> {
    Origin(usize),
    Label(Label),
    Instruction(I),
    Bytes(Arc<[u8]>),
    Data(Format, Box<[Value]>),
    Reserve(usize),
    Repeat {
        count: usize,
        body: Box<[Statement<S, I>]>,
    },
}

pub struct Program<S, I> {
    expressions: expr::Expressions,
    labels: u32,
    pub body: Vec<Statement<S, I>>,
}

impl<S, I> Default for Program<S, I> {
    fn default() -> Self {
        Self {
            expressions: Default::default(),
            labels: 0,
            body: Vec::new(),
        }
    }
}
impl<S, I> Program<S, I> {
    /// Validate one postfix expression and keep a single copy across visits.
    pub fn expression(&mut self, terms: &[Term]) -> Result<Value, Error> {
        self.expressions.store(terms)
    }
    /// Allocate before binding so forward references need no string lookup.
    pub fn label(&mut self) -> Result<Label, Error> {
        let id = Label(self.labels);
        self.labels = self.labels.checked_add(1).ok_or(Error::Overflow)?;
        Ok(id)
    }
    pub fn push(&mut self, source: S, op: Op<S, I>) {
        self.body.push(Statement { source, op });
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Failure<S> {
    pub source: S,
    pub error: Error,
}

/// A visit borrows its statement. Repeats never duplicate instruction payloads.
struct Visit<'a, S, I> {
    stmt: &'a Statement<S, I>,
    pc: usize,
    end: usize,
}
pub struct Layout<'a, S, I> {
    expressions: &'a expr::Expressions,
    labels: Vec<Option<usize>>,
    visits: Vec<Visit<'a, S, I>>,
    end: usize,
}

impl<S: Copy, I: Instruction> Program<S, I> {
    /// The caller sets a work limit, including non-emitting statements.
    pub fn layout(&self, mut budget: usize) -> Result<Layout<'_, S, I>, Failure<S>> {
        let mut layout = Layout {
            expressions: &self.expressions,
            labels: vec![None; self.labels as usize],
            visits: Vec::new(),
            end: 0,
        };
        layout.walk(&self.body, &mut budget, 0)?;
        Ok(layout)
    }
}

impl<'a, S: Copy, I: Instruction> Layout<'a, S, I> {
    fn walk(
        &mut self,
        body: &'a [Statement<S, I>],
        budget: &mut usize,
        depth: usize,
    ) -> Result<(), Failure<S>> {
        for stmt in body {
            let fail = |error| Failure {
                source: stmt.source,
                error,
            };
            *budget = budget.checked_sub(1).ok_or_else(|| fail(Error::Budget))?;
            let pc = self.end;
            let size = match &stmt.op {
                Op::Origin(addr) => {
                    self.end = *addr;
                    continue;
                }
                Op::Label(id) => {
                    let slot = self
                        .labels
                        .get_mut(id.0 as usize)
                        .ok_or_else(|| fail(Error::Undefined(*id)))?;
                    if slot.replace(pc).is_some() {
                        return Err(fail(Error::Duplicate(*id)));
                    }
                    continue;
                }
                Op::Repeat { count, body } => {
                    if *count == 0 || body.is_empty() {
                        continue;
                    }
                    if depth >= 64 {
                        return Err(fail(Error::Depth));
                    }
                    // Reject huge counts before reserving or walking any visits.
                    if *count > *budget / body.len() {
                        return Err(fail(Error::Budget));
                    }
                    for _ in 0..*count {
                        self.walk(body, budget, depth + 1)?;
                    }
                    continue;
                }
                Op::Instruction(ins) => ins.size(),
                Op::Bytes(data) => data.len(),
                Op::Data(fmt, values) => fmt
                    .width()
                    .checked_mul(values.len())
                    .ok_or_else(|| fail(Error::Overflow))?,
                Op::Reserve(n) => {
                    self.end = pc.checked_add(*n).ok_or_else(|| fail(Error::Overflow))?;
                    continue;
                }
            };
            self.end = pc.checked_add(size).ok_or_else(|| fail(Error::Overflow))?;
            self.visits.push(Visit {
                stmt,
                pc,
                end: self.end,
            });
        }
        Ok(())
    }

    pub fn end_pc(&self) -> usize {
        self.end
    }
    pub fn visits(&self) -> usize {
        self.visits.len()
    }

    /// Reuse a scratch buffer across operations and stream literal blocks directly.
    pub fn emit(
        &self,
        mut write: impl FnMut(S, usize, &[u8]) -> Result<(), Error>,
    ) -> Result<(), Failure<S>> {
        let mut out = Vec::new();
        for visit in &self.visits {
            let source = visit.stmt.source;
            let fail = |error| Failure { source, error };
            let ctx = Context {
                pc: visit.pc,
                next_pc: visit.end,
                expressions: self.expressions,
                labels: &self.labels,
            };
            out.clear();
            let bytes = match &visit.stmt.op {
                Op::Bytes(bytes) => bytes.as_ref(),
                Op::Instruction(ins) => {
                    ins.encode(&ctx, &mut out).map_err(fail)?;
                    &out[..]
                }
                Op::Data(fmt, values) => {
                    for &value in values {
                        fmt.encode(ctx.resolve(value).map_err(fail)?, ctx.next_pc, &mut out)
                            .map_err(fail)?;
                    }
                    &out[..]
                }
                _ => return Err(fail(Error::InvalidInstruction)),
            };
            if bytes.len() != visit.end - visit.pc {
                return Err(fail(Error::SizeMismatch));
            }
            write(source, visit.pc, bytes).map_err(fail)?;
        }
        Ok(())
    }
}
