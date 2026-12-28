//! Lossless source shorthand for unrolled absolute loads and stores.
//! Never collapse the decoded graph or change the original xrefs.
use super::*;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repeat {
    pub start: u16,
    pub count: u16,
    pub index: String,
    pub bases: Vec<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct Run {
    pub start: u16,
    pub count: u16,
    pub strides: Vec<u16>,
}
impl Run {
    pub fn instructions(&self) -> usize {
        self.strides.len() * self.count as usize
    }
}

fn eligible(i: &Decoded) -> bool {
    !i.undocumented
        && matches!(i.mnemonic, Mnemonic::Lda | Mnemonic::Sta)
        && matches!(i.mode, Mode::Absolute | Mode::AbsoluteX | Mode::AbsoluteY)
        && i.size == 3
}

impl Project {
    // Every interior label (including a branch target), comment or entry
    // breaks a run. The first opcode keeps its label and documentation.
    fn run_at(&self, a: &Analysis, start: u16, width: usize) -> Option<Run> {
        if !(1..=4).contains(&width) {
            return None;
        }
        let mut strides = Vec::new();
        let mut count = 0u16;
        'rows: for row in 0..256u16 {
            for col in 0..width {
                let delta = 3 * (row as usize * width + col);
                let Some(pc) = start.checked_add(delta as u16) else {
                    break 'rows;
                };
                let Some(i) = a.code.get(&pc).filter(|i| eligible(i)) else {
                    break 'rows;
                };
                if pc != start
                    && (a.names.contains_key(&pc)
                        || self.comments.iter().any(|c| c.address == pc)
                        || self.entries.contains(&pc))
                {
                    break 'rows;
                }
                if row == 0 {
                    continue;
                }
                let first = &a.code[&(start + 3 * col as u16)];
                if first.opcode != i.opcode {
                    break 'rows;
                }
                let Some(diff) = i.operand?.checked_sub(first.operand?).filter(|&n| n > 0) else {
                    break 'rows;
                };
                if row == 1 {
                    strides.push(diff);
                }
                if strides[col].checked_mul(row) != Some(diff) {
                    break 'rows;
                }
            }
            count += 1;
        }
        (count >= 3).then_some(Run {
            start,
            count,
            strides,
        })
    }

    /// Review only. A progression of addresses does not establish purpose.
    pub fn repeat_candidates(&self, a: &Analysis) -> Vec<Run> {
        let mut results = Vec::new();
        let mut next = 0usize;
        for (&pc, i) in &a.code {
            if (pc as usize) < next || !eligible(i) || a.repeat_sites.contains_key(&pc) {
                continue;
            }
            for width in 1..=4 {
                if let Some(run) = self.run_at(a, pc, width) {
                    if a.repeat_sites
                        .range(pc..)
                        .next()
                        .is_some_and(|(&other, _)| ((other - pc) as usize) < 3 * run.instructions())
                    {
                        continue;
                    }
                    next = pc as usize + 3 * run.instructions();
                    results.push(run);
                    break;
                }
            }
        }
        results.sort_by_key(|run| std::cmp::Reverse(run.instructions() - run.strides.len()));
        results
    }

    pub(super) fn prepare_repeats(
        &self,
        a: &mut Analysis,
        used: &BTreeSet<String>,
    ) -> Result<BTreeMap<u16, (usize, String)>, String> {
        let mut blocks = BTreeMap::new();
        for r in &self.repeats {
            let err = || {
                format!("invalid repeat at ${:04x}: check count, symbols, opcodes, stride and interior labels/comments",r.start)
            };
            let width = r.bases.len();
            let run = self.run_at(a, r.start, width).ok_or_else(err)?;
            if r.count < 3
                || r.count > run.count
                || invalid_symbol(&r.index)
                || used.contains(&r.index.to_lowercase())
                || matches!(r.index.to_lowercase().as_str(), "x" | "a" | "y")
            {
                return Err(err());
            }
            let mut text = format!("    repeat {}, {} {{\n", r.count, r.index);
            for (col, base) in r.bases.iter().enumerate() {
                let pc = r.start + 3 * col as u16;
                let i = &a.code[&pc];
                let grid = self.grids.iter().find(|g| g.region == *base);
                let ram = self.ram.iter().find(|t| t.name.as_ref() == Some(base));
                let alias = self.aliases.iter().find(|v| v.name == *base);
                let table = self.tables.iter().find(|t| t.name == *base);
                let (addr, len) = if let Some(v) = alias {
                    (v.address, v.length)
                } else if let Some(t) = ram {
                    (t.start, t.length)
                } else if let Some(t) = table {
                    (t.start, t.length)
                } else if let Some(g) = grid {
                    (
                        *self.names.get(base).ok_or_else(err)?,
                        g.rows as usize * g.width as usize,
                    )
                } else {
                    return Err(err());
                };
                let stride = run.strides[col];
                let off = i.operand.unwrap().checked_sub(addr).ok_or_else(err)?;
                if off as usize + stride as usize * (r.count as usize - 1) >= len {
                    return Err(err());
                }
                for row in 0..r.count {
                    let at = pc + 3 * width as u16 * row;
                    if a.repeat_sites.insert(at, r.start).is_some() {
                        return Err(err());
                    }
                    let view = a.alias_operands.get(&at);
                    if alias.is_some() != view.is_some()
                        || view.is_some_and(|v| v.split_whitespace().next() != Some(base.as_str()))
                    {
                        return Err(err());
                    }
                }
                let mut expr = base.clone();
                let mut extra = off;
                if let Some(g) = grid {
                    if off >= g.width {
                        let rows = off / g.width;
                        if rows == 1 {
                            expr.push_str(&format!(" + {}", g.width_name));
                        } else {
                            expr.push_str(&format!(" + {rows} * {}", g.width_name));
                        }
                        extra = off % g.width;
                    }
                }
                if extra > 0 {
                    expr.push_str(&format!(" + {extra}"));
                }
                expr.push_str(&format!(" + {}", r.index));
                if let Some(g) = grid.filter(|g| g.width == stride) {
                    expr.push_str(&format!(" * {}", g.width_name));
                } else if stride != 1 {
                    expr.push_str(&format!(" * {stride}"));
                }
                let op = if i.mnemonic == Mnemonic::Lda {
                    "lda"
                } else {
                    "sta"
                };
                let suffix = match i.mode {
                    Mode::AbsoluteX => ",x",
                    Mode::AbsoluteY => ",y",
                    _ => "",
                };
                writeln!(text, "        {op} {expr}{suffix}").unwrap();
            }
            text.push_str("    }\n");
            blocks.insert(r.start, (3 * width * r.count as usize, text));
        }
        Ok(blocks)
    }
}
