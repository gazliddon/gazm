//! Test blocks live outside the assembled program. Resolve their names against
//! the final symbol table so forward references and sizing are already settled.
use super::cpu::Execution;
use crate::{assembler::Assembler, cpukind::CpuKind};
use anyhow::{bail, ensure, Context, Result};
use emu6809::cpu::{RegEnum, Regs};
use std::{fs, path::Path};

pub struct Case {
    pub name: String,
    pub location: String,
    body: Vec<(usize, String)>,
}
pub fn read(path: &Path) -> Result<Vec<Case>> {
    let mut cases = vec![];
    let mut open: Option<Case> = None;
    for (i, line) in fs::read_to_string(path)?.lines().enumerate() {
        let line = line.split(';').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        let location = format!("{}:{}", path.display(), i + 1);
        if line == "}" {
            cases.push(
                open.take()
                    .with_context(|| format!("{location} unexpected closing brace"))?,
            );
        } else if let Some(case) = open.as_mut() {
            case.body.push((i + 1, line.into()));
        } else {
            let name = line
                .strip_prefix("test ")
                .and_then(|s| s.strip_suffix('{'))
                .map(str::trim)
                .and_then(|s| s.strip_prefix('"'))
                .and_then(|s| s.strip_suffix('"'))
                .filter(|s| !s.trim().is_empty() && !s.contains('"') && !s.starts_with('-'))
                .with_context(|| format!("{location} expected test \"name\" {{"))?;
            open = Some(Case {
                name: name.into(),
                location,
                body: vec![],
            });
        }
    }
    if let Some(case) = open {
        bail!("{} missing closing brace", case.location)
    }
    Ok(cases)
}

fn number(asm: &Assembler, token: &str) -> Result<usize> {
    let t = token.trim();
    if let Some(hex) = t.strip_prefix('$') {
        return Ok(usize::from_str_radix(hex, 16)?);
    }
    if let Some(bits) = t.strip_prefix('%') {
        return Ok(usize::from_str_radix(bits, 2)?);
    }
    if let Ok(v) = t.parse::<usize>() {
        return Ok(v);
    }
    let path = format!("::{}", t.trim_start_matches("::"));
    let value = asm
        .get_symbols()
        .get_symbol_info_from_name(&path)
        .or_else(|_| {
            asm.get_symbols()
                .get_symbol_info_from_name(&path.to_ascii_lowercase())
        })
        .ok()
        .and_then(|s| s.value)
        .with_context(|| format!("Unknown symbol {t}"))?;
    Ok(value.try_into()?)
}

fn addr(asm: &Assembler, token: &str) -> Result<u16> {
    number(asm, token)?
        .try_into()
        .with_context(|| format!("Address out of range {token}"))
}
fn register(cpu: CpuKind, name: &str) -> Result<RegEnum> {
    use RegEnum::*;
    let reg = match name.trim().to_ascii_lowercase().as_str() {
        "sp" => S,
        "sr" => CC,
        s => s
            .parse()
            .map_err(|_| anyhow::anyhow!("Unknown register {name}"))?,
    };
    ensure!(
        cpu == CpuKind::Cpu6809 || matches!(reg, A | B | CC | X | S | PC),
        "{reg} unavailable on 6800"
    );
    Ok(reg)
}
fn reg_name(s: &str) -> Option<&str> {
    s.strip_prefix("reg ").or_else(|| s.strip_prefix('@'))
}

