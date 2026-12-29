//! Assembly IR. A producer supplies source handles and typed
//! instructions. Layout and emission have no dependency on the producer.
use std::sync::Arc;
mod expr;
mod math;
pub use expr::{ArithmeticError, BinaryOp, ExprId, Term};
pub use math::{apply_float, Builtin, Number};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value {
    Constant(i64),
    Address(Label),
    Pc,
    Expr(ExprId),
    /// Slot in the nearest enclosing repeat or call that defines it.
    Binding(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Format {
    Byte,
    SignedByte,
    Relative8,
    WordLe,
    WordBe,
    LongBe,
    QuadBe,
    UnsignedByte,
}

impl Format {
    pub fn width(self) -> usize {
        match self {
            Self::WordLe | Self::WordBe => 2,
            Self::LongBe => 4,
            Self::QuadBe => 8,
            _ => 1,
        }
    }

    /// Relative offsets use the address following the entire instruction.
    pub fn encode(self, value: i64, next_pc: usize, out: &mut Vec<u8>) -> Result<(), Error> {
        match self {
            Self::Byte if (-128..=255).contains(&value) => out.push(value as u8),
            Self::UnsignedByte => {
                out.push(u8::try_from(value).map_err(|_| Error::Range(self, value))?)
            }
            Self::LongBe if (i32::MIN as i64..=u32::MAX as i64).contains(&value) => {
                out.extend((value as u32).to_be_bytes())
            }
            Self::QuadBe => out.extend(value.to_be_bytes()),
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
    Unbound(u32),
    Duplicate(Label),
    Range(Format, i64),
    Overflow,
    Budget,
    WhileLimit,
    OutsideLoop,
    SectionOverflow(u32),
    Depth,
    InvalidInstruction,
    Encoding(String),
    UndocumentedOpcode,
    InvalidByteRange,
    InvalidExpression,
    FloatResult,
    FloatBitwiseOp,
    ExpectedInteger,
    Arithmetic(ArithmeticError),
    SizeMismatch,
}

/// A backend may retain the opcode and register operands for later analysis.
pub trait Instruction: Sized {
    type State: Default;
    /// Return a replacement only when this visit needs another encoding.
    /// During selection only preceding labels are known and next_pc equals pc.
    fn select(&self, _ctx: &Context<'_>, _state: &mut Self::State) -> Result<Option<Self>, Error> {
        Ok(None)
    }

    fn size(&self) -> usize;
    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error>;
}

// All statements in one iteration or call share one frame. The parent and
// call-site PC let forward arguments resolve later in their original scope.
enum Bindings<'a> {
    Index(u32, i64),
    Args(&'a [(u32, Value)], usize),
}
struct Frame<'a> {
    parent: Option<usize>,
    pc: usize,
    bindings: Bindings<'a>,
}

#[derive(Clone, Copy)]
pub struct Context<'a> {
    frames: &'a [Frame<'a>],
    frame: Option<usize>,
    pub pc: usize,
    pub next_pc: usize,
    expressions: &'a expr::Expressions,
    labels: &'a [Option<i64>],
}
impl Context<'_> {
    /// Active call sites, innermost first. Iterating does not allocate.
    pub fn call_sites(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(self.frame, |&i| self.frames[i].parent).filter_map(|i| {
            match self.frames[i].bindings {
                Bindings::Args(_, site) => Some(site),
                _ => None,
            }
        })
    }

    /// Active loop bindings in lexical order, outermost first.
    pub fn for_each_index(&self, mut visit: impl FnMut(u32, i64)) {
        fn walk(frames: &[Frame<'_>], link: Option<usize>, visit: &mut impl FnMut(u32, i64)) {
            if let Some(i) = link {
                let frame = &frames[i];
                walk(frames, frame.parent, visit);
                if let Bindings::Index(slot, n) = frame.bindings {
                    visit(slot, n);
                }
            }
        }
        walk(self.frames, self.frame, &mut visit);
    }

    fn slice<'b>(&self, bytes: &'b [u8], offset: Value, count: Value) -> Result<&'b [u8], Error> {
        let start = usize::try_from(self.resolve(offset)?).map_err(|_| Error::InvalidByteRange)?;
        let len = usize::try_from(self.resolve(count)?).map_err(|_| Error::InvalidByteRange)?;
        let end = start.checked_add(len).ok_or(Error::InvalidByteRange)?;
        bytes.get(start..end).ok_or(Error::InvalidByteRange)
    }

    pub fn resolve(&self, value: Value) -> Result<i64, Error> {
        let n = match value {
            Value::Constant(n) => return Ok(n),
            Value::Pc => self.pc,
            Value::Binding(slot) => {
                let mut link = self.frame;
                while let Some(i) = link {
                    let f = &self.frames[i];
                    match f.bindings {
                        Bindings::Index(key, n) if key == slot => return Ok(n),
                        Bindings::Args(args, _) => {
                            if let Some((_, arg)) = args.iter().find(|(key, _)| *key == slot) {
                                return Self {
                                    pc: f.pc,
                                    frame: f.parent,
                                    ..*self
                                }
                                .resolve(*arg);
                            }
                        }
                        _ => {}
                    }
                    link = f.parent;
                }
                return Err(Error::Unbound(slot));
            }
            Value::Expr(id) => return self.expressions.eval(id, self),
            Value::Address(id) => {
                return self
                    .labels
                    .get(id.0 as usize)
                    .copied()
                    .flatten()
                    .ok_or(Error::Undefined(id))
            }
        };
        i64::try_from(n).map_err(|_| Error::Overflow)
    }
}

