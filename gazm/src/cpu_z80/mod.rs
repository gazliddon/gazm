pub mod assembler;
pub mod frontend;
#[cfg(feature = "ir-verify")]
pub(crate) mod ir;

/// The shared AST node kind, aliased for the backend's `From` impls.
pub type NodeKind = crate::frontend::AstNodeKind;

#[cfg(test)]
mod tests {
    use crate::assembler::Assembler;
    use crate::cpukind::CpuKind;
    use crate::opts::Opts;

    /// Assemble `src` as a Z80 project and return the bytes at `addr`.
    fn assemble_bytes(name: &str, src: &str, addr: usize, count: usize) -> Vec<u8> {
        let path = std::env::temp_dir().join(format!("gazm_z80_{name}.gazm"));
        std::fs::write(&path, src).unwrap();

        let opts = Opts {
            project_file: path.clone(),
            assemble_dir: Some(std::env::temp_dir()),
            cpu: CpuKind::CpuZ80,
            ..Default::default()
        };
        let mut asm = Assembler::new(opts).unwrap();
        let res = asm.assemble();
        let _ = std::fs::remove_file(&path);
        assert!(res.is_ok(), "Assembly failed: {:?}", res.err());

        asm.get_binary()
            .get_bytes(addr, count)
            .expect("Can't read bytes")
            .to_vec()
    }

    #[test]
    fn z80_instructions_encode() {
        let cases: &[(&str, &[u8])] = &[
            ("nop", &[0x00]),
            ("out0 ($12),b", &[0xed, 0x01, 0x12]),
            ("out0 ($12),a", &[0xed, 0x39, 0x12]),
            ("jp ($1234)", &[0xc3, 0x34, 0x12]),
            ("ld (ix),42", &[0xdd, 0x36, 0, 42]),
            ("halt", &[0x76]),
            ("ld a,5", &[0x3e, 0x05]),
            ("ld b,c", &[0x41]),
            ("ld a,b", &[0x78]),
            ("ld hl,1234", &[0x21, 0xd2, 0x04]),
            ("ld (254),a", &[0x32, 0xfe, 0x00]),
            ("ld a,(254)", &[0x3a, 0xfe, 0x00]),
            ("ld a,(bc)", &[0x0a]),
            // Case-insensitive: mnemonics, registers and parenthesised
            // registers match the templates in any case.
            ("LD A,(BC)", &[0x0a]),
            ("ld a,(HL)", &[0x7e]),
            ("ld a,(Hl)", &[0x7e]),
            ("LD (DE),A", &[0x12]),
            ("ld (DE),a", &[0x12]),
            ("LD A,5", &[0x3e, 0x05]),
            ("ld (IX+2),3", &[0xdd, 0x36, 0x02, 0x03]),
            ("LD IXH,5", &[0xdd, 0x26, 0x05]),
            ("LDIR", &[0xed, 0xb0]),
            ("ld a,(ix-1)", &[0xdd, 0x7e, 0xff]),
            ("ld (ix+2),3", &[0xdd, 0x36, 0x02, 0x03]),
            ("ld ixh,5", &[0xdd, 0x26, 0x05]),
            ("ld iyh,5", &[0xfd, 0x26, 0x05]),
            ("ldir", &[0xed, 0xb0]),
            ("bit 0,(ix+1)", &[0xdd, 0xcb, 0x01, 0x46]),
            ("set 3,a", &[0xcb, 0xdf]),
            ("res 7,(hl)", &[0xcb, 0xbe]),
            ("inc ix", &[0xdd, 0x23]),
            ("dec b", &[0x05]),
            ("add hl,de", &[0x19]),
            ("add a,c", &[0x81]),
            ("and l", &[0xa5]),
            ("xor (hl)", &[0xae]),
            ("cp 10", &[0xfe, 0x0a]),
            ("push bc", &[0xc5]),
            ("pop af", &[0xf1]),
            ("ex de,hl", &[0xeb]),
            ("ex af,af'", &[0x08]),
            ("ret", &[0xc9]),
            ("ret z", &[0xc8]),
            ("ret nz", &[0xc0]),
            ("jp 1234", &[0xc3, 0xd2, 0x04]),
            ("jp (ix)", &[0xdd, 0xe9]),
            ("call 1234", &[0xcd, 0xd2, 0x04]),
            ("call nc,1234", &[0xd4, 0xd2, 0x04]),
            ("rst 8", &[0xcf]),
            ("rst 0", &[0xc7]),
            ("in a,(254)", &[0xdb, 0xfe]),
            ("out (254),a", &[0xd3, 0xfe]),
            ("in a,(c)", &[0xed, 0x78]),
            ("out (c),b", &[0xed, 0x41]),
            ("ld a,i", &[0xed, 0x57]),
            ("ld sp,hl", &[0xf9]),
            ("ex (sp),ix", &[0xdd, 0xe3]),
            ("di", &[0xf3]),
            ("ei", &[0xfb]),
            ("scf", &[0x37]),
            ("ccf", &[0x3f]),
            ("daa", &[0x27]),
            ("cpl", &[0x2f]),
            ("neg", &[0xed, 0x44]),
            ("im 1", &[0xed, 0x56]),
            ("rla", &[0x17]),
            ("rrca", &[0x0f]),
            ("rlc b", &[0xcb, 0x00]),
            ("sla (hl)", &[0xcb, 0x26]),
            ("srl (ix+0)", &[0xdd, 0xcb, 0x00, 0x3e]),
        ];

        for (i, (line, expected)) in cases.iter().enumerate() {
            let src = format!("org 0\n  {line}");
            let got = assemble_bytes(&format!("enc_{i}"), &src, 0, expected.len());
            assert_eq!(&got, expected, "encoding of {line:?}");
        }
    }

