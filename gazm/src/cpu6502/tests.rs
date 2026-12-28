use super::*;
use crate::opts::Opts;
use emu6502::{cpu_core::ISA, decode::disassemble};

fn assemble(src: &str, count: usize, allow_undocumented: bool) -> Result<Vec<u8>, String> {
    let path = std::env::temp_dir().join(format!(
        "gazm_6502_{}_{:?}.gazm",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&path, src).unwrap();
    let opts = Opts {
        project_file: path.clone(),
        assemble_dir: Some(std::env::temp_dir()),
        cpu: CpuKind::Cpu6502,
        allow_undocumented,
        ..Default::default()
    };
    let mut asm = Assembler::new(opts).unwrap();
    let result = asm.assemble();
    std::fs::remove_file(path).unwrap();
    result.map_err(|e| format!("{e:?}"))?;
    Ok(asm.get_binary().get_bytes(0x1000, count).unwrap().to_vec())
}

#[test]
fn modes() {
    let expected = [
        0xa9, 0x42, 0x85, 32, 0x95, 32, 0x8d, 52, 18, 0x9d, 52, 18, 0x99, 52, 18, 0x81, 32, 0x91,
        32, 0x61, 16, 0x71, 16, 0xd1, 16, 0xbd, 52, 18, 0x6e, 52, 18, 0x7e, 52, 18, 0x8c, 52, 18,
        0xd8, 0x0a, 0x4a, 0xb6, 16, 0xad, 66, 0, 0xd0, 1, 0xea, 0x6c, 52, 18, 0, 16,
    ];
    assert_eq!(
        assemble(
            include_str!("../../assets/test_src/6502/modes.gazm"),
            expected.len(),
            false
        )
        .unwrap(),
        expected
    );
}

#[test]
fn every_opcode_roundtrips() {
    for high in [0, 0xab] {
        let mut bytes = vec![];
        for opcode in 0..=255u8 {
            let len = ISA.get_opcode_info(opcode).unwrap().opcode_data.size as usize;
            bytes.extend_from_slice(&[opcode, 0x80, high][..len]);
        }
        bytes.extend([0xad, 0xff]);
        for allow in [false, true] {
            let source = format!("org $1000\n{}", disassemble(0x1000, &bytes, allow));
            assert_eq!(assemble(&source, bytes.len(), allow).unwrap(), bytes);
        }
    }
}

#[test]
fn option_and_diagnostics() {
    let src = "org $1000\n  lax $20\n  slo ($40,x)\n  nop #1\n";
    assert!(assemble(src, 6, false)
        .unwrap_err()
        .contains("allow-undocumented"));
    assert_eq!(assemble(src, 6, true).unwrap(), [0xa7, 32, 3, 64, 0x80, 1]);
    for line in [
        "bne $1082",
        "bne $0f81",
        "sta #1",
        "lda ($12,y)",
        "lda <$100",
        "lda #256",
    ] {
        assert!(
            assemble(&format!("org $1000\n  {line}\n"), 1, false).is_err(),
            "{line}"
        );
    }
}

#[test]
fn operand_widths_survive_sizing_and_emission() {
    let source = r#"
        org $1000
a       equ $ff
        LdA a
        lda a+1
        lda >a
        lda <a,x
        asl A
        asl
        lda later
later:  nop
    "#;
    let expected = [
        0xa5, 0xff, 0xad, 0, 1, 0xad, 0xff, 0, 0xb5, 0xff, 0x0a, 0x0a, 0xad, 0x0f, 0x10, 0xea,
    ];
    assert_eq!(assemble(source, expected.len(), false).unwrap(), expected);
}
