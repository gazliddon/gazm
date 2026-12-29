//! Standalone and differential assembly paths. Lower before the normal sizer binds any addresses.
//! The verifier can consult the old plan, but IR layout and encoding cannot.
use super::{Assembler, AssemblyPlan};
use crate::{
    cpu6502::ir::Mos6502,
    cpu6800::{
        frontend::{AddrModeParseType as Mode6800, NodeKind6800},
        ir::M6800,
    },
    cpu6809::{frontend::NodeKind6809, ir::M6809},
    cpu_z80::{frontend::NodeKindZ80, ir::Z80},
    frontend::{AstNodeKind, CpuSpecific, LabelDefinition},
    gazmsymbols::SymbolScopeId,
    semantic::{Ast, AstNodeId, AstNodeRef},
};

use gazm_ir::{Context, Error, Format, Instruction, Label, Op, Program, Term, Value};
use std::collections::HashMap;

mod jaguar;
mod labels;
use jaguar::{Form, Jaguar};
use labels::LabelIndex;

pub(super) enum Target {
    Jaguar(Box<Jaguar>),
    Z80(Z80),
    Mos6502(Mos6502),
    M6800(M6800),
    M6809(M6809),
}
impl Instruction for Target {
    type State = Option<u8>;
    fn select(&self, ctx: &Context<'_>, state: &mut Self::State) -> Result<Option<Self>, Error> {
        match self {
            Self::Jaguar(i) => Ok(i
                .select(ctx, &mut ())?
                .map(|ins| Self::Jaguar(Box::new(ins)))),
            Self::Z80(_) => Ok(None),
            Self::Mos6502(i) => Ok(i.select(ctx, &mut ())?.map(Self::Mos6502)),
            Self::M6800(i) => Ok(i.select(ctx, &mut ())?.map(Self::M6800)),
            Self::M6809(i) => Ok(i.select(ctx, state)?.map(Self::M6809)),
        }
    }
    fn size(&self) -> usize {
        match self {
            Self::Jaguar(i) => i.size(),
            Self::Z80(i) => i.size(),
            Self::Mos6502(i) => i.size(),
            Self::M6800(i) => i.size(),
            Self::M6809(i) => i.size(),
        }
    }
    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error> {
        match self {
            Self::Jaguar(i) => i.encode(ctx, out),
            Self::Z80(i) => i.encode(ctx, out),
            Self::Mos6502(i) => i.encode(ctx, out),
            Self::M6800(i) => i.encode(ctx, out),
            Self::M6809(i) => i.encode(ctx, out),
        }
    }
}
type Module = Program<AstNodeId, Target>;
use crate::frontend::MsgPart;
use std::path::PathBuf;
mod output;

enum Action {
    Write(PathBuf, Value, Value),
    Reference(PathBuf, Value, Option<Value>),
    Exec(Value),
    Put(Value),
    Message {
        condition: Option<Value>,
        parts: Vec<MsgPart>,
        values: Vec<Value>,
    },
}
pub(super) struct Lowered {
    pub(super) module: Module,
    symbols: Vec<SymbolScopeId>,
    actions: Vec<Action>,
    labels: LabelIndex,
    sections: HashMap<String, u32>,
}

impl Lowered {
    pub(super) fn section_name(&self, id: u32) -> Option<&str> {
        self.sections
            .iter()
            .find_map(|(name, &key)| (key == id).then_some(name.as_str()))
    }
}

struct Lower<'a> {
    asm: &'a mut Assembler,
    tree: &'a Ast,
    current: AstNodeId,
    slots: Vec<u32>,
    symbols: Vec<SymbolScopeId>,
    actions: Vec<Action>,
    active: Vec<AstNodeId>,
    scope: u64,
    labels: LabelIndex,
    sections: HashMap<String, u32>,
    module: Module,
}