fn check(asm: &Assembler, exec: &Execution, before: &Regs, test: &str) -> Result<()> {
    if let Some(list) = test.strip_prefix("preserved ") {
        for name in list.split(',') {
            let reg = register(asm.opts.cpu, name)?;
            let (expected, actual) = (before.get(&reg), exec.regs.get(&reg));
            ensure!(
                expected == actual,
                "{reg} expected {expected}, got {actual}"
            );
        }
        return Ok(());
    }
    if let Some(list) = test.strip_prefix("writes_only ") {
        let mut ranges = vec![];
        if list != "none" {
            for part in list.split(',') {
                let range = if let Some((start, end)) = part.split_once("..=") {
                    addr(asm, start)?..=addr(asm, end)?
                } else if let Some((start, end)) = part.split_once("..") {
                    addr(asm, start)?..=addr(asm, end)?.checked_sub(1).context("Empty range")?
                } else {
                    let a = addr(asm, part)?;
                    a..=a
                };
                ensure!(!range.is_empty(), "Empty address range {part}");
                ranges.push(range);
            }
        }
        for (a, pc) in &exec.bus.writes {
            ensure!(
                ranges.iter().any(|r| r.contains(a)),
                "Unexpected write to ${a:04X} at PC ${pc:04X}"
            );
        }
        return Ok(());
    }
    let (left, op, right) = ["==", "<=", ">=", "!=", "<", ">"]
        .into_iter()
        .find_map(|op| test.split_once(op).map(|(l, r)| (l.trim(), op, r.trim())))
        .context("Expected a comparison")?;
    let actual = match left {
        "cycles" => exec.cycles,
        "stack_used" => exec.stack_used,
        _ if left.starts_with("word ") => {
            let i = usize::from(addr(asm, &left[5..])?);
            usize::from(u16::from_be_bytes([
                exec.bus.bytes[i],
                exec.bus.bytes[(i + 1) & 0xffff],
            ]))
        }
        _ => {
            if let Some(r) = reg_name(left) {
                usize::from(exec.regs.get(&register(asm.opts.cpu, r)?))
            } else {
                usize::from(exec.bus.bytes[usize::from(addr(asm, left)?)])
            }
        }
    };
    let expected = number(asm, right)?;
    let ok = match op {
        "==" => actual == expected,
        "!=" => actual != expected,
        "<=" => actual <= expected,
        ">=" => actual >= expected,
        "<" => actual < expected,
        _ => actual > expected,
    };
    ensure!(ok, "{left} expected {op} {expected}, got {actual}");
    Ok(())
}

impl Case {
    pub fn execute(&self, asm: &Assembler, exec: &mut Execution, trace: bool) -> Result<()> {
        let mut before = None;
        let mut checked = false;
        for (line, statement) in &self.body {
            let mut step = || -> Result<()> {
                if let Some(set) = statement.strip_prefix("set ") {
                    ensure!(
                        before.is_none() && !checked,
                        "Set inputs before calling or checking"
                    );
                    let (dest, value) = set
                        .split_once(',')
                        .context("Expected set destination, value")?;
                    let val = number(asm, value)?;
                    if let Some(name) = reg_name(dest.trim()) {
                        let reg = register(asm.opts.cpu, name)?;
                        ensure!(reg != RegEnum::PC, "Use call to set the entry point");
                        if matches!(reg, RegEnum::A | RegEnum::B | RegEnum::CC | RegEnum::DP) {
                            u8::try_from(val)?;
                        }
                        exec.regs.set(&reg, val.try_into()?);
                    } else if let Some(target) = dest.trim().strip_prefix("word ") {
                        // Setup bypasses the write log, just like byte initialisation.
                        let i = usize::from(addr(asm, target)?);
                        let [hi, lo] = u16::try_from(val)?.to_be_bytes();
                        exec.bus.bytes[i] = hi;
                        exec.bus.bytes[(i + 1) & 0xffff] = lo;
                    } else {
                        exec.bus.bytes[usize::from(addr(asm, dest)?)] = val.try_into()?;
                    }
                } else if let Some(target) = statement.strip_prefix("call ") {
                    ensure!(
                        before.is_none() && !checked,
                        "Use one call before assertions"
                    );
                    let pc = addr(asm, target)?;
                    before = Some(exec.regs.clone());
                    exec.call(asm.opts.cpu, pc, trace)?;
                } else if let Some(test) = statement.strip_prefix("assert ") {
                    if before.is_none() {
                        ensure!(
                            ![
                                "preserved ",
                                "writes_only ",
                                "cycles",
                                "stack_used",
                                "reg ",
                                "@"
                            ]
                            .iter()
                            .any(|s| test.starts_with(s)),
                            "This assertion requires a call"
                        );
                    }
                    checked = true;
                    check(asm, exec, before.as_ref().unwrap_or(&exec.regs), test)?;
                } else {
                    bail!("Unknown statement {statement}")
                }
                Ok(())
            };
            step().with_context(|| format!("line {line} ({statement})"))?;
        }
        ensure!(checked, "Test contains no assertions");
        Ok(())
    }
}
