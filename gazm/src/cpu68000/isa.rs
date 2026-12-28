#![deny(unused_imports)]
//! The 68000 instruction table: emu68000's MAME-validated entries, indexed
//! for assembly by (mnemonic, size). The entries are sorted by mask
//! specificity (the emulator's order), so "first matching row" reproduces
//! the disassembler's — and MadMac's — encoding choice.

use std::collections::HashMap;
use std::sync::OnceLock;

use emu68000::isa::{Dbase, Form, Size};

/// Row order within each group follows the instruction database.
#[derive(Default)]
struct Rows {
    bare: Vec<usize>,
    byte: Vec<usize>,
    word: Vec<usize>,
    long: Vec<usize>,
    short_branch: Vec<usize>,
    word_branch: Vec<usize>,
}

pub struct Table {
    pub db: &'static Dbase,
    by_name: HashMap<&'static str, Rows>,
}

pub static TABLE: OnceLock<Table> = OnceLock::new();

/// The initialised table, built on first use.
pub fn table() -> &'static Table {
    TABLE.get_or_init(Table::build)
}

/// Mnemonics whose immediate forms use the `*i` spelling (MadMac), and
/// whose An-destination forms use the `*a` spelling.
static IMM_ALIASES: &[(&str, &str)] = &[
    ("sub", "subi"),
    ("add", "addi"),
    ("cmp", "cmpi"),
    ("and", "andi"),
    ("or", "ori"),
    ("eor", "eori"),
];

/// Mnemonics whose An-destination form uses the `*a` spelling:
/// `cmp a1,a0` assembles as `cmpa.l A1,A0` (MadMac/rmac).
static AN_ALIASES: &[(&str, &str)] = &[("add", "adda"), ("sub", "suba"), ("cmp", "cmpa")];

impl Table {
    fn build() -> Table {
        let db = Dbase::get();
        let mut by_name = HashMap::<_, Rows>::new();
        for (i, insn) in db.entries.iter().enumerate() {
            let rows = by_name.entry(insn.mnemonic).or_default();
            match insn.size {
                Size::B => rows.byte.push(i),
                Size::W => rows.word.push(i),
                Size::L => rows.long.push(i),
                Size::None => {
                    rows.bare.push(i);
                    match insn.form {
                        Form::Bcc8 => rows.short_branch.push(i),
                        Form::Bcc16 | Form::Dbcc => rows.word_branch.push(i),
                        _ => {}
                    }
                }
            }
        }
        // Bare branches try short first, preserving specificity within each group.
        for rows in by_name.values_mut() {
            rows.bare.sort_by_key(|&i| db.entries[i].form != Form::Bcc8);
        }
        Table { db, by_name }
    }

    pub fn row(&self, idx: usize) -> &'static emu68000::isa::Insn {
        &self.db.entries[idx]
    }

    /// Rows for the immediate-operand alias of `mn` (e.g. `sub` ->
    /// `subi`): used when `mn`'s own rows don't match an immediate
    /// operand.
    pub fn alias_rows(&self, mn: &str, suffix: Option<Size>) -> Option<&[usize]> {
        let alias = IMM_ALIASES
            .iter()
            .find(|(base, _)| *base == mn)
            .map(|(_, alias)| *alias)?;
        self.lookup(alias, suffix)
    }

    /// Rows for the An-destination alias of `mn` (e.g. `cmp` -> `cmpa`):
    /// used when `mn`'s own rows don't match an An destination.
    pub fn an_alias_rows(&self, mn: &str, suffix: Option<Size>) -> Option<&[usize]> {
        let alias = AN_ALIASES
            .iter()
            .find(|(base, _)| *base == mn)
            .map(|(_, alias)| *alias)?;
        self.lookup(alias, suffix)
    }

    /// The 16-bit branch row for a Bcc8 mnemonic (used by the sane-mode
    /// auto-extension of out-of-range short branches).
    pub fn branch_w_row(&self, mn: &str) -> Option<usize> {
        self.db
            .entries
            .iter()
            .position(|i| i.mnemonic == mn && i.form == Form::Bcc16)
    }

    /// Default to word, then long (moveq). For size-less instructions
    /// a suffix is an annotation, except on branches.
    pub fn lookup(&self, mn: &str, suffix: Option<Size>) -> Option<&[usize]> {
        let rows = self.by_name.get(mn)?;
        let selected = match suffix {
            None if !rows.bare.is_empty() => &rows.bare,
            None if !rows.word.is_empty() => &rows.word,
            None => &rows.long,
            Some(Size::B) if !rows.short_branch.is_empty() => &rows.short_branch,
            Some(Size::B) if !rows.byte.is_empty() => &rows.byte,
            Some(Size::W) if !rows.word.is_empty() => &rows.word,
            Some(Size::L) if !rows.long.is_empty() => &rows.long,
            Some(_) if !rows.word_branch.is_empty() => &rows.word_branch,
            Some(_) => &rows.bare,
        };
        (!selected.is_empty()).then_some(selected)
    }
}

/// The mnemonic spellings the identifier classifier recognises: every
/// bare mnemonic, every `mnemonic.size` spelling, and `.w` for the
/// 8-bit branch mnemonics (the 16-bit spelling).
pub static MNEMONICS: OnceLock<std::collections::HashSet<String>> = OnceLock::new();

pub fn mnemonic_set() -> &'static std::collections::HashSet<String> {
    MNEMONICS.get_or_init(|| {
        let db = Dbase::get();
        let mut set = std::collections::HashSet::new();
        for insn in &db.entries {
            set.insert(insn.mnemonic.to_string());
            if insn.size != Size::None {
                set.insert(format!("{}.{}", insn.mnemonic, insn.size.suffix()));
            } else {
                // MadMac accepts a size suffix on any mnemonic; for
                // size-less rows the suffix is an annotation (`btst.b`,
                // `bra.w`).
                set.insert(format!("{}.b", insn.mnemonic));
                set.insert(format!("{}.w", insn.mnemonic));
                set.insert(format!("{}.l", insn.mnemonic));
            }
            if insn.form == Form::Bcc8 {
                set.insert(format!("{}.w", insn.mnemonic));
            }
        }
        set
    })
}