impl Lower<'_> {
    fn label(&mut self, id: SymbolScopeId) -> Result<Label, String> {
        self.labels
            .get_or_create(id, &mut self.module)
            .map_err(|e| format!("{e:?}"))
    }

    fn label_operand(&mut self, def: &LabelDefinition) -> Result<Value, String> {
        let reader = self.asm.get_symbols().get_reader(self.scope);
        let symbol = match def {
            LabelDefinition::Scoped(id) => reader.get_symbol_info_from_id(*id),
            LabelDefinition::Text(name) | LabelDefinition::TextScoped(name) => {
                reader.get_symbol_info(name)
            }
        }
        .map_err(|e| format!("{e:?}"))?;
        if let Some(slot) = self
            .slots
            .iter()
            .rev()
            .find(|&&i| self.symbols[i as usize] == symbol.symbol_id)
        {
            return Ok(Value::Binding(*slot));
        }
        Ok(match symbol.value {
            Some(n) => Value::Constant(n),
            None => Value::Address(self.label(symbol.symbol_id)?),
        })
    }

    fn value(&mut self, node: AstNodeRef) -> Result<Value, String> {
        // Literal and symbol operands need no postfix scratch buffer.
        match &node.value().item {
            AstNodeKind::Num(n, _) => return Ok(Value::Constant(*n)),
            AstNodeKind::Pc => return Ok(Value::Pc),
            AstNodeKind::Label(def) => return self.label_operand(def),
            _ => {}
        }
        let mut terms = smallvec::SmallVec::<[Term; 4]>::new();
        self.terms(node, &mut terms)?;
        self.module
            .expression(&terms)
            .map_err(|e| format!("IR expression: {e:?}"))
    }
    fn terms(
        &mut self,
        node: AstNodeRef,
        terms: &mut smallvec::SmallVec<[Term; 4]>,
    ) -> Result<(), String> {
        use AstNodeKind::*;
        let term = match &node.value().item {
            Call(name) if name == "sizeof" => Term::Push(Value::Constant(
                self.asm
                    .eval_node(node, self.scope)
                    .map_err(|e| e.to_string())?,
            )),
            Call(name) => {
                let function = gazm_ir::Builtin::lookup(name)
                    .ok_or_else(|| format!("Unknown function {name}"))?;
                if node.children().count() != function.arity() {
                    return Err(format!(
                        "Function {name} takes {} arguments",
                        function.arity()
                    ));
                }
                for arg in node.children() {
                    self.terms(arg, terms)?;
                }
                Term::Call(function)
            }
            Fnum(n, _) => Term::Float(*n),
            Num(n, _) => Term::Push(Value::Constant(*n)),
            Pc => Term::Push(Value::Pc),
            PostFixExpr => {
                for child in node.children() {
                    self.terms(child, terms)?;
                }
                return Ok(());
            }
            UnaryTerm => {
                let mut children = node.children();
                if !matches!(children.next().map(|n| &n.value().item), Some(Sub)) {
                    return Err("unsupported IR unary expression".into());
                }
                self.terms(children.next().ok_or("missing unary operand")?, terms)?;
                Term::Negate
            }
            Label(def) => Term::Push(self.label_operand(def)?),
            other => Term::Binary(
                other
                    .binary_operator()
                    .ok_or_else(|| format!("unsupported IR operand {other:?}"))?
                    .1,
            ),
        };
        terms.push(term);
        Ok(())
    }

    fn action(&mut self, action: Action) -> Op<AstNodeId, Target> {
        let id = self.actions.len();
        self.actions.push(action);
        Op::Action(id)
    }
    fn block<'n>(
        &mut self,
        children: impl Iterator<Item = AstNodeRef<'n>>,
    ) -> Result<gazm_ir::Block<AstNodeId, Target>, String> {
        let start = self.module.body.len();
        for child in children {
            self.lower(child)?;
        }
        Ok(self.module.body.split_off(start).into_boxed_slice())
    }
    fn lower(&mut self, node: AstNodeRef) -> Result<(), String> {
        self.current = node.id();
        use AstNodeKind::*;
        if self.asm.opts.madmac_compat
            && matches!(
                node.value().item,
                EmitWords(_)
                    | EmitLongs(_)
                    | EmitQuads(_)
                    | ReserveWords
                    | ReserveLongs
                    | DcbFill(2 | 4)
            )
        {
            // MadMac binds an inline label after the implicit pad. A label
            // on the preceding line still points at the unaligned address.
            let inline = self.module.body.last().is_some_and(|stmt| {
                matches!(stmt.op, Op::Label(_))
                    && self.tree.tree.get(stmt.source).is_some_and(|label| {
                        label.value().pos.src() == node.value().pos.src()
                            && label.value().pos.line() == node.value().pos.line()
                    })
            });
            self.module.push(node.id(), Op::Align(2));
            if inline {
                let len = self.module.body.len();
                self.module.body.swap(len - 1, len - 2);
            }
        }
        let op = match &node.value().item {
            GrabMem => {
                let mut args = node.children();
                Op::Copy {
                    source: self.value(args.next().ok_or("missing grabmem source")?)?,
                    count: self.value(args.next().ok_or("missing grabmem count")?)?,
                }
            }
            Align(n) => Op::Align(*n),
            Fill | DcbFill(_) | ZeroWords => {
                let mut args = node.children();
                let count = self.value(args.next().ok_or("missing fill count")?)?;
                let format = match node.value().item {
                    DcbFill(2) | ZeroWords => Format::WordBe,
                    DcbFill(4) => Format::LongBe,
                    _ => Format::UnsignedByte,
                };
                let value = if matches!(node.value().item, ZeroWords) {
                    Value::Constant(0)
                } else {
                    self.value(args.next().ok_or("missing fill value")?)?
                };
                Op::Fill {
                    format,
                    count,
                    value,
                }
            }

            TokenizedFile(..) | Block => {
                if !self.asm.opts.skip_source_map {
                    self.module.push(node.id(), Op::Marker);
                }
                for child in node.children() {
                    self.lower(child)?;
                }
                return Ok(());
            }
            Assert(parts) | Log(parts) => {
                let mut children = node.children();
                let condition = if matches!(node.value().item, Assert(_)) {
                    Some(self.value(children.next().ok_or("missing condition")?)?)
                } else {
                    None
                };
                let values = children
                    .map(|n| self.value(n))
                    .collect::<Result<Vec<_>, _>>()?;
                self.action(Action::Message {
                    condition,
                    parts: parts.to_vec(),
                    values,
                })
            }
            WriteBin(path) | IncBinRef(path) => {
                let mut children = node.children();
                let start = self.value(children.next().ok_or("missing address")?)?;
                let count = children.next().map(|n| self.value(n)).transpose()?;
                if matches!(node.value().item, WriteBin(_)) {
                    self.action(Action::Write(
                        path.clone(),
                        start,
                        count.ok_or("missing byte count")?,
                    ))
                } else {
                    self.action(Action::Reference(path.clone(), start, count))
                }
            }
            Exec | Put => {
                let value = self.value(node.first_child().ok_or("missing address")?)?;
                self.action(if matches!(node.value().item, Exec) {
                    Action::Exec(value)
                } else {
                    Action::Put(value)
                })
            }
            Extern(_) | Import | StructDef(_) => Op::Marker,
            Section(name) => {
                let next = self.sections.len() as u32;
                let id = *self.sections.entry(name.clone()).or_insert(next);
                let start = node.first_child().map(|n| self.value(n)).transpose()?;
                let limit = node.children().nth(1).map(|n| self.value(n)).transpose()?;
                Op::Section { id, start, limit }
            }
            ScopeId(id) => {
                self.scope = *id;
                Op::Marker
            }
            AssignmentFromPc(LabelDefinition::Scoped(id)) => {
                let label = self.label(*id)?;
                if let Some(expr) = node.first_child() {
                    Op::Define(label, self.value(expr)?)
                } else {
                    Op::Label(label)
                }
            }
            Org | ReserveBytes | ReserveWords | ReserveLongs => {
                let count = self.value(node.first_child().ok_or("missing layout operand")?)?;
                match node.value().item {
                    Org => Op::Origin(count),
                    ReserveWords => Op::Reserve { count, width: 2 },
                    ReserveLongs => Op::Reserve { count, width: 4 },
                    _ => Op::Reserve { count, width: 1 },
                }
            }
            MacroDef(..) => Op::Marker,
            MacroCallProcessed {
                scope_id,
                macro_id,
                params_vec_of_id,
            } => {
                if self.active.len() >= 64 || self.active.contains(macro_id) {
                    return Err("recursive or too deeply nested IR macro".into());
                }
                let base = self.slots.len();
                let first = self.symbols.len();
                let args = node
                    .children()
                    .enumerate()
                    .map(|(i, child)| Ok(((first + i) as u32, self.value(child)?)))
                    .collect::<Result<Box<[_]>, String>>()?;
                if args.len() != params_vec_of_id.len() {
                    return Err("macro arity mismatch".into());
                }
                let caller = self.scope;
                self.active.push(*macro_id);
                self.scope = *scope_id;
                self.symbols.extend(params_vec_of_id.iter().copied());
                self.slots.extend(first as u32..self.symbols.len() as u32);
                let definition = self.tree.tree.get(*macro_id).ok_or("missing macro body")?;
                let body = self.block(definition.children())?;
                self.slots.truncate(base);
                self.scope = caller;
                self.active.pop();
                Op::Call { args, body }
            }
            Break => Op::Break,
            Continue => Op::Continue,
            If => {
                let mut children = node.children();
                let condition = self.value(children.next().ok_or("missing if condition")?)?;
                let mut alternative = None;
                let yes = self.block(children.take_while(|child| {
                    if matches!(child.value().item, Else) {
                        alternative = Some(*child);
                        false
                    } else {
                        true
                    }
                }))?;
                let no = if let Some(other) = alternative {
                    self.block(other.children())?
                } else {
                    Box::default()
                };
                Op::If { condition, yes, no }
            }
            While => {
                let mut children = node.children();
                let condition = self.value(children.next().ok_or("missing while condition")?)?;
                Op::While {
                    condition,
                    body: self.block(children)?,
                }
            }
            Repeat { .. } | For { .. } => {
                let mut children = node.children();
                let (start, name) = match &node.value().item {
                    For { index } => (
                        Some(self.value(children.next().ok_or("missing range start")?)?),
                        Some(index.as_str()),
                    ),
                    Repeat { index } => (None, index.as_deref()),
                    _ => unreachable!(),
                };
                let end = self.value(children.next().ok_or("missing loop bound")?)?;
                let base = self.slots.len();
                let index = name.and_then(|name| {
                    let reader = self.asm.get_symbols().get_reader(self.scope);
                    let id = reader.get_symbol_info(name).ok()?.symbol_id;
                    let slot = self.symbols.len() as u32;
                    self.symbols.push(id);
                    self.slots.push(slot);
                    Some(slot)
                });
                let body = self.block(children)?;
                self.slots.truncate(base);
                match start {
                    Some(start) => Op::For {
                        start,
                        end,
                        index,
                        body,
                    },
                    None => Op::Repeat {
                        count: end,
                        index,
                        body,
                    },
                }
            }
            TargetSpecific(cpu @ (CpuSpecific::Cpu68000(_) | CpuSpecific::CpuJagrisc(_))) => {
                let form = match cpu {
                    CpuSpecific::Cpu68000(crate::cpu68000::frontend::NodeKind68000::OpCode(
                        row,
                        ins,
                    )) => Form::M68k {
                        row: *row,
                        ins: ins.clone(),
                        madmac: self.asm.opts.madmac_compat,
                        ignore_relative_errors: self.asm.opts.ignore_relative_offset_errors,
                    },
                    CpuSpecific::CpuJagrisc(crate::cpujrisc::frontend::NodeKindJrisc::OpCode(
                        ins,
                    )) => Form::Jrisc(ins.clone()),
                    _ => return Err("expected Jaguar instruction".into()),
                };
                let mut args = smallvec::SmallVec::new();
                for child in node.children() {
                    args.push(self.value(child)?);
                }
                Op::Instruction(Target::Jaguar(Box::new(Jaguar { form, args })))
            }
            TargetSpecific(CpuSpecific::Cpu6502(op)) => {
                let arg = node.first_child().map(|n| self.value(n)).transpose()?;
                Op::Instruction(Target::Mos6502(Mos6502::new(
                    *op,
                    arg,
                    self.asm.opts.allow_undocumented,
                    self.asm.opts.ignore_relative_offset_errors,
                )))
            }
            TargetSpecific(CpuSpecific::Cpu6800(NodeKind6800::OpCode(id, mode))) => {
                let arg = node.first_child().map(|n| self.value(n)).transpose()?;
                let ins = M6800::new(
                    *id,
                    matches!(mode, Mode6800::Extended(true)),
                    arg,
                    self.asm.opts.ignore_relative_offset_errors,
                )
                .map_err(|e| format!("{e:?}"))?;
                Op::Instruction(Target::M6800(ins))
            }
            TargetSpecific(CpuSpecific::Cpu6809(kind)) => {
                let arg = || node.first_child().ok_or("missing operand");
                let ins = match kind {
                    NodeKind6809::SetDp => M6809::SetDp(self.value(arg()?)?),
                    NodeKind6809::OpCode(id, mode) => {
                        let value = match node.first_child() {
                            Some(child) => Some(match &child.value().item {
                                TargetSpecific(CpuSpecific::Cpu6809(
                                    NodeKind6809::RegisterSet(regs),
                                )) => Value::Constant(crate::cpu6809::ir::mask(regs) as i64),
                                _ => self.value(child)?,
                            }),
                            None => None,
                        };
                        M6809::Op {
                            id: *id,
                            mode: *mode,
                            arg: value,
                            ignore_range: self.asm.opts.ignore_relative_offset_errors,
                        }
                    }
                    _ => return Err("unexpected 6809 operand".into()),
                };
                Op::Instruction(Target::M6809(ins))
            }
            IncBin(path) => {
                let data = match self.asm.read_binary_file(path) {
                    Ok((_, data)) => data,
                    Err(e) => {
                        // A skipped branch may name a platform-specific file that isn't present.
                        self.module.push(node.id(), Op::Fail(e.to_string().into()));
                        return Ok(());
                    }
                };
                let bytes = data.into();
                let mut args = node.children();
                match (args.next(), args.next()) {
                    (Some(offset), Some(count)) => Op::Slice {
                        bytes,
                        offset: self.value(offset)?,
                        count: self.value(count)?,
                    },
                    _ => Op::Bytes(bytes),
                }
            }
            LiteralBytes(bytes) => Op::Bytes(bytes.clone()),
            EmitString(text) => Op::Bytes(text.as_bytes().into()),
            EmitBytes(n) | EmitWords(n) | EmitLongs(n) | EmitQuads(n) => {
                let format = match (&node.value().item, self.asm.opts.cpu.endianness()) {
                    (EmitBytes(_), _) => Format::Byte,
                    (EmitLongs(_), _) => Format::LongBe,
                    (EmitQuads(_), _) => Format::QuadBe,
                    (_, crate::cpukind::Endianness::Big) => Format::WordBe,
                    _ => Format::WordLe,
                };
                if *n == 1 {
                    Op::Scalar(
                        format,
                        self.value(node.first_child().ok_or("missing data operand")?)?,
                    )
                } else {
                    let mut values = Vec::with_capacity(*n);
                    for child in node.children() {
                        values.push(self.value(child)?);
                    }
                    Op::Data(format, values.into_boxed_slice())
                }
            }
            TargetSpecific(CpuSpecific::CpuZ80(NodeKindZ80::OpCode(id, operands))) => {
                let mut args = [None; 2];
                for (i, child) in node.children().enumerate() {
                    *args.get_mut(i).ok_or("too many instruction arguments")? =
                        Some(self.value(child)?);
                }
                Op::Instruction(Target::Z80(Z80 {
                    id: *id,
                    operands: *operands,
                    args,
                }))
            }
            Assignment(_) | Comment(_) | Doc(_) | BlankLine => Op::Marker,
            other => {
                return Err(format!(
                    "unsupported IR statement at line {}: {other:?}",
                    node.value().pos.line()
                ))
            }
        };
        // Source-only statements have no effect on layout or emitted bytes.
        if !self.asm.opts.skip_source_map || !matches!(op, Op::Marker) {
            self.module.push(node.id(), op);
        }
        Ok(())
    }
}

