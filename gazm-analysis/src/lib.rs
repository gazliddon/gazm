//! Reproducible, conservative 6502 control-flow discovery for a flat C64 image.
mod repeat;
pub use repeat::{Repeat, Run};
mod alias;
pub use alias::Alias;
mod grid;
pub use grid::Grid;
pub mod research;
pub mod research6502;
use emu6502::{
    cpu_core::{AddrModeEnum as Mode, Mnemonic},
    decode::{decode, disassemble, Decoded},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Write,
};

pub const HARDWARE: &str = include_str!("../assets/c64.gazm");
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    pub entries: Vec<u16>,
    /// Mutable JMP-indirect pointers assigned by adjacent immediate LDA / absolute STA pairs.
    pub dynamic_vectors: BTreeSet<u16>,
    pub jump_tables: Vec<Table>,
    pub io_visible: bool,
    pub allow_undocumented: bool,
    pub names: BTreeMap<String, u16>,
    pub constants: Vec<Constant>,
    pub tables: Vec<Table>,
    pub comments: Vec<Comment>,
    pub locals: Vec<Local>,
    pub routines: Vec<RoutineDoc>,
    pub ram: Vec<RamRange>,
    pub grids: Vec<Grid>,
    pub aliases: Vec<Alias>,
    pub repeats: Vec<Repeat>,
    pub references: Vec<Reference>,
}
/// Uninitialised workspace outside the image. Addresses within it retain their original names.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RamRange {
    /// A named block emits one reservation and base-relative operands.
    pub name: Option<String>,
    pub length_name: Option<String>,
    #[serde(default)]
    pub indices: Vec<String>,
    pub start: u16,
    pub length: usize,
    pub description: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constant {
    pub name: String,
    pub value: u8,
    /// Instruction addresses, never operand byte addresses.
    pub sites: Vec<u16>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub name: String,
    pub start: u16,
    pub length: usize,
    /// Store this data table separately as <name>.bin.
    #[serde(default)]
    pub incbin: bool,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comment {
    pub address: u16,
    pub text: String,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Local {
    pub address: u16,
    pub scope: u16,
    pub name: String,
}

#[derive(Debug, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct RoutineDoc {
    pub address: u16,
    pub summary: String,
    pub inputs: String,
    pub outputs: String,
    pub alters: String,
    #[serde(default)]
    pub reads: String,
    #[serde(default)]
    pub writes: String,
    #[serde(default)]
    pub requires: String,
}
impl RoutineDoc {
    fn emit(&self, out: &mut String, name: &str) {
        let rule = "; ------------------------------------------------------------";
        writeln!(out, "\n{rule}\n; {name}\n;\n; {}\n;", self.summary).unwrap();
        for (key, val) in [
            ("In", &self.inputs),
            ("Out", &self.outputs),
            ("Alters", &self.alters),
            ("Reads", &self.reads),
            ("Writes", &self.writes),
            ("Requires", &self.requires),
        ] {
            if !val.is_empty() {
                writeln!(out, "; {key:<9}{val}").unwrap();
            }
        }
        writeln!(out, "{rule}").unwrap();
    }
}
#[derive(Debug, Deserialize)]
pub struct Reference {
    pub title: String,
    pub url: String,
    pub terms: BTreeMap<String, String>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Access {
    Call,
    Jump,
    Branch,
    Read,
    Write,
    Modify,
    Pointer,
    PointerHigh,
    IndexedPointer,
    VectorLow,
    VectorHigh,
}
#[derive(Debug, Copy, Clone)]
pub struct Xref {
    pub from: u16,
    pub access: Access,
    pub indexed: bool,
}
#[derive(Default)]
pub struct Analysis {
    pub code: BTreeMap<u16, Decoded>,
    pub blocks: BTreeSet<u16>,
    pub names: BTreeMap<u16, String>,
    pub refs: BTreeMap<u16, Vec<Xref>>,
    pub review: BTreeSet<String>,
    pub source: String,
    pub local_scopes: BTreeMap<u16, u16>,
    pub inherited_stubs: BTreeSet<u16>,
    pub immediates: BTreeMap<u16, String>,
    pub reserved_bytes: usize,
    pub repeat_sites: BTreeMap<u16, u16>,
    pub alias_operands: BTreeMap<u16, String>,
    pub grid_operands: BTreeMap<u16, String>,
    pub vector_operands: BTreeMap<u16, (u16, Access)>,
}

fn reference(i: Decoded) -> Option<(u16, Xref)> {
    use Mnemonic::*;
    use Mode::*;
    let target = i.operand?;
    let access = match (i.mode, i.mnemonic) {
        (Immediate, _) => return None,
        (Relative, _) => Access::Branch,
        (Indirect | IndirectY, _) => Access::Pointer,
        (IndirectX, _) => Access::IndexedPointer,
        (_, Jsr) => Access::Call,
        (_, Jmp) => Access::Jump,
        (_, Sta | Stx | Sty | Sax | Ahx | Tas | Shx | Shy) => Access::Write,
        (_, Asl | Rol | Lsr | Ror | Inc | Dec | Dcp | Isc | Slo | Sre | Rla | Rra) => {
            Access::Modify
        }
        _ => Access::Read,
    };
    Some((
        target,
        Xref {
            from: i.pc,
            access,
            indexed: matches!(
                i.mode,
                AbsoluteX | AbsoluteY | ZeroPageX | ZeroPageY | IndirectX
            ),
        },
    ))
}

fn hardware() -> BTreeMap<u16, Vec<&'static str>> {
    let mut map = BTreeMap::<u16, Vec<_>>::new();
    for line in HARDWARE
        .lines()
        .filter(|s| !s.is_empty() && !s.starts_with(';'))
    {
        let (name, value) = line.split_once(" equ $").unwrap();
        map.entry(u16::from_str_radix(value, 16).unwrap())
            .or_default()
            .push(name.trim());
    }
    map
}

fn invalid_symbol(name: &str) -> bool {
    name.is_empty()
        || !name
            .bytes()
            .enumerate()
            .all(|(i, c)| c == b'_' || c.is_ascii_alphabetic() || i > 0 && c.is_ascii_digit())
        || name.parse::<Mnemonic>().is_ok()
}

fn dimension(
    out: &mut String,
    values: &mut BTreeMap<String, usize>,
    used: &mut BTreeSet<String>,
    name: &str,
    value: usize,
) -> Result<(), String> {
    if values.get(name) == Some(&value) {
        return Ok(());
    }
    if invalid_symbol(name) || !used.insert(name.to_lowercase()) {
        return Err(format!("invalid or conflicting dimension {name}"));
    }
    values.insert(name.into(), value);
    writeln!(out, "{name} equ {value}").unwrap();
    Ok(())
}

impl Project {
    /// Return the pointer, destination and low/high immediate sites. Only
    /// consider reachable instruction boundaries, never raw data signatures.
    fn vector_assignment(
        &self,
        code: &BTreeMap<u16, Decoded>,
        first: u16,
    ) -> Option<(u16, u16, u16, u16)> {
        let pair = |pc: u16| {
            let load = code.get(&pc)?;
            let store = code.get(&pc.wrapping_add(2))?;
            if load.opcode != 0xa9 || store.opcode != 0x8d {
                return None;
            }
            Some((store.operand?, load.operand?, pc))
        };
        let a = pair(first)?;
        let b = pair(first.wrapping_add(5))?;
        let ((ptr, lo, low_site), (upper, hi, high_site)) = if a.0 < b.0 { (a, b) } else { (b, a) };
        // NMOS JMP indirect wraps the high byte within the same page.
        if ptr & 255 == 255 || ptr + 1 != upper || !self.dynamic_vectors.contains(&ptr) {
            return None;
        }
        Some((ptr, lo | (hi << 8), low_site, high_site))
    }

    pub fn analyze(&self, origin: u16, bytes: &[u8]) -> Result<Analysis, String> {
        let start = origin as usize;
        if bytes.is_empty() || bytes.len() > 65536 - start {
            return Err("image must fit in 64 KiB".into());
        }
        let image = start..start + bytes.len();
        let mut a = Analysis::default();
        let mut blocked = BTreeSet::new();
        let mut used = BTreeSet::new();
        for t in &self.tables {
            let pos = t.start as usize;
            if !image.contains(&pos) || t.length == 0 || t.length > image.end - pos {
                return Err(format!("invalid table {}", t.name));
            }
            for b in pos..pos + t.length {
                if !blocked.insert(b as u16) {
                    return Err("overlapping tables".into());
                }
            }
        }
        // A named block can share its first byte with a reviewed
        // variable from another phase. Keep both symbols addressable.
        let mut first_symbols = BTreeMap::new();
        for r in &self.ram {
            if let Some(base) = &r.name {
                if let Some((label, _)) = self.names.iter().find(|(_, v)| **v == r.start) {
                    if label != base {
                        if invalid_symbol(base) || !used.insert(base.to_lowercase()) {
                            return Err(format!("invalid or duplicate RAM base {base}"));
                        }
                        first_symbols.insert(r.start, label);
                    }
                }
            }
        }
        let blocks = self
            .ram
            .iter()
            .filter_map(|r| r.name.as_ref().map(|name| (name, r.start)))
            .filter(|(name, addr)| {
                self.names.get(*name) != Some(addr) && !first_symbols.contains_key(addr)
            });
        for (name, addr) in self.names.iter().map(|(n, &v)| (n, v)).chain(blocks).chain(
            self.tables
                .iter()
                .chain(self.jump_tables.iter())
                .map(|t| (&t.name, t.start)),
        ) {
            if invalid_symbol(name)
                || !used.insert(name.to_lowercase())
                || a.names.insert(addr, name.clone()).is_some()
            {
                return Err(format!("duplicate or invalid symbol {name} at ${addr:04x}"));
            }
        }
        for c in &self.constants {
            if invalid_symbol(&c.name) || !used.insert(c.name.to_lowercase()) || c.sites.is_empty()
            {
                return Err(format!("invalid, duplicate or unused constant {}", c.name));
            }
            for &pc in &c.sites {
                if a.immediates.insert(pc, c.name.clone()).is_some() {
                    return Err(format!("multiple constants at ${pc:04x}"));
                }
            }
        }
        let mut todo = VecDeque::from(self.entries.clone());
        // Explicit runs of absolute JMP stubs, measured in bytes.
        for t in &self.jump_tables {
            if t.incbin {
                return Err("incbin requires a data table".into());
            }
            let pos = t.start as usize;
            if !image.contains(&pos)
                || t.length == 0
                || t.length % 3 != 0
                || t.length > image.end - pos
            {
                return Err(format!("invalid jump table {}", t.name));
            }
            for n in (pos..pos + t.length).step_by(3) {
                if bytes[n - start] != 0x4c {
                    return Err(format!("expected JMP at ${n:04x}"));
                }
                todo.push_back(n as u16);
            }
        }
        let mut occupied = BTreeSet::new();
        while let Some(mut pc) = todo.pop_front() {
            a.blocks.insert(pc);
            loop {
                let pos = pc as usize;
                if a.code.contains_key(&pc) {
                    break;
                }
                if !image.contains(&pos) {
                    a.review.insert(format!("${pc:04x} outside image"));
                    break;
                }
                let Some(i) = decode(pc, &bytes[pos - start..]) else {
                    a.review.insert(format!("${pc:04x} truncated instruction"));
                    break;
                };
                let range = pos..pos + i.size as usize;
                if range
                    .clone()
                    .any(|n| occupied.contains(&(n as u16)) || blocked.contains(&(n as u16)))
                {
                    a.review.insert(format!(
                        "${pc:04x} conflicts with data or another instruction"
                    ));
                    break;
                }
                if i.undocumented {
                    a.review.insert(format!("${pc:04x} undocumented {i}"));
                    if !self.allow_undocumented {
                        break;
                    }
                }
                occupied.extend(range.map(|n| n as u16));
                a.code.insert(pc, i);
                if !self.dynamic_vectors.is_empty() && matches!(i.opcode, 0xa9 | 0x8d) {
                    // Whichever of the four instructions is decoded last completes the pair.
                    for delta in [0, 2, 5, 7] {
                        let first = pc.wrapping_sub(delta);
                        let Some((ptr, handler, low, high)) =
                            self.vector_assignment(&a.code, first)
                        else {
                            continue;
                        };
                        if !image.contains(&(handler as usize)) || blocked.contains(&handler) {
                            a.review.insert(format!("vector ${ptr:04x} at ${first:04x} targets unavailable ${handler:04x}"));
                            continue;
                        }
                        for (from, access) in [(low, Access::VectorLow), (high, Access::VectorHigh)]
                        {
                            if a.vector_operands.insert(from, (handler, access)).is_some()
                                || a.immediates.contains_key(&from)
                            {
                                return Err(format!("ambiguous vector or constant at ${from:04x}"));
                            }
                            a.refs.entry(handler).or_default().push(Xref {
                                from,
                                access,
                                indexed: false,
                            });
                        }
                        todo.push_back(handler);
                    }
                }
                let next = pc.wrapping_add(i.size as u16);
                if let Some((target, x)) = reference(i) {
                    a.refs.entry(target).or_default().push(x);
                    if x.access == Access::Pointer {
                        let high = (target & 0xff00) | (target.wrapping_add(1) & 255);
                        a.refs.entry(high).or_default().push(Xref {
                            from: pc,
                            access: Access::PointerHigh,
                            indexed: false,
                        });
                    }
                    if matches!(x.access, Access::Call | Access::Jump | Access::Branch) {
                        todo.push_back(target);
                        if x.access != Access::Jump {
                            a.blocks.insert(next);
                        }
                    }
                    if i.mode == Mode::Indirect {
                        a.review
                            .insert(format!("${pc:04x} indirect jump via ${target:04x}"));
                    }
                }
                if matches!(
                    i.mnemonic,
                    Mnemonic::Jmp | Mnemonic::Brk | Mnemonic::Rti | Mnemonic::Rts | Mnemonic::Jam
                ) {
                    break;
                }
                pc = next;
            }
        }
        a.blocks.retain(|pc| a.code.contains_key(pc));
        let mut hw = hardware();
        hw.retain(|&addr, _| addr <= 1 || self.io_visible);
        let mut local_candidates = BTreeSet::new();
        let mut aliases = BTreeMap::new();
        let mut operands = BTreeMap::new();
        let mut targets: BTreeSet<u16> = a.refs.keys().copied().collect();
        targets.extend(self.entries.iter().copied());
        for target in targets {
            let refs = a.refs.get(&target).map(Vec::as_slice).unwrap_or_default();
            let has = |kind| refs.iter().any(|x| x.access == kind);
            let routine =
                has(Access::Call) || has(Access::VectorLow) || self.entries.contains(&target);
            let control = routine || has(Access::Jump) || has(Access::Branch);
            let indexed = refs.iter().any(|x| x.indexed);
            let pointer = has(Access::Pointer);
            if occupied.contains(&target) && (has(Access::Write) || has(Access::Modify)) {
                a.review
                    .insert(format!("${target:04x} possible write into code"));
            }
            if (0xd000..=0xdfff).contains(&target) && !self.io_visible {
                a.review
                    .insert(format!("${target:04x} check RAM / ROM / I/O mapping"));
            }
            let prefix = if routine {
                "sub"
            } else if control {
                "loc"
            } else if pointer {
                "ptr"
            } else if has(Access::PointerHigh) {
                "ptr_hi"
            } else if indexed {
                "table"
            } else if target < 256 {
                "zp"
            } else {
                "mem"
            };
            let mut auto = format!("{prefix}_{target:04x}");
            if indexed {
                a.review
                    .insert(format!("${target:04x} indexed base, extent unknown"));
            }
            if !control && !a.names.contains_key(&target) {
                if let Some(names) = hw.get(&target) {
                    auto = names[0].into();
                    for x in refs {
                        if let [_, write] = names.as_slice() {
                            if x.access == Access::Write {
                                aliases.insert(write.to_string(), target);
                                operands.insert(x.from, write.to_string());
                            }
                        }
                    }
                }
            }
            if !a.names.contains_key(&target) {
                if !routine
                    && a.code.contains_key(&target)
                    && refs.iter().all(|r| r.access == Access::Branch)
                {
                    local_candidates.insert(target);
                }
                while !used.insert(auto.to_lowercase()) {
                    auto.push('_')
                }
                a.names.insert(target, auto);
            }
        }
        for c in &self.constants {
            for &pc in &c.sites {
                if !a.code.get(&pc).is_some_and(|i| {
                    i.mode == Mode::Immediate
                        && i.operand == Some(u16::from(c.value))
                        && !i.undocumented
                }) {
                    return Err(format!(
                        "{} requires a documented immediate #${:02x} at ${pc:04x}",
                        c.name, c.value
                    ));
                }
            }
            writeln!(a.source, "{} equ ${:02x}", c.name, c.value).unwrap();
        }
        // Keep user names even for addresses inside an instruction. Such symbols
        // need equates because there is no source line at that byte boundary.
        let inline = |addr: u16| {
            image.contains(&(addr as usize))
                && (!occupied.contains(&addr) || a.code.contains_key(&addr))
        };
        // Inherit only from reviewed names in declared absolute JMP tables.
        // An explicit entry name (including the table base) always wins.
        let explicit: BTreeSet<_> = self.names.values().copied().collect();
        for t in &self.jump_tables {
            for offset in (3..t.length).step_by(3) {
                let pc = t.start + offset as u16;
                if explicit.contains(&pc) {
                    continue;
                }
                let Some(target) = a
                    .code
                    .get(&pc)
                    .and_then(|i| i.operand)
                    .filter(|v| explicit.contains(v) && a.code.contains_key(v))
                else {
                    continue;
                };
                let stem = format!("{}_stub", a.names[&target]);
                let mut name = stem.clone();
                if !used.insert(name.to_lowercase()) {
                    name = format!("{stem}_{pc:04x}");
                    while !used.insert(name.to_lowercase()) {
                        name.push('_');
                    }
                }
                local_candidates.remove(&pc);
                a.names.insert(pc, name);
                a.inherited_stubs.insert(pc);
            }
        }
        // A global definition changes Gazm's local scope. Promoting one branch
        // destination can split another branch's scope, so iterate to a fixed point.
        let mut globals: BTreeSet<u16> = a
            .names
            .keys()
            .copied()
            .filter(|&pc| inline(pc) && !local_candidates.contains(&pc))
            .collect();
        loop {
            let before = local_candidates.len();
            local_candidates.retain(|&target| {
                let scope = |pc| globals.range(..=pc).next_back().copied();
                let owner = scope(target);
                let local =
                    owner.is_some() && a.refs[&target].iter().all(|r| scope(r.from) == owner);
                if !local {
                    globals.insert(target);
                }
                local
            });
            if before == local_candidates.len() {
                break;
            }
        }
        let mut overrides = BTreeMap::new();
        for l in &self.locals {
            if invalid_symbol(&l.name)
                || !local_candidates.contains(&l.address)
                || globals.range(..=l.address).next_back() != Some(&l.scope)
                || overrides.insert(l.address, &l.name).is_some()
            {
                return Err(format!(
                    "invalid, duplicate or out-of-scope local {} at ${:04x}",
                    l.name, l.address
                ));
            }
        }
        let mut scoped = BTreeSet::new();
        for pc in local_candidates {
            let stem = if a.refs[&pc].iter().any(|r| r.from >= pc) {
                "loop"
            } else {
                "skip"
            };
            let name = overrides
                .get(&pc)
                .map(|n| format!("!{n}"))
                .unwrap_or_else(|| format!("!{stem}_{pc:04x}"));
            if !scoped.insert((
                globals.range(..=pc).next_back().copied(),
                name.to_lowercase(),
            )) {
                return Err(format!("duplicate local {name} at ${pc:04x}"));
            }
            a.local_scopes
                .insert(pc, *globals.range(..=pc).next_back().unwrap());
            a.names.insert(pc, name);
        }
        let mut docs = BTreeMap::new();
        for doc in &self.routines {
            let fields = [
                &doc.summary,
                &doc.inputs,
                &doc.outputs,
                &doc.alters,
                &doc.reads,
                &doc.writes,
                &doc.requires,
            ];
            if !globals.contains(&doc.address)
                || !a.code.contains_key(&doc.address)
                || fields[..4].iter().any(|v| v.trim().is_empty())
                || fields.iter().any(|v| v.chars().any(char::is_control))
                || docs.insert(doc.address, doc).is_some()
            {
                return Err(format!(
                    "invalid or duplicate routine header at ${:04x}",
                    doc.address
                ));
            }
        }
        // Reserve only declared workspace. A missing symbol does not prove the
        // size of the variable before it, so leave anonymous bytes separate.
        let mut reserved = BTreeSet::new();
        let mut layout = String::new();
        let mut ranges = self.ram.iter().collect::<Vec<_>>();
        ranges.sort_by_key(|r| r.start);
        let mut dimensions = BTreeMap::new();
        let mut next_address = None;
        for range in ranges {
            let first = usize::from(range.start);
            if range.length == 0
                || range.length > 65536 - first
                || range.description.trim().is_empty()
                || range.description.chars().any(char::is_control)
            {
                return Err(format!("invalid RAM range at ${first:04x}"));
            }
            let fixed = self.io_visible
                && range.name.is_some()
                && first >= 0xd800
                && first + range.length <= 0xdc00;
            let size = if let Some(symbol) = &range.length_name {
                if fixed || range.name.is_none() {
                    return Err("length_name requires a named reservation".into());
                }
                dimension(
                    &mut a.source,
                    &mut dimensions,
                    &mut used,
                    symbol,
                    range.length,
                )?;
                symbol.clone()
            } else {
                range.length.to_string()
            };
            if !fixed {
                a.reserved_bytes += range.length;
                if next_address != Some(first) {
                    writeln!(layout, "\n; {}\n    org ${first:04x}", range.description).unwrap();
                } else {
                    writeln!(layout, "; {}", range.description).unwrap();
                }
                next_address = Some(first + range.length);
            }
            let mut gap = 0;
            let mut high_byte = None;
            for pos in first..first + range.length {
                let addr = pos as u16;
                // Colour RAM is the one RAM window in the C64 I/O map.
                let colour_ram = self.io_visible && (0xd800..0xdc00).contains(&addr);
                let device =
                    hw.contains_key(&addr) || self.io_visible && (0xd000..0xe000).contains(&addr);
                if image.contains(&pos) || (device && !colour_ram) || !reserved.insert(addr) {
                    return Err(format!(
                        "RAM overlaps image, hardware or another range at ${addr:04x}"
                    ));
                }
                if range.name.is_some() {
                    continue;
                }
                if high_byte == Some(addr) {
                    let base = &a.names[&(addr - 1)];
                    a.names.insert(addr, format!("{base} + 1"));
                    continue;
                }
                if let Some(name) = a.names.get(&addr) {
                    if gap != 0 {
                        writeln!(layout, "    rmb {gap}").unwrap();
                        gap = 0;
                    }
                    // A decoded (zp),Y proves both bytes. Do not merge
                    // across a range boundary or an overlapping pointer.
                    let pair = addr < 255
                        && pos + 1 < first + range.length
                        && !explicit.contains(&(addr + 1))
                        && a.refs.get(&(addr + 1)).is_some_and(|refs| {
                            refs.iter().any(|r| r.access == Access::PointerHigh)
                                && !refs.iter().any(|r| {
                                    matches!(r.access, Access::Pointer | Access::IndexedPointer)
                                })
                        });
                    if pair {
                        high_byte = Some(addr + 1);
                    }
                    let size = if pair { 2 } else { 1 };
                    writeln!(layout, "{:<24}rmb {size}", format!("{name}: ")).unwrap();
                } else {
                    gap += 1;
                }
            }
            let mut indices = BTreeMap::new();
            for name in &range.indices {
                let c = self
                    .constants
                    .iter()
                    .find(|c| &c.name == name)
                    .ok_or_else(|| format!("unknown index {name}"))?;
                if range.name.is_none()
                    || usize::from(c.value) >= range.length
                    || indices.insert(u16::from(c.value), name).is_some()
                {
                    return Err(format!("invalid or duplicate RAM index {name}"));
                }
            }
            if let Some(base) = &range.name {
                if fixed {
                    writeln!(a.source, "; {}\n{base} equ ${first:04x}", range.description).unwrap();
                } else {
                    writeln!(layout, "{:<32}rmb {size}", format!("{base}: ")).unwrap();
                }
                if let Some(label) = first_symbols.get(&range.start) {
                    writeln!(layout, "{label} equ {base}").unwrap();
                }
                for (&addr, label) in a
                    .names
                    .range_mut(range.start..=((first + range.length - 1) as u16))
                {
                    if addr == range.start {
                        continue;
                    }
                    let offset = addr - range.start;
                    let expression = match indices.get(&offset) {
                        Some(name) => format!("{base} + {name}"),
                        None if offset < 10 => format!("{base} + {offset}"),
                        None => format!("{base} + ${offset:03x}"),
                    };
                    if explicit.contains(&addr) {
                        writeln!(layout, "{label} equ {expression}").unwrap();
                    } else {
                        *label = expression;
                    }
                }
            } else if gap != 0 {
                writeln!(layout, "    rmb {gap}").unwrap();
            }
        }
        for (&addr, name) in &a.names {
            if reserved.contains(&addr) {
                continue;
            }
            if !inline(addr)
                || self
                    .tables
                    .iter()
                    .any(|t| t.incbin && t.start < addr && usize::from(addr - t.start) < t.length)
            {
                writeln!(a.source, "{name} equ ${addr:04x}").unwrap()
            }
        }
        for (name, addr) in aliases {
            if !used.insert(name.to_lowercase()) {
                return Err(format!("reserved hardware alias {name}"));
            }
            writeln!(a.source, "{name} equ ${addr:04x}").unwrap()
        }
        let mut grid_sites = BTreeMap::new();
        let mut mapped = BTreeSet::new();
        let mut grid_cells = BTreeSet::new();
        for grid in &self.grids {
            let (start, length) = if let Some(r) = self
                .ram
                .iter()
                .find(|r| r.name.as_ref() == Some(&grid.region))
            {
                (r.start, r.length)
            } else {
                let start = *self
                    .names
                    .get(&grid.region)
                    .ok_or_else(|| format!("unknown grid {}", grid.region))?;
                let length = usize::from(grid.width) * usize::from(grid.rows);
                let end = usize::from(start) + length;
                if !image.contains(&usize::from(start))
                    || end > image.end
                    || (usize::from(start)..end).any(|v| occupied.contains(&(v as u16)))
                {
                    return Err(format!("grid {} must cover image data only", grid.region));
                }
                (start, length)
            };
            let area = usize::from(grid.width) * usize::from(grid.rows);
            if area > length || !(0..area).all(|i| grid_cells.insert(start + i as u16)) {
                return Err(format!("overlapping or oversized grid {}", grid.region));
            }
            if !mapped.insert(start) {
                return Err(format!("duplicate grid {}", grid.region));
            }
            dimension(
                &mut a.source,
                &mut dimensions,
                &mut used,
                &grid.width_name,
                grid.width.into(),
            )?;
            grid.apply(start, length, &explicit, &mut a, &mut grid_sites)?;
        }
        // Inline screen bytes still belong to the image. Suppress only
        // anonymous interior labels whose every use is a grid expression.
        let hidden: BTreeSet<_> = a
            .refs
            .iter()
            .filter_map(|(&addr, refs)| {
                (image.contains(&(addr as usize))
                    && !explicit.contains(&addr)
                    && !a.code.contains_key(&addr)
                    && a.names[&addr].starts_with("table_")
                    && !self.tables.iter().any(|t| t.start == addr)
                    && refs.iter().all(|r| grid_sites.contains_key(&r.from)))
                .then_some(addr)
            })
            .collect();
        a.grid_operands = grid_sites;
        if !layout.is_empty() {
            a.source.push_str(&layout);
            a.source.push('\n');
        }
        if !self.aliases.is_empty() {
            writeln!(a.source, "; Address aliases for shared RAM").unwrap();
            for view in &self.aliases {
                view.apply(&mut a, &mut used, &reserved)?;
            }
            a.source.push('\n');
        }
        writeln!(a.source, "    org ${origin:04x}").unwrap();
        let mut comments = BTreeMap::<u16, Vec<&str>>::new();
        for note in &self.comments {
            if !image.contains(&(note.address as usize))
                || occupied.contains(&note.address) && !a.code.contains_key(&note.address)
            {
                return Err(format!(
                    "comment must be on an instruction or data boundary at ${:04x}",
                    note.address
                ));
            }
            comments.entry(note.address).or_default().push(&note.text);
        }
        let mut assets = BTreeMap::new();
        for t in self.tables.iter().filter(|t| t.incbin) {
            for pos in (t.start as usize + 1)..(t.start as usize + t.length) {
                let addr = pos as u16;
                if comments.contains_key(&addr) {
                    return Err(format!(
                        "split incbin table {} at interior comment ${addr:04x}",
                        t.name
                    ));
                }
            }
            assets.insert(t.start, t);
        }
        let repeats = self.prepare_repeats(&mut a, &used)?;
        let mut offset = 0;
        while offset < bytes.len() {
            let pc = (start + offset) as u16;
            if let Some(doc) = docs.get(&pc) {
                doc.emit(&mut a.source, &a.names[&pc]);
                writeln!(a.source, "{}:", a.names[&pc]).unwrap();
            }
            if let Some(notes) = comments.get(&pc) {
                for note in notes {
                    for line in note.lines() {
                        writeln!(a.source, "    ; {line}").unwrap();
                    }
                }
            }
            if let Some(name) = a
                .names
                .get(&pc)
                .filter(|_| !docs.contains_key(&pc) && !hidden.contains(&pc))
            {
                writeln!(a.source, "{name}:").unwrap()
            }
            if let Some((size, body)) = repeats.get(&pc) {
                a.source.push_str(body);
                offset += size;
                continue;
            }
            if let Some(t) = assets.get(&pc) {
                writeln!(a.source, "    incbin \"{}.bin\"", t.name).unwrap();
                offset += t.length;
                continue;
            }
            if let Some(&i) = a.code.get(&pc) {
                let size = i.size as usize;
                let mut line =
                    disassemble(pc, &bytes[offset..offset + size], self.allow_undocumented);
                if let Some((addr, _)) = reference(i) {
                    let symbol = a
                        .alias_operands
                        .get(&pc)
                        .or_else(|| a.grid_operands.get(&pc))
                        .or_else(|| operands.get(&pc))
                        .unwrap_or(&a.names[&addr]);
                    let literal = if i.size == 2 && i.mode != Mode::Relative {
                        format!("${addr:02x}")
                    } else {
                        format!("${addr:04x}")
                    };
                    // A zero-page forward reference must stay short during sizing.
                    let force =
                        if matches!(i.mode, Mode::ZeroPage | Mode::ZeroPageX | Mode::ZeroPageY) {
                            "<"
                        } else {
                            ""
                        };
                    if !line.contains(" ; ") {
                        line = line.replacen(&literal, &format!("{force}{symbol}"), 1)
                    }
                }
                if let Some(symbol) = a.immediates.get(&pc) {
                    let (op, _) = line
                        .split_once('#')
                        .ok_or_else(|| format!("missing immediate at ${pc:04x}"))?;
                    line = format!("{op}#{symbol}\n");
                }
                if let Some(&(target, part)) = a.vector_operands.get(&pc) {
                    let op = if part == Access::VectorHigh {
                        ">> 8"
                    } else {
                        "& $ff"
                    };
                    line = format!("    lda #{} {op}\n", a.names[&target]);
                }
                a.source.push_str(&line);
                offset += size;
            } else {
                a.source.push_str("    db ");
                for n in 0..16 {
                    if offset >= bytes.len() {
                        break;
                    }
                    let addr = (start + offset) as u16;
                    if n > 0
                        && ((a.names.contains_key(&addr) && !hidden.contains(&addr))
                            || comments.contains_key(&addr)
                            || a.code.contains_key(&addr))
                    {
                        break;
                    }
                    if n > 0 {
                        a.source.push(',')
                    }
                    write!(a.source, "${:02x}", bytes[offset]).unwrap();
                    offset += 1;
                }
                a.source.push('\n');
            }
        }
        Ok(a)
    }
}