pub struct Statement<S, I> {
    pub source: S,
    pub op: Op<S, I>,
}
pub type Block<S, I> = Box<[Statement<S, I>]>;
pub enum Op<S, I> {
    /// Producer-specific directive. The sink receives its context in source order.
    Action(usize),
    /// Report a deferred input error only if layout visits this statement.
    Fail(Box<str>),
    Marker,
    If {
        condition: Value,
        yes: Block<S, I>,
        no: Block<S, I>,
    },
    While {
        condition: Value,
        body: Block<S, I>,
    },
    For {
        start: Value,
        end: Value,
        index: Option<u32>,
        body: Block<S, I>,
    },
    Break,
    Continue,
    Origin(Value),
    Align(usize),
    Fill {
        format: Format,
        count: Value,
        value: Value,
    },
    Section {
        id: u32,
        start: Option<Value>,
        limit: Option<Value>,
    },
    Label(Label),
    Define(Label, Value),
    Instruction(I),
    Bytes(Arc<[u8]>),
    /// A binary include with bounds evaluated in the active visit.
    Slice {
        bytes: Arc<[u8]>,
        offset: Value,
        count: Value,
    },
    Scalar(Format, Value),
    Data(Format, Box<[Value]>),
    /// Snapshot physical memory at replay time. Requires a host memory sink.
    Copy {
        source: Value,
        count: Value,
    },
    Reserve {
        count: Value,
        width: usize,
    },
    Call {
        /// Producer-defined expansion ID for optional source provenance.
        site: usize,
        args: Box<[(u32, Value)]>,
        body: Block<S, I>,
    },
    Repeat {
        count: Value,
        index: Option<u32>,
        body: Block<S, I>,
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
    frame: Option<usize>,
    replacement: Option<usize>,
    stmt: &'a Statement<S, I>,
    pc: usize,
    end: usize,
}
enum Flow<S> {
    Next,
    Break(S),
    Continue(S),
}
struct Section {
    start: usize,
    end: usize,
    limit: Option<usize>,
}
impl Section {
    fn advance_to(&mut self, id: u32, pc: usize) -> Result<(), Error> {
        if self
            .limit
            .is_some_and(|n| pc.saturating_sub(self.start) > n)
        {
            return Err(Error::SectionOverflow(id));
        }
        self.end = pc;
        Ok(())
    }
}

pub struct Layout<'a, S, I> {
    frames: Vec<Frame<'a>>,
    replacements: Vec<I>,
    expressions: &'a expr::Expressions,
    labels: Vec<Option<i64>>,
    visits: Vec<Visit<'a, S, I>>,
    end: usize,
    section: Option<u32>,
    counters: std::collections::HashMap<u32, Section>,
}