pub(super) fn lower(asm: &mut Assembler, tree: &Ast) -> GResult<Lowered> {
    let scope = asm.get_symbols().get_root_scope_id();
    let labels = LabelIndex::new(scope, asm.get_symbols().symbols().len());
    let mut lower = Lower {
        asm,
        tree,
        current: tree.tree.root().id(),
        slots: Vec::new(),
        symbols: Vec::new(),
        actions: Vec::new(),
        active: Vec::new(),
        scope,
        labels,
        sections: HashMap::new(),
        module: Module::default(),
    };
    // The measured workloads lower roughly 35-65% of semantic nodes
    // to statements. Never size from a loop's potential trip count.
    let nodes = tree.tree.nodes().len();
    lower.module.body.reserve(nodes - nodes / 3);
    if let Err(message) = lower.lower(tree.tree.root()) {
        let node = tree
            .tree
            .get(lower.current)
            .unwrap_or_else(|| tree.tree.root());
        return Err(lower.asm.make_user_error(message, node, true).into());
    }
    Ok(Lowered {
        module: lower.module,
        symbols: lower.symbols,
        actions: lower.actions,
        sections: lower.sections,
        labels: lower.labels,
    })
}

mod verify;

use crate::{
    cpukind::CpuKind,
    error::{GResult, GazmErrorKind},
    messages::{phase, record_plan_entries},
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Ir,
    Verify,
    Legacy,
}

