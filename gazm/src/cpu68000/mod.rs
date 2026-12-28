#![deny(unused_imports)]
pub mod assembler;
pub mod frontend;
mod isa;

/// The shared AST node kind, aliased for the backend's `From` impls.
pub type NodeKind = crate::frontend::AstNodeKind;

#[cfg(test)]
mod tests {
    use crate::{assembler::Assembler, cpukind::CpuKind, opts::Opts};

    #[test]
    fn register_addressing_aliases_and_branch_sizes() {
        let source = r#"
            org $1000
            MOVE.L D0,D1
            move.w (SP)+,D2
            move.w D2,-(sp)
            move.w 4(A0,D1.W),d0
            move.w ($1234).w,d1
            sub #3,(a0)
            cmp a1,a0
            movem.l d0-d2/a0,-(sp)
            bra.s skip
            nop
skip:       bra.w finish
            nop
finish:     rts
disp        equ 6
            move.w disp(a0),d3
            move.w $1234.l,d4
            movem.l (sp)+,d0-d2/a0
            move.w sr,d0
        "#;
        let dir = std::env::temp_dir();
        let path = dir.join(format!("gazm_68k_operands_{}.s", std::process::id()));
        std::fs::write(&path, source).unwrap();
        let result = Assembler::assemble_once(Opts {
            project_file: path.clone(),
            assemble_dir: Some(dir),
            cpu: CpuKind::Cpu68000,
            ..Default::default()
        });
        let _ = std::fs::remove_file(path);
        let asm = result.unwrap();
        let words: [u16; 26] = [
            0x2200, 0x341f, 0x3f02, 0x3030, 0x1004, 0x3238, 0x1234, 0x0450, 0x0003, 0xb0c9, 0x48e7,
            0xe080, 0x6002, 0x4e71, 0x6000, 0x0004, 0x4e71, 0x4e75, 0x3628, 0x0006, 0x3839, 0x0000,
            0x1234, 0x4cdf, 0x0107, 0x40c0,
        ];
        let expected = words.map(u16::to_be_bytes);
        assert_eq!(
            asm.get_binary().get_bytes(0x1000, words.len() * 2).unwrap(),
            expected.as_flattened()
        );
    }
}
