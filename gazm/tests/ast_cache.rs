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
