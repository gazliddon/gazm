use std::{fs, process::Command};

#[test]
fn pooled_targets_keep_config_order_and_independent_timings() {
    let dir = std::env::temp_dir().join(format!("gazm-targets-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let mut config = String::new();
    for name in ["small", "medium", "large"] {
        config.push_str(&format!(
            "[[targets]]\nname='{name}'\nproject-file='{name}.asm'\ncpu='Cpu6809'\n"
        ));
    }
    fs::write(dir.join("gazm.toml"), config).unwrap();
    fs::write(dir.join("small.asm"), "    nop\n").unwrap();
    fs::write(dir.join("medium.asm"), "    include \"small.asm\"\n").unwrap();
    fs::write(
        dir.join("large.asm"),
        "    include \"small.asm\"\n    include \"medium.asm\"\n",
    )
    .unwrap();

    for workers in [1, 2, 4] {
        let file = format!("times-{workers}.jsonl");
        let output = Command::new(env!("CARGO_BIN_EXE_gazm"))
            .current_dir(&dir)
            .env("RAYON_NUM_THREADS", workers.to_string())
            .args(["--timings", &file, "check"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let rows: Vec<_> = fs::read_to_string(dir.join(file))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect();
        assert_eq!(rows.len(), 3);
        for (i, name) in ["small", "medium", "large"].iter().enumerate() {
            assert_eq!(rows[i]["target"], *name);
            assert_eq!(rows[i]["source_files"], i + 1);
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn batch_cleanup_preserves_requested_ast_and_reports_write_failures() {
    let dir = std::env::temp_dir().join(format!("gazm-cleanup-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("main.asm"),
        "    org 0\n    fcb 1,2\n    writebin \"out.bin\",0,2\n",
    )
    .unwrap();
    let run = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_gazm"))
            .current_dir(&dir)
            .env("RAYON_NUM_THREADS", "2")
            .args(["asm", "main.asm"])
            .args(extra)
            .output()
            .unwrap()
    };
    let dump = run(&["--ast-file", "tree.txt"]);
    assert!(dump.status.success(), "{dump:?}");
    assert!(fs::read_to_string(dir.join("tree.txt"))
        .unwrap()
        .contains("fcb"));
    assert_eq!(fs::read(dir.join("out.bin")).unwrap(), [1, 2]);

    // An existing directory prevents the parallel output path from writing the ROM.
    fs::remove_file(dir.join("out.bin")).unwrap();
    fs::create_dir(dir.join("out.bin")).unwrap();
    let failed = run(&[]);
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stdout).contains("out.bin"),
        "{failed:?}"
    );
    fs::remove_dir_all(dir).unwrap();
}
