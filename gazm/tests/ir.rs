#![cfg(feature = "ir-verify")]

use std::{fs, process::Command};

// Exercise both pipelines with a real driver and a separately specified image.
// Check the timing phases too so a disabled verifier cannot silently pass.
fn verify(cpu: &str, name: &str, body: &str, expected: &[u8]) {
    let dir = std::env::temp_dir().join(format!("gazm-ir-{}-{name}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("gazm.toml"),
        format!("[[targets]]\nname='main'\nproject-file='main.asm'\ncpu='{cpu}'\n"),
    )
    .unwrap();
    fs::write(
        dir.join("main.asm"),
        format!("    org $1000\n{body}\n    writebin \"out.bin\",$1000,*-$1000\n"),
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_gazm"))
        .current_dir(&dir)
        .env("GAZM_VERIFY_IR", "1")
        .args(["build", "--timings", "times.jsonl"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read(dir.join("out.bin")).unwrap(), expected);
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("times.jsonl")).unwrap()).unwrap();
    for phase in ["ir_lower", "ir_layout", "ir_verify"] {
        assert!(report["phases_ms"][phase].is_number());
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