impl Mode {
    pub(super) fn select(cpu: CpuKind) -> GResult<Self> {
        let enabled =
            |name: &str| std::env::var_os(name).as_deref() == Some(std::ffi::OsStr::new("1"));
        let strict = enabled("GAZM_IR_ONLY");
        let verify = enabled("GAZM_VERIFY_IR");
        let legacy = enabled("GAZM_LEGACY");
        if (strict && verify) || (legacy && (strict || verify)) {
            return Err(
                "Choose only one of GAZM_IR_ONLY, GAZM_VERIFY_IR or GAZM_LEGACY"
                    .to_string()
                    .into(),
            );
        }
        if cpu == CpuKind::Cpu65c02 && (strict || verify) {
            return Err(format!("IR-only mode does not support {cpu:?}").into());
        }
        if legacy || cpu == CpuKind::Cpu65c02 {
            return Ok(Self::Legacy);
        }
        if verify || (!strict && cfg!(all(test, feature = "ir-verify"))) {
            return Ok(Self::Verify);
        }
        Ok(Self::Ir)
    }
}

pub(super) fn assemble(asm: &mut Assembler, tree: &Ast, mode: Mode) -> GResult<()> {
    let size = |asm: &mut Assembler| -> GResult<AssemblyPlan> {
        let plan = phase("sizing", || super::sizer::size(asm, tree))?;
        record_plan_entries(plan.entries().len());
        if asm.asm_out.errors.has_errors() {
            return Err(GazmErrorKind::Diagnostics(asm.asm_out.errors.clone()));
        }
        Ok(plan)
    };
    if mode == Mode::Legacy {
        let plan = size(asm)?;
        return phase("emission", || super::compile::compile(asm, tree, &plan));
    }
    let ir = phase("ir_lower", || lower(asm, tree))?;
    let layout = phase("ir_layout", || ir.module.layout(1_000_000))
        .map_err(|e| ir.diagnostic(asm, tree, e))?;
    if mode == Mode::Verify {
        let plan = size(asm)?;
        return verify::verify(&ir, &layout, asm, tree, &plan);
    }
    record_plan_entries(layout.visits());
    phase("ir_emission", || output::emit(asm, tree, &ir, &layout))
}