impl<S: Copy, I: Instruction> Program<S, I> {
    /// The caller sets a work limit, including non-emitting statements.
    pub fn layout(&self, mut budget: usize) -> Result<Layout<'_, S, I>, Failure<S>> {
        let mut layout = Layout {
            frames: Vec::new(),
            replacements: Vec::new(),
            expressions: &self.expressions,
            labels: vec![None; self.labels as usize],
            visits: Vec::with_capacity(self.body.len().min(budget)),
            end: 0,
            section: None,
            counters: Default::default(),
        };
        match layout.walk(&self.body, &mut budget, 0, None, &mut I::State::default())? {
            Flow::Next => {}
            Flow::Break(source) | Flow::Continue(source) => {
                return Err(Failure {
                    source,
                    error: Error::OutsideLoop,
                })
            }
        }
        Ok(layout)
    }
}

impl<'a, S: Copy, I: Instruction> Layout<'a, S, I> {
    fn walk(
        &mut self,
        body: &'a [Statement<S, I>],
        budget: &mut usize,
        depth: usize,
        frame: Option<usize>,
        state: &mut I::State,
    ) -> Result<Flow<S>, Failure<S>> {
        for stmt in body {
            if depth > 64 {
                return Err(Failure {
                    source: stmt.source,
                    error: Error::Depth,
                });
            }
            let fail = |error| Failure {
                source: stmt.source,
                error,
            };
            *budget = budget.checked_sub(1).ok_or_else(|| fail(Error::Budget))?;
            let pc = self.end;
            let ctx = Context {
                pc,
                next_pc: pc,
                expressions: self.expressions,
                labels: &self.labels,
                frames: &self.frames,
                frame,
            };
            let mut replacement = None;
            let size = match &stmt.op {
                Op::Break => return Ok(Flow::Break(stmt.source)),
                Op::Continue => return Ok(Flow::Continue(stmt.source)),
                Op::If { condition, yes, no } => {
                    let selected = if ctx.resolve(*condition).map_err(fail)? != 0 {
                        yes
                    } else {
                        no
                    };
                    match self.walk(selected, budget, depth + 1, frame, state)? {
                        Flow::Next => continue,
                        flow => return Ok(flow),
                    }
                }
                Op::While { condition, body } => {
                    let mut iterations = 0;
                    loop {
                        // Rebuild the context after each body. The PC, labels
                        // and frame arena may all have changed.
                        let test = Context {
                            pc: self.end,
                            next_pc: self.end,
                            labels: &self.labels,
                            frames: &self.frames,
                            frame,
                            expressions: self.expressions,
                        };
                        if test.resolve(*condition).map_err(fail)? == 0 {
                            break;
                        }
                        if iterations == 65_536 {
                            return Err(fail(Error::WhileLimit));
                        }
                        iterations += 1;
                        *budget = budget.checked_sub(1).ok_or_else(|| fail(Error::Budget))?;
                        if matches!(
                            self.walk(body, budget, depth + 1, frame, state)?,
                            Flow::Break(_)
                        ) {
                            break;
                        }
                    }
                    continue;
                }
                Op::Section { id, start, limit } => {
                    let address = |v| {
                        usize::try_from(ctx.resolve(v).map_err(fail)?)
                            .map_err(|_| fail(Error::Overflow))
                    };
                    // A section switch saves even a PC changed by a bare origin.
                    if let Some(previous) = self.section {
                        if let Some(section) = self.counters.get_mut(&previous) {
                            section.advance_to(previous, pc).map_err(fail)?;
                        }
                    }
                    if let Some(v) = start {
                        let start = address(*v)?;
                        self.counters.insert(
                            *id,
                            Section {
                                start,
                                end: start,
                                limit: limit.map(address).transpose()?,
                            },
                        );
                    }
                    // First use of an implicit section inherits the current
                    // address and put offset. Resuming one resets the offset.
                    if !self.counters.contains_key(id) {
                        self.counters.insert(
                            *id,
                            Section {
                                start: pc,
                                end: pc,
                                limit: None,
                            },
                        );
                        self.section = Some(*id);
                        continue;
                    }
                    self.section = Some(*id);
                    self.end = self.counters[id].end;
                    self.visits.push(Visit {
                        frame,
                        replacement,
                        stmt,
                        pc: self.end,
                        end: self.end,
                    });
                    continue;
                }
                Op::Origin(addr) => {
                    self.end = usize::try_from(ctx.resolve(*addr).map_err(fail)?)
                        .map_err(|_| fail(Error::Overflow))?;
                    self.visits.push(Visit {
                        frame,
                        replacement,
                        stmt,
                        pc: self.end,
                        end: self.end,
                    });
                    continue;
                }
                Op::Label(id) | Op::Define(id, _) => {
                    let address = match &stmt.op {
                        Op::Define(_, value) => ctx.resolve(*value).map_err(fail)?,
                        _ => i64::try_from(pc).map_err(|_| fail(Error::Overflow))?,
                    };
                    let slot = self
                        .labels
                        .get_mut(id.0 as usize)
                        .ok_or_else(|| fail(Error::Undefined(*id)))?;
                    if slot.replace(address).is_some() {
                        return Err(fail(Error::Duplicate(*id)));
                    }
                    0
                }
                Op::Fail(msg) => return Err(fail(Error::Encoding(msg.to_string()))),
                Op::Action(_) | Op::Marker => 0,
                Op::Call { args, body, site } => {
                    if depth >= 64 {
                        return Err(fail(Error::Depth));
                    }
                    self.frames.push(Frame {
                        parent: frame,
                        pc,
                        bindings: Bindings::Args(args, *site),
                    });
                    match self.walk(body, budget, depth + 1, Some(self.frames.len() - 1), state)? {
                        Flow::Next => continue,
                        flow => return Ok(flow),
                    }
                }
                Op::Repeat {
                    count: end,
                    index,
                    body,
                }
                | Op::For {
                    end, index, body, ..
                } => {
                    let start = match &stmt.op {
                        Op::For { start, .. } => ctx.resolve(*start).map_err(fail)?,
                        _ => 0,
                    };
                    let end = ctx.resolve(*end).map_err(fail)?;
                    if body.is_empty() {
                        continue;
                    }
                    // Charge actual visits. An early break may make even a
                    // huge range cheap. Never preallocate by the trip count.
                    for i in start..end {
                        let link = if let Some(slot) = index {
                            self.frames.push(Frame {
                                parent: frame,
                                pc: self.end,
                                bindings: Bindings::Index(*slot, i),
                            });
                            Some(self.frames.len() - 1)
                        } else {
                            frame
                        };
                        if matches!(
                            self.walk(body, budget, depth + 1, link, state)?,
                            Flow::Break(_)
                        ) {
                            break;
                        }
                    }
                    continue;
                }
                Op::Instruction(ins) => {
                    if let Some(selected) = ins.select(&ctx, state).map_err(fail)? {
                        let size = selected.size();
                        replacement = Some(self.replacements.len());
                        self.replacements.push(selected);
                        size
                    } else {
                        ins.size()
                    }
                }
                Op::Align(boundary) => {
                    let rem = pc
                        .checked_rem(*boundary)
                        .ok_or_else(|| fail(Error::Overflow))?;
                    if rem == 0 {
                        continue;
                    }
                    boundary - rem
                }
                Op::Fill { format, count, .. } => {
                    let n = usize::try_from(ctx.resolve(*count).map_err(fail)?)
                        .map_err(|_| fail(Error::Overflow))?;
                    // Bound repeated data just as we bound a repeated statement.
                    *budget = budget.checked_sub(n).ok_or_else(|| fail(Error::Budget))?;
                    n.checked_mul(format.width())
                        .ok_or_else(|| fail(Error::Overflow))?
                }
                Op::Bytes(data) => data.len(),
                Op::Slice {
                    bytes,
                    offset,
                    count,
                } => ctx.slice(bytes, *offset, *count).map_err(fail)?.len(),
                Op::Scalar(fmt, _) => fmt.width(),
                Op::Data(fmt, values) => fmt
                    .width()
                    .checked_mul(values.len())
                    .ok_or_else(|| fail(Error::Overflow))?,
                Op::Copy { count, .. } => usize::try_from(ctx.resolve(*count).map_err(fail)?)
                    .map_err(|_| fail(Error::Overflow))?,
                Op::Reserve { count, width } => {
                    let count = usize::try_from(ctx.resolve(*count).map_err(fail)?)
                        .map_err(|_| fail(Error::Overflow))?;
                    count
                        .checked_mul(*width)
                        .ok_or_else(|| fail(Error::Overflow))?
                }
            };
            self.end = pc.checked_add(size).ok_or_else(|| fail(Error::Overflow))?;
            if let Some(id) = self.section.filter(|_| size != 0) {
                if let Some(section) = self.counters.get_mut(&id) {
                    section.advance_to(id, self.end).map_err(fail)?;
                }
            }
            self.visits.push(Visit {
                frame,
                replacement,
                stmt,
                pc,
                end: self.end,
            });
        }
        Ok(Flow::Next)
    }

