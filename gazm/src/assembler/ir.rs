//! Differential Z80 path. Lower before the normal sizer binds any addresses.
//! The verifier can consult the old plan, but IR layout and encoding cannot.
use super::{Assembler, AssemblyPlan};
use crate::{
    cpu_z80::{frontend::NodeKindZ80, ir::Z80},
    frontend::{AstNodeKind, CpuSpecific, LabelDefinition},
    gazmsymbols::SymbolScopeId,
    semantic::{Ast, AstNodeId, AstNodeRef},
};

use gazm_ir::{Error, Format, Label, Op, Program, Term, Value};
use std::collections::HashMap;

type Module = Program<AstNodeId, Z80>;

struct Lower<'a> {
    asm: &'a Assembler,
    scope: u64,
    labels: HashMap<SymbolScopeId, Label>,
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

    fn lower(&mut self, node: AstNodeRef) -> Result<(), String> {
        use AstNodeKind::*;
        let op = match &node.value().item {
            TokenizedFile(..) | Block => {
                for child in node.children() {
                    self.lower(child)?;
                }
                return Ok(());
            }
            ScopeId(id) => {
                self.scope = *id;
                return Ok(());
            }
            AssignmentFromPc(LabelDefinition::Scoped(id)) if node.first_child().is_none() => {
                Op::Label(self.label(*id)?)
            }
            Org | ReserveBytes | ReserveWords | ReserveLongs => {
                let n = self
                    .asm
                    .eval_first_arg(node, self.scope)
                    .map_err(|e| e.to_string())?
                    .0;
                let n = usize::try_from(n).map_err(|_| "negative origin or reservation")?;
                match node.value().item {
                    Org => Op::Origin(n),
                    ReserveWords => Op::Reserve(n.checked_mul(2).ok_or("reservation overflow")?),
                    ReserveLongs => Op::Reserve(n.checked_mul(4).ok_or("reservation overflow")?),
                    _ => Op::Reserve(n),
                }
            }
            Repeat { index: None } => {
                let mut children = node.children();
                let count = self
                    .asm
                    .eval_node(children.next().ok_or("missing repeat count")?, self.scope)
                    .map_err(|e| e.to_string())?;
                let count = usize::try_from(count).map_err(|_| "negative repeat count")?;
                let start = self.module.body.len();
                if count != 0 {
                    for child in children {
                        self.lower(child)?;
                    }
                }
                let body = self.module.body.split_off(start).into_boxed_slice();
                Op::Repeat { count, body }
            }
            LiteralBytes(bytes) => Op::Bytes(bytes.clone()),
            EmitString(text) => Op::Bytes(text.as_bytes().into()),
            EmitBytes(_) | EmitWords(_) => {
                let format = if matches!(node.value().item, EmitBytes(_)) {
                    Format::Byte
                } else {
                    Format::WordLe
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
                Op::Instruction(Z80 {
                    id: *id,
                    operands: *operands,
                    args,
                })
            }
            // Equates were resolved by semantics. File writes stay with
            // the normal driver so verification never writes a second ROM.
            Assignment(_) | Comment(_) | Doc(_) | BlankLine | WriteBin(_) => return Ok(()),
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

pub(super) fn lower(asm: &Assembler, tree: &Ast) -> Result<Module, String> {
    let mut lower = Lower {
        asm,
        scope: asm.get_symbols().get_root_scope_id(),
        labels: HashMap::new(),
        module: Module::default(),
    };
    lower.lower(tree.tree.root())?;
    Ok(lower.module)
}

pub(super) fn verify(
    layout: &gazm_ir::Layout<AstNodeId, Z80>,
    asm: &Assembler,
    tree: &Ast,
    plan: &AssemblyPlan,
) -> Result<(), String> {
    use AstNodeKind::*;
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
            if expected.next() != Some((id, pc))
                || binary.data.get(pc..pc + bytes.len()) != Some(bytes)
            {
                return Err(Error::SizeMismatch);
            }
            Ok(())
        })
        .map_err(|e| {
            format!(
                "IR verification at {:?}: {:?}",
                tree.tree.get(e.source).map(|n| n.value().pos.clone()),
                e.error
            )
        })?;
    if expected.next().is_some() || layout.end_pc() != binary.get_write_address() {
        return Err("IR and legacy layout have different lengths".into());
    }
    Ok(())
}
