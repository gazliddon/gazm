//! A secondary view of shared storage, restricted to reviewed operand sites.
use super::*;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alias {
    pub name: String,
    pub address: u16,
    pub length: usize,
    pub relative_to: Option<String>,
    /// Inclusive instruction addresses. Each range must actually use the view.
    pub ranges: Vec<[u16; 2]>,
}

impl Alias {
    pub(super) fn apply(
        &self,
        a: &mut Analysis,
        used: &mut BTreeSet<String>,
        reserved: &BTreeSet<u16>,
    ) -> Result<(), String> {
        let first = self.address;
        if self.length == 0
            || self.length > 65536 - usize::from(first)
            || self.ranges.is_empty()
            || invalid_symbol(&self.name)
            || !used.insert(self.name.to_lowercase())
        {
            return Err(format!("invalid or duplicate alias {}", self.name));
        }
        let last = first + (self.length - 1) as u16;
        if !(first..=last).all(|v| reserved.contains(&v)) {
            return Err(format!("{} extends outside declared RAM", self.name));
        }
        let base = a
            .names
            .get(&first)
            .ok_or_else(|| format!("missing base name for {}", self.name))?;
        if let Some(anchor) = &self.relative_to {
            let (&addr, _) = a
                .names
                .iter()
                .find(|(_, n)| *n == anchor)
                .ok_or_else(|| format!("unknown alias anchor {anchor}"))?;
            let delta = i32::from(first) - i32::from(addr);
            let op = if delta < 0 { "-" } else { "+" };
            writeln!(a.source, "{} equ {anchor} {op} {}", self.name, delta.abs()).unwrap();
        } else {
            writeln!(a.source, "{} equ {base}", self.name).unwrap();
        }
        for &[lo, hi] in &self.ranges {
            if lo > hi || !a.code.contains_key(&lo) || !a.code.contains_key(&hi) {
                return Err(format!("invalid instruction range for {}", self.name));
            }
            let mut hits = 0;
            for (&pc, &i) in a.code.range(lo..=hi) {
                let Some((addr, r)) = reference(i) else {
                    continue;
                };
                if !(first..=last).contains(&addr)
                    || !matches!(
                        r.access,
                        Access::Read
                            | Access::Write
                            | Access::Modify
                            | Access::Pointer
                            | Access::IndexedPointer
                    )
                {
                    continue;
                }
                let mut expr = self.name.clone();
                if addr != first {
                    expr.push_str(&format!(" + {}", addr - first));
                }
                if a.alias_operands.insert(pc, expr).is_some() {
                    return Err(format!("overlapping aliases at ${pc:04x}"));
                }
                a.grid_operands.remove(&pc);
                hits += 1;
            }
            if hits == 0 {
                return Err(format!("unused alias {} at ${lo:04x}", self.name));
            }
        }
        Ok(())
    }
}
