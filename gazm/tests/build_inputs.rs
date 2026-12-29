use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);
impl Project {
    fn new(name: &str, config: &str) -> Self {
        let root = std::env::temp_dir().join(format!("gazm-input-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let p = Self(root);
        p.write("gazm.toml", config);
        p
    }
    fn write(&self, path: &str, data: impl AsRef<[u8]>) {
        fs::write(self.0.join(path), data).unwrap();
    }
    fn run(&self, threads: &str, args: &[&str], success: bool) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_gazm"))
            .current_dir(&self.0)
            .env("RAYON_NUM_THREADS", threads)
            .env_remove("GAZM_CACHE_DIR")
            .args(args)
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.success(), success, "{text}");
        text
    }
    fn bytes(&self) -> Vec<u8> {
        fs::read(self.0.join("out.bin")).unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const CART: &str = r#"[[targets]]
name="cart"
project-file="main.asm"
cpu="Cpu68000"
madmac-compat=true
depends-on=["gpu"]
[[targets]]
name="gpu"
project-file="gpu.asm"
cpu="Cpu6809"
"#;

#[test]
fn producer_must_finish_even_when_a_stale_binary_exists() {
    for threads in ["1", "4"] {
        let p = Project::new(threads, CART);
        fs::create_dir(p.0.join("parts")).unwrap();
        p.write(
            "main.asm",
            "    org 0\n    include \"parts/pack.s\"\n    writebin \"out.bin\",0,*\n",
        );
        p.write(
            "parts/pack.s",
            r#"macro gpu_program(filename) {
    dc.l $f03000,filesize(filename)
    incbin filename,0,filesize(filename) & ~3
}
    gpu_program "gpu.bin"
    dc.l filesize("gpu.bin")
"#,
        );
        p.write(
            "gpu.asm",
            "    org 0\n    fcb 1,2,3,4,$e4,0\n    writebin \"gpu.bin\",0,6\n",
        );
        assert!(p.run(threads, &["check"], false).contains("gpu.bin"));
        assert!(!p.0.join("gpu.bin").exists());
        p.run(threads, &["build"], true);
        assert_eq!(
            p.bytes(),
            [0, 0xf0, 0x30, 0, 0, 0, 0, 6, 1, 2, 3, 4, 0, 0, 0, 6]
        );
        p.run(threads, &["check"], true);
        p.write(
            "gpu.asm",
            "    org 0\n    fcb 4,3,2,1\n    writebin \"gpu.bin\",0,4\n",
        );
        p.run(threads, &["build"], true);
        assert_eq!(
            p.bytes(),
            [0, 0xf0, 0x30, 0, 0, 0, 0, 4, 4, 3, 2, 1, 0, 0, 0, 4]
        );
        p.write("gpu.asm", "    lda #unknown_symbol\n");
        fs::remove_file(p.0.join("out.bin")).unwrap();
        assert!(p
            .run(threads, &["build"], false)
            .contains("dependency 'gpu' failed"));
        assert!(!p.0.join("out.bin").exists());
    }
}
#[test]
fn graph_errors_precede_execution() {
    for (key, config) in [
        ("unknown", CART.replace("[\"gpu\"]", "[\"missing\"]")),
        (
            "cycle",
            CART.replace("name=\"gpu\"", "name=\"gpu\"\ndepends-on=[\"cart\"]"),
        ),
    ] {
        let p = Project::new(key, &config);
        p.write(
            "gpu.asm",
            "    org 0\n    fcb 1\n    writebin \"gpu.bin\",0,1\n",
        );
        assert!(p.run("4", &["build"], false).contains(key));
        assert!(!p.0.join("gpu.bin").exists());
    }
}
const MOS: &str = "[opts]\ncpu='Cpu6502'\nproject-file='main.asm'\n";
#[test]
fn sprite_rows_preserve_bytes_and_loop_parameters() {
    let p = Project::new("rows", MOS);
    p.write("rows.inc","SPRITE_ROW_BYTES equ 3\n;;; Address of one sprite row.\nfn spr_row(sprite, row) = sprite + row * SPRITE_ROW_BYTES\n");
    p.write(
        "main.asm",
        r#"    include "rows.inc"
nmeye_sprite equ $5b40
nmeye_gaze equ $30de
    org $313f
    repeat 4, row {
        lda nmeye_gaze + row,y
        sta spr_row(nmeye_sprite, 16 + row)
    }
    writebin "out.bin",$313f,24
"#,
    );
    for args in [
        vec!["build"],
        vec!["build"],
        vec!["build", "--no-cache"],
        vec!["build", "--ast-cache"],
    ] {
        p.run("4", &args, true);
        assert_eq!(
            p.bytes(),
            [
                0xb9, 0xde, 0x30, 0x8d, 0x70, 0x5b, 0xb9, 0xdf, 0x30, 0x8d, 0x73, 0x5b, 0xb9, 0xe0,
                0x30, 0x8d, 0x76, 0x5b, 0xb9, 0xe1, 0x30, 0x8d, 0x79, 0x5b
            ]
        );
    }
}
#[test]
fn functions_handle_forward_references_widths_and_nested_arguments() {
    let p = Project::new("widths", MOS);
    p.write(
        "main.asm",
        r#"fn equ 1
    org 0
start:
    lda plus(start,255)
    lda plus(start,256)
    lda plus(end_label,1)
end_label:
    if twice(fn) == 2 {
        lda #round(scale(1.5))
    }
    lda <plus(start,255)
    lda >plus(start,255)
    writebin "out.bin",0,*
fn scale(value) = value * 2
fn plus(base,offset) = base + offset
fn twice(value) = plus(value,value)
"#,
    );
    p.run("1", &["build"], true);
    let bytes = p.bytes();
    assert_eq!(
        bytes,
        [0xa5, 255, 0xad, 0, 1, 0xad, 9, 0, 0xa9, 3, 0xa5, 255, 0xad, 255, 0]
    );
    let source = fs::read_to_string(p.0.join("main.asm")).unwrap();
    p.write(
        "main.asm",
        source.replace("plus(end_label,1)", "end_label+1"),
    );
    p.run("1", &["build"], true);
    assert_eq!(p.bytes(), bytes);
}
#[test]
fn scoped_function_uses_definition_constants_and_caller_arguments() {
    let p = Project::new("scope", &MOS.replace("Cpu6502", "Cpu6809"));
    p.write(
        "main.asm",
        r#"amount equ 4
fn add_amount(n) = n + amount
    scope child
amount equ 9
    org 0
    lda #add_amount(amount)
    writebin "out.bin",0,2
"#,
    );
    p.run("1", &["build"], true);
    assert_eq!(p.bytes(), [0x86, 13]);
}
#[test]
fn invalid_calls_are_diagnosed() {
    let p = Project::new("bad", MOS);
    for (body, msg) in [
        ("fn trouble(v,v) = v", "Duplicate parameter"),
        ("fn sin(v) = v", "builtin"),
        ("fn again(v) = again(v)", "Recursive"),
        (
            "fn first(v) = second(v)\nfn second(v) = first(v)",
            "Recursive",
        ),
        ("fn calc(v) = v\n    lda calc(1,2)", "takes 1"),
        ("    lda absent(4)", "Unknown function"),
        ("fn frac(v) = v * 0.5\n    lda frac(3)", "float"),
    ] {
        p.write("main.asm", format!("    org 0\n{body}\n"));
        let text = p.run("1", &["build"], false);
        assert!(text.to_lowercase().contains(&msg.to_lowercase()), "{text}");
    }
}

#[test]
fn manual_examples_are_executable_and_private_projects_are_excluded() {
    let p = Project::new("manual", MOS);
    let chapter = include_str!("../assets/guides/functions.md");
    let code = chapter
        .split("```asm\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    p.write("main.asm", code);
    p.run("1", &["build"], true);
    let expected = chapter
        .split("```text\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap()
        .split_whitespace()
        .map(|n| u8::from_str_radix(n, 16).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(p.bytes(), expected);
    let page = p.run("1", &["explain", "spr_row", "--json"], true);
    let topic: serde_json::Value = serde_json::from_str(&page).unwrap();
    assert_eq!(topic["signature"], "fn spr_row(sprite, row)");
    assert!(page.contains("Address of the first byte"));
    assert!(p
        .run("1", &["explain", "syntax", "--json"], true)
        .contains("6502"));
    fs::create_dir(p.0.join("docs")).unwrap();
    p.write("docs/confidential.md", "PRIVATE_PROJECT_TEXT");
    p.run("1", &["docs", "build", "--out", "ref"], true);
    let data = fs::read_to_string(p.0.join("ref/topics.json")).unwrap();
    assert!(!data.contains("PRIVATE_PROJECT_TEXT"));
    let db: serde_json::Value = serde_json::from_str(&data).unwrap();
    let rows = db["topics"].as_array().unwrap();
    let ids = rows
        .iter()
        .map(|r| r["id"].as_str().unwrap())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(ids.len(), rows.len());
    for row in rows {
        for link in row["related"].as_array().unwrap() {
            assert!(ids.contains(link.as_str().unwrap()));
        }
    }
    assert!(ids.contains("6502/functions") && ids.contains("jrisc/depends-on"));
    assert!(!ids.contains("6502/tfr"));
    let pack = include_str!("../assets/guides/filesize.md")
        .split("```asm\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    p.write(
        "gazm.toml",
        "[opts]\ncpu='Cpu68000'\nmadmac-compat=true\nproject-file='main.asm'\n",
    );
    p.write("main.asm", pack);
    p.write("gpu.bin", [1, 2, 3, 4, 0xe4, 0]);
    p.run("1", &["build"], true);
    assert_eq!(p.bytes(), [0, 0xf0, 0x30, 0, 0, 0, 0, 6, 1, 2, 3, 4]);
}

#[test]
fn source_facts_preserve_target_include_and_macro_identity() {
    use gazm::{
        assembler::{facts::SymbolRole, Assembler},
        opts::Opts,
    };
    let p = Project::new("facts", MOS);
    p.write(
        "main.asm",
        r#"    include "nested.asm"
    org $2000
    put $1000
base:
    push_byte(base)
    push_byte(base+1)
    rmb 3
    fdb base
"#,
    );
    p.write("nested.asm", "    include \"definition.asm\"\n");
    p.write(
        "definition.asm",
        "macro push_byte(ptr) {\n    ldx #ptr\n}\n",
    );
    for target in ["first", "second"] {
        let opts = Opts {
            target_name: Some(target.into()),
            assemble_dir: Some(p.0.clone()),
            project_file: "main.asm".into(),
            ..Default::default()
        };
        let asm = Assembler::assemble_with_facts(opts).unwrap();
        let f = asm.asm_out.source_facts.as_ref().unwrap();
        assert_eq!(f.target.as_deref(), Some(target));
        let def = f
            .symbols
            .iter()
            .find(|s| s.role == SymbolRole::Label)
            .unwrap();
        assert_eq!(
            asm.get_symbols()
                .get_symbol_info_from_id(def.id)
                .unwrap()
                .name(),
            "base"
        );
        assert_eq!(
            f.symbols
                .iter()
                .filter(|s| s.role == SymbolRole::Reference && s.id == def.id)
                .count(),
            3
        );
        assert_eq!(
            f.symbols.iter().filter(|s| s.expansion.is_some()).count(),
            2
        );
        assert_eq!(f.writes.len(), 3);
        assert_eq!(f.writes[0].logical, 0x2000..0x2003);
        assert_eq!(f.writes[0].physical, 0x1000..0x1003);
        assert_eq!(f.writes[2].physical, 0x1009..0x100b);
        for (i, w) in f.writes[..2].iter().enumerate() {
            assert!(w.instruction);
            assert_eq!(w.origin.includes.len(), 2);
            let expansion = &f.expansions[w.macros[0]];
            assert_eq!(expansion.call.position.line(), 4 + i);
            assert_eq!(expansion.declaration.includes.len(), 2);
            assert!(asm
                .get_source_info(&w.origin.position)
                .unwrap()
                .file()
                .ends_with("definition.asm"));
        }
    }
}