impl Lowered {
    fn diagnostic(
        &self,
        asm: &Assembler,
        tree: &Ast,
        failure: gazm_ir::Failure<AstNodeId>,
    ) -> GazmErrorKind {
        let Some(node) = tree.tree.get(failure.source) else {
            return GazmErrorKind::from(format!("{:?}", failure.error));
        };
        let message = match failure.error {
            Error::SectionOverflow(id) => format!(
                "Section '{}' overflowed",
                self.section_name(id).unwrap_or("<unknown>")
            ),
            Error::InvalidByteRange => "incbin range outside file".to_string(),
            Error::UndocumentedOpcode => {
                "Undocumented opcode. Set allow-undocumented = true to enable it".to_string()
            }
            Error::OutsideLoop => "break or continue outside a loop".to_string(),
            Error::WhileLimit => "while exceeded 65536 iterations".to_string(),
            Error::Budget => "Assembly exceeded its work budget".to_string(),
            Error::Encoding(message) => message,
            Error::FloatResult => {
                "Expression evaluates to a float, use round() to convert it to an integer"
                    .to_string()
            }
            Error::FloatBitwiseOp => {
                "Bitwise and shift operators require integer operands".to_string()
            }
            Error::ExpectedInteger => "Expected an integer operand".to_string(),
            Error::Arithmetic(gazm_ir::ArithmeticError::DivisionByZero) => {
                "Integer division by zero".to_string()
            }
            Error::Arithmetic(gazm_ir::ArithmeticError::DivisionOverflow) => {
                "Integer division overflow".to_string()
            }
            Error::Range(Format::Relative8, val) => return super::branch_error(asm, node, val),
            Error::Range(format, val) => {
                let dest_type = match format {
                    Format::Byte => "i8 or u8",
                    Format::UnsignedByte => "u8",
                    Format::SignedByte | Format::Relative8 => "i8",
                    Format::WordLe | Format::WordBe => "i16 or u16",
                    Format::LongBe => "i32 or u32",
                    Format::QuadBe => "i64",
                };
                return asm.binary_error(
                    node,
                    super::BinaryError::DoesNotFit {
                        dest_type: dest_type.to_string(),
                        val,
                    },
                );
            }
            other => format!("Assembly error: {other:?}"),
        };
        asm.make_user_error(message, node, true).into()
    }
}
