//! Measurements belong to a single test input. A PC may be visited many
//! times with different branch costs, operands or direct-page settings.
use super::{cpu::Execution, *};
use crate::{assembler::Assembler, cpukind::CpuKind};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Default)]
pub(super) struct Sample {
    count: usize,
    cycles: usize,
    min: usize,
    max: usize,
    page: Option<u8>,
}

impl Sample {
    pub(super) fn record(&mut self, cycles: usize, page: u8) {
        if self.count == 0 {
            self.min = cycles;
            self.page = Some(page);
        }
        if self.page != Some(page) {
            self.page = None;
        }
        self.count += 1;
        self.cycles += cycles;
        self.min = self.min.min(cycles);
        self.max = self.max.max(cycles);
    }
}

#[derive(serde::Serialize)]
pub(crate) struct Hotspot {
    pub pc: u16,
    pub hits: usize,
    pub cycles: usize,
    pub min_cycles: usize,
    pub max_cycles: usize,
    pub file: Option<PathBuf>,
    /// One-based line, like the CLI diagnostics.
    pub line: Option<usize>,
    pub source: Option<String>,
    pub suggestion: Option<String>,
}

// Only suggest alternatives with a known equivalent addressing mode.
// Never rewrite code. Relocation, timing constraints and other input paths
// may invalidate a saving observed in this particular run.
fn suggestion(cpu: CpuKind, pc: u16, bytes: &[u8], page: Option<u8>) -> Option<String> {
    let (&op, operand) = bytes.split_first()?;
    let cpu9 = cpu == CpuKind::Cpu6809;
    let short = match (cpu9, op, operand) {
        (true, 0x16, [hi, lo]) => Some(("BRA", 3, hi, lo)),
        (true, 0x17, [hi, lo]) => Some(("BSR", 3, hi, lo)),
        (true, 0x10, [0x22..=0x2f, hi, lo]) => Some(("short conditional branch", 4, hi, lo)),
        _ => None,
    };
    if let Some((name, len, hi, lo)) = short {
        let target = pc
            .wrapping_add(len)
            .wrapping_add(u16::from_be_bytes([*hi, *lo]));
        let offset = target.wrapping_sub(pc.wrapping_add(2)) as i16;
        if i8::try_from(offset).is_ok() {
            return Some(format!(
                "Target ${target:04X} is in short range. Try {name} and recheck layout and timing."
            ));
        }
    }
    // A mask bit in the upper nibble denotes a 16-bit register.
    if cpu9 && matches!(op, 0x34..=0x37) {
        if let [mask] = operand {
            if mask.count_ones() > 1 {
                let bytes = mask.count_ones() + (mask >> 4).count_ones();
                return Some(format!("Transfers {bytes} stack bytes per visit. Check which registers callers need preserved before changing the mask."));
            }
        }
    }
    // LDA/B, STA/B and the unprefixed extended 16-bit loads/stores.
    if let [hi, _] = operand {
        if matches!(op, 0xb6 | 0xb7 | 0xbe | 0xbf | 0xf6 | 0xf7 | 0xfe | 0xff)
            || (cpu9 && matches!(op, 0xfc | 0xfd))
        {
            if cpu9 && page == Some(*hi) {
                return Some(format!("DP was ${hi:02X} on every visit. Consider direct addressing if all callers guarantee this page."));
            }
            if !cpu9 && *hi == 0 {
                return Some("Operand fits page zero. Consider direct addressing.".into());
            }
        }
    }
    None
}

