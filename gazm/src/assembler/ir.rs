//! Standalone and differential assembly paths. Lower before the normal sizer binds any addresses.
//! The verifier can consult the old plan, but IR layout and encoding cannot.
use super::{Assembler, AssemblyPlan};
use crate::{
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

pub(super) enum Target {
    Z80(Z80),
    M6800(M6800),
    M6809(M6809),
}
impl Instruction for Target {
    type State = Option<u8>;
    fn select(&self, ctx: &Context<'_>, state: &mut Self::State) -> Result<Option<Self>, Error> {
        match self {
            Self::Z80(_) => Ok(None),
            Self::M6800(i) => Ok(i.select(ctx, &mut ())?.map(Self::M6800)),
            Self::M6809(i) => Ok(i.select(ctx, state)?.map(Self::M6809)),
        }
    }
    fn size(&self) -> usize {
        match self {
            Self::Z80(i) => i.size(),
            Self::M6800(i) => i.size(),
            Self::M6809(i) => i.size(),
        }
    }
    fn encode(&self, ctx: &Context<'_>, out: &mut Vec<u8>) -> Result<(), Error> {
        match self {
            Self::Z80(i) => i.encode(ctx, out),
            Self::M6800(i) => i.encode(ctx, out),
            Self::M6809(i) => i.encode(ctx, out),
        }
    }
}
type Module = Program<AstNodeId, Target>;
use crate::frontend::MsgPart;
use std::path::PathBuf;
mod output;
pub(super) use output::emit;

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
    labels: HashMap<SymbolScopeId, Label>,
    sections: HashMap<String, u32>,
}

struct Lower<'a> {
    asm: &'a Assembler,
    tree: &'a Ast,
    slots: Vec<u32>,
    symbols: Vec<SymbolScopeId>,
    actions: Vec<Action>,
    active: Vec<AstNodeId>,
    scope: u64,
    labels: HashMap<SymbolScopeId, Label>,
    sections: HashMap<String, u32>,
    module: Module,
}

impl Lower<'_> {
    fn label(&mut self, id: SymbolScopeId) -> Result<Label, String> {
        if let Some(&label) = self.labels.get(&id) {
            return Ok(label);
        }
        let label = self.module.label().map_err(|e| format!("{e:?}"))?;
        self.labels.insert(id, label);
        Ok(label)
    }

    fn value(&mut self, node: AstNodeRef) -> Result<Value, String> {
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
        let reader = self.asm.get_symbols().get_reader(self.scope);
        let term = match &node.value().item {
            Call(name) if name == "sizeof" => Term::Push(Value::Constant(
                self.asm
                    .eval_node(node, self.scope)
                    .map_err(|e| e.to_string())?,
            )),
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
            Label(def) => {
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
                    terms.push(Term::Push(Value::Binding(*slot)));
                    return Ok(());
                }
                Term::Push(match symbol.value {
                    Some(n) => Value::Constant(n),
                    None => Value::Address(self.label(symbol.symbol_id)?),
                })
            }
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
        use AstNodeKind::*;
        let op = match &node.value().item {
            TokenizedFile(..) | Block => {
                self.module.push(node.id(), Op::Marker);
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
            Import | StructDef(_) => Op::Marker,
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
            TargetSpecific(CpuSpecific::Cpu6800(NodeKind6800::OpCode(id, mode))) => {
                let arg = node.first_child().map(|n| self.value(n)).transpose()?;
                let ins = M6800::new(*id, matches!(mode, Mode6800::Extended(true)), arg)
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
                        }
                    }
                    _ => return Err("unexpected 6809 operand".into()),
                };
                Op::Instruction(Target::M6809(ins))
            }
            LiteralBytes(bytes) => Op::Bytes(bytes.clone()),
            EmitString(text) => Op::Bytes(text.as_bytes().into()),
            EmitBytes(_) | EmitWords(_) => {
                let format = match (&node.value().item, self.asm.opts.cpu.endianness()) {
                    (EmitBytes(_), _) => Format::Byte,
                    (_, crate::cpukind::Endianness::Big) => Format::WordBe,
                    _ => Format::WordLe,
                };
                let values = node
                    .children()
                    .map(|child| self.value(child))
                    .collect::<Result<Box<[_]>, _>>()?;
                Op::Data(format, values)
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
        self.module.push(node.id(), op);
        Ok(())
    }
}

pub(super) fn lower(asm: &Assembler, tree: &Ast) -> Result<Lowered, String> {
    let mut lower = Lower {
        asm,
        tree,
        slots: Vec::new(),
        symbols: Vec::new(),
        actions: Vec::new(),
        active: Vec::new(),
        scope: asm.get_symbols().get_root_scope_id(),
        labels: HashMap::new(),
        sections: HashMap::new(),
        module: Module::default(),
    };
    lower.lower(tree.tree.root())?;
    Ok(Lowered {
        module: lower.module,
        symbols: lower.symbols,
        actions: lower.actions,
        sections: lower.sections,
        labels: lower.labels,
    })
}

pub(super) fn verify(
    layout: &gazm_ir::Layout<AstNodeId, Target>,
    asm: &Assembler,
    tree: &Ast,
    plan: &AssemblyPlan,
) -> Result<(), String> {
    use AstNodeKind::*;
    let mut mismatch = None;
    let mut expected = plan.iter().filter_map(|(entry, fixup)| {
        let kind = fixup.unwrap_or(&tree.tree.get(entry.node_id)?.value().item);
        matches!(
            kind,
            TargetSpecific(_) | LiteralBytes(_) | EmitBytes(_) | EmitWords(_) | EmitString(_)
        )
        .then_some((entry.node_id, entry.pc))
    });
    let binary = asm.get_binary();
    layout
        .emit(|id, pc, bytes| {
            let previous = expected.next();
            if previous != Some((id, pc)) {
                mismatch = Some(format!(
                    "expected {previous:?}, IR selected {id:?} at ${pc:04X}"
                ));
                return Err(Error::SizeMismatch);
            }
            if let Some((offset, byte)) = bytes
                .iter()
                .enumerate()
                .find(|(i, b)| binary.data.get(pc + i) != Some(*b))
            {
                let addr = pc + offset;
                mismatch = Some(format!(
                    "at ${addr:04X} IR emitted ${byte:02X}, original byte {:?}",
                    binary.data.get(addr)
                ));
                return Err(Error::SizeMismatch);
            }
            Ok(())
        })
        .map_err(|e| {
            format!(
                "IR verification at {:?}: {}",
                tree.tree.get(e.source).map(|n| n.value().pos),
                mismatch.unwrap_or_else(|| format!("{:?}", e.error))
            )
        })?;
    if expected.next().is_some() || layout.end_pc() != binary.get_write_address() {
        return Err("IR and legacy layout have different lengths".into());
    }
    Ok(())
}
