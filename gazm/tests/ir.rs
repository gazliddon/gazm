use std::{fs, process::Command};

// Exercise both pipelines with a real driver and a separately specified image.
// Check the timing phases too so a disabled verifier cannot silently pass.
fn verify(cpu: &str, name: &str, body: &str, expected: &[u8]) {
    let madmac = matches!(cpu, "Cpu68000" | "CpuJagrisc");
    let dir = std::env::temp_dir().join(format!("gazm-ir-{}-{name}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("gazm.toml"),
        format!("[[targets]]\nname='main'\nproject-file='main.asm'\ncpu='{cpu}'\nmetadata='main.meta'\nmadmac-compat={madmac}\n"),
    )
    .unwrap();
    fs::write(
        dir.join("main.asm"),
        format!("    org $1000\n{body}\n    writebin \"out.bin\",$1000,*-$1000\n"),
    )
    .unwrap();
    fs::write(dir.join("data.bin"), [1, 2, 3, 4]).unwrap();
    let mut previous = None;
    for mode in [
        "GAZM_LEGACY",
        "GAZM_VERIFY_IR",
        "uncached",
        "file",
        "cold",
        "warm",
        "explicit",
    ] {
        let times = format!("{mode}.jsonl");
        let mut command = Command::new(env!("CARGO_BIN_EXE_gazm"));
        command
            .current_dir(&dir)
            .env("GAZM_CACHE_DIR", dir.join("cache"))
            .env_remove("GAZM_LEGACY")
            .env_remove("GAZM_IR_ONLY")
            .env_remove("GAZM_VERIFY_IR");
        if mode.starts_with("GAZM_") {
            command.env(mode, "1");
        }
        command.arg("build");
        match mode {
            "file" => {
                command.arg("--file-ir");
            }
            "uncached" => {
                command.arg("--no-cache");
            }
            "explicit" => {
                command.arg("--ir-cache");
            }
            _ => {}
        }
        let result = command.args(["--timings", &times]).output().unwrap();
        assert!(
            result.status.success(),
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(fs::read(dir.join("out.bin")).unwrap(), expected);
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.join(&times)).unwrap()).unwrap();
        fs::remove_file(dir.join("out.bin")).unwrap();
        let target = gazm_metadata::Target::load_file(&dir.join("main.meta")).unwrap();
        fs::remove_file(dir.join("main.meta")).unwrap();
        let mut symbols = target
            .symbols
            .all()
            .iter()
            .map(|s| (s.scoped_name.clone(), s.value))
            .collect::<Vec<_>>();
        symbols.sort();
        let boundaries = target
            .source_map
            .boundaries()
            .iter()
            .map(|b| (b.addr, b.len, b.file_id, b.line))
            .collect::<Vec<_>>();
        if name == "relocate" {
            let source = &target.source_map;
            let logical = source.location_at(0x2000).unwrap();
            let physical = source.location_at_physical(0x1001).unwrap();
            assert_eq!(
                (logical.file_id, logical.line),
                (physical.file_id, physical.line)
            );
        }
        let metadata = (symbols, boundaries, target.source_map.exec_addr());
        if let Some(expected) = previous.replace(metadata.clone()) {
            assert_eq!(metadata, expected);
        }
        let standalone = !mode.starts_with("GAZM_");
        assert_eq!(
            report["ir_cache_hits"],
            if matches!(mode, "warm" | "explicit") {
                1
            } else {
                0
            }
        );
        assert_eq!(
            report["phases_ms"]["ir_verify"].is_number(),
            mode == "GAZM_VERIFY_IR"
        );
        for phase in ["sizing", "emission"] {
            assert_eq!(
                report["phases_ms"][phase].is_number(),
                !standalone,
                "{report}"
            );
        }
        assert_eq!(report["phases_ms"]["ir_emission"].is_number(), standalone);
        for phase in ["ir_lower", "ir_layout"] {
            assert_eq!(
                report["phases_ms"][phase].is_number(),
                mode != "GAZM_LEGACY"
            );
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn macro_visits_select_all_four_indexed_widths_and_capture_caller_pc() {
    verify(
        "Cpu6809",
        "widths",
        r#"
    macro one(n) {
        lda n,x
    }
    macro later(ptr) {
        fcb $ff
        fdb ptr
    }
    repeat 4,i {
        one(i*i*i*5)
    }
    setdp $40
    repeat 2,j {
        lda $40ff+j
    }
    later(*)
    later(done)
done: nop
"#,
        &[
            0xa6, 0x84, 0xa6, 5, 0xa6, 0x88, 40, 0xa6, 0x89, 0, 135, 0x96, 0xff, 0xb6, 0x41, 0,
            0xff, 0x10, 0x10, 0xff, 0x10, 0x16, 0x12,
        ],
    );
}

#[test]
fn indexed_macro_table_and_6809_addressing() {
    verify(
        "Cpu6809",
        "table",
        r#"
    macro table(base,count) {
        repeat count,i {
            fdb base+i*2
        }
    }
    table($10,2)
    table($14,1)
    setdp $10
    lda >$1000
    lda <$1000
    lda target
    lda [-4,y]
    lda [>5,pc]
    pshs a,b,x
    tfr x,y
target: lbra target
"#,
        &[
            0, 0x10, 0, 0x12, 0, 0x14, 0xb6, 0x10, 0, 0x96, 0, 0xb6, 0x10, 0x19, 0xa6, 0xb8, 0xfc,
            0xa6, 0x9d, 0, 5, 0x34, 0x16, 0x1f, 0x12, 0x16, 0xff, 0xfd,
        ],
    );
}

#[test]
fn inner_repeat_reads_outer_index() {
    verify(
        "CpuZ80",
        "nested",
        r#"
    repeat 2,i {
        repeat i+1,j {
            ld a,i*16+j
        }
    }
"#,
        &[0x3e, 0, 0x3e, 16, 0x3e, 17],
    );
}

#[test]
fn macro_reservations_read_the_index_and_sections_resume_at_their_own_pc() {
    verify(
        "Cpu6809",
        "reserve",
        r#"
    macro pad(n) {
        rmb n
        fcb n
    }
    section first, start=$1000
    repeat 3,i {
        pad(i)
    }
    section other, start=$1100
    nop
    section first
    fcb $ff
"#,
        &[0, 0, 1, 0, 0, 2, 0xff],
    );
}

#[test]
fn sound_cpu_selects_direct_and_forced_extended() {
    verify(
        "Cpu6800",
        "sound",
        "
    ldaa #$12
    staa $20
    staa >$20
    rts",
        &[0x86, 0x12, 0x97, 0x20, 0xb7, 0, 0x20, 0x39],
    );
}

#[test]
fn control_flow_uses_live_pc_and_exits_only_the_nearest_loop() {
    verify(
        "Cpu6809",
        "flow",
        r#"
    while * < $1003 {
        fcb 0
    }
    for i in 1..5 {
        if i == 2 {
            continue
            fcb $ff
        } else if i == 3 {
            fcb $aa
        } else {
            fcb i
        }
        repeat 3,j {
            if j == 1 {
                break
                fcb $ff
            }
            fcb i+10
        }
    }
"#,
        &[0, 0, 0, 1, 11, 0xaa, 13, 4, 14],
    );
}

#[test]
fn standalone_errors_do_not_fall_back_or_write_an_image() {
    let dir = std::env::temp_dir().join(format!("gazm-ir-{}-errors", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("data.bin"), [1, 2, 3, 4]).unwrap();
    for (cpu, body, message) in [
        ("Cpu6502", "lax $20", "allow-undocumented"),
        (
            "Cpu6502",
            "incbin \"data.bin\",3,2",
            "incbin range outside file",
        ),
        ("Cpu68000", "bra.s $1800", "branch out of range"),
        ("CpuJagrisc", "jr $1100", "PC relative overflow"),
        ("Cpu65c02", "nop", "IR-only mode does not support"),
        ("Cpu6809", "assert 0, \"bad count\"", "bad count"),
        (
            "Cpu6809",
            "while 1 { continue }",
            "while exceeded 65536 iterations",
        ),
        (
            "Cpu6809",
            "section tiny, start=$1000, size=1\n    fcb 1,2",
            "Section 'tiny' overflowed",
        ),
        ("Cpu6809", "put $10000\n    fcb 1", "physical: $10000"),
        ("Cpu6809", "bra $1800", "Branch out of range"),
        ("Cpu6800", "bra $1800", "Branch out of range"),
        ("Cpu6502", "bne $1800", "Branch out of range"),
        ("Cpu6809", "grabmem $ffff,2", "grabmem range outside binary"),
        ("Cpu6809", "break", "outside a loop"),
    ] {
        fs::write(
            dir.join("gazm.toml"),
            format!("[[targets]]\nname='main'\nproject-file='main.asm'\ncpu='{cpu}'\n"),
        )
        .unwrap();
        fs::write(
            dir.join("main.asm"),
            format!("    org $1000\n    {body}\n    writebin \"out.bin\",$1000,1\n"),
        )
        .unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_gazm"));
        command.env_remove("GAZM_IR_ONLY");
        if cpu == "Cpu65c02" {
            command.env("GAZM_IR_ONLY", "1");
        }
        let result = command
            .current_dir(&dir)
            .env("GAZM_CACHE_DIR", dir.join("cache"))
            .env_remove("GAZM_VERIFY_IR")
            .env_remove("GAZM_LEGACY")
            .arg("build")
            .output()
            .unwrap();
        let error = format!(
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(
            !result.status.success() && error.contains(message),
            "{error}"
        );
        assert!(!dir.join("out.bin").exists());
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn relocated_writes_are_checked_before_overwrite_and_section_resume_resets_put() {
    verify(
        "Cpu6809",
        "relocate",
        r#"
    section home, start=$1000, size=3
    section remote, start=$2000
    put $1001
    nop
    fcb $33
    org $2100
    put $1002
    fcb $44
    section home
    fcb $11
    org $1003
"#,
        &[0x11, 0x12, 0x44],
    );
}

#[test]
fn mos6502_wraps_relative_branches_at_the_address_boundary() {
    verify(
        "Cpu6502",
        "wrap",
        r#"
    org $fffe
    put $1000
    bne $0001
    org $1002
"#,
        &[0xd0, 1],
    );
}

#[test]
fn mos6502_selects_width_per_visit_and_includes_binary_slices() {
    verify(
        "Cpu6502",
        "slices",
        r#"
    repeat 2,i {
        lda $ff+i,x
        incbin "data.bin",i,2
    }
    lda >$20
    lda later
later: rts
    incbin "data.bin",0,0
    incbin "data.bin"
"#,
        &[
            0xb5, 0xff, 1, 2, 0xbd, 0, 1, 2, 3, 0xad, 0x20, 0, 0xad, 0x0f, 0x10, 0x60, 1, 2, 3, 4,
        ],
    );
}

#[test]
fn m68k_selects_quick_moves_and_branch_widths() {
    verify(
        "Cpu68000",
        "m68k",
        r#"
start: move.l #7,d0
    bra start
    bra next
next: move.l #$12345678,d1
    rts
"#,
        &[
            0x70, 7, 0x60, 0xfc, 0x60, 0, 0, 2, 0x22, 0x3c, 0x12, 0x34, 0x56, 0x78, 0x4e, 0x75,
        ],
    );
}

#[test]
fn madmac_inline_label_tracks_padding_and_phrase_alignment() {
    verify(
        "Cpu68000",
        "madmac",
        r#"
    dc.b $aa
aligned: dc.w aligned
    .phrase
    dcb.l 2,$12345678
"#,
        &[
            0xaa, 0, 0x10, 2, 0, 0, 0, 0, 0x12, 0x34, 0x56, 0x78, 0x12, 0x34, 0x56, 0x78,
        ],
    );
}

#[test]
fn jrisc_movei_stores_low_word_first_and_jump_counts_words() {
    verify(
        "CpuJagrisc",
        "jrisc",
        r#"
start: movei #$12345678,r3
    moveq #5,r4
    jr start
    nop
"#,
        &[
            0x98, 3, 0x56, 0x78, 0x12, 0x34, 0x8c, 0xa4, 0xd7, 0x60, 0xe4, 0,
        ],
    );
}

#[test]
fn grabmem_snapshots_overlapping_writes() {
    verify(
        "Cpu6809",
        "grab",
        "    fcb $11,$22,$33\n    org $1001\n    grabmem $1000,3",
        &[0x11, 0x11, 0x22, 0x33],
    );
}

#[test]
fn skipped_binary_include_can_be_missing() {
    verify(
        "Cpu6809",
        "skip-file",
        r#"    if 0 { incbin "absent.bin" } else { fcb 42 }"#,
        &[42],
    );
}

#[test]
fn large_files_preserve_relocations_and_order_across_chunks() {
    // Cross both the streaming threshold and multiple cache record blocks.
    let mut program = String::from("begin: nop\n");
    let mut bytes = vec![0x12];
    for i in 0..5000 {
        program.push_str(&format!("    fcb {i} & 255 ; chunk boundary test\n"));
        bytes.push(i as u8);
    }
    program.push_str("    fdb begin\n");
    bytes.extend([0x10, 0]);
    verify("Cpu6809", "many-chunks", &program, &bytes);
}