pub(super) fn rows(asm: &Assembler, exec: &Execution) -> Vec<Hotspot> {
    let Some(samples) = &exec.profile else {
        return vec![];
    };
    let mut rows: BTreeMap<_, _> = samples
        .iter()
        .map(|(&pc, s)| {
            (
                pc,
                Hotspot {
                    pc,
                    hits: s.count,
                    cycles: s.cycles,
                    min_cycles: s.min,
                    max_cycles: s.max,
                    file: None,
                    line: None,
                    source: None,
                    suggestion: None,
                },
            )
        })
        .collect();
    // Walk the source map once, even when a large routine touches thousands of PCs.
    for m in &asm.asm_out.source_map.mappings {
        if m.item_type != grl_sources::ItemType::OpCode || m.mem_range.is_empty() {
            continue;
        }
        let Ok(pc) = u16::try_from(m.mem_range.start) else {
            continue;
        };
        let Some(row) = rows.get_mut(&pc) else {
            continue;
        };
        let Ok(file) = asm.sources().get_source_file_from_id(m.file_id) else {
            continue;
        };
        row.file = Some(file.file.clone());
        row.line = Some(m.line + 1);
        row.source = file.get_line(m.line).map(|s| s.trim().to_owned());
        let Some(bytes) = asm.get_binary().data.get(m.mem_range.clone()) else {
            continue;
        };
        if exec.bus.bytes.get(m.mem_range.clone()) == Some(bytes)
            && !exec
                .bus
                .writes
                .range(pc..)
                .next()
                .is_some_and(|(&a, _)| usize::from(a) < m.mem_range.end)
        {
            row.suggestion = suggestion(asm.opts.cpu, pc, bytes, samples[&pc].page);
        }
    }
    let mut rows = rows.into_values().collect::<Vec<_>>();
    rows.sort_by_key(|r| (std::cmp::Reverse(r.cycles), r.pc));
    rows
}

pub(crate) struct Observation {
    pub cycles: usize,
    pub failure: Option<String>,
    pub rows: Vec<Hotspot>,
}

/// Run only the named, isolated test. Never invoke the machine runner,
/// create a failed-test file, or write project binaries from the editor.
pub(crate) fn observe(asm: &Assembler, name: &str) -> Result<Observation> {
    ensure!(
        matches!(asm.opts.cpu, CpuKind::Cpu6809 | CpuKind::Cpu6800),
        "Profiling supports 6809 and 6800"
    );
    super::suite::check_flat(asm)?;
    let target = asm.opts.target_name.as_deref().unwrap_or("main");
    let root = glob::Pattern::escape(&asm.cwd.to_string_lossy());
    let pattern = format!("{root}/{}", suite::test_pattern(target)?);
    let (cases, _) = suite::load_cases(&pattern)?;
    let test = cases
        .into_iter()
        .find(|test| test.name == name)
        .with_context(|| format!("No test named {name} in {pattern}"))?;
    let mut exec = Execution::new(&asm.get_binary().data);
    exec.profile = Some(BTreeMap::new());
    let failure = test
        .execute(asm, &mut exec, false)
        .err()
        .map(|e| format!("{e:#}"));
    Ok(Observation {
        cycles: exec.cycles,
        failure,
        rows: rows(asm, &exec),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use CpuKind::{Cpu6800, Cpu6809};

    #[test]
    fn branch_range_is_relative_to_the_short_instruction() {
        for (delta, fits) in [(-130i16, false), (-129, true), (126, true), (127, false)] {
            let [hi, lo] = delta.to_be_bytes();
            assert_eq!(
                suggestion(Cpu6809, 0xfffe, &[0x16, hi, lo], None).is_some(),
                fits
            );
        }
        assert!(suggestion(Cpu6809, 0x1000, &[0x10, 0x26, 0, 4], None).is_some());
        assert!(suggestion(Cpu6800, 0x1000, &[0x16, 0, 4], None).is_none());
    }

    #[test]
    fn hints_depend_on_cpu_and_all_observations() {
        let mut sample = Sample::default();
        sample.record(5, 0x10);
        let code = &[0xb6, 0x10, 0];
        assert!(suggestion(Cpu6809, 0, code, sample.page).is_some());
        assert!(suggestion(Cpu6800, 0, code, sample.page).is_none());
        assert!(suggestion(Cpu6800, 0, &[0xb6, 0, 1], None).is_some());
        sample.record(6, 0);
        sample.record(5, 0x10);
        assert!(suggestion(Cpu6809, 0, code, sample.page).is_none());
        assert_eq!((sample.min, sample.max, sample.cycles), (5, 6, 16));
        assert!(suggestion(Cpu6809, 0, &[0x34, 0x16], None)
            .unwrap()
            .contains("4 stack bytes"));
    }
}
