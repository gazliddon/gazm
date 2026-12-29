include!(concat!(env!("OUT_DIR"), "/helptext.rs"));

use crate::cpukind::CpuKind;
use std::fmt::Write;

impl std::fmt::Display for ErrCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.short())
    }
}

/// Keep the prose editable and take encodings from the same tables as the parser.
pub(crate) fn opcode_help(cpu: CpuKind, name: &str) -> Option<String> {
    let name = crate::frontend::ascii_lowercase(name);
    let (text, mut rows): (_, Vec<_>) = match cpu {
        CpuKind::Cpu6809 => {
            let info = crate::cpu6809::assembler::ISA_DBASE.get_opcode(&name)?;
            let rows = info
                .ops
                .iter()
                .map(|op| (op.opcode, format!("{:?}", op.addr_mode), op.size, op.cycles))
                .collect();
            (opcode_text("6809", &name)?, rows)
        }
        CpuKind::Cpu6800 => {
            let info = emu6800::cpu_core::DBASE.get_opcode(&name)?;
            let rows = info
                .addr_modes
                .iter()
                .map(|(mode, op)| (op.opcode, format!("{mode:?}"), op.size, op.cycles))
                .collect();
            (opcode_text("6800", &name)?, rows)
        }
        _ => return None,
    };
    rows.sort_unstable();
    // Neovim hover renderers understand fenced code but may show raw GFM tables.
    let (heading, body) = text.split_once('\n').unwrap_or((text, ""));
    let title = heading.trim_start_matches("## ");
    let mut md = format!("`{title}`\n\n{}\n\n```text\n", body.trim());
    writeln!(
        md,
        "{:<14} {:>6}  {:>5}  {:>6}",
        "Mode", "Opcode", "Bytes", "Cycles"
    )
    .ok()?;
    for (opcode, mode, bytes, cycles) in &rows {
        let opcode = format!("${opcode:02X}");
        writeln!(md, "{mode:<14} {opcode:>6}  {bytes:>5}  {cycles:>6}").ok()?;
    }
    md.push_str("```\n");
    if cpu == CpuKind::Cpu6809 {
        let supports = |mode: &str| rows.iter().any(|row| row.1 == mode);
        if supports("Indexed") {
            md.push_str("\nIndexed sizes and timings depend on the offset and indexing mode.");
        } else if supports("RegisterSet") {
            md.push_str("\nAdd one cycle per byte transferred.");
        } else if supports("Relative16") && !matches!(name.as_ref(), "lbra" | "lbsr" | "lbrn") {
            md.push_str("\nTiming depends on whether the branch is taken.");
        }
    }
    Some(md)
}

/// Read contiguous Gazm doc comments from the original source. The parser
/// skips comments, so this also works without adding nodes to the hot path.
pub(crate) fn definition_doc(
    asm: &crate::assembler::Assembler,
    pos: &grl_sources::Position,
) -> Option<String> {
    let grl_sources::AsmSource::FileId(id) = pos.src() else {
        return None;
    };
    let file = asm.sources().get_source_file_from_id(id).ok()?;
    let mut lines = Vec::new();
    for i in (0..pos.line()).rev() {
        let Some(text) = file.get_line(i)?.trim_start().strip_prefix(";;;") else {
            break;
        };
        lines.push(text.trim());
    }
    if lines.is_empty() {
        return None;
    }
    lines.reverse();
    Some(lines.join("\n"))
}

/// The CLI and editor share the signature and the same source documentation.
pub(crate) fn function_page(
    asm: &crate::assembler::Assembler,
    node: crate::semantic::AstNodeRef<'_>,
) -> Option<(String, String, String)> {
    let crate::frontend::AstNodeKind::Function(name, params) = &node.value().item else {
        return None;
    };
    let signature = format!("fn {name}({})", params.join(", "));
    let docs = definition_doc(asm, &node.value().pos).unwrap_or_default();
    Some((
        name.clone(),
        signature.clone(),
        format!("## `{signature}`\n\n{docs}"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opcode_examples_assemble_on_their_target_cpu() {
        use crate::{assembler::Assembler, opts::Opts};
        let dir = std::env::temp_dir().join(format!("gazm-help-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for &(target, mnemonic) in OPCODES {
            let cpu = match target {
                "6800" => CpuKind::Cpu6800,
                "6809" => CpuKind::Cpu6809,
                _ => panic!("Unknown CPU {target}"),
            };
            let code = opcode_text(target, mnemonic)
                .and_then(|page| page.split_once("```asm\n"))
                .and_then(|(_, rest)| rest.split_once("\n```"))
                .map(|(code, _)| code)
                .unwrap_or_else(|| panic!("Missing example for {target} {mnemonic}"));
            let path = dir.join(format!("{target}-{mnemonic}.gazm"));
            std::fs::write(&path, format!("    org $1000\n{code}\n")).unwrap();
            let mut asm = Assembler::new(Opts {
                cpu,
                project_file: path,
                assemble_dir: Some(dir.clone()),
                ..Default::default()
            })
            .unwrap();
            let result = asm.assemble();
            assert!(result.is_ok(), "{target} {mnemonic}: {result:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_motorola_mnemonic_has_help() {
        for name in crate::cpu6809::assembler::ISA_DBASE.mnemonics() {
            assert!(opcode_help(CpuKind::Cpu6809, name).is_some(), "6809 {name}");
        }
        for byte in 0..=255 {
            if let Some(info) = emu6800::cpu_core::DBASE.get_instruction_info_from_opcode(byte) {
                let name = info.get_mnemonic_text();
                let help = opcode_help(CpuKind::Cpu6800, &name);
                assert!(
                    help.is_some_and(|text| text.contains(&format!("${byte:02X}"))),
                    "6800 {name}"
                );
            }
        }
    }
}