    #[test]
    fn exchange_and_implicit_displacements() {
        let src =
            "org 0\n  ex af,af'\n  LD A,(IX)\n  EX AF,AF'\n  ld (iy),a\n  jp (ix)\n  bit 3,(iy)";
        let expected = [
            0x08, 0xdd, 0x7e, 0, 0x08, 0xfd, 0x77, 0, 0xdd, 0xe9, 0xfd, 0xcb, 0, 0x5e,
        ];
        assert_eq!(
            assemble_bytes("ex_indexed", src, 0, expected.len()),
            expected
        );
    }

    #[test]
    fn z80_repeated_branch_to_forward_label() {
        let src = "org $100\n    repeat 2 {\n        jr done\n    }\ndone: dw done";
        assert_eq!(
            assemble_bytes("repeat_jr", src, 0x100, 6),
            [0x18, 2, 0x18, 0, 4, 1]
        );
    }

    #[test]
    fn forward_label_arithmetic() {
        let src = "org $100\nstart: dw end-start\n   db (end-start)*2\nend: nop";
        assert_eq!(assemble_bytes("label_math", src, 0x100, 4), [3, 0, 6, 0]);
    }

    #[test]
    fn z80_relative_jumps() {
        let src = "org 0\n  jr skip\n  nop\n  nop\n  nop\n  nop\nskip: nop";
        // jr at 0 (2 bytes); skip is at 6: displacement = 6 - 2 = 4.
        assert_eq!(assemble_bytes("jr_skip", src, 0, 3), vec![0x18, 0x04, 0x00]);
    }

    #[test]
    fn z80_directives() {
        let src = "org 0\n  defb 1,2,3\n  defw 1234\n  defs 2\n  db 4\n  defm \"hi\"";
        assert_eq!(
            assemble_bytes("z80_defs", src, 0, 10),
            vec![1, 2, 3, 0xd2, 0x04, 0, 0, 4, b'h', b'i']
        );
    }

    #[test]
    fn defm_accepts_mixed_strings_and_values() {
        // SkoolKit-style DEFM: numbers and strings interleaved; strings
        // expand to their character bytes.
        let src = "org 0\n  defm 9,\"DEC\",9,\"E\"";
        assert_eq!(
            assemble_bytes("z80_defm_mixed", src, 0, 6),
            vec![9, b'D', b'E', b'C', 9, b'E']
        );
    }
}
