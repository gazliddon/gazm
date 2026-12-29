use std::{fs, process::Command};

#[test]
fn cli_shares_parsed_files_across_processes_and_repairs_bad_entries() {
    let dir = std::env::temp_dir().join(format!("gazm-ast-cli-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("gazm.toml"),
        "[opts]\nproject-file = \"main.gazm\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("main.gazm"),
        "    org 0\n    include \"part.gazm\"\n    writebin \"out.bin\",0,2\n",
    )
    .unwrap();
    let part = dir.join("part.gazm");
    fs::write(&part, "    lda #1\n").unwrap();
    let run = |mode: &str, enabled: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_gazm"));
        cmd.current_dir(&dir)
            .args([mode, "--timings", "stats.jsonl"]);
        if enabled {
            cmd.arg("--ast-cache");
        } else {
            cmd.arg("--no-cache");
        }
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let history = fs::read_to_string(dir.join("stats.jsonl")).unwrap();
        let stats: serde_json::Value =
            serde_json::from_str(history.lines().last().unwrap()).unwrap();
        stats["ast_cache_hits"].as_u64().unwrap()
    };
    assert_eq!(run("check", false), 0);
    assert!(!dir.join(".gazm").exists());
    assert_eq!(run("check", true), 0);
    assert!(!dir.join("out.bin").exists());
    assert_eq!(run("build", true), 2);
    assert_eq!(fs::read(dir.join("out.bin")).unwrap(), [0x86, 1]);
    fs::write(&part, "    lda #2\n").unwrap();
    assert_eq!(run("build", true), 1);
    assert_eq!(fs::read(dir.join("out.bin")).unwrap(), [0x86, 2]);
    let cache = dir.join(".gazm/ast-v1");
    let entries = fs::read_dir(&cache)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(entries.len(), 2);
    fs::write(entries[0].path(), b"truncated").unwrap();
    assert_eq!(run("check", true), 1);
    assert_eq!(run("check", true), 2);
    fs::write(&part, "    lda #99999999999999999999999999\n").unwrap();
    for _ in 0..2 {
        let out = Command::new(env!("CARGO_BIN_EXE_gazm"))
            .current_dir(&dir)
            .args(["check", "--ast-cache"])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("part.gazm"));
    }
    fs::write(&part, "    lda #3\n").unwrap();
    fs::remove_dir_all(dir.join(".gazm")).unwrap();
    fs::write(dir.join(".gazm"), "cache unavailable").unwrap();
    assert_eq!(run("check", true), 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn cached_operands_bind_per_include_and_observe_changed_inputs() {
    let dir = std::env::temp_dir().join(format!("gazm-ir-rebind-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("gazm.toml"), "[opts]\nproject-file='main.gazm'\n").unwrap();
    let caller = |a: u8, b: u8, offset: u8| {
        fs::write(
            dir.join("main.gazm"),
            format!(
                r#"    org $1000
    macro putval(n) {{
        fcb n+{offset}
    }}
    scope first
argval equ {a}
    include "body.gazm"
    scope second
argval equ {b}
    include "body.gazm"
    writebin "out.bin",$1000,*-$1000
"#
            ),
        )
        .unwrap();
    };
    fs::write(
        dir.join("body.gazm"),
        r#"    lda #argval
    putval(argval)
    incbin "blob.bin"
"#,
    )
    .unwrap();
    let run = |expected: &[u8], hits: u64| {
        let result = Command::new(env!("CARGO_BIN_EXE_gazm"))
            .current_dir(&dir)
            .env("GAZM_CACHE_DIR", dir.join("cache"))
            .args(["build", "--timings", "stats.jsonl"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        let rows = fs::read_to_string(dir.join("stats.jsonl")).unwrap();
        let row: serde_json::Value = serde_json::from_str(rows.lines().last().unwrap()).unwrap();
        assert_eq!(row["ir_cache_hits"], hits);
        assert_eq!(row["ast_cache_hits"], 0);
        assert_eq!(fs::read(dir.join("out.bin")).unwrap(), expected);
        fs::remove_file(dir.join("out.bin")).unwrap();
    };
    caller(2, 5, 1);
    fs::write(dir.join("blob.bin"), [7]).unwrap();
    run(&[0x86, 2, 3, 7, 0x86, 5, 6, 7], 0);
    run(&[0x86, 2, 3, 7, 0x86, 5, 6, 7], 2);
    caller(8, 9, 2);
    run(&[0x86, 8, 10, 7, 0x86, 9, 11, 7], 1);
    fs::write(dir.join("blob.bin"), [13]).unwrap();
    run(&[0x86, 8, 10, 13, 0x86, 9, 11, 13], 2);
    let entry = fs::read_dir(dir.join("cache/ir-v1"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(entry, b"truncated").unwrap();
    run(&[0x86, 8, 10, 13, 0x86, 9, 11, 13], 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn default_check_primes_build_and_cache_is_optional() {
    let dir = std::env::temp_dir().join(format!("gazm-auto-cli-{}", std::process::id()));
    let cache = dir.join(".gazm");
    let cwd = dir.join("nested");
    fs::create_dir_all(&cwd).unwrap();
    fs::write(dir.join("gazm.toml"), "[opts]\nproject-file='main.asm'\n").unwrap();
    fs::write(
        dir.join("main.asm"),
        "    org 0\n    lda #1\n    writebin \"out.bin\",0,2\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_gazm"))
            .current_dir(&cwd)
            .env_remove("GAZM_CACHE_DIR")
            .args(args)
            .args(["../gazm.toml", "--timings", "stats.jsonl"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let rows = fs::read_to_string(cwd.join("stats.jsonl")).unwrap();
        let row: serde_json::Value = serde_json::from_str(rows.lines().last().unwrap()).unwrap();
        row["ir_cache_hits"].as_u64().unwrap()
    };
    assert_eq!(run(&["check", "--no-cache"]), 0);
    assert!(!cache.exists());
    assert_eq!(run(&["check"]), 0);
    assert!(!dir.join("out.bin").exists());
    assert_eq!(run(&["build"]), 1);
    assert_eq!(fs::read(dir.join("out.bin")).unwrap(), [0x86, 1]);
    assert_eq!(run(&["check", "--no-cache"]), 0);
    assert!(cache.join("ir-v1").is_dir());
    assert!(!cwd.join(".gazm").exists());
    fs::remove_dir_all(&cache).unwrap();
    fs::write(&cache, "unavailable").unwrap();
    assert_eq!(run(&["check"]), 0);
    fs::remove_dir_all(dir).unwrap();
}
