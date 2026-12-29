//! Per-file work. The worker has no assembler, project symbol IDs or PC.
//! Keep scope-bearing nodes, unresolved uses and source anchors in an indexed
//! skeleton. Lower instruction operands and data to two contiguous arrays.
//! An Input consumes the next use below that anchor in the current instance.
use super::{AstNodeKind as Kind, CpuSpecific, NodeId};
use crate::{
    cpu6809::frontend::NodeKind6809,
    cpukind::{CpuKind, Endianness},
    semantic::{AstNodeRef, AstTree},
};
use gazm_ir::{BinaryOp, Builtin, Format};
use smallvec::SmallVec;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub(crate) enum Code {
    Instruction(CpuSpecific),
    Data(Format),
    Reserve(u8),
    Origin,
    Copy,
    Fill(Format),
}
impl Code {
    pub(crate) fn word_aligned(&self) -> bool {
        matches!(
            self,
            Self::Data(Format::WordBe | Format::WordLe | Format::LongBe | Format::QuadBe)
                | Self::Reserve(2 | 4)
                | Self::Fill(Format::WordBe | Format::LongBe)
        )
    }
}
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub(crate) enum Atom {
    Integer(i64),
    Float(f64),
    Pc,
    Input,
    Binary(BinaryOp),
    Negate,
    Call(Builtin),
    End,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Default, PartialEq, Clone)]
pub(crate) struct Program {
    // Each end offset is the start of the next operation's operands.
    ops: Vec<(Code, u32)>,
    atoms: Vec<Atom>,
}

impl Program {
    pub(super) fn arena_bytes(&self) -> usize {
        self.ops.capacity() * std::mem::size_of::<(Code, u32)>()
            + self.atoms.capacity() * std::mem::size_of::<Atom>()
    }

    pub(super) fn validate(&self, nodes: usize) -> Option<()> {
        if self.ops.len() > nodes {
            return None;
        }
        let mut last = 0;
        for (code, end) in &self.ops {
            if *end < last {
                return None;
            }
            if let Code::Instruction(cpu) = code {
                super::disk_cache::validate_instruction(cpu)?;
            }
            last = *end;
        }
        (last as usize == self.atoms.len()).then_some(())
    }

    pub(crate) fn get(&self, index: u32) -> Option<(&Code, &[Atom])> {
        let i = index as usize;
        let (code, end) = self.ops.get(i)?;
        let start = if i == 0 {
            0
        } else {
            self.ops[i - 1].1 as usize
        };
        Some((code, self.atoms.get(start..*end as usize)?))
    }
}

// Unsupported expressions remain in the skeleton for the regular binder.
// In particular, sizeof needs the project's struct definitions.
#[derive(Default)]
struct Operands {
    uses: SmallVec<[NodeId; 4]>,
    removed: u32,
}

impl Operands {
    fn expression(&mut self, node: AstNodeRef, out: &mut Vec<Atom>) -> Option<()> {
        use Kind::*;
        self.removed += 1;
        let atom = match &node.value().item {
            Label(_) | LocalLabel(_) => {
                self.uses.push(node.id());
                self.removed -= 1;
                Atom::Input
            }
            Pc => Atom::Pc,
            Num(n, _) => Atom::Integer(*n),
            Fnum(n, _) => Atom::Float(*n),
            TargetSpecific(CpuSpecific::Cpu6809(NodeKind6809::RegisterSet(regs))) => {
                Atom::Integer(crate::cpu6809::ir::mask(regs) as i64)
            }
            PostFixExpr => {
                for child in node.children() {
                    self.expression(child, out)?;
                }
                return Some(());
            }
            UnaryTerm => {
                let mut args = node.children();
                if !matches!(args.next()?.value().item, Sub) {
                    return None;
                }
                self.removed += 1;
                self.expression(args.next()?, out)?;
                Atom::Negate
            }
            Call(name) => {
                let f = Builtin::lookup(name)?;
                if node.children().count() != f.arity() {
                    return None;
                }
                for child in node.children() {
                    self.expression(child, out)?;
                }
                Atom::Call(f)
            }
            other => Atom::Binary(other.binary_operator()?.1),
        };
        out.push(atom);
        Some(())
    }
}

pub(super) fn lower(tree: &mut AstTree, cpu: CpuKind) {
    use Kind::*;
    let count = tree.nodes().len();
    let mut program = Program {
        ops: Vec::with_capacity(count / 3),
        atoms: Vec::with_capacity(count),
    };
    // Only instruction and data operands are removed. No candidate statement
    // can contain another candidate statement.
    for id in tree.ids() {
        let code = match &tree.value(id).item {
            TargetSpecific(CpuSpecific::Cpu6809(NodeKind6809::RegisterSet(_))) => continue,
            TargetSpecific(cpu) => Code::Instruction(cpu.clone()),
            EmitBytes(_) => Code::Data(Format::Byte),
            EmitWords(_) => Code::Data(if cpu.endianness() == Endianness::Big {
                Format::WordBe
            } else {
                Format::WordLe
            }),
            EmitLongs(_) => Code::Data(Format::LongBe),
            EmitQuads(_) => Code::Data(Format::QuadBe),
            ReserveBytes => Code::Reserve(1),
            ReserveWords => Code::Reserve(2),
            ReserveLongs => Code::Reserve(4),
            GrabMem => Code::Copy,
            Org => Code::Origin,
            Fill | DcbFill(1) => Code::Fill(Format::UnsignedByte),
            DcbFill(2) => Code::Fill(Format::WordBe),
            DcbFill(4) => Code::Fill(Format::LongBe),
            _ => continue,
        };
        let mut operands = Operands::default();
        let start = program.atoms.len();
        let Some(node) = tree.get(id) else { continue };
        if node
            .children()
            .try_for_each(|child| {
                operands.expression(child, &mut program.atoms)?;
                program.atoms.push(Atom::End);
                Some(())
            })
            .is_none()
        {
            program.atoms.truncate(start);
            continue;
        }
        // Detach the former operand subtrees, then retain only the name
        // references in postfix order. finish_parse preserves insertion order.
        if operands.removed != 0 {
            while let Some(child) = tree.get(id).and_then(|n| n.first_child()) {
                tree.detach(child.id());
            }
            for use_id in operands.uses {
                tree.detach(use_id);
                tree.append_detached(id, use_id);
            }
        }
        let index = program.ops.len() as u32;
        program.ops.push((code, program.atoms.len() as u32));
        tree.value_mut(id).item = FileOp {
            index,
            folded: operands.removed,
        };
    }
    tree.finish_parse();
    tree.program = Some(Box::new(program));
}

// Each chunk owns a disjoint operation range. Join in source order regardless
// of worker completion order. No expression or input can cross a chunk.
pub(super) fn merge(parts: &mut [AstTree]) -> Program {
    let mut result = Program::default();
    let programs = parts.iter().filter_map(|p| p.program.as_ref());
    result
        .ops
        .reserve(programs.clone().map(|p| p.ops.len()).sum());
    result.atoms.reserve(programs.map(|p| p.atoms.len()).sum());
    for part in parts {
        let Some(mut program) = part.program.take() else {
            continue;
        };
        let base = result.ops.len() as u32;
        let offset = result.atoms.len() as u32;
        if base != 0 {
            for id in part.ids() {
                if let Kind::FileOp { index, .. } = &mut part.value_mut(id).item {
                    *index += base;
                }
            }
        }
        for (_, end) in &mut program.ops {
            *end += offset;
        }
        result.ops.append(&mut program.ops);
        result.atoms.append(&mut program.atoms);
    }
    result
}