    /// Publish frame bindings in execution order, including empty bodies.
    /// Resolve arguments at the call site after forward labels are known.
    pub fn for_each_binding(&self, mut visit: impl FnMut(u32, i64)) -> Result<(), Error> {
        for frame in &self.frames {
            match frame.bindings {
                Bindings::Index(slot, n) => visit(slot, n),
                Bindings::Args(args, _) => {
                    let caller = Context {
                        frames: &self.frames,
                        frame: frame.parent,
                        pc: frame.pc,
                        next_pc: frame.pc,
                        expressions: self.expressions,
                        labels: &self.labels,
                    };
                    for &(slot, arg) in args {
                        visit(slot, caller.resolve(arg)?);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn label_value(&self, label: Label) -> Option<i64> {
        self.labels.get(label.0 as usize).copied().flatten()
    }
    pub fn section_range(&self, id: u32) -> Option<std::ops::Range<usize>> {
        self.counters
            .get(&id)
            .map(|section| section.start..section.end)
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
        self.replay(
            |e| e,
            |stmt, ctx, data| {
                if matches!(stmt.op, Op::Copy { .. }) {
                    return Err(Failure {
                        source: stmt.source,
                        error: Error::InvalidInstruction,
                    });
                }
                if let Some(bytes) = data {
                    write(stmt.source, ctx.pc, bytes).map_err(|error| Failure {
                        source: stmt.source,
                        error,
                    })?;
                }
                Ok(())
            },
        )
    }

    /// Replay also reports non-byte operations, preserving host directives,
    /// reservations and source markers in exact layout order.
    pub fn replay<E>(
        &self,
        mut on_error: impl FnMut(Failure<S>) -> E,
        mut sink: impl FnMut(&Statement<S, I>, &Context<'_>, Option<&[u8]>) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut out = Vec::new();
        for visit in &self.visits {
            let source = visit.stmt.source;
            let mut fail = |error| on_error(Failure { source, error });
            let ctx = Context {
                frames: &self.frames,
                frame: visit.frame,
                pc: visit.pc,
                next_pc: visit.end,
                expressions: self.expressions,
                labels: &self.labels,
            };
            out.clear();
            let bytes = match &visit.stmt.op {
                Op::Fill { format, value, .. } => {
                    let n = (visit.end - visit.pc) / format.width();
                    let v = ctx.resolve(*value).map_err(&mut fail)?;
                    for _ in 0..n {
                        format.encode(v, ctx.next_pc, &mut out).map_err(&mut fail)?;
                    }
                    &out[..]
                }
                Op::Bytes(bytes) => bytes.as_ref(),
                Op::Slice {
                    bytes,
                    offset,
                    count,
                } => ctx.slice(bytes, *offset, *count).map_err(&mut fail)?,
                Op::Instruction(ins) => {
                    let selected = visit.replacement.map_or(ins, |i| &self.replacements[i]);
                    selected.encode(&ctx, &mut out).map_err(&mut fail)?;
                    &out[..]
                }
                Op::Scalar(fmt, value) => {
                    fmt.encode(
                        ctx.resolve(*value).map_err(&mut fail)?,
                        ctx.next_pc,
                        &mut out,
                    )
                    .map_err(&mut fail)?;
                    &out[..]
                }
                Op::Data(fmt, values) => {
                    for &value in values {
                        fmt.encode(
                            ctx.resolve(value).map_err(&mut fail)?,
                            ctx.next_pc,
                            &mut out,
                        )
                        .map_err(&mut fail)?;
                    }
                    &out[..]
                }
                _ => {
                    sink(visit.stmt, &ctx, None)?;
                    continue;
                }
            };
            if bytes.len() != visit.end - visit.pc {
                return Err(fail(Error::SizeMismatch));
            }
            sink(visit.stmt, &ctx, Some(bytes))?;
        }
        Ok(())
    }
}
