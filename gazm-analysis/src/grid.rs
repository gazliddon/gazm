//! Row-major views of named RAM blocks. Only reviewed instruction sites
//! use pre-decremented bases or rewrite immediate operands.
use super::*;
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    pub region: String,
    pub width_name: String,
    pub width: u16,
    pub rows: u16,
    #[serde(default)]
    pub before_row: Vec<u16>,
    #[serde(default)]
    pub linear: Vec<u16>,
    #[serde(default)]
    pub counts: Vec<u16>,
    #[serde(default)]
    pub last_indices: Vec<u16>,
}
impl Grid {
    fn span(&self, rows: u32) -> String {
        if rows == 1 {
            self.width_name.clone()
        } else {
            format!("{rows} * {}", self.width_name)
        }
    }
    pub(super) fn apply(
        &self,
        start: u16,
        length: usize,
        explicit: &BTreeSet<u16>,
        a: &mut Analysis,
        operands: &mut BTreeMap<u16, String>,
    ) -> Result<(), String> {
        let w = u32::from(self.width);
        let cells = w * u32::from(self.rows);
        if cells == 0 || cells as usize > length {
            return Err(format!("invalid grid dimensions for {}", self.region));
        }

        let mut overrides = BTreeSet::new();
        for &pc in self.linear.iter().chain(&self.before_row) {
            if !overrides.insert(pc) {
                return Err(format!("duplicate grid site at ${pc:04x}"));
            }
        }
        for (&addr, refs) in a.refs.range(start..=(u32::from(start) + cells - 1) as u16) {
            let offset = u32::from(addr - start);
            for r in refs {
                let pc = r.from;
                if !matches!(r.access, Access::Read | Access::Write | Access::Modify) {
                    continue;
                }
                if self.linear.contains(&pc) {
                    overrides.remove(&pc);
                    if offset != 0
                        && !explicit.contains(&addr)
                        && a.names[&addr].starts_with("table_")
                    {
                        operands.insert(pc, format!("{} + ${offset:03x}", self.region));
                    }
                    continue;
                }
                let before = self.before_row.contains(&pc);
                if before {
                    if !r.indexed || (offset + 1) % w != 0 || offset + 1 >= cells {
                        return Err(format!(
                            "expected indexed operand one byte before a row at ${pc:04x}"
                        ));
                    }
                    overrides.remove(&pc);
                }
                // Keep explicitly named cells and the original base.
                if offset == 0 || explicit.contains(&addr) {
                    continue;
                }
                let pos = offset + u32::from(before);
                let mut expr = self.region.clone();
                if pos >= w {
                    expr.push_str(&format!(" + {}", self.span(pos / w)));
                }
                if pos % w != 0 {
                    expr.push_str(&format!(" + {}", pos % w));
                }
                if before {
                    expr.push_str(" - 1");
                }
                operands.insert(pc, expr);
            }
        }
        if let Some(pc) = overrides.first() {
            return Err(format!("no matching grid access at ${pc:04x}"));
        }
        for (list, last) in [(&self.counts, false), (&self.last_indices, true)] {
            for &pc in list {
                let i = a
                    .code
                    .get(&pc)
                    .filter(|i| i.mode == Mode::Immediate && !i.undocumented)
                    .ok_or_else(|| format!("expected immediate at ${pc:04x}"))?;
                let n = u32::from(i.operand.unwrap()) + u32::from(last);
                if n == 0
                    || n > w * u32::from(self.rows)
                    || n % w != 0
                    || a.immediates.contains_key(&pc)
                    || a.vector_operands.contains_key(&pc)
                {
                    return Err(format!("invalid or conflicting grid count at ${pc:04x}"));
                }
                let mut expr = self.span(n / w);
                if last {
                    expr.push_str(" - 1");
                }
                a.immediates.insert(pc, expr);
            }
        }
        Ok(())
    }
}
