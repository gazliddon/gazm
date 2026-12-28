//! Translate the existing decoder's edges and operand references to portable facts.
use crate::{
    research::{Graph, Instruction, Use},
    Access, Analysis, Mnemonic, Mode,
};
pub fn graph(a: &Analysis) -> Graph {
    use Mnemonic::*;
    let mut g = Graph::new();
    for (&pc, i) in &a.code {
        let mut node = Instruction::default();
        let next = pc.wrapping_add(u16::from(i.size)) as u64;
        match i.mnemonic {
            Rti | Rts => node.exit = Some("return"),
            Jam | Brk => node.exit = Some("trap"),
            Jmp if i.mode == Mode::Indirect => node.exit = Some("indirect jump"),
            Jmp => node.successors.extend(i.operand.map(u64::from)),
            _ => {
                node.successors.push(next);
                if i.mode == Mode::Relative {
                    node.successors.extend(i.operand.map(u64::from))
                }
                if i.mnemonic == Jsr {
                    node.calls.extend(i.operand.map(u64::from))
                }
            }
        }
        g.insert(pc.into(), node);
    }
    for (&addr, refs) in &a.refs {
        for r in refs {
            let kind = match r.access {
                Access::Read => "read",
                Access::Write => "write",
                Access::Modify => "modify",
                Access::Pointer => "pointer",
                Access::PointerHigh => "pointer_high",
                Access::IndexedPointer => "indexed_pointer",
                _ => continue,
            };
            if let Some(i) = g.get_mut(&u64::from(r.from)) {
                i.accesses.push(Use {
                    base: addr.into(),
                    kind,
                    indexed: r.indexed,
                })
            }
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{research::summarize, Project};
    #[test]
    fn branch_call_and_indexed_modify() {
        // INC $4000,X / BNE start / JSR $2009 / RTS / RTS
        let image = [0xfe, 0, 0x40, 0xd0, 0xfb, 0x20, 9, 0x20, 0x60, 0x60];
        let p = Project {
            entries: vec![0x2000],
            ..Default::default()
        };
        let g = graph(&p.analyze(0x2000, &image).unwrap());
        let r = summarize(&g, 0x2000, 64);
        assert_eq!(r.visited.len(), 4);
        assert_eq!(r.backward_edges, [(0x2003, 0x2000)]);
        assert_eq!(r.calls[&0x2005], [0x2009]);
        assert_eq!(summarize(&g, 0x2009, 64).callers, [0x2005]);
        assert_eq!(r.exits[&0x2008], "return");
        let operand = &g[&0x2000].accesses[0];
        assert_eq!(
            (operand.base, operand.kind, operand.indexed),
            (0x4000, "modify", true)
        );
    }
}

/// Conservative direct register use. A write may be restored later.
#[derive(serde::Serialize, Default)]
pub struct Effects {
    pub registers_read: std::collections::BTreeSet<char>,
    pub registers_written: std::collections::BTreeSet<char>,
    pub memory_reads: std::collections::BTreeSet<String>,
    pub memory_writes: std::collections::BTreeSet<String>,
    pub scope: &'static str,
}
pub fn effects(a: &Analysis, graph: &Graph, r: &crate::research::Routine) -> Effects {
    use Mnemonic::*;
    let mut out=Effects{scope:"Direct A/X/Y use and operand bases, including shared tails. Excludes callees, flags, stack and effective indirect addresses. Verify live inputs and preserved registers manually.",..Default::default()};
    for pc in &r.visited {
        let i = a.code[&(*pc as u16)];
        let (read, write) = match i.mnemonic {
            Lda | Pla => ("", "A"),
            Ldx | Tsx => ("", "X"),
            Ldy => ("", "Y"),
            Sta | Cmp | Bit | Pha => ("A", ""),
            Stx | Cpx | Txs | Shx => ("X", ""),
            Sty | Cpy | Shy => ("Y", ""),
            Tax => ("A", "X"),
            Tay => ("A", "Y"),
            Txa => ("X", "A"),
            Tya => ("Y", "A"),
            Inx | Dex => ("X", "X"),
            Iny | Dey => ("Y", "Y"),
            Adc | Sbc | And | Ora | Eor | Slo | Rla | Sre | Rra | Isc | Anc | Alr | Arr => {
                ("A", "A")
            }
            Asl | Lsr | Rol | Ror if i.mode == Mode::Accumulator => ("A", "A"),
            Dcp => ("A", ""),
            Axs => ("AX", "X"),
            Sax | Ahx | Tas => ("AX", ""),
            Xaa => ("AX", "A"),
            Lax | Las => ("", "AX"),
            _ => ("", ""),
        };
        out.registers_read.extend(read.chars());
        out.registers_written.extend(write.chars());
        match i.mode {
            Mode::AbsoluteX | Mode::ZeroPageX | Mode::IndirectX => {
                out.registers_read.insert('X');
            }
            Mode::AbsoluteY | Mode::ZeroPageY | Mode::IndirectY => {
                out.registers_read.insert('Y');
            }
            _ => (),
        }
        for u in &graph[pc].accesses {
            let base = u.base as u16;
            let name = a
                .alias_operands
                .get(&(*pc as u16))
                .map(|alias| {
                    if u.kind == "pointer_high" {
                        format!("{alias} + 1")
                    } else {
                        alias.clone()
                    }
                })
                .or_else(|| a.names.get(&base).cloned())
                .unwrap_or_else(|| format!("${base:04X}"));
            if u.kind != "write" {
                out.memory_reads.insert(name.clone());
            }
            if matches!(u.kind, "write" | "modify") {
                out.memory_writes.insert(name);
            }
        }
    }
    out
}
